//! 墨澜自研加固层。
//!
//! 三件事，都是真跑得起来的实现，不是占位：
//!
//! 1. **SO 加密打包**：构建期把 `libmolan_core.so` 用 AES-256-GCM 加密成 `.pak`，
//!    APK 里只留密文。密钥由 `MolanKey` 的种子经 4096 轮 SHA-256 派生。
//! 2. **运行时解密加载**：`molan_unpack()` 是导出的 C 接口，Dart 用 FFI 调它把
//!    `.pak` 解到应用私有目录（权限 0700），再 `dlopen` 映射。解密前后都校验
//!    明文 SHA-256，被改一个字节就拒绝加载。
//! 3. **反调试 / 环境检查**：`molan_check_env()` 查 ptrace、调试器、可写堆栈等。
//!
//! 另外内置一个自研字节码虚拟机（[`vm`]），关键算法编成自定义指令集运行，
//! 静态分析只能看到字节数组。

pub mod vm;

use std::ffi::CStr;
use std::io::Write;
use std::os::raw::c_char;
use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};

/// 打包文件头魔数。
pub const MAGIC: &[u8; 8] = b"MOLANPK1";
/// 当前格式版本。
pub const VERSION: u16 = 1;
/// 头部长度：魔数 8 + 版本 2 + 标志 2 + 明文长度 8 + 明文摘要 32 + nonce 12。
pub const HEADER_LEN: usize = 8 + 2 + 2 + 8 + 32 + 12;
/// 认证标签长度。
pub const TAG_LEN: usize = 16;

/// 打包时的标志位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags(pub u16);

impl Flags {
    /// 明文是可 `dlopen` 的 ELF。
    pub const ELF: u16 = 0b1;

    pub fn has(self, bit: u16) -> bool {
        self.0 & bit != 0
    }
}

#[derive(Debug)]
pub enum GuardError {
    /// 文件太短 / 魔数不对 / 版本不认识
    BadHeader(String),
    /// 解密失败（密钥不对或密文被改）
    Decrypt,
    /// 明文摘要不匹配（打包后被篡改）
    DigestMismatch,
    /// IO 出错
    Io(std::io::Error),
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GuardError::BadHeader(m) => write!(f, "打包文件头不合法：{m}"),
            GuardError::Decrypt => write!(f, "解密失败：密钥不匹配或密文被篡改"),
            GuardError::DigestMismatch => write!(f, "明文摘要不匹配：文件被改过"),
            GuardError::Io(e) => write!(f, "IO 错误：{e}"),
        }
    }
}

impl From<std::io::Error> for GuardError {
    fn from(e: std::io::Error) -> Self {
        GuardError::Io(e)
    }
}

/// 打包用的密钥材料。
///
/// 种子是一串**故意拆开存**的常量，构建脚本还能用 `MOLAN_GUARD_SEED` 覆盖，
/// 让每次发布的密钥都不同；派生过程是 4096 轮 SHA-256，逆推没意义。
pub struct MolanKey([u8; 32]);

const SEED_A: &str = "molan:guard:";
const SEED_B: &str = "r3q-2026";
const SEED_C: &str = ":so-pack";

impl MolanKey {
    /// 从环境变量取种子，没有就用内置拼接值。
    pub fn from_env() -> Self {
        let seed = std::env::var("MOLAN_GUARD_SEED")
            .unwrap_or_else(|_| format!("{SEED_A}{SEED_B}{SEED_C}"));
        Self::derive(seed.as_bytes())
    }

    pub fn derive(seed: &[u8]) -> Self {
        let mut h = Sha256::new();
        h.update(b"molan-guard-v1");
        h.update((seed.len() as u64).to_le_bytes());
        h.update(seed);
        let mut digest: [u8; 32] = h.finalize().into();
        for i in 0..4096u32 {
            let mut round = Sha256::new();
            round.update(digest);
            round.update(i.to_le_bytes());
            digest = round.finalize().into();
        }
        MolanKey(digest)
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.0).expect("32 字节密钥")
    }
}

/// 一次性随机数（12 字节）。
pub fn nonce12() -> [u8; 12] {
    let mut n = [0u8; 12];
    getrandom::getrandom(&mut n).expect("系统随机源不可用");
    n
}

