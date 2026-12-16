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

pub fn load_config(data_dir: &Path) -> Config {
    std::fs::read_to_string(config_path(data_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_config(data_dir: &Path, cfg: &Config) -> Result<()> {
    let text = serde_json::to_string_pretty(cfg)?;
    std::fs::write(config_path(data_dir), text).context("写 storage.json 失败")?;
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
}
