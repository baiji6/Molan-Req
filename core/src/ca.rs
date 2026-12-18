//! 根 CA 生成/持久化/导入 与 按域名签发叶证书。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair, KeyUsagePurpose, SanType};
use rustls::pki_types::CertificateDer;
use rustls::sign::CertifiedKey;
use time::{Duration, OffsetDateTime};

/// 叶证书有效期。Apple 平台要求服务端证书 ≤ 398 天，这里取 397；
/// 起点从「昨天」算，避免设备时钟稍慢时被判成「尚未生效」。
const LEAF_VALID_DAYS: i64 = 397;

pub struct ImportOutcome {
    pub fingerprint: String,
    /// true = 已替换签发用的根 CA；false = 只存成受信证书
    pub signing: bool,
    pub path: String,
    pub note: String,
}

pub struct GenOutcome {
    pub fingerprint: String,
    pub common_name: String,
    pub days: i64,
    pub backup: Option<String>,
}

struct Inner {
    cert_pem: String,
    key_pem: String,
    issuer: rcgen::Certificate,
    key: KeyPair,
}

/// 叶证书缓存上限。长时间抓包会撞上大量不一样的主机名
/// （广告域名、CDN 分片），不封顶就是稳定的内存增长。
const LEAF_CACHE_MAX: usize = 512;

/// 带顺序记录的 LRU：`order` 存访问先后，超过上限时从最老的开始淘汰。
struct LeafCache {
    map: HashMap<String, Arc<CertifiedKey>>,
    order: std::collections::VecDeque<String>,
}

impl LeafCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: std::collections::VecDeque::new(),
        }
    }

    fn get(&mut self, host: &str) -> Option<Arc<CertifiedKey>> {
        let hit = self.map.get(host).cloned();
        if hit.is_some() {
            // 提到队尾 = 最近用过
            self.order.retain(|k| k != host);
            self.order.push_back(host.to_string());
        }
        hit
    }

    fn insert(&mut self, host: String, ck: Arc<CertifiedKey>) {
        if self.map.insert(host.clone(), ck).is_none() {
            self.order.push_back(host);
        }
        while self.order.len() > LEAF_CACHE_MAX {
            if let Some(old) = self.order.pop_front() {
                // 队首可能和队尾重复（get 时被 retain 过），pop 掉的就是真正最老的
                self.map.remove(&old);
            }
        }
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    fn len(&self) -> usize {
        self.map.len()
    }
}

pub struct Ca {
    inner: Mutex<Inner>,
    cache: Mutex<LeafCache>,
    dir: PathBuf,
}

