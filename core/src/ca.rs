//! 根 CA 生成/持久化 与 按域名签发叶证书。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose, SanType,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;

pub struct Ca {
    pub ca_cert_pem: String,
    pub ca_key_pem: String,
    cert: rcgen::Certificate,
    key: KeyPair,
    cache: std::sync::Mutex<HashMap<String, Arc<CertifiedKey>>>,
}

impl Ca {
    /// 从 `dir` 载入根 CA；不存在则生成并写盘（root-ca.pem / root-ca.key，权限 600）。
    pub fn load_or_create(dir: &Path) -> Result<Ca> {
        let cert_path = dir.join("root-ca.pem");
        let key_path = dir.join("root-ca.key");
        if cert_path.exists() && key_path.exists() {
            // 复用磁盘上的根 CA：证书 PEM 原样保留用于分发，私钥用于签发叶证书。
            // rcgen 0.13 不能把已有证书反解成 CertificateParams，因此用同一套 DN/CA 约束
            // 重建一个签名用的 issuer 对象；签名私钥一致，客户端用磁盘上的根证书即可验通。
            let ca_cert_pem = std::fs::read_to_string(&cert_path)?;
            let ca_key_pem = std::fs::read_to_string(&key_path)?;
            let key = KeyPair::from_pem(&ca_key_pem).context("解析根 CA 私钥失败")?;
            let cert = issuer_params().self_signed(&key)?;
            return Ok(Ca {
                ca_cert_pem,
                ca_key_pem,
                cert,
                key,
                cache: Default::default(),
            });
        }
        let params = issuer_params();
        let key = KeyPair::generate().context("生成根 CA 密钥失败")?;
        let cert = params.self_signed(&key)?;
        let ca_cert_pem = cert.pem();
        let ca_key_pem = key.serialize_pem();
        std::fs::create_dir_all(dir)?;
        std::fs::write(&cert_path, &ca_cert_pem)?;
        std::fs::write(&key_path, &ca_key_pem)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(Ca {
            ca_cert_pem,
            ca_key_pem,
            cert,
            key,
            cache: Default::default(),
        })
    }

    pub fn data_dir(&self) -> PathBuf {
        PathBuf::new()
    }

    /// 取（或签发）某域名的叶证书，结果按域名缓存。
    pub fn leaf_for(&self, host: &str) -> Result<Arc<CertifiedKey>> {
        if let Some(hit) = self.cache.lock().unwrap().get(host) {
            return Ok(hit.clone());
        }
        let mut params = CertificateParams::default();
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, host);
        params.distinguished_name = dn;
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = rcgen::date_time_ymd(2025, 1, 1);
        params.not_after = rcgen::date_time_ymd(2027, 1, 1);
        let san = match host.parse::<std::net::IpAddr>() {
            Ok(ip) => SanType::IpAddress(ip),
            Err(_) => SanType::DnsName(host.try_into().context("非法 SNI")?),
        };
        params.subject_alt_names = vec![san];
        let leaf_key = KeyPair::generate()?;
        let leaf_cert = params.signed_by(&leaf_key, &self.cert, &self.key)?;

        let cert_chain = vec![CertificateDer::from(leaf_cert.der().to_vec())];
        let key_der = PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into());
        let ck = CertifiedKey::from_der(cert_chain, key_der, &rustls::crypto::ring::default_provider())
            .context("构建叶证书失败")?;
        let ck = Arc::new(ck);
        self.cache
            .lock()
            .unwrap()
            .insert(host.to_string(), ck.clone());
        Ok(ck)
    }
}

/// 根 CA 的参数模板：新建与复用磁盘私钥时共用，保证签发者 DN 一致。
fn issuer_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, "rea-cross Root CA");
    dn.push(DnType::OrganizationName, "rea-cross");
    params.distinguished_name = dn;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params.not_before = rcgen::date_time_ymd(2025, 1, 1);
    params.not_after = rcgen::date_time_ymd(2035, 1, 1);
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
    d.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}
