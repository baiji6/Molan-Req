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

struct Inner {
    cert_pem: String,
    key_pem: String,
    issuer: rcgen::Certificate,
    key: KeyPair,
}

pub struct Ca {
    inner: Mutex<Inner>,
    cache: Mutex<HashMap<String, Arc<CertifiedKey>>>,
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
            cache: Default::default(),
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
            return Ok(hit.clone());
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
        self.cache
            .lock()
            .unwrap()
            .insert(host.to_string(), ck.clone());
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
