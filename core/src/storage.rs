//! 快照保存：本地文件 / WebDAV / FTP 三种去处。

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::net;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// local | webdav | ftp
    pub kind: String,
    /// webdav 填目录 URL（如 https://dav.example.com/remote.php/dav/files/me），ftp 填 host:port
    pub url: String,
    pub username: String,
    pub password: String,
    /// 远端文件名/相对路径
    pub path: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            kind: "local".into(),
            url: String::new(),
            username: String::new(),
            password: String::new(),
            path: "molan-req/backup.json".into(),
        }
    }
}

pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("storage.json")
}

/// 落盘的密码前缀，标明这一串是密文。
const SECRET_PREFIX: &str = "enc:v1:";

fn secret_key(data_dir: &Path) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let path = data_dir.join(".secret-key");
    let raw = if path.exists() {
        std::fs::read(&path).context("读 .secret-key 失败")?
    } else {
        let mut k = [0u8; 32];
        {
            use std::io::Read;
            std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut k))
                .context("读 /dev/urandom 失败")?;
        }
        std::fs::write(&path, k).context("写 .secret-key 失败")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        k.to_vec()
    };
    // 磁盘上存 32 字节随机数，实际使用的 AES key 由它派生
    Ok(Sha256::digest(&raw).into())
}

/// 明文 → `enc:v1:<base64(iv || 密文)>`。IV 每次随机。
fn encrypt_secret(key: &[u8; 32], plain: &str) -> Result<String> {
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    if plain.is_empty() {
        return Ok(String::new());
    }
    let mut iv = [0u8; 16];
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut iv))
            .context("读 /dev/urandom 失败")?;
    }
    let enc = cbc::Encryptor::<aes::Aes256>::new_from_slices(key, &iv)
        .map_err(|_| anyhow!("AES key 长度不对"))?
        .encrypt_padded_vec_mut::<Pkcs7>(plain.as_bytes());
    let mut out = Vec::with_capacity(16 + enc.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&enc);
    Ok(format!("{SECRET_PREFIX}{}", crate::tools::b64_encode(&out)))
}

fn decrypt_secret(key: &[u8; 32], stored: &str) -> String {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    let Some(b64) = stored.strip_prefix(SECRET_PREFIX) else {
        return stored.to_string(); // 旧版本的明文配置，读出来照样能用
    };
    let Ok(raw) = crate::tools::b64_decode(b64) else {
        return String::new();
    };
    if raw.len() < 17 {
        return String::new();
    }
    let (iv, ct) = raw.split_at(16);
    match cbc::Decryptor::<aes::Aes256>::new_from_slices(key, iv)
        .map_err(|_| anyhow!("AES key 长度不对"))
        .and_then(|d| d.decrypt_padded_vec_mut::<Pkcs7>(ct).map_err(|_| anyhow!("解密失败")))
    {
        Ok(plain) => String::from_utf8_lossy(&plain).to_string(),
        Err(_) => String::new(),
    }
}

