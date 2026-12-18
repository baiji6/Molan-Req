//! 极简 HTTP/1.1 报文读写：请求行/状态行 + 头 + Content-Length / chunked / 连接关闭。

use anyhow::{bail, Result};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

pub const MAX_HEAD: usize = 256 * 1024;
/// 单行（请求行 / 每个 header）的上限。正常 header 撑死几 KB，
/// 8 KB 足够，再大就是来打内存的。
pub const MAX_LINE: usize = 8 * 1024;
/// chunked 分块长度行的上限（`1f3a\r\n` 这种，正常十几个字节）。
pub const MAX_CHUNK_LINE: usize = 128;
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
    // 首行也要有上限：以前只在循环里累加 total，
    // 一条 200 MB 的 `GET /aaaa…` 能先把内存吃光
    if line.len() > MAX_LINE {
        bail!("请求行超过上限: {} 字节", line.len());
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
        if line.len() > MAX_LINE {
            bail!("请求行超过上限: {} 字节", line.len());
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
        if n > MAX_LINE || total > MAX_HEAD {
            bail!("header 超过上限（单行 {n} / 合计 {total} 字节）");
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

pub async fn read_chunked<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        if r.read_line(&mut size_line).await? == 0 {
            break;
        }
        if size_line.len() > MAX_CHUNK_LINE {
            bail!("chunk 长度行超过上限: {} 字节", size_line.len());
        }
        let size_str = size_line.trim().split(';').next().unwrap_or("0").trim().to_string();
        let size = usize::from_str_radix(&size_str, 16)
            .map_err(|_| anyhow::anyhow!("chunk 长度不是十六进制: {size_str:?}"))?;
        // 先校验再分配：恶意的 `7FFFFFFFFFFFFFFF` 会直接 vec![0; 9.2EB] 把进程打挂
        if size > MAX_BODY {
            bail!("chunk 分块过大: {size} 字节（上限 {MAX_BODY}）");
        }
        if out.len() + size > MAX_BODY {
            bail!("chunked body 超过上限: {} + {size}", out.len());
        }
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

/// 读响应体：chunked 逐块解、有 Content-Length 按长度读、两者都没有才读到连接关闭。
///
/// 以前 net.rs / replay.rs 各自判断「有没有 transfer-encoding」再决定怎么读，
/// 于是 chunked 响应会去读「直到对端关闭」，遇到 keep-alive 的上游就一直挂着。
pub async fn read_response_body<R: AsyncRead + Unpin>(
    r: &mut BufReader<R>,
    head: &Head,
) -> Result<Vec<u8>> {
    let chunked = head
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    if chunked {
        return read_chunked(r).await;
    }
    if head.get("content-length").is_some() {
        return read_body(r, head).await;
    }
    read_until_eof(r).await
}

/// 把「已经读进 BufReader 缓冲区、还没被消费」的字节接回流的最前面。
///
/// CONNECT 隧道就栽在这上面：客户端常把 `CONNECT host:443` 和 TLS 的 ClientHello
/// 打进同一个 TCP 包，ClientHello 于是留在 BufReader 的缓冲区里；直接
/// `into_inner()` 只拿到裸 TcpStream，缓冲里的字节被丢掉，握手永远等不到数据。
pub struct Prepend<T> {
    prefix: Vec<u8>,
    pos: usize,
    inner: T,
}

impl<T> Prepend<T> {
    pub fn new(prefix: Vec<u8>, inner: T) -> Self {
        Self { prefix, pos: 0, inner }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Prepend<T> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if self.pos < self.prefix.len() {
            let remain = &self.prefix[self.pos..];
            let n = remain.len().min(buf.remaining());
            buf.put_slice(&remain[..n]);
            self.pos += n;
            return std::task::Poll::Ready(Ok(()));
        }
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Prepend<T> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, data)
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn prepend_replays_buffered_bytes_first() {
        let (a, b) = tokio::io::duplex(64);
        drop(a);
        let mut p = Prepend::new(b"HELLO".to_vec(), b);
        let mut out = Vec::new();
        p.read_to_end(&mut out).await.unwrap();
        assert_eq!(out, b"HELLO");
    }

    /// N7：`7FFFFFFFFFFFFFFF` 这种分块长度必须在分配前就拦住。
    #[tokio::test]
    async fn chunked_rejects_absurd_size_before_allocating() {
        let (mut a, b) = tokio::io::duplex(4096);
        a.write_all(b"7FFFFFFFFFFFFFFF\r\n").await.unwrap();
        drop(a);
        let mut r = BufReader::new(b);
        let err = read_chunked(&mut r).await.unwrap_err().to_string();
        assert!(err.contains("chunk 分块过大"), "实际: {err}");
    }

    /// 累加超限也要拦（每个分块都在合法范围内，但总量爆掉）。
    #[tokio::test]
    async fn chunked_rejects_cumulative_overflow() {
        let (mut a, b) = tokio::io::duplex(4096);
        // 先声明一个超过 MAX_BODY 的块
        let big = format!("{:x}\r\n", MAX_BODY + 1);
        a.write_all(big.as_bytes()).await.unwrap();
        drop(a);
        let mut r = BufReader::new(b);
        let err = read_chunked(&mut r).await.unwrap_err().to_string();
        assert!(err.contains("上限"), "实际: {err}");
    }

    /// 非十六进制的分块长度要报错，而不是悄悄当 0 收尾。
    #[tokio::test]
    async fn chunked_rejects_non_hex_size() {
        let (mut a, b) = tokio::io::duplex(4096);
        a.write_all(b"zzzz\r\n").await.unwrap();
        drop(a);
        let mut r = BufReader::new(b);
        assert!(read_chunked(&mut r).await.is_err());
    }

    /// N8：超长请求行要在读进来之前就拒绝。
    #[tokio::test]
    async fn head_rejects_oversized_request_line() {
        let (mut a, b) = tokio::io::duplex(MAX_LINE * 4);
        let line = format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_LINE + 10));
        a.write_all(line.as_bytes()).await.unwrap();
        drop(a);
        let mut r = BufReader::new(b);
        let err = read_head(&mut r).await.unwrap_err().to_string();
        assert!(err.contains("请求行超过上限"), "实际: {err}");
    }

    /// 单个 header 行超限同样要拦。
    #[tokio::test]
    async fn head_rejects_oversized_header_line() {
        let (mut a, b) = tokio::io::duplex(MAX_LINE * 4);
        let h = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_LINE + 10));
        a.write_all(h.as_bytes()).await.unwrap();
        drop(a);
        let mut r = BufReader::new(b);
        assert!(read_head(&mut r).await.is_err());
    }
}
