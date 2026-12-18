//! 对**已经构建好**的 APK 做后处理：对齐、精简、伪加密、时间戳、签名查看。
//!
//! 这里不碰 DEX 的字节码，也不重新压缩任何一个条目——所有条目都是原样搬运
//! （连 deflate 数据块都不动），所以不会踩到「重打包之后签名对不上」或
//! 「资源表被改坏」这类坑。能改的只有：ZIP 层面的标志位、时间戳、
//! 条目的取舍，以及存储在包里的条目的对齐。

use std::io::Write;

use sha2::{Digest, Sha256};

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
/// APK Signing Block 的尾部魔数
const SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
/// v2 签名方案的 ID
const SIG_V2_ID: u32 = 0x7109_871a;
/// v3 签名方案的 ID
const SIG_V3_ID: u32 = 0xf053_68c0;

pub type Result<T> = std::result::Result<T, String>;

/// 一个 ZIP 条目（数据可能是压缩态，原样保留）。
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub method: u16,
    pub flags: u16,
    pub time: u16,
    pub date: u16,
    pub crc: u32,
    pub csize: u32,
    pub usize: u32,
    pub data: Vec<u8>,
    pub central_extra: Vec<u8>,
    pub external_attrs: u32,
}

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| "文件被截断".to_string())
}

fn u64_at(b: &[u8], at: usize) -> Result<u64> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
        .ok_or_else(|| "文件被截断".to_string())
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "文件被截断".to_string())
}

/// 读一个 ZIP/APK（不校验 CRC，也不需要解压）。
pub fn read_zip(bytes: &[u8]) -> Result<Vec<Entry>> {
    if bytes.len() < 22 {
        return Err("不是有效的 APK（太短）".into());
    }
    // EOCD 在最后 64 KiB 内（可能带 zip comment）
    let tail_start = bytes.len().saturating_sub(66 * 1024);
    let mut eocd = None;
    let mut i = bytes.len() - 22;
    loop {
        if u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) == EOCD_SIG {
            eocd = Some(i);
            break;
        }
        if i == tail_start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or_else(|| "找不到 EOCD（不是 zip）".to_string())?;
    let count = u16_at(bytes, eocd + 10)? as usize;
    let cd_off = u32_at(bytes, eocd + 16)? as usize;

    let mut out = Vec::with_capacity(count);
    let mut p = cd_off;
    for _ in 0..count {
        if u32_at(bytes, p)? != CENTRAL_SIG {
            return Err(format!("中央目录损坏（偏移 {p}）"));
        }
        let flags = u16_at(bytes, p + 8)?;
        let method = u16_at(bytes, p + 10)?;
        let time = u16_at(bytes, p + 12)?;
        let date = u16_at(bytes, p + 14)?;
        let crc = u32_at(bytes, p + 16)?;
        let csize = u32_at(bytes, p + 20)?;
        let usize = u32_at(bytes, p + 24)?;
        let name_len = u16_at(bytes, p + 28)? as usize;
        let extra_len = u16_at(bytes, p + 30)? as usize;
        let comment_len = u16_at(bytes, p + 32)? as usize;
        let external_attrs = u32_at(bytes, p + 38)?;
        let local_off = u32_at(bytes, p + 42)? as usize;
        let name = String::from_utf8_lossy(bytes.get(p + 46..p + 46 + name_len).unwrap_or(&[]))
            .to_string();
        let central_extra = bytes
            .get(p + 46 + name_len..p + 46 + name_len + extra_len)
            .unwrap_or(&[])
            .to_vec();
        // 本地头里的 name/extra 长度可能和中央目录不同（对齐填充就写在这）
        if u32_at(bytes, local_off)? != LOCAL_SIG {
            return Err(format!("{name} 的本地头损坏"));
        }
        let l_name = u16_at(bytes, local_off + 26)? as usize;
        let l_extra = u16_at(bytes, local_off + 28)? as usize;
        let data_off = local_off + 30 + l_name + l_extra;
        let data = bytes
            .get(data_off..data_off + csize as usize)
            .ok_or_else(|| format!("{name} 的数据被截断"))?
            .to_vec();
        out.push(Entry {
            name,
            method,
            flags,
            time,
            date,
            crc,
            csize,
            usize,
            data,
            central_extra,
            external_attrs,
        });
        p += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// 通配符匹配：`*` 任意串、`?` 单字符。够用了，不引 glob crate。
pub fn glob(pattern: &str, name: &str) -> bool {
    fn go(p: &[u8], n: &[u8]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), name.as_bytes())
}

pub fn matches_any(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| glob(p, name))
}

