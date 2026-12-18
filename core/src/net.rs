//! 极简 HTTP 客户端：给「检测更新」「云端保存」用，只支持 HTTP/1.1。

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::http1::{self, Head};

/// 编码统一走 `tools::b64_encode`（Basic 认证也用它）。
pub fn base64(data: &[u8]) -> String {
    crate::tools::b64_encode(data)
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

/// 整个请求（连接 + 握手 + 写完 + 读完）的总上限。
/// 只卡 `connect` 和单次 `read` 是不够的：上游慢慢吐字节、
/// 或者干脆不发 body 也不关连接，都能把调用方永久挂住。
pub const OVERALL_TIMEOUT: Duration = Duration::from_secs(120);

pub async fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<Response> {
    tokio::time::timeout(OVERALL_TIMEOUT, request_inner(method, url, headers, body))
        .await
        .map_err(|_| anyhow!("请求 {url} 超过 {} 秒未完成，已放弃", OVERALL_TIMEOUT.as_secs()))?
}

async fn request_inner(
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
    head.set(
        "User-Agent",
        &format!("Molan-Req/{}", env!("CARGO_PKG_VERSION")),
    );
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
    let body = http1::read_response_body(r, &head).await?;
    Ok(Response {
        status,
        headers: head.headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