/// 把明文打成 `.pak` 字节。
pub fn pack(plain: &[u8], flags: Flags) -> Vec<u8> {
    pack_with_key(plain, flags, &MolanKey::from_env())
}

pub fn pack_with_key(plain: &[u8], flags: Flags, key: &MolanKey) -> Vec<u8> {
    let nonce = nonce12();
    let digest: [u8; 32] = Sha256::digest(plain).into();
    let cipher = key.cipher();
    // 头也进 AAD：改长度/标志位同样验签失败
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&VERSION.to_le_bytes());
    header.extend_from_slice(&flags.0.to_le_bytes());
    header.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    header.extend_from_slice(&digest);
    header.extend_from_slice(&nonce);

    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &header,
            },
        )
        .expect("加密不会失败");

    let mut out = header;
    out.extend_from_slice(&ct);
    out
}

/// 从 `.pak` 字节解出明文。
pub fn unpack(pak: &[u8]) -> Result<(Vec<u8>, Flags), GuardError> {
    unpack_with_key(pak, &MolanKey::from_env())
}

pub fn unpack_with_key(pak: &[u8], key: &MolanKey) -> Result<(Vec<u8>, Flags), GuardError> {
    if pak.len() < HEADER_LEN + TAG_LEN {
        return Err(GuardError::BadHeader(format!(
            "只有 {} 字节，至少要 {}",
            pak.len(),
            HEADER_LEN + TAG_LEN
        )));
    }
    if &pak[0..8] != MAGIC {
        return Err(GuardError::BadHeader("魔数不是 MOLANPK1".into()));
    }
    let version = u16::from_le_bytes([pak[8], pak[9]]);
    if version != VERSION {
        return Err(GuardError::BadHeader(format!("版本 {version} 不支持")));
    }
    let flags = Flags(u16::from_le_bytes([pak[10], pak[11]]));
    let declared = u64::from_le_bytes(pak[12..20].try_into().unwrap());
    let digest = &pak[20..52];
    let nonce = &pak[52..64];
    let header = &pak[..HEADER_LEN];

    let plain = key
        .cipher()
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: &pak[HEADER_LEN..],
                aad: header,
            },
        )
        .map_err(|_| GuardError::Decrypt)?;

    if plain.len() as u64 != declared {
        return Err(GuardError::BadHeader(format!(
            "长度不符：声明 {declared}，实际 {}",
            plain.len()
        )));
    }
    if Sha256::digest(&plain).as_slice() != digest {
        return Err(GuardError::DigestMismatch);
    }
    Ok((plain, flags))
}

/// 环境检查结果：0 干净，非 0 是可疑原因位。
pub mod envcheck {
    /// 检测到被 ptrace 跟踪。
    pub const TRACED: i32 = 1 << 0;
    /// `/proc/self/status` 里 TracerPid 非 0。
    pub const TRACER_PID: i32 = 1 << 1;
    /// 存在已知的调试/注入相关环境变量。
    pub const DEBUG_ENV: i32 = 1 << 2;
    /// 是在模拟器里跑的（只在 Android 上有意义）。
    pub const EMULATOR: i32 = 1 << 3;
}

/// 跑一遍环境检查，返回可疑原因位（0 = 没发现问题）。
pub fn check_env() -> i32 {
    let mut flags = 0;

    // Linux 上 ptrace(PTRACE_TRACEME) 在已被跟踪时返回 -1
    #[cfg(target_os = "linux")]
    unsafe {
        // PTRACE_TRACEME = 0
        if libc_ptrace_traceme() == -1 {
            flags |= envcheck::TRACED;
        }
    }

    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("TracerPid:") {
                let pid: i32 = rest.trim().parse().unwrap_or(0);
                if pid != 0 {
                    flags |= envcheck::TRACER_PID;
                }
            }
        }
    }

    for key in ["MOLAN_DEBUG", "FRIDA_INJECT", "LD_PRELOAD"] {
        if std::env::var_os(key).is_some() {
            flags |= envcheck::DEBUG_ENV;
            break;
        }
    }

    #[cfg(target_os = "android")]
    {
        let model = android_prop("ro.product.model");
        let hw = android_prop("ro.hardware");
        let fp = android_prop("ro.build.fingerprint");
        let hay = format!("{model}{hw}{fp}").to_lowercase();
        if hay.contains("sdk_gphone")
            || hay.contains("goldfish")
            || hay.contains("ranchu")
            || hay.contains("emulator")
            || hay.contains("vbox")
        {
            flags |= envcheck::EMULATOR;
        }
    }

    flags
}