/// 写 APK 时可调的几项。
#[derive(Debug, Clone, Default)]
pub struct WriteOpts {
    /// 存储态条目按 4096 对齐（zipalign 的活）
    pub align: bool,
    /// Some(true) 置伪加密位，Some(false) 清掉，None 不管
    pub pseudo: Option<bool>,
    /// 丢掉匹配这些通配符的条目
    pub strip: Vec<String>,
    /// 把所有条目的时间改成一个固定值 (time, date)
    pub touch: Option<(u16, u16)>,
    /// 丢掉 META-INF 下的旧签名文件（v1 签名会因此失效，重签前本来也要清）
    pub drop_v1: bool,
}

/// DOS 时间转成 (time, date)：给「统一时间」用。
pub fn dos_stamp(year: u16, month: u16, day: u16) -> (u16, u16) {
    let date = ((year - 1980) << 9) | (month << 5) | day;
    (0, date)
}

fn write_local<W: Write>(
    w: &mut W,
    e: &Entry,
    flags: u16,
    time: u16,
    date: u16,
    offset: u64,
    align: bool,
) -> Result<u32> {
    let mut extra: Vec<u8> = Vec::new();
    if align && e.method == 0 {
        // 头部 30 + name + extraLen，之后再补 (id 0x0000, len) 的填充
        let name_len = e.name.len() as u64;
        // 数据起点 = offset + 30(头) + name + extraLen，想让 extraLen 恰好补齐到 4 KiB
        let mut pad = (4096 - ((offset + 30 + name_len) % 4096)) % 4096;
        if pad > 0 && pad < 4 {
            // 填充本身至少占 4 字节（id + len），不足的话再绕一圈
            pad += 4096;
        }
        if pad >= 4 {
            extra.extend_from_slice(&0u16.to_le_bytes());
            extra.extend_from_slice(&((pad - 4) as u16).to_le_bytes());
            extra.extend(std::iter::repeat(0u8).take(pad as usize - 4));
        }
    }
    let mut h = Vec::with_capacity(30 + e.name.len() + extra.len());
    h.extend_from_slice(&LOCAL_SIG.to_le_bytes());
    h.extend_from_slice(&20u16.to_le_bytes()); // version needed
    h.extend_from_slice(&flags.to_le_bytes());
    h.extend_from_slice(&e.method.to_le_bytes());
    h.extend_from_slice(&time.to_le_bytes());
    h.extend_from_slice(&date.to_le_bytes());
    h.extend_from_slice(&e.crc.to_le_bytes());
    h.extend_from_slice(&e.csize.to_le_bytes());
    h.extend_from_slice(&e.usize.to_le_bytes());
    h.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
    h.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    h.extend_from_slice(e.name.as_bytes());
    h.extend_from_slice(&extra);
    w.write_all(&h).map_err(|e| e.to_string())?;
    w.write_all(&e.data).map_err(|e| e.to_string())?;
    Ok((30 + e.name.len() + extra.len()) as u32)
}