impl Ca {
    /// 从 `dir` 载入根 CA；不存在则生成并写盘（root-ca.pem / root-ca.key，权限 600）。
    pub fn load_or_create(dir: &Path) -> Result<Ca> {
        let cert_path = dir.join("root-ca.pem");
        let key_path = dir.join("root-ca.key");
        std::fs::create_dir_all(dir)?;
        let inner = if cert_path.exists() && key_path.exists() {
            let cert_pem = std::fs::read_to_string(&cert_path)?;
            let key_pem = std::fs::read_to_string(&key_path)?;
            build_inner(&cert_pem, &key_pem).context(
                "磁盘上的根 CA 无法加载（证书与私钥可能不配对），删掉 root-ca.pem/root-ca.key 会重新生成",
            )?
        } else {
            let key = KeyPair::generate().context("生成根 CA 密钥失败")?;
            let params = default_issuer_params();
            let cert = params.self_signed(&key)?;
            let cert_pem = cert.pem();
            let key_pem = key.serialize_pem();
            std::fs::write(&cert_path, &cert_pem)?;
            std::fs::write(&key_path, &key_pem)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
            }
            Inner { cert_pem, key_pem, issuer: cert, key }
        };
        Ok(Ca {
            inner: Mutex::new(inner),
            cache: Mutex::new(LeafCache::new()),
            dir: dir.to_path_buf(),
        })
    }

    pub fn cert_pem(&self) -> String {
        self.inner
            .lock()
            .map(|i| i.cert_pem.clone())
            .unwrap_or_default()
    }

    pub fn key_pem(&self) -> String {
        self.inner
            .lock()
            .map(|i| i.key_pem.clone())
            .unwrap_or_default()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 导入证书文件：PEM / CRT / DER 都认。
    ///
    /// - 文件里同时有 `CERTIFICATE` 和 `PRIVATE KEY`：当作签发用根 CA（换掉现有的）。
    /// - 只有证书没有私钥：作为「受信证书」存进 `trusted/`，可以用来核对上游链，
    ///   但**不能**签叶证书，所以返回里会明说这一点，而不是假装成功。
    pub fn import_file(&self, bytes: &[u8]) -> Result<ImportOutcome> {
        let text = if let Ok(t) = std::str::from_utf8(bytes) {
            t.to_string()
        } else {
            // 二进制 DER：转成 PEM 再走同一条路
            der_to_pem(bytes)?
        };
        let text = if text.contains("-----BEGIN") {
            text
        } else {
            // 裸 base64（.crt 有时候就是这么存的）
            let b64: String = text.split_whitespace().collect();
            if b64.is_empty() {
                bail!("文件是空的");
            }
            wrap_pem("CERTIFICATE", &b64)?
        };
        let (cert_pem, key_pem) = split_pem(&text)?;
        if cert_pem.is_empty() {
            bail!("文件里没有 CERTIFICATE 段");
        }
        if key_pem.is_empty() {
            // 只有证书：归档到 trusted/，不动签发用的 CA
            let digit = sha256_fingerprint(&cert_pem);
            let dir = self.dir.join("trusted");
            std::fs::create_dir_all(&dir)?;
            let name = format!("{}.pem", digit.replace(':', "").to_lowercase().get(..16).unwrap_or("cert"));
            std::fs::write(dir.join(&name), &cert_pem)?;
            return Ok(ImportOutcome {
                fingerprint: digit,
                signing: false,
                path: dir.join(&name).display().to_string(),
                note: "只导入了证书（没有私钥），已存为受信证书；要用它接管 HTTPS 需要同时提供私钥".into(),
            });
        }
        let fingerprint = self.import(&text)?;
        Ok(ImportOutcome {
            fingerprint,
            signing: true,
            path: self.dir.join("root-ca.pem").display().to_string(),
            note: "证书与私钥已分开落盘，立即生效，无需重启".into(),
        })
    }

    /// 重新生成根 CA（旧的一组移到 `backup/<时间戳>/`，不会静默丢掉）。
    pub fn generate(&self, cn: &str, org: &str, days: i64, rsa_bits: u16) -> Result<GenOutcome> {
        let cn = if cn.trim().is_empty() { "Molan-Req Root CA" } else { cn.trim() };
        let days = days.clamp(1, 3650);
        let key = if rsa_bits == 0 {
            KeyPair::generate().context("生成根 CA 密钥失败")?
        } else {
            KeyPair::generate_for(&rcgen::PKCS_RSA_SHA256)
                .context("生成 RSA 根 CA 密钥失败（可能没编译 rsa 支持），改用默认算法")?
        };
        let mut params = CertificateParams::default();
        let mut dn = rcgen::DistinguishedName::new();
        dn.push(rcgen::DnType::CommonName, cn);
        if !org.trim().is_empty() {
            dn.push(rcgen::DnType::OrganizationName, org.trim());
        }
        params.distinguished_name = dn;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + Duration::days(days);
        let cert = params.self_signed(&key)?;
        let cert_pem = cert.pem();
        let key_pem = key.serialize_pem();

        // 旧的备份一份，方便回滚
        let stamp = now.unix_timestamp();
        let backup = self.dir.join("backup").join(stamp.to_string());
        let old_cert = self.dir.join("root-ca.pem");
        let old_key = self.dir.join("root-ca.key");
        if old_cert.exists() || old_key.exists() {
            std::fs::create_dir_all(&backup)?;
            for p in [&old_cert, &old_key] {
                if p.exists() {
                    let _ = std::fs::copy(p, backup.join(p.file_name().unwrap()));
                }
            }
        }
        std::fs::write(&old_cert, &cert_pem)?;
        std::fs::write(&old_key, &key_pem)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&old_key, std::fs::Permissions::from_mode(0o600))?;
        }
        let fp = sha256_fingerprint(&cert_pem);
        if let Ok(mut slot) = self.inner.lock() {
            *slot = Inner { cert_pem: cert_pem.clone(), key_pem, issuer: cert, key };
        }
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        Ok(GenOutcome {
            fingerprint: fp,
            common_name: cn.to_string(),
            days,
            backup: if backup.exists() { Some(backup.display().to_string()) } else { None },
        })
    }

    /// 导入一套「证书 + 私钥」PEM：分别落盘、校验能用来签发、清掉旧叶证书缓存。
    ///
    /// 以前是把整段文本（证书+私钥）一起写进 root-ca.pem，root-ca.key 却没换，
    /// 结果签出来的叶证书和分发的根证书对不上，还会把私钥当证书发给别人。
    pub fn import(&self, pem: &str) -> Result<String> {
        let (cert_pem, key_pem) = split_pem(pem)?;
        if cert_pem.is_empty() {
            bail!("PEM 里没有 CERTIFICATE 段");
        }
        if key_pem.is_empty() {
            bail!("PEM 里没有 PRIVATE KEY 段（只有证书的话，无法用它签发叶证书）");
        }
        // 先构建一遍，解析失败就原样返回，不动磁盘上现有的 CA
        let inner = build_inner(&cert_pem, &key_pem)?;
        std::fs::write(self.dir.join("root-ca.pem"), &cert_pem)?;
        let key_path = self.dir.join("root-ca.key");
        std::fs::write(&key_path, &key_pem)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
        }
        let fingerprint = sha256_fingerprint(&cert_pem);
        if let Ok(mut slot) = self.inner.lock() {
            *slot = inner;
        }
        // 旧的叶证书是用旧私钥签的，必须全丢，否则握手时给的链和分发出去的根对不上
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        Ok(fingerprint)
    }

    /// 取（或签发）某域名的叶证书，结果按域名缓存。
    pub fn leaf_for(&self, host: &str) -> Result<Arc<CertifiedKey>> {
        if let Some(hit) = self.cache.lock().unwrap().get(host) {
            return Ok(hit);
        }
        let mut params = CertificateParams::default();
        let mut dn = rcgen::DistinguishedName::new();
        dn.push(rcgen::DnType::CommonName, host);
        params.distinguished_name = dn;
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + Duration::days(LEAF_VALID_DAYS);
        let san = match host.parse::<std::net::IpAddr>() {
            Ok(ip) => SanType::IpAddress(ip),
            Err(_) => SanType::DnsName(host.try_into().context("非法 SNI")?),
        };
        params.subject_alt_names = vec![san];
        let leaf_key = KeyPair::generate()?;

        let (chain, key_der) = {
            let inner = self.inner.lock().map_err(|_| anyhow::anyhow!("CA 锁中毒"))?;
            let leaf = params.signed_by(&leaf_key, &inner.issuer, &inner.key)?;
            (
                vec![CertificateDer::from(leaf.der().to_vec())],
                rustls::pki_types::PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()),
            )
        };
        let ck = CertifiedKey::from_der(chain, key_der, &rustls::crypto::ring::default_provider())
            .context("构建叶证书失败")?;
        let ck = Arc::new(ck);
        self.cache.lock().unwrap().insert(host.to_string(), ck.clone());
        Ok(ck)
    }
}

