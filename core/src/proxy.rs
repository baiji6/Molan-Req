//! MITM 代理主循环：CONNECT 隧道 + 动态签发叶证书 + HTTP/1.1 转发 + 记录。

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use rustls::pki_types::ServerName;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::ca::Ca;
use crate::http1::{self, Head};
use crate::record::{describe_body, now_iso, Record, Store};
use crate::rules::{self, Effect};

pub struct Settings {
    pub proxy_addr: String,
    pub api_addr: String,
    pub body_keep: usize,
}

/// 依据 ClientHello 里的 SNI 现场签发证书。
struct SniResolver {
    ca: Arc<Ca>,
}

impl std::fmt::Debug for SniResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SniResolver")
    }
}

impl ResolvesServerCert for SniResolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?.to_string();
        match self.ca.leaf_for(&name) {
            Ok(ck) => Some(ck),
            Err(e) => {
                eprintln!("[proxy] 签发 {name} 证书失败: {e:#}");
                None
            }
        }
    }
}

pub struct Proxy {
    ca: Arc<Ca>,
    store: Arc<Store>,
    settings: Arc<Settings>,
    server_config: Arc<ServerConfig>,
    client_config: Arc<ClientConfig>,
}

impl Proxy {
    pub fn new(ca: Arc<Ca>, store: Arc<Store>, settings: Arc<Settings>) -> Result<Proxy> {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let client_config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let server_config = ServerConfig::builder()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(SniResolver { ca: ca.clone() }));
        Ok(Proxy {
            ca,
            store,
            settings,
            server_config: Arc::new(server_config),
            client_config: Arc::new(client_config),
        })
    }

    pub async fn run(self: Arc<Self>) -> Result<()> {
        let listener = TcpListener::bind(&self.settings.proxy_addr)
            .await
            .with_context(|| format!("监听代理端口 {} 失败", self.settings.proxy_addr))?;
        println!("[proxy] MITM 代理监听 http://{}", self.settings.proxy_addr);
        println!("[proxy] 根证书: data/root-ca.pem（安装后即可解密 HTTPS）");
        loop {
            let (sock, peer) = listener.accept().await?;
            let me = self.clone();
            tokio::spawn(async move {
                if let Err(e) = me.handle(sock, peer.to_string()).await {
                    eprintln!("[proxy] 连接异常({peer}): {e:#}");
                }
            });
        }
    }

    async fn handle(&self, sock: TcpStream, peer: String) -> Result<()> {
        let mut reader = BufReader::new(sock);
        let head = match http1::read_head(&mut reader).await? {
            Some(h) => h,
            None => return Ok(()),
        };
        if head.line.to_ascii_uppercase().starts_with("CONNECT ") {
            let authority = head.line.split_whitespace().nth(1).unwrap_or("").to_string();
            let (host, port) = split_authority(&authority, 443);
            let mut sock = reader.into_inner();
            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await?;
            sock.flush().await?;
            let acceptor = TlsAcceptor::from(self.server_config.clone());
            let tls = acceptor
                .accept(sock)
                .await
                .with_context(|| format!("与客户端完成 TLS 握手失败({host})"))?;
            let mut tls_reader = BufReader::new(tls);
            loop {
                let head = match http1::read_head(&mut tls_reader).await {
                    Ok(Some(h)) => h,
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!("[proxy] 读取请求失败({host}): {e:#}");
                        break;
                    }
                };
                if self
                    .forward(&mut tls_reader, head, "https", &host, port, &peer)
                    .await
                    .is_err()
                {
                    break;
                }
            }
            return Ok(());
        }
        // 明文 HTTP 代理请求（absolute-form）
        let target = head.line.split_whitespace().nth(1).unwrap_or("").to_string();
        if let Some(rest) = target.strip_prefix("http://") {
            let (authority, path) = match rest.find('/') {
                Some(i) => (&rest[..i], &rest[i..]),
                None => (rest, "/"),
            };
            let (host, port) = split_authority(authority, 80);
            let _ = path;
            self.forward(&mut reader, head, "http", &host, port, &peer).await?;
        }
        Ok(())
    }

    /// 转发一条请求，回写响应，并把整条记录存起来。
    async fn forward<W>(
        &self,
        client: &mut BufReader<W>,
        mut head: Head,
        scheme: &str,
        host: &str,
        port: u16,
        peer: &str,
    ) -> Result<()>
    where
        W: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let started = Instant::now();
        let started_at = now_iso();
        let parts: Vec<&str> = head.line.split_whitespace().collect();
        if parts.len() < 2 {
            return Err(anyhow!("非法请求行: {}", head.line));
        }
        let method = parts[0].to_string();
        let http_version = parts.get(2).unwrap_or(&"HTTP/1.1").to_string();
        let mut path = parts[1].to_string();
        if let Some(rest) = path.strip_prefix("http://").or_else(|| path.strip_prefix("https://")) {
            path = match rest.find('/') {
                Some(i) => rest[i..].to_string(),
                None => "/".to_string(),
            };
        }

        let mut req_body = http1::read_body(client, &head).await.unwrap_or_default();
        let id = self.store.reserve_id();
        let default_port = if scheme == "https" { 443 } else { 80 };
        let url = if port == default_port {
            format!("{scheme}://{host}{path}")
        } else {
            format!("{scheme}://{host}:{port}{path}")
        };

        // —— WebSocket：握手照抄过去，之后全双工透传 ——
        let is_ws = head
            .get("upgrade")
            .map(|v| v.to_ascii_lowercase().contains("websocket"))
            .unwrap_or(false);
        if is_ws {
            return self
                .websocket(
                    client,
                    head,
                    method,
                    url,
                    scheme,
                    host,
                    port,
                    id,
                    started,
                    started_at,
                    http_version,
                    peer,
                )
                .await;
        }

        // —— 重写 / Mock / 拦截规则（命中就不连上游）——
        let rule_effect = match rules::global().read() {
            Ok(set) => set.apply_request(&method, &url, &mut head, &mut req_body),
            Err(_) => Effect::Continue,
        };
        match rule_effect {
            Effect::Hold { rule } => {
                println!("[bp] 命中规则 {rule}，挂起等待放行");
                match crate::bp::hold(
                    &method,
                    &url,
                    &head.headers,
                    &req_body,
                    Duration::from_secs(120),
                )
                .await
                {
                    crate::bp::Decision::Abort { status } => {
                        let body = format!("aborted by breakpoint {rule}").into_bytes();
                        let resp = format!(
                            "HTTP/1.1 {status} Aborted\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                            body.len()
                        );
                        client.write_all(resp.as_bytes()).await?;
                        client.write_all(&body).await?;
                        client.flush().await?;
                        self.store.push(Record {
                            id,
                            method: method.clone(),
                            scheme: scheme.to_string(),
                            host: host.to_string(),
                            url: url.clone(),
                            http_version: http_version.clone(),
                            status,
                            reason: format!("Aborted by {rule}"),
                            request_headers: head.headers.clone(),
                            response_headers: vec![],
                            request_body: describe_body(&req_body, "", self.settings.body_keep),
                            response_body: describe_body(&body, "text/plain", self.settings.body_keep),
                            started_at,
                            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                            tls: scheme == "https",
                            client: peer.to_string(),
                            error: None,
                        });
                        return Ok(());
                    }
                    crate::bp::Decision::Resume { headers, body } => {
                        // 控制接口只给 action 时两个都是空的，表示「原样放行」
                        if !headers.is_empty() {
                            head.headers = headers;
                        }
                        if !body.is_empty() {
                            req_body = body;
                        }
                    }
                }
            }
            Effect::Continue => {}
            Effect::Respond { status, content_type, body, reason, rule } => {
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                body.len()
            );
            client.write_all(resp.as_bytes()).await?;
            client.write_all(&body).await?;
            client.flush().await?;
            self.store.push(Record {
                id,
                method: method.clone(),
                scheme: scheme.to_string(),
                host: host.to_string(),
                url: url.clone(),
                http_version: http_version.clone(),
                status,
                reason: format!("{reason} by {rule}"),
                request_headers: head.headers.clone(),
                response_headers: vec![("Content-Type".into(), content_type.clone())],
                request_body: describe_body(&req_body, head.get("content-type").unwrap_or(""), self.settings.body_keep),
                response_body: describe_body(&body, &content_type, self.settings.body_keep),
                started_at,
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                tls: scheme == "https",
                client: peer.to_string(),
                error: None,
            });
            return Ok(());
            }
        }

        head.remove("proxy-connection");
        head.remove("proxy-authorization");
        head.set("Host", &host_header(host, port, scheme));
        head.set("Connection", "close");

        let upstream = tokio::time::timeout(
            Duration::from_secs(15),
            TcpStream::connect((host, port)),
        )
        .await
        .map_err(|_| anyhow!("连接上游超时 {host}:{port}"))?
        .with_context(|| format!("连接上游失败 {host}:{port}"))?;

        let result = self
            .exchange(upstream, &method, &path, &head, &req_body, scheme, host)
            .await;

        match result {
            Ok((mut resp_head, mut resp_body)) => {
                let mut status: u16 = resp_head
                    .line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let reason = resp_head
                    .line
                    .splitn(3, ' ')
                    .nth(2)
                    .unwrap_or("")
                    .to_string();
                // —— 响应侧重写 ——
                if let Ok(set) = rules::global().read() {
                    let mut st = status;
                    set.apply_response(&method, &url, &mut st, &mut resp_head, &mut resp_body);
                    if st != status {
                        status = st;
                        resp_head.line = format!("HTTP/1.1 {status} Rewritten");
                    }
                }
                let mut out_head = resp_head.clone();
                out_head.remove("transfer-encoding");
                out_head.remove("connection");
                out_head.set("Content-Length", &resp_body.len().to_string());
                out_head.set("Connection", "keep-alive");
                http1::write_head(client, &resp_head.line, &out_head.headers).await?;
                client.write_all(&resp_body).await?;
                client.flush().await?;

                let req_ct = head.get("content-type").unwrap_or("").to_string();
                let resp_ct = resp_head.get("content-type").unwrap_or("").to_string();
                self.store.push(Record {
                    id,
                    method,
                    scheme: scheme.to_string(),
                    host: host.to_string(),
                    url,
                    http_version: http_version.clone(),
                    status,
                    reason,
                    request_headers: head.headers.clone(),
                    response_headers: resp_head.headers.clone(),
                    request_body: describe_body(&req_body, &req_ct, self.settings.body_keep),
                    response_body: describe_body(&resp_body, &resp_ct, self.settings.body_keep),
                    started_at,
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    tls: scheme == "https",
                    client: peer.to_string(),
                    error: None,
                });
                Ok(())
            }
            Err(e) => {
                let msg = format!("{e:#}");
                eprintln!("[proxy] {method} {url} 失败: {msg}");
                let body = msg.as_bytes();
                let resp = format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    body.len()
                );
                client.write_all(resp.as_bytes()).await?;
                client.write_all(body).await?;
                client.flush().await?;
                self.store.push(Record {
                    id,
                    method,
                    scheme: scheme.to_string(),
                    host: host.to_string(),
                    url,
                    http_version: http_version.clone(),
                    status: 502,
                    reason: "Bad Gateway".into(),
                    request_headers: head.headers.clone(),
                    response_headers: vec![],
                    request_body: describe_body(&req_body, "", self.settings.body_keep),
                    response_body: describe_body(body, "text/plain", self.settings.body_keep),
                    started_at,
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    tls: scheme == "https",
                    client: peer.to_string(),
                    error: Some(msg),
                });
                Ok(())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]

    #[allow(clippy::too_many_arguments)]
    async fn websocket<W>(
        &self,
        client: &mut BufReader<W>,
        head: Head,
        method: String,
        url: String,
        scheme: &str,
        host: &str,
        port: u16,
        id: u64,
        started: Instant,
        started_at: String,
        http_version: String,
        peer: &str,
    ) -> Result<()>
    where
        W: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let mut head = head;
        head.remove("proxy-connection");
        head.remove("proxy-authorization");
        head.set("Host", &host_header(host, port, scheme));
        head.set("Connection", "Upgrade");
        head.set("Upgrade", "websocket");

        let upstream = tokio::time::timeout(
            Duration::from_secs(15),
            TcpStream::connect((host, port)),
        )
        .await
        .map_err(|_| anyhow!("连接上游超时 {host}:{port}"))?
        .with_context(|| format!("连接上游失败 {host}:{port}"))?;

        let outcome: Result<(Head, Vec<u8>, u64)> = if scheme == "https" {
            let connector = TlsConnector::from(self.client_config.clone());
            let name = ServerName::try_from(host.to_string())
                .map_err(|_| anyhow!("非法域名 {host}"))?;
            let mut tls = connector.connect(name, upstream).await.context("上游 TLS 握手失败")?;
            http1::write_head(&mut tls, &head.line, &head.headers).await?;
            tls.flush().await?;
            let mut r = BufReader::new(tls);
            let resp = http1::read_head(&mut r).await?.ok_or_else(|| anyhow!("上游没有返回"))?;
            let leftover = r.buffer().to_vec();
            let mut stream = r.into_inner();
            client.write_all(render_head(&resp).as_bytes()).await?;
            if !leftover.is_empty() {
                client.write_all(&leftover).await?;
            }
            client.flush().await?;
            let (a, b) = tokio::io::copy_bidirectional(client.get_mut(), &mut stream).await?;
            let _ = stream.shutdown().await;
            Ok((resp, leftover, a + b))
        } else {
            let mut plain = upstream;
            http1::write_head(&mut plain, &head.line, &head.headers).await?;
            plain.flush().await?;
            let mut r = BufReader::new(plain);
            let resp = http1::read_head(&mut r).await?.ok_or_else(|| anyhow!("上游没有返回"))?;
            let leftover = r.buffer().to_vec();
            let mut stream = r.into_inner();
            client.write_all(render_head(&resp).as_bytes()).await?;
            if !leftover.is_empty() {
                client.write_all(&leftover).await?;
            }
            client.flush().await?;
            let (a, b) = tokio::io::copy_bidirectional(client.get_mut(), &mut stream).await?;
            let _ = stream.shutdown().await;
            Ok((resp, leftover, a + b))
        };

        match outcome {
            Ok((resp, _leftover, bytes)) => {
                let status: u16 = resp
                    .line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let reason = resp.line.splitn(3, ' ').nth(2).unwrap_or("").to_string();
                println!("[ws] {method} {url} → {status}，双向 {} 字节", bytes);
                self.store.push(Record {
                    id,
                    method,
                    scheme: scheme.to_string(),
                    host: host.to_string(),
                    url,
                    http_version,
                    status,
                    reason: format!("{reason} (WebSocket 透传 {bytes}B)"),
                    request_headers: head.headers.clone(),
                    response_headers: resp.headers.clone(),
                    request_body: describe_body(b"", "", 0),
                    response_body: describe_body(b"", "", 0),
                    started_at,
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    tls: scheme == "https",
                    client: peer.to_string(),
                    error: None,
                });
                Ok(())
            }
            Err(e) => {
                let msg = format!("{e:#}");
                eprintln!("[ws] {method} {url} 失败: {msg}");
                let body = msg.as_bytes();
                let resp = format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    body.len()
                );
                client.write_all(resp.as_bytes()).await?;
                client.write_all(body).await?;
                client.flush().await?;
                Ok(())
            }
        }
    }

    async fn exchange(
        &self,
        upstream: TcpStream,
        method: &str,
        path: &str,
        head: &Head,
        req_body: &[u8],
        scheme: &str,
        host: &str,
    ) -> Result<(Head, Vec<u8>)> {
        if scheme == "https" {
            let connector = TlsConnector::from(self.client_config.clone());
            let server_name = ServerName::try_from(host.to_string())
                .map_err(|_| anyhow!("非法域名 {host}"))?;
            let mut tls = connector
                .connect(server_name, upstream)
                .await
                .context("上游 TLS 握手失败")?;
            let first = format!("{method} {path} HTTP/1.1");
            http1::write_head(&mut tls, &first, &head.headers).await?;
            if !req_body.is_empty() {
                tls.write_all(req_body).await?;
                tls.flush().await?;
            }
            read_exchange(&mut tls).await
        } else {
            let mut plain = upstream;
            let first = format!("{method} {path} HTTP/1.1");
            http1::write_head(&mut plain, &first, &head.headers).await?;
            if !req_body.is_empty() {
                plain.write_all(req_body).await?;
                plain.flush().await?;
            }
            read_exchange(&mut plain).await
        }
    }
}