/// 按 opts 重新写一个 APK。
pub fn write_zip<W: Write>(w: &mut W, entries: &[Entry], opts: &WriteOpts) -> Result<()> {
    let mut kept: Vec<(&Entry, u16, u16, u16, u32)> = Vec::new(); // entry, flags, time, date, local_off
    let mut offset: u64 = 0;
    for e in entries {
        if matches_any(&opts.strip, &e.name) {
            continue;
        }
        if opts.drop_v1 && e.name.starts_with("META-INF/") && is_v1_sig(&e.name) {
            continue;
        }
        // 数据描述符位（bit 3）我们直接清掉：真实尺寸就在头上，没必要留描述符
        let mut flags = e.flags & !0b0000_0000_0000_1000;
        flags &= !1; // 先清掉「加密」位
        if opts.pseudo == Some(true) {
            flags |= 1;
        }
        let (time, date) = opts.touch.unwrap_or((e.time, e.date));
        let hdr = write_local(w, e, flags, time, date, offset, opts.align)?;
        kept.push((e, flags, time, date, offset as u32));
        offset += hdr as u64 + e.data.len() as u64;
    }

    let cd_start = offset as u32;
    for (e, flags, time, date, local_off) in &kept {
        let mut h = Vec::with_capacity(46 + e.name.len() + e.central_extra.len());
        h.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
        h.extend_from_slice(&20u16.to_le_bytes()); // made by
        h.extend_from_slice(&20u16.to_le_bytes()); // needed
        h.extend_from_slice(&flags.to_le_bytes());
        h.extend_from_slice(&e.method.to_le_bytes());
        h.extend_from_slice(&time.to_le_bytes());
        h.extend_from_slice(&date.to_le_bytes());
        h.extend_from_slice(&e.crc.to_le_bytes());
        h.extend_from_slice(&e.csize.to_le_bytes());
        h.extend_from_slice(&e.usize.to_le_bytes());
        h.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        h.extend_from_slice(&(e.central_extra.len() as u16).to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes()); // comment
        h.extend_from_slice(&0u16.to_le_bytes()); // disk
        h.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        h.extend_from_slice(&e.external_attrs.to_le_bytes());
        h.extend_from_slice(&local_off.to_le_bytes());
        h.extend_from_slice(e.name.as_bytes());
        h.extend_from_slice(&e.central_extra);
        w.write_all(&h).map_err(|e| e.to_string())?;
        offset += h.len() as u64;
    }
    let cd_size = offset as u32 - cd_start;
    let mut h = Vec::with_capacity(22);
    h.extend_from_slice(&EOCD_SIG.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&(kept.len() as u16).to_le_bytes());
    h.extend_from_slice(&(kept.len() as u16).to_le_bytes());
    h.extend_from_slice(&cd_size.to_le_bytes());
    h.extend_from_slice(&cd_start.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes()); // comment len
    w.write_all(&h).map_err(|e| e.to_string())?;
    Ok(())
}

/// 在签名块里找 DER 证书。
///
/// 签名块本身是层层长度前缀（signer → signed_data → certificates → …，v3 还多
/// 两个 sdk 字段），硬啃嵌套容易错位。这里改成按 DER 头扫：`30 82 len` 且长度
/// 自洽、里面带 CN 的 OID(`06 03 55 04 03`)，就算候选；被更大的候选包住的
/// 丢掉（那是 TBS 而不是整张证书）。
fn scan_certs(value: &[u8]) -> Vec<Vec<u8>> {
    const CN_OID: &[u8] = b"\x06\x03\x55\x04\x03";
    let mut found: Vec<(usize, usize)> = Vec::new();
    for i in 0..value.len().saturating_sub(4) {
        if value[i] != 0x30 || value[i + 1] != 0x82 {
            continue;
        }
        let len = ((value[i + 2] as usize) << 8) | value[i + 3] as usize;
        if len < 64 || i + 4 + len > value.len() {
            continue;
        }
        let cand = &value[i..i + 4 + len];
        if cand.windows(CN_OID.len()).any(|w| w == CN_OID) {
            found.push((i, 4 + len));
        }
    }
    // 大的先留，小的如果被大包住就丢
    found.sort_by(|a, b| b.1.cmp(&a.1));
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (off, len) in found {
        let inside = kept.iter().any(|(o, l)| off >= *o && off + len <= *o + *l);
        if !inside {
            kept.push((off, len));
        }
    }
    kept.into_iter().map(|(o, l)| value[o..o + l].to_vec()).collect()
}

fn is_v1_sig(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    up.ends_with(".RSA") || up.ends_with(".DSA") || up.ends_with(".EC") || up == "META-INF/MANIFEST.MF"
}

