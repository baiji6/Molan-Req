//! 重放：把一条已记录（或 HAR 导入）的请求原样再发一次，结果作为新记录入库。

use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::http1::{self, Head};
use crate::record::{describe_body, now_iso, Record};

fn split_url(url: &str) -> Option<(String, String, String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
            (h.to_string(), p.parse().ok()?)
        }
        _ => (
            authority.to_string(),
            if scheme == "https" { 443 } else { 80 },
        ),
    };
    Some((scheme.to_string(), host, path, port))
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = T.iter().position(|&x| x == c)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub async fn replay(rec: &Record, body_keep: usize) -> Result<Record> {
    let (scheme, host, path, port) =
        split_url(&rec.url).ok_or_else(|| anyhow!("URL 无法解析: {}", rec.url))?;
    let started = Instant::now();
    let started_at = now_iso();

    let mut head = Head {
        line: format!("{} {} HTTP/1.1", rec.method, path),
        headers: rec.request_headers.clone(),
    };
    head.remove("proxy-connection");
    head.remove("proxy-authorization");
    head.remove("connection");
    head.remove("content-length");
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

    let body: Vec<u8> = match rec.request_body.encoding.as_str() {
        "base64" => b64_decode(&rec.request_body.data).unwrap_or_default(),
        _ => rec.request_body.data.as_bytes().to_vec(),
    };
    if !body.is_empty() {
        head.set("Content-Length", &body.len().to_string());
    }

    let sock = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| anyhow!("连接 {host}:{port} 超时"))?
        .with_context(|| format!("连接 {host}:{port} 失败"))?;

    let method = rec.method.clone();
    let (resp_head, resp_body) = if scheme == "https" {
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
            tls.write_all(&body).await?;
        }
        tls.flush().await?;
        let mut r = BufReader::new(tls);
        let h = http1::read_head(&mut r).await?.ok_or_else(|| anyhow!("上游没有返回"))?;
        let b = if h.get("transfer-encoding").is_some() {
            http1::read_until_eof(&mut r).await?
        } else {
            http1::read_body(&mut r, &h).await?
        };
        (h, b)
    } else {
        let mut plain = sock;
        http1::write_head(&mut plain, &head.line, &head.headers).await?;
        if !body.is_empty() {
            plain.write_all(&body).await?;
        }
        plain.flush().await?;
        let mut r = BufReader::new(plain);
        let h = http1::read_head(&mut r).await?.ok_or_else(|| anyhow!("上游没有返回"))?;
        let b = if h.get("transfer-encoding").is_some() {
            http1::read_until_eof(&mut r).await?
        } else {
            http1::read_body(&mut r, &h).await?
        };
        (h, b)
    };

    let status: u16 = resp_head
        .line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let reason = resp_head.line.splitn(3, ' ').nth(2).unwrap_or("").to_string();

    Ok(Record {
        id: 0,
        method,
        scheme: scheme.clone(),
        host: host.clone(),
        url: rec.url.clone(),
        http_version: "HTTP/1.1".into(),
        status,
        reason,
        request_headers: head.headers.clone(),
        response_headers: resp_head.headers.clone(),
        request_body: describe_body(&body, head.get("content-type").unwrap_or(""), body_keep),
        response_body: describe_body(
            &resp_body,
            resp_head.get("content-type").unwrap_or(""),
            body_keep,
        ),
        started_at,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        tls: scheme == "https",
        client: "replay".into(),
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls() {
        assert_eq!(
            split_url("https://a.test/x?y=1").unwrap(),
            ("https".into(), "a.test".into(), "/x?y=1".into(), 443)
        );
        assert_eq!(
            split_url("http://b.test:8080").unwrap(),
            ("http".into(), "b.test".into(), "/".into(), 8080)
        );
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(b64_decode("aGVsbG8=").unwrap(), b"hello".to_vec());
        assert_eq!(b64_decode("5L2g5aW9").unwrap(), "你好".as_bytes().to_vec());
    }
}