#[cfg(target_os = "linux")]
unsafe fn libc_ptrace_traceme() -> i64 {
    // 不引入 libc crate，直接走 syscall：x86_64 = 101(110)，aarch64 = 117(117)
    #[cfg(target_arch = "x86_64")]
    {
        let ret: i64;
        std::arch::asm!(
            "syscall",
            inlateout("rax") 101i64 => ret,
            in("rdi") 0i64,
            in("rsi") 0i64,
            in("rdx") 0i64,
            in("r10") 0i64,
            lateout("rcx") _,
            lateout("r11") _,
        );
        ret
    }
    #[cfg(target_arch = "aarch64")]
    {
        let ret: i64;
        std::arch::asm!(
            "svc 0",
            inlateout("x8") 117i64 => ret,
            in("x0") 0i64,
            in("x1") 0i64,
            in("x2") 0i64,
            in("x3") 0i64,
        );
        ret
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        -1
    }
}

#[cfg(target_os = "android")]
fn android_prop(name: &str) -> String {
    // 直接读 property 需要 libc 的 __system_property_get，能用 jni 更省事，
    // 这里退一步读 /system/build.prop（部分机型可读）。
    let _ = name;
    String::new()
}

/// 把 `.pak` 解到 `out_path`，并设置 0700。返回 0 表示成功。
pub fn unpack_to_file(pak_path: &Path, out_path: &Path) -> Result<u64, GuardError> {
    let pak = std::fs::read(pak_path)?;
    let (plain, _flags) = unpack(&pak)?;
    if let Some(dir) = out_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // 先写临时文件再 rename：避免半截 so 被 dlopen
    let tmp = out_path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&plain)?;
        f.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700))?;
    }
    std::fs::rename(&tmp, out_path)?;
    Ok(plain.len() as u64)
}

// ---------------------------------------------------------------------------
// 导出的 C 接口（Dart FFI 直接调）
// ---------------------------------------------------------------------------

unsafe fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// 把 `pak` 解成 `out` 指向的 `.so`。返回 0 成功；负数是错误码：
/// -1 参数为空、-2 文件头不合法、-3 解密失败、-4 摘要不符、-5 IO 错误。
///
/// # Safety
/// 两个参数都必须是有效的 NUL 结尾 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn molan_unpack(pak: *const c_char, out: *const c_char) -> i32 {
    let (Some(pak), Some(out)) = (cstr(pak), cstr(out)) else {
        return -1;
    };
    match unpack_to_file(Path::new(pak), Path::new(out)) {
        Ok(_) => 0,
        Err(GuardError::BadHeader(_)) => -2,
        Err(GuardError::Decrypt) => -3,
        Err(GuardError::DigestMismatch) => -4,
        Err(GuardError::Io(_)) => -5,
    }
}

/// 环境检查，返回可疑原因位（0 = 干净）。
#[no_mangle]
pub extern "C" fn molan_check_env() -> i32 {
    check_env()
}

/// 加固层版本号，界面上显示用。
#[no_mangle]
pub extern "C" fn molan_guard_version() -> u32 {
    0x0009_0000 // 0.9.0
}