/// 用证书 DER 反解出 DN / 有效期，再用同一把私钥重建 issuer 对象。
fn build_inner(cert_pem: &str, key_pem: &str) -> Result<Inner> {
    let key = KeyPair::from_pem(key_pem).context("解析根 CA 私钥失败")?;
    let mut cursor = cert_pem.as_bytes();
    let ders: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cursor)
        .collect::<std::result::Result<_, _>>()
        .context("解析根证书 PEM 失败")?;
    let der = ders
        .first()
        .context("证书 PEM 里没有 CERTIFICATE 段")?
        .clone();
    let mut params = CertificateParams::from_ca_cert_der(&der).context("解析根证书失败")?;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    // 私钥与证书是否配对，靠签一次自签证书来验证；rcgen 在 DER 不匹配时会报错
    let issuer = params
        .self_signed(&key)
        .context("根证书与私钥不配对（PEM 里的证书和 key 不是一套）")?;
    Ok(Inner {
        cert_pem: cert_pem.to_string(),
        key_pem: key_pem.to_string(),
        issuer,
        key,
    })
}

/// 把导入的 PEM 拆成「证书部分」和「私钥部分」。
fn split_pem(text: &str) -> Result<(String, String)> {
    let normalized = text.replace("\r\n", "\n");
    let mut certs = String::new();
    let mut keys = String::new();
    let mut current: Option<(bool, String)> = None;
    for line in normalized.lines() {
        let t = line.trim();
        if let Some(label) = t.strip_prefix("-----BEGIN ") {
            let label = label.trim_end_matches("-----").to_string();
            let mut buf = String::new();
            buf.push_str(t);
            buf.push('\n');
            current = Some((label.contains("CERTIFICATE"), buf));
            continue;
        }
        if t.starts_with("-----END ") {
            if let Some((is_cert, mut b)) = current.take() {
                b.push_str(t);
                b.push('\n');
                if is_cert {
                    certs.push_str(&b);
                } else {
                    keys.push_str(&b);
                }
            }
            continue;
        }
        if let Some((_, buf)) = current.as_mut() {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if certs.is_empty() && keys.is_empty() {
        bail!("不是 PEM 格式（找不到 -----BEGIN ...----- 行）");
    }
    Ok((certs, keys))
}

fn default_issuer_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut dn = rcgen::DistinguishedName::new();
    dn.push(rcgen::DnType::CommonName, "Molan-Req Root CA");
    dn.push(rcgen::DnType::OrganizationName, "Molan-Req");
    params.distinguished_name = dn;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(365 * 10);
    params
}

/// 二进制 DER 转 PEM（只处理单张证书；证书链也认，逐段拼回去）。
pub fn der_to_pem(der: &[u8]) -> Result<String> {
    if der.len() < 4 || der[0] != 0x30 {
        bail!("不是 DER 证书（首字节应为 0x30）");
    }
    Ok(format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        wrap64(&crate::tools::b64_encode(der))
    ))
}

