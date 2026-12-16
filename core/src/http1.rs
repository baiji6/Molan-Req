//! 极简 HTTP/1.1 报文读写：请求行/状态行 + 头 + Content-Length / chunked / 连接关闭。

use anyhow::{bail, Result};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

pub const MAX_HEAD: usize = 256 * 1024;
pub const MAX_BODY: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Head {
    pub line: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, name: &str, value: &str) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.headers.push((name.to_string(), value.to_string()));
    }
    pub fn remove(&mut self, name: &str) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    }
}

/// 读取一条报文头；EOF 返回 None。
pub async fn read_head<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Option<Head>> {
    let mut line = String::new();
    let mut n = r.read_line(&mut line).await?;
    if n == 0 {
        return Ok(None);
    }
    let mut first = line.trim_end().to_string();
    let mut guard = 0;
    while first.is_empty() {
        guard += 1;
        if guard > 8 {
            return Ok(None);
        }
        line.clear();
        n = r.read_line(&mut line).await?;
        if n == 0 {
            return Ok(None);
        }
        first = line.trim_end().to_string();
    }
    let mut head = Head { line: first, headers: vec![] };
    let mut total = 0usize;
    loop {
        line.clear();
        let n = r.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        total += n;
        if total > MAX_HEAD {
            bail!("header 超过上限");
        }
        let t = line.trim_end_matches(['\r', '\n']);
        if t.is_empty() {
            break;
        }
        if let Some((k, v)) = t.split_once(':') {
            head.headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    Ok(Some(head))
}

/// 按头部定界读取报文体。
pub async fn read_body<R: AsyncRead + Unpin>(r: &mut BufReader<R>, head: &Head) -> Result<Vec<u8>> {
    if let Some(te) = head.get("transfer-encoding") {
        if te.to_ascii_lowercase().contains("chunked") {
            return read_chunked(r).await;
        }
    }
    if let Some(cl) = head.get("content-length") {
        let len: usize = cl.trim().parse().unwrap_or(0);
        if len > MAX_BODY {
            bail!("body 超过上限: {len}");
        }
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf).await?;
        return Ok(buf);
    }
    Ok(Vec::new())
}

async fn read_chunked<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        if r.read_line(&mut size_line).await? == 0 {
            break;
        }
        let size_str = size_line.trim().split(';').next().unwrap_or("0").trim().to_string();
        let size = usize::from_str_radix(&size_str, 16).unwrap_or(0);
        if size == 0 {
            loop {
                let mut t = String::new();
                if r.read_line(&mut t).await? == 0 || t.trim().is_empty() {
                    break;
                }
            }
            break;
        }
        let mut buf = vec![0u8; size];
        r.read_exact(&mut buf).await?;
        out.extend_from_slice(&buf);
        let mut crlf = [0u8; 2];
        let _ = r.read_exact(&mut crlf).await;
        if out.len() > MAX_BODY {
            bail!("chunked body 超过上限");
        }
    }
    Ok(out)
}

pub async fn write_head<W: AsyncWrite + Unpin>(
    w: &mut W,
    first: &str,
    headers: &[(String, String)],
) -> Result<()> {
    let mut buf = Vec::with_capacity(512);
    buf.extend_from_slice(first.as_bytes());
    buf.extend_from_slice(b"\r\n");
    for (k, v) in headers {
        buf.extend_from_slice(k.as_bytes());
        buf.extend_from_slice(b": ");
        buf.extend_from_slice(v.as_bytes());
        buf.extend_from_slice(b"\r\n");
    }
    buf.extend_from_slice(b"\r\n");
    w.write_all(&buf).await?;
    w.flush().await?;
    Ok(())
}

/// 读到连接关闭为止（响应既无 Content-Length 也无 chunked 时使用）。
pub async fn read_until_eof<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > MAX_BODY {
            bail!("body 超过上限");
        }
    }
    Ok(out)
}