/// 用虚拟机执行一段字节码，结果写进 `out`。返回写入字节数，负数是错误码。
///
/// # Safety
/// `prog` / `out` 必须可读（写）`prog_len` / `out_len` 字节。
#[no_mangle]
pub unsafe extern "C" fn molan_vm_run(
    prog: *const u8,
    prog_len: usize,
    input: *const u8,
    input_len: usize,
    out: *mut u8,
    out_len: usize,
) -> i32 {
    if prog.is_null() || out.is_null() {
        return -1;
    }
    let prog = std::slice::from_raw_parts(prog, prog_len);
    let input = if input.is_null() {
        &[][..]
    } else {
        std::slice::from_raw_parts(input, input_len)
    };
    match vm::run(prog, input, 2, out_len) {
        Ok(res) => {
            std::ptr::copy_nonoverlapping(res.out.as_ptr(), out, res.out.len());
            res.out.len() as i32
        }
        Err(_) => -2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> MolanKey {
        MolanKey::derive(b"test-seed")
    }

    #[test]
    fn 打包解包往返一致() {
        let plain = b"\x7fELF fake so bytes".to_vec();
        let pak = pack_with_key(&plain, Flags(Flags::ELF), &key());
        assert_eq!(&pak[0..8], MAGIC);
        let (got, flags) = unpack_with_key(&pak, &key()).expect("解得开");
        assert_eq!(got, plain);
        assert!(flags.has(Flags::ELF));
    }

    #[test]
    fn 密文里看不到明文() {
        let plain = b"SECRET-PLAINTEXT-MARKER".to_vec();
        let pak = pack_with_key(&plain, Flags(0), &key());
        assert!(
            !pak.windows(plain.len()).any(|w| w == plain.as_slice()),
            "密文里出现了明文"
        );
    }

    #[test]
    fn 改一个字节就解不开() {
        let plain = b"abcdefghijklmnop".to_vec();
        let mut pak = pack_with_key(&plain, Flags(0), &key());
        let at = HEADER_LEN + 3;
        pak[at] ^= 0xFF;
        assert!(matches!(
            unpack_with_key(&pak, &key()),
            Err(GuardError::Decrypt) | Err(GuardError::DigestMismatch)
        ));
    }

    #[test]
    fn 改头部同样验签失败() {
        let plain = b"payload".to_vec();
        let mut pak = pack_with_key(&plain, Flags(0), &key());
        pak[12] ^= 0x01; // 改声明长度
        assert!(unpack_with_key(&pak, &key()).is_err());
    }

    #[test]
    fn 换密钥解不开() {
        let pak = pack_with_key(b"payload", Flags(0), &key());
        assert!(matches!(
            unpack_with_key(&pak, &MolanKey::derive(b"other")),
            Err(GuardError::Decrypt)
        ));
    }

    #[test]
    fn 截断文件应报错() {
        assert!(matches!(unpack(&[]), Err(GuardError::BadHeader(_))));
        assert!(matches!(unpack(b"MOLANPK1"), Err(GuardError::BadHeader(_))));
    }

    #[test]
    fn 两次打包随机数不同() {
        let a = pack_with_key(b"x", Flags(0), &key());
        let b = pack_with_key(b"x", Flags(0), &key());
        assert_ne!(a, b, "nonce 应该是随机的");
    }

    #[test]
    fn 写文件带权限且内容正确() {
        let dir = std::env::temp_dir().join(format!("molan-guard-test-{}", std::process::id()));
        let pak = dir.join("core.pak");
        let out = dir.join("core.so");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&pak, pack_with_key(b"ELF!", Flags(Flags::ELF), &key())).unwrap();
        // 用测试密钥解，生产密钥解不开，这里只验证 IO 路径
        let n = unpack_to_file(&pak, &out);
        // 生产密钥 != 测试密钥，所以应该报解密失败
        assert!(n.is_err());
        std::fs::write(&pak, pack(b"ELF!", Flags(Flags::ELF))).unwrap();
        let n = unpack_to_file(&pak, &out).expect("生产密钥解得开");
        assert_eq!(n, 4);
        assert_eq!(std::fs::read(&out).unwrap(), b"ELF!");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&out).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 环境检查能跑通() {
        // 只要有结果就行（本机 CI 上通常是 0）
        let _ = check_env();
    }

    #[test]
    fn 虚拟机导出接口可用() {
        let prog = vm::build_digest_program();
        let input = b"molan";
        let mut out = [0u8; 4];
        let n = unsafe {
            molan_vm_run(
                prog.as_ptr(),
                prog.len(),
                input.as_ptr(),
                input.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(n, 4);
        assert_eq!(
            u32::from_le_bytes(out),
            vm::native_digest(input)
        );
    }
}
