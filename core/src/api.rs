//! 给 Flutter 端用的本地控制接口（只监听回环地址）。

use std::sync::Arc;

use anyhow::Result;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::ca::Ca;
use crate::har;
use crate::record::Store;

pub async fn serve(addr: String, store: Arc<Store>, ca: Arc<Ca>) -> Result<()> {
    let listener = TcpListener::bind(&addr).await?;
    println!("[api] 控制接口监听 http://{addr}");
    loop {
        let (sock, _) = listener.accept().await?;
        let store = store.clone();
        let ca = ca.clone();
        tokio::spawn(async move {
            let _ = handle(sock, store, ca).await;
        });
    }
}

async fn handle(sock: TcpStream, store: Arc<Store>, ca: Arc<Ca>) -> Result<()> {
    let mut reader = BufReader::new(sock);
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        return Ok(());
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    // 丢掉请求头
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).await? == 0 || h.trim().is_empty() {
            break;
        }
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let param = |k: &str| -> Option<String> {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(key, _)| *key == k)
            .map(|(_, v)| v.to_string())
    };

    let (status, ctype, body) = match (method.as_str(), path.as_str()) {
        ("GET", "/api/health") => (
            200,
            "application/json",
            format!(
                "{{\"status\":\"ok\",\"program\":\"rea-cross\",\"version\":\"{}\",\"records\":{},\"storage\":\"memory\"}}",
                env!("CARGO_PKG_VERSION"),
                store.len()
            ),
        ),
        ("GET", "/api/records") => {
            let since: u64 = param("since").and_then(|v| v.parse().ok()).unwrap_or(0);
            let limit: usize = param("limit").and_then(|v| v.parse().ok()).unwrap_or(500);
            let (records, latest) = store.list(since, limit);
            (
                200,
                "application/json",
                serde_json::json!({ "latest": latest, "records": records }).to_string(),
            )
        }
        ("GET", "/api/har") => (200, "application/json", har::export(&store).to_string()),
        ("GET", "/api/ca.pem") => (200, "application/x-pem-file", ca.ca_cert_pem.clone()),
        ("POST", "/api/clear") => {
            store.clear();
            (200, "application/json", "{\"cleared\":true}".to_string())
        }
        _ => (404, "application/json", "{\"error\":\"not found\"}".to_string()),
    };

    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET,POST,OPTIONS\r\nConnection: close\r\n\r\n",
        body.as_bytes().len()
    );
    let mut sock = reader.into_inner();
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.flush().await?;
    Ok(())
}