pub fn load_config(data_dir: &Path) -> Config {
    let mut cfg: Config = std::fs::read_to_string(config_path(data_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if let Ok(key) = secret_key(data_dir) {
        cfg.password = decrypt_secret(&key, &cfg.password);
    }
    cfg
}

/// 写配置：密码用 `.secret-key` 派生出的 AES-256 加密，文件权限 600。
pub fn save_config(data_dir: &Path, cfg: &Config) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let key = secret_key(data_dir)?;
    let mut on_disk = cfg.clone();
    on_disk.password = encrypt_secret(&key, &cfg.password)?;
    let text = serde_json::to_string_pretty(&on_disk)?;
    let path = config_path(data_dir);
    std::fs::write(&path, text).context("写 storage.json 失败")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn mask(cfg: &Config) -> serde_json::Value {
    serde_json::json!({
        "kind": cfg.kind,
        "url": cfg.url,
        "username": cfg.username,
        "password": if cfg.password.is_empty() { "" } else { "******" },
        "path": cfg.path,
    })
}

pub async fn put(cfg: &Config, data: &[u8], data_dir: &Path) -> Result<String> {
    match cfg.kind.as_str() {
        "local" => {
            let dest = data_dir.join("backup.json");
            std::fs::write(&dest, data).context("写本地快照失败")?;
            Ok(format!("local:{}", dest.display()))
        }
        "webdav" => webdav_put(cfg, data).await,
        "ftp" => ftp_put(cfg, data).await,
        other => bail!("未知保存方式: {other}"),
    }
}

pub async fn get(cfg: &Config, data_dir: &Path) -> Result<Vec<u8>> {
    match cfg.kind.as_str() {
        "local" => std::fs::read(data_dir.join("backup.json")).context("读本地快照失败"),
        "webdav" => webdav_get(cfg).await,
        "ftp" => ftp_get(cfg).await,
        other => bail!("未知保存方式: {other}"),
    }
}

fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn basic_auth(user: &str, pass: &str) -> String {
    format!("Basic {}", crate::net::base64(format!("{user}:{pass}").as_bytes()))
}

async fn webdav_put(cfg: &Config, data: &[u8]) -> Result<String> {
    if cfg.url.is_empty() {
        bail!("webdav 需要填服务器地址");
    }
    let url = join_url(&cfg.url, &cfg.path);
    let resp = net::request(
        "PUT",
        &url,
        &[
            ("Authorization".into(), basic_auth(&cfg.username, &cfg.password)),
            ("Content-Type".into(), "application/json".into()),
        ],
        data,
    )
    .await?;
    if !(200..300).contains(&resp.status) {
        bail!("WebDAV 保存失败 HTTP {}: {}", resp.status, resp.text().chars().take(200).collect::<String>());
    }
    Ok(format!("webdav:{url} ({} 字节)", data.len()))
}

async fn webdav_get(cfg: &Config) -> Result<Vec<u8>> {
    let url = join_url(&cfg.url, &cfg.path);
    let resp = net::request(
        "GET",
        &url,
        &[("Authorization".into(), basic_auth(&cfg.username, &cfg.password))],
        b"",
    )
    .await?;
    if resp.status != 200 {
        bail!("WebDAV 读取失败 HTTP {}", resp.status);
    }
    Ok(resp.body)
}

async fn read_reply(r: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<String> {
    let mut out = String::new();
    loop {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(20), r.read_line(&mut line))
            .await
            .map_err(|_| anyhow!("FTP 响应超时"))??;
        if n == 0 {
            bail!("FTP 连接被关闭");
        }
        out.push_str(&line);
        // 多行响应形如 "227-..."，最后一行第 4 个字符是空格
        let b = line.as_bytes();
        if b.len() >= 4 && b[3] == b' ' {
            break;
        }
    }
    Ok(out.trim_end().to_string())
}

fn code(reply: &str) -> u16 {
    reply
        .lines()
        .last()
        .and_then(|l| l.get(..3))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

async fn ftp_login(cfg: &Config) -> Result<(tokio::net::tcp::OwnedWriteHalf, BufReader<tokio::net::tcp::OwnedReadHalf>)> {
    let addr = if cfg.url.contains(':') {
        cfg.url.clone()
    } else {
        format!("{}:21", cfg.url)
    };
    let stream = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(&addr))
        .await
        .map_err(|_| anyhow!("连接 FTP {addr} 超时"))?
        .with_context(|| format!("连接 FTP {addr} 失败"))?;
    let (rd, mut wr) = stream.into_split();
    let mut br = BufReader::new(rd);
    let greet = read_reply(&mut br).await?;
    if code(&greet) != 220 {
        bail!("FTP 欢迎语异常: {greet}");
    }
    let cmds = [
        format!("USER {}", cfg.username),
        format!("PASS {}", cfg.password),
        "TYPE I".to_string(),
    ];
    for c in cmds {
        wr.write_all(format!("{c}\r\n").as_bytes()).await?;
        wr.flush().await?;
        let r = read_reply(&mut br).await?;
        let cd = code(&r);
        if !(200..=399).contains(&cd) {
            bail!("FTP 命令失败: {r}");
        }
    }
    Ok((wr, br))
}

async fn ftp_pasv(
    wr: &mut tokio::net::tcp::OwnedWriteHalf,
    br: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> Result<TcpStream> {
    wr.write_all(b"PASV\r\n").await?;
    wr.flush().await?;
    let r = read_reply(br).await?;
    let start = r.find('(').ok_or_else(|| anyhow!("PASV 响应异常: {r}"))?;
    let end = r.find(')').ok_or_else(|| anyhow!("PASV 响应异常: {r}"))?;
    let nums: Vec<u16> = r[start + 1..end]
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    if nums.len() != 6 {
        bail!("PASV 端口解析失败: {r}");
    }
    let host = format!("{}.{}.{}.{}", nums[0], nums[1], nums[2], nums[3]);
    let port = nums[4] * 256 + nums[5];
    TcpStream::connect((host.as_str(), port))
        .await
        .context("连接 FTP 数据端口失败")
}

async fn ftp_put(cfg: &Config, data: &[u8]) -> Result<String> {
    let (mut wr, mut br) = ftp_login(cfg).await?;
    let mut data_sock = ftp_pasv(&mut wr, &mut br).await?;
    wr.write_all(format!("STOR {}\r\n", cfg.path).as_bytes()).await?;
    wr.flush().await?;
    let r = read_reply(&mut br).await?;
    if code(&r) != 150 && code(&r) != 125 {
        bail!("FTP STOR 被拒绝: {r}");
    }
    data_sock.write_all(data).await?;
    data_sock.flush().await?;
    drop(data_sock);
    let done = read_reply(&mut br).await?;
    wr.write_all(b"QUIT\r\n").await?;
    let _ = wr.flush().await;
    if code(&done) != 226 {
        bail!("FTP 传输未确认: {done}");
    }
    Ok(format!("ftp:{}/{} ({} 字节)", cfg.url, cfg.path, data.len()))
}

async fn ftp_get(cfg: &Config) -> Result<Vec<u8>> {
    let (mut wr, mut br) = ftp_login(cfg).await?;
    let mut data_sock = ftp_pasv(&mut wr, &mut br).await?;
    wr.write_all(format!("RETR {}\r\n", cfg.path).as_bytes()).await?;
    wr.flush().await?;
    let r = read_reply(&mut br).await?;
    if code(&r) != 150 && code(&r) != 125 {
        bail!("FTP RETR 被拒绝: {r}");
    }
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        use tokio::io::AsyncReadExt;
        let n = data_sock.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    drop(data_sock);
    let _ = read_reply(&mut br).await;
    wr.write_all(b"QUIT\r\n").await?;
    let _ = wr.flush().await;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_auth() {
        assert_eq!(join_url("https://d.test/a/", "/b/c.json"), "https://d.test/a/b/c.json");
        assert_eq!(basic_auth("u", "p"), "Basic dTpw");
        assert_eq!(Config::default().kind, "local");
        assert!(mask(&Config { password: "secret".into(), ..Default::default() })["password"] == "******");
    }

    #[test]
    fn ftp_code_parsing() {
        assert_eq!(code("220 ready"), 220);
        assert_eq!(code("150-a\n150 b"), 150);
    }

    #[test]
    fn password_is_encrypted_on_disk() {
        let dir = std::env::temp_dir().join(format!("molan-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config {
            kind: "webdav".into(),
            url: "https://dav.test/".into(),
            username: "me".into(),
            password: "p@ssw0rd!".into(),
            path: "b.json".into(),
        };
        save_config(&dir, &cfg).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(!raw.contains("p@ssw0rd!"), "密码不能明文落盘: {raw}");
        assert!(raw.contains(SECRET_PREFIX));
        // 读回来还是明文，界面要能显示/编辑
        assert_eq!(load_config(&dir).password, "p@ssw0rd!");
        // 每次加密都用新 IV
        save_config(&dir, &cfg).unwrap();
        let raw2 = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert_ne!(raw, raw2, "IV 必须随机，不能出现相同的密文");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
