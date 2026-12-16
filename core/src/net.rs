//! 极简 HTTP 客户端：给「检测更新」「云端保存」用，只支持 HTTP/1.1。

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::http1::{self, Head};

pub fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18 & 63) as usize] as char);
        out.push(T[(n >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn split_url(url: &str) -> Result<(String, String, String, u16)> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| anyhow!("URL 缺少 scheme: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h.to_string(), p.parse::<u16>()?)
        }
        _ => (
            authority.to_string(),
            if scheme == "https" { 443 } else { 80 },
        ),
    };
    Ok((scheme.to_string(), host, path, port))
}

pub async fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<Response> {
    let (scheme, host, path, port) = split_url(url)?;
    let mut head = Head {
        line: format!("{method} {path} HTTP/1.1"),
        headers: headers.to_vec(),
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    head.set(
        "Host",
        &if port == default_port {
            host.clone()
        } else {
            format!("{host}:{port}")
        },
    );
    head.set("Connection", "close");
    head.set("User-Agent", "Molan-Req/0.7");
    if !body.is_empty() {
        head.set("Content-Length", &body.len().to_string());
    }

    let sock = tokio::time::timeout(Duration::from_secs(20), TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| anyhow!("连接 {host}:{port} 超时"))?
        .with_context(|| format!("连接 {host}:{port} 失败"))?;

    let raw = if scheme == "https" {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cfg = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = TlsConnector::from(std::sync::Arc::new(cfg));
        let name = ServerName::try_from(host.clone()).map_err(|_| anyhow!("非法域名 {host}"))?;
        let mut tls = connector.connect(name, sock).await.context("TLS 握手失败")?;
        http1::write_head(&mut tls, &head.line, &head.headers).await?;
        if !body.is_empty() {
            tls.write_all(body).await?;
        }
        tls.flush().await?;
        let mut r = BufReader::new(tls);
        read_resp(&mut r).await?
    } else {
        let mut plain = sock;
        http1::write_head(&mut plain, &head.line, &head.headers).await?;
        if !body.is_empty() {
            plain.write_all(body).await?;
        }
        plain.flush().await?;
        let mut r = BufReader::new(plain);
        read_resp(&mut r).await?
    };
    Ok(raw)
}

async fn read_resp<R: tokio::io::AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Response> {
    let head = http1::read_head(r)
        .await?
        .ok_or_else(|| anyhow!("上游没有返回"))?;
    let status = head
        .line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body = if head
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        dechunk(&http1::read_until_eof(r).await?)
    } else if head.get("transfer-encoding").is_some() {
        http1::read_until_eof(r).await?
    } else {
        http1::read_body(r, &head).await.unwrap_or_default()
    };
    Ok(Response {
        status,
        headers: head.headers,
        body,
    })
}

/// 把 chunked 传输编码拆成裸 body（REST 调试页面直接展示用）。
fn dechunk(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let rel = match raw[i..].windows(2).position(|w| w == b"\r\n") {
            Some(p) => p,
            None => break,
        };
        let line = String::from_utf8_lossy(&raw[i..i + rel]).to_string();
        let size_hex = line.split(';').next().unwrap_or("").trim().to_string();
        let size = match usize::from_str_radix(&size_hex, 16) {
            Ok(n) => n,
            Err(_) => break,
        };
        i += rel + 2;
        if size == 0 {
            break;
        }
        let end = (i + size).min(raw.len());
        out.extend_from_slice(&raw[i..end]);
        i = end + 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_is_decoded() {
        let raw = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(dechunk(raw), b"hello world".to_vec());
    }

    #[test]
    fn url_split() {
        assert_eq!(
            split_url("https://api.github.com/repos/a/b").unwrap(),
            ("https".into(), "api.github.com".into(), "/repos/a/b".into(), 443)
        );
        assert_eq!(
            split_url("http://127.0.0.1:8080/x").unwrap(),
            ("http".into(), "127.0.0.1".into(), "/x".into(), 8080)
        );
    }
}