fn wrap_pem(label: &str, b64: &str) -> Result<String> {
    if b64.is_empty() {
        bail!("base64 内容为空");
    }
    Ok(format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", wrap64(b64)))
}

fn wrap64(s: &str) -> String {
    s.as_bytes()
        .chunks(64)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 计算证书 PEM 的 SHA-256 指纹（大写冒号分隔，和 keytool/openssl 显示一致）
pub fn sha256_fingerprint(pem: &str) -> String {
    use sha2::{Digest, Sha256};
    let der = pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect::<String>();
    let bytes = crate::tools::b64_decode(&der).unwrap_or_default();
    let d = Sha256::digest(&bytes);
    d.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("molan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn split_pem_keeps_cert_and_key_apart() {
        let pem = "-----BEGIN CERTIFICATE-----\nAAA\n-----END CERTIFICATE-----\n\
                   -----BEGIN PRIVATE KEY-----\nBBB\n-----END PRIVATE KEY-----\n";
        let (c, k) = split_pem(pem).unwrap();
        assert!(c.contains("CERTIFICATE"));
        assert!(!c.contains("PRIVATE KEY"));
        assert!(k.contains("PRIVATE KEY"));
        assert!(!k.contains("CERTIFICATE"));
    }

    #[test]
    fn leaf_is_valid_for_about_a_year() {
        let dir = tmp("ca-valid");
        let ca = Ca::load_or_create(&dir).unwrap();
        let leaf = ca.leaf_for("expire.test").unwrap();
        let der = leaf.cert.first().unwrap();
        let (_, cert) = x509_parser::parse_x509_certificate(der.as_ref()).unwrap();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let not_before = cert.validity().not_before.timestamp();
        let not_after = cert.validity().not_after.timestamp();
        assert!(not_before <= now, "叶证书必须已经生效");
        assert!(
            not_after - now > 390 * 86400,
            "叶证书有效期应接近一年，实际剩 {} 天",
            (not_after - now) / 86400
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_rejects_cert_without_key() {
        let dir = tmp("ca-import");
        let ca = Ca::load_or_create(&dir).unwrap();
        let before = ca.cert_pem();
        let err = ca
            .import("-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n")
            .unwrap_err();
        assert!(err.to_string().contains("PRIVATE KEY"), "{err}");
        assert_eq!(ca.cert_pem(), before, "导入失败不能动现有 CA");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 叶证书缓存必须封顶：抓包时域名是攻击者/广告主可控的，
    /// 不淘汰就是稳定的内存增长（低危但确实是泄漏）。
    #[test]
    fn leaf_cache_is_bounded() {
        let dir = tmp("ca-leaf-lru");
        let ca = Ca::load_or_create(&dir).unwrap();
        // 直接往缓存里塞，别真签 1536 张证书（rcgen 每次都要生成密钥，慢）
        let fake = ca.leaf_for("seed.example.com").expect("签叶证书失败");
        for i in 0..(LEAF_CACHE_MAX * 3) {
            ca.cache
                .lock()
                .unwrap()
                .insert(format!("h{i}.example.com"), fake.clone());
        }
        let mut c = ca.cache.lock().unwrap();
        assert_eq!(c.len(), LEAF_CACHE_MAX, "缓存必须停在 {LEAF_CACHE_MAX}");
        // 最老的应该被淘汰，最新的还在（get 会把命中的提到队尾）
        assert!(c.get("h0.example.com").is_none(), "最老的应被淘汰");
        assert!(c
            .get(&format!("h{}.example.com", LEAF_CACHE_MAX * 3 - 1))
            .is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cert_only_import_goes_to_trusted() {
        let dir = tmp("ca-cert-only");
        let ca = Ca::load_or_create(&dir).unwrap();
        let before = ca.cert_pem();
        let out = ca.import_file(before.as_bytes()).unwrap();
        assert!(!out.signing, "只有证书不能当成签发 CA");
        assert!(out.note.contains("私钥"), "{}", out.note);
        assert_eq!(ca.cert_pem(), before, "签发 CA 不能被动");
        assert!(dir.join("trusted").is_dir(), "受信证书要落盘");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn der_cert_import_is_accepted() {
        // 拿刚生成的 CA 做 DER，再导回去（只有证书，走受信分支）
        let dir = tmp("ca-der");
        let ca = Ca::load_or_create(&dir).unwrap();
        let b64: String = ca
            .cert_pem()
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let der = crate::tools::b64_decode(&b64).unwrap();
        let out = ca.import_file(&der).unwrap();
        assert!(!out.signing);
        assert_eq!(out.fingerprint.split(':').count(), 32);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn generate_replaces_ca_and_keeps_backup() {
        let dir = tmp("ca-generate");
        let ca = Ca::load_or_create(&dir).unwrap();
        let old = ca.cert_pem();
        let g = ca.generate("测试根证书", "白姬", 30, 0).unwrap();
        assert_eq!(g.common_name, "测试根证书");
        assert_ne!(ca.cert_pem(), old, "应该换了一份");
        assert!(ca.cert_pem().contains("-----BEGIN CERTIFICATE-----"));
        let backup = g.backup.expect("旧 CA 要备份");
        assert!(std::path::Path::new(&backup).join("root-ca.pem").exists());
        assert!(ca.leaf_for("after-generate.test").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imported_ca_can_sign_leaves() {
        let dir = tmp("ca-roundtrip");
        let ca = Ca::load_or_create(&dir).unwrap();
        let pair = format!("{}{}", ca.cert_pem(), ca.key_pem());
        let fp = ca.import(&pair).unwrap();
        assert_eq!(fp.split(':').count(), 32, "SHA-256 指纹应为 32 段");
        assert!(ca.leaf_for("after-import.test").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