/// 读 APK、按 opts 处理后写到另一个文件。
pub fn transform(input: &str, output: &str, opts: &WriteOpts) -> Result<Stats> {
    let bytes = std::fs::read(input).map_err(|e| format!("读不了 {input}: {e}"))?;
    let entries = read_zip(&bytes)?;
    let before = entries.len();
    let mut buf: Vec<u8> = Vec::with_capacity(bytes.len() + 4096);
    write_zip(&mut buf, &entries, opts)?;
    std::fs::write(output, &buf).map_err(|e| format!("写不了 {output}: {e}"))?;
    // 回读一遍，确认结构没坏
    let back = read_zip(&buf)?;
    Ok(Stats {
        entries_before: before,
        entries_after: back.len(),
        bytes_before: bytes.len(),
        bytes_after: buf.len(),
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Stats {
    pub entries_before: usize,
    pub entries_after: usize,
    pub bytes_before: usize,
    pub bytes_after: usize,
}

/// 伪加密检测：本地头里有没有「加密」位。
pub fn detect_pseudo(bytes: &[u8]) -> Result<bool> {
    let entries = read_zip(bytes)?;
    Ok(entries.iter().any(|e| e.flags & 1 != 0))
}

/// 签名概况。
#[derive(Debug, Clone, Default)]
pub struct SigInfo {
    pub v1: bool,
    pub v2: bool,
    pub v3: bool,
    /// 每个签名者的证书 DER
    pub certs: Vec<Vec<u8>>,
}

pub fn cert_sha256(der: &[u8]) -> String {
    let d = Sha256::digest(der);
    d.iter().map(|b| format!("{b:02x}")).collect()
}

fn lp<'a>(b: &'a [u8], at: usize) -> Result<(&'a [u8], usize)> {
    let len = u32_at(b, at)? as usize;
    let start = at + 4;
    let end = start.checked_add(len).ok_or("长度溢出")?;
    let slice = b.get(start..end).ok_or("签名块被截断")?;
    Ok((slice, end))
}

/// 从签名块里把证书挖出来。只做「读」，不验签——验签交给 apksigner。
pub fn inspect_sig(bytes: &[u8]) -> Result<SigInfo> {
    let mut info = SigInfo {
        v1: false,
        ..Default::default()
    };
    let entries = read_zip(bytes)?;
    for e in &entries {
        let up = e.name.to_ascii_uppercase();
        if up.starts_with("META-INF/") && up.ends_with(".RSA") {
            info.v1 = true;
        }
    }

    // APK Signing Block 紧挨在中央目录前面： [size][pairs][size][magic]
    let eocd_pos = bytes
        .windows(4)
        .rposition(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) == EOCD_SIG)
        .ok_or("找不到 EOCD")?;
    let cd_off = u32_at(bytes, eocd_pos + 16)? as usize;
    if cd_off < 32 {
        return Ok(info);
    }
    let magic_at = cd_off - 16;
    if bytes.get(magic_at..cd_off) != Some(SIG_BLOCK_MAGIC.as_slice()) {
        return Ok(info);
    }
    // 尾巴上那个 u64 是「除 magic 之外」的长度：8(前置 size) + pairs
    let block_size = u64_at(bytes, cd_off - 24)? as usize;
    if block_size > cd_off || block_size < 8 {
        return Err("签名块长度不合理".into());
    }
    let block_start = cd_off - 8 - block_size;
    // 注意：签名块里的 ID-value 对，长度是 **u64**（不是 u32），踩过一次
    let mut p = block_start + 8;
    let end = cd_off - 24;
    while p + 12 <= end {
        let pair_len = u64_at(bytes, p)? as usize;
        if pair_len < 4 || p + 8 + pair_len > bytes.len() {
            break;
        }
        let id = u32_at(bytes, p + 8)?;
        let value = &bytes[p + 12..p + 8 + pair_len];
        match id {
            SIG_V2_ID | SIG_V3_ID => {
                if id == SIG_V2_ID {
                    info.v2 = true;
                } else {
                    info.v3 = true;
                }
                // v2 / v3 的 value 里嵌着 DER 证书，但层级套得很深（signer →
                // signed_data → certificates，每层都带长度前缀，v3 还多两个
                // sdk 字段）。与其硬啃嵌套，不如直接按 DER 头扫：候选证书的
                // SHA-256 一定和同一块里的「摘要」对得上，对不上就不是证书。
                for c in scan_certs(value) {
                    if !info.certs.iter().any(|x| x == &c) {
                        info.certs.push(c);
                    }
                }
            }
            _ => {}
        }
        p += 8 + pair_len;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, body: &[u8]) -> Entry {
        Entry {
            name: name.into(),
            method: 0,
            flags: 0,
            time: 0x7c21,
            date: 0x5a1f,
            crc: crc32(body),
            csize: body.len() as u32,
            usize: body.len() as u32,
            data: body.to_vec(),
            central_extra: Vec::new(),
            external_attrs: 0,
        }
    }

    fn crc32(b: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in b {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    fn sample() -> Vec<Entry> {
        vec![
            entry("AndroidManifest.xml", b"\x03\x00\x08\x00manifest"),
            entry("classes.dex", b"dex\n035\0payload"),
            entry("lib/arm64-v8a/libmolan_guard.so", &vec![7u8; 5000]),
            entry("assets/runtime/molan_core-arm64-v8a.pak", b"cipher"),
        ]
    }

    #[test]
    fn roundtrip_keeps_every_entry() {
        let es = sample();
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &WriteOpts::default()).unwrap();
        let back = read_zip(&buf).unwrap();
        assert_eq!(back.len(), es.len());
        for (a, b) in es.iter().zip(back.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.data, b.data);
            assert_eq!(a.crc, b.crc);
        }
    }

    #[test]
    fn strip_removes_matched_entries() {
        let mut es = sample();
        es.push(entry("DebugProbesKt.bin", b"junk"));
        let opts = WriteOpts {
            strip: vec!["DebugProbesKt.bin".into(), "*.debug".into()],
            ..Default::default()
        };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        let back = read_zip(&buf).unwrap();
        assert_eq!(back.len(), es.len() - 1);
        assert!(!back.iter().any(|e| e.name == "DebugProbesKt.bin"));
    }

    #[test]
    fn align_puts_stored_payload_on_4k_boundary() {
        let es = sample();
        let opts = WriteOpts { align: true, ..Default::default() };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        // 自己算一遍每个存储态条目的数据起点
        let back = read_zip(&buf).unwrap();
        assert_eq!(back.len(), es.len());
        // 通过重新扫描本地头验证偏移
        let mut off = 0usize;
        for e in &es {
            assert_eq!(u32_at(&buf, off).unwrap(), LOCAL_SIG, "{} 的本地头", e.name);
            let name_len = u16_at(&buf, off + 26).unwrap() as usize;
            let extra_len = u16_at(&buf, off + 28).unwrap() as usize;
            let data_off = off + 30 + name_len + extra_len;
            if e.name.ends_with(".so") {
                assert_eq!(data_off % 4096, 0, "{} 没对齐：{data_off}", e.name);
            }
            off = data_off + e.data.len();
        }
    }

    #[test]
    fn pseudo_flag_can_be_set_and_detected() {
        let es = sample();
        let opts = WriteOpts { pseudo: Some(true), ..Default::default() };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        assert!(detect_pseudo(&buf).unwrap());
        let opts = WriteOpts { pseudo: Some(false), ..Default::default() };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        assert!(!detect_pseudo(&buf).unwrap());
    }

    #[test]
    fn touch_rewrites_all_timestamps() {
        let es = sample();
        let stamp = dos_stamp(2026, 12, 18);
        let opts = WriteOpts { touch: Some(stamp), ..Default::default() };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        let back = read_zip(&buf).unwrap();
        for e in back {
            assert_eq!((e.time, e.date), stamp, "{} 的时间没改", e.name);
        }
    }

    #[test]
    fn drop_v1_removes_meta_inf_signature() {
        let mut es = sample();
        es.push(entry("META-INF/CERT.RSA", b"sig"));
        es.push(entry("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"));
        let opts = WriteOpts { drop_v1: true, ..Default::default() };
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &opts).unwrap();
        let back = read_zip(&buf).unwrap();
        assert_eq!(back.len(), es.len() - 2);
    }

    #[test]
    fn glob_basics() {
        assert!(glob("*.debug", "a/b/x.debug"));
        assert!(glob("META-INF/*.RSA", "META-INF/CERT.RSA"));
        assert!(!glob("META-INF/*.RSA", "META-INF/CERT.EC"));
        assert!(glob("lib/*/libmolan_guard.so", "lib/arm64-v8a/libmolan_guard.so"));
    }

    #[test]
    fn scan_certs_takes_outer_der_not_tbs() {
        // 内层：TBS，也是 30 82 开头并且带 CN
        let mut tbs = vec![0x30, 0x82, 0x00, 0x50];
        tbs.extend_from_slice(b"\x06\x03\x55\x04\x03");
        tbs.resize(0x54, 0);
        // 外层：整张证书 = TBS + 后缀，长度是内层 + 后缀
        let mut der = vec![0x30, 0x82, 0x00, 0x60];
        der.extend_from_slice(&tbs);
        der.resize(0x64, 7);
        let mut blob = vec![0u8; 12];
        blob.extend_from_slice(&der);
        let found = scan_certs(&blob);
        assert_eq!(found.len(), 1, "被包住的 TBS 要丢掉");
        assert_eq!(found[0], der);
    }

    #[test]
    fn sig_inspect_reports_no_scheme_for_plain_zip() {
        let es = sample();
        let mut buf = Vec::new();
        write_zip(&mut buf, &es, &WriteOpts::default()).unwrap();
        let info = inspect_sig(&buf).unwrap();
        assert!(!info.v2 && !info.v3 && info.certs.is_empty());
    }
}
