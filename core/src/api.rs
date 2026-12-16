//! 给 Flutter 端用的本地控制接口（只监听回环地址）。

use std::sync::Arc;

use anyhow::Result;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::ca::Ca;
use crate::har;
use crate::record::Store;
use crate::replay;
use crate::rules;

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
    // 读请求头，顺手记下 Content-Length，POST 的 body 要读掉
    let mut content_length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).await? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut req_body = vec![0u8; content_length.min(1 << 20)];
    if content_length > 0 {
        use tokio::io::AsyncReadExt;
        let _ = reader.read_exact(&mut req_body).await;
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
        ("POST", "/api/har/import") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match har::import(&text) {
                Ok(mut recs) => {
                    let n = recs.len();
                    for r in recs.iter_mut() {
                        r.id = store.reserve_id();
                        store.push(r.clone());
                    }
                    (200, "application/json", format!("{{\"ok\":true,\"imported\":{n}}}"))
                }
                Err(e) => (
                    400,
                    "application/json",
                    serde_json::json!({ "error": format!("{e:#}") }).to_string(),
                ),
            }
        }
        ("POST", "/api/replay") => {
            let id: u64 = param("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            let (recs, _) = store.list(0, 5000);
            match recs.into_iter().find(|r| r.id == id) {
                Some(rec) => match replay::replay(&rec, 262_144).await {
                    Ok(mut new_rec) => {
                        new_rec.id = store.reserve_id();
                        let new_id = new_rec.id;
                        let status = new_rec.status;
                        store.push(new_rec);
                        (
                            200,
                            "application/json",
                            serde_json::json!({ "ok": true, "id": new_id, "replayed_from": id, "status": status }).to_string(),
                        )
                    }
                    Err(e) => (
                        502,
                        "application/json",
                        serde_json::json!({ "error": format!("{e:#}") }).to_string(),
                    ),
                },
                None => (
                    404,
                    "application/json",
                    serde_json::json!({ "error": format!("没有 id={id} 的记录") }).to_string(),
                ),
            }
        }
        ("GET", "/api/pending") => {
            let list = crate::bp::list();
            (
                200,
                "application/json",
                serde_json::json!({ "pending": list }).to_string(),
            )
        }
        ("POST", "/api/pending/resume") => {
            let id: u64 = param("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            let act = param("action").unwrap_or_else(|| "resume".to_string());
            let decision = if act == "abort" {
                let status: u16 = param("status").and_then(|v| v.parse().ok()).unwrap_or(403);
                crate::bp::Decision::Abort { status }
            } else {
                crate::bp::Decision::Resume { headers: vec![], body: vec![] }
            };
            let ok = crate::bp::resolve(id, decision);
            (
                if ok { 200 } else { 404 },
                "application/json",
                serde_json::json!({ "ok": ok, "id": id }).to_string(),
            )
        }
        ("GET", "/api/ca.pem") => (200, "application/x-pem-file", ca.ca_cert_pem.clone()),
        ("GET", "/api/rules") => {
            let body = match rules::global().read() {
                Ok(set) => serde_json::to_string(&*set).unwrap_or_else(|_| "{\"rules\":[]}".into()),
                Err(_) => "{\"rules\":[]}".into(),
            };
            (200, "application/json", body)
        }
        ("POST", "/api/rules") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match rules::RuleSet::from_json(&text) {
                Ok(set) => {
                    let n = set.rules.len();
                    rules::replace(set);
                    (200, "application/json", format!("{{\"ok\":true,\"rules\":{n}}}"))
                }
                Err(e) => (
                    400,
                    "application/json",
                    serde_json::json!({ "error": format!("{e:#}") }).to_string(),
                ),
            }
        }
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