fn render_head(h: &Head) -> String {
    let mut out = String::with_capacity(256);
    out.push_str(&h.line);
    out.push_str("\r\n");
    for (k, v) in &h.headers {
        out.push_str(k);
        out.push_str(": ");
        out.push_str(v);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    out
}

async fn read_exchange<S>(stream: &mut S) -> Result<(Head, Vec<u8>)>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut reader = BufReader::new(stream);
    let head = http1::read_head(&mut reader)
        .await?
        .ok_or_else(|| anyhow!("上游未返回响应"))?;
    let status: u16 = head.line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let no_body = status == 204 || status == 304 || status < 200;
    let body = if no_body {
        Vec::new()
    } else if head.get("content-length").is_none() && head.get("transfer-encoding").is_none() {
        http1::read_until_eof(&mut reader).await.unwrap_or_default()
    } else {
        http1::read_body(&mut reader, &head).await?
    };
    Ok((head, body))
}

fn split_authority(authority: &str, default_port: u16) -> (String, u16) {
    match authority.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
            (h.to_string(), p.parse().unwrap_or(default_port))
        }
        _ => (authority.to_string(), default_port),
    }
}

fn host_header(host: &str, port: u16, scheme: &str) -> String {
    let default = if scheme == "https" { 443 } else { 80 };
    if port == default {
        host.to_string()
    } else {
        format!("{host}:{port}")
    }
}

/// 供 api 层复用：把 BufReader 的连接读一行请求行。
pub async fn read_api_line(reader: &mut BufReader<TcpStream>) -> Result<Option<String>> {
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    Ok(Some(line))
}
