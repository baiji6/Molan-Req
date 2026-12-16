//! 给 Flutter 端用的本地控制接口（只监听回环地址）。

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::ca::Ca;
use crate::har;
use crate::record::Store;
use crate::replay;
use crate::{rules, storage, tools, update};

pub async fn serve(addr: String, store: Arc<Store>, ca: Arc<Ca>, data_dir: Arc<PathBuf>) -> Result<()> {
    let listener = TcpListener::bind(&addr).await?;
    println!("[api] 控制接口监听 http://{addr}");
    loop {
        let (sock, _) = listener.accept().await?;
        let store = store.clone();
        let ca = ca.clone();
        let data_dir = data_dir.clone();
        tokio::spawn(async move {
            let _ = handle(sock, store, ca, data_dir).await;
        });
    }
}

async fn handle(sock: TcpStream, store: Arc<Store>, ca: Arc<Ca>, data_dir: Arc<PathBuf>) -> Result<()> {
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
        ("GET", "/api/update") => {
            let repo = param("repo").unwrap_or_else(|| update::DEFAULT_REPO.to_string());
            let current = param("current").unwrap_or_else(|| "0.7.0".to_string());
            let api_base = param("api_base").unwrap_or_else(|| "https://api.github.com".to_string());
            match update::check(&repo, &current, &api_base).await {
                Ok(v) => (200, "application/json", v.to_string()),
                Err(e) => (
                    502,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string(),
                ),
            }
        }
        ("GET", "/api/storage") => {
            let cfg = storage::load_config(&data_dir);
            (200, "application/json", serde_json::json!({ "config": storage::mask(&cfg) }).to_string())
        }
        ("POST", "/api/storage") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match serde_json::from_str::<storage::Config>(&text) {
                Ok(cfg) => match storage::save_config(&data_dir, &cfg) {
                    Ok(_) => (200, "application/json", serde_json::json!({ "ok": true, "config": storage::mask(&cfg) }).to_string()),
                    Err(e) => (500, "application/json", serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string()),
                },
                Err(e) => (400, "application/json", serde_json::json!({ "ok": false, "error": format!("配置解析失败: {e}") }).to_string()),
            }
        }
        ("POST", "/api/storage/save") => {
            let cfg = storage::load_config(&data_dir);
            let (records, _) = store.list(0, 5000);
            let rules_text = std::fs::read_to_string(data_dir.join("rules.json")).unwrap_or_default();
            let payload = serde_json::json!({
                "app": "molan-req",
                "version": "0.7.0",
                "savedAt": crate::record::now_iso(),
                "kind": cfg.kind,
                "rules": serde_json::from_str::<serde_json::Value>(&rules_text).unwrap_or(serde_json::Value::Null),
                "records": records,
            });
            let bytes = serde_json::to_vec_pretty(&payload).unwrap_or_default();
            match storage::put(&cfg, &bytes, &data_dir).await {
                Ok(dest) => (200, "application/json", serde_json::json!({ "ok": true, "dest": dest, "bytes": bytes.len() }).to_string()),
                Err(e) => (502, "application/json", serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string()),
            }
        }
        ("POST", "/api/storage/load") => {
            let cfg = storage::load_config(&data_dir);
            match storage::get(&cfg, &data_dir).await {
                Ok(bytes) => {
                    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
                    if let Some(rules) = v.get("rules") {
                        if !rules.is_null() {
                            let _ = std::fs::write(data_dir.join("rules.json"), rules.to_string());
                        }
                    }
                    let mut n = 0usize;
                    if let Some(arr) = v.get("records").and_then(|r| r.as_array()) {
                        for item in arr {
                            if let Ok(mut rec) = serde_json::from_value::<crate::record::Record>(item.clone()) {
                                rec.id = store.reserve_id();
                                store.push(rec);
                                n += 1;
                            }
                        }
                    }
                    (200, "application/json", serde_json::json!({ "ok": true, "imported": n, "bytes": bytes.len() }).to_string())
                }
                Err(e) => (502, "application/json", serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string()),
            }
        }
        ("GET", "/api/runtimes") => {
            let mut out = serde_json::Map::new();
            for (name, rel) in [("node", "runtime/node/bin/node"), ("python", "runtime/python/bin/python3")] {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                    .unwrap_or_default();
                let candidate = exe_dir.join(rel);
                let (bin, source) = if candidate.exists() {
                    (candidate, "bundled")
                } else {
                    (PathBuf::from(name), "system")
                };
                let ver = std::process::Command::new(&bin)
                    .arg("--version")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "未安装".into());
                out.insert(name.to_string(), serde_json::json!({ "source": source, "path": bin.display().to_string(), "version": ver }));
            }
            (200, "application/json", serde_json::Value::Object(out).to_string())
        }
        ("POST", "/api/tools") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            let req: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            match tools::run(&req) {
                Ok(v) => (200, "application/json", v.to_string()),
                Err(e) => (400, "application/json", serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string()),
            }
        }
        ("POST", "/api/ca/import") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            if !text.contains("BEGIN CERTIFICATE") || !text.contains("PRIVATE KEY") {
                (400, "application/json", serde_json::json!({ "ok": false, "error": "需要同时包含证书与私钥的 PEM（BEGIN CERTIFICATE + PRIVATE KEY）" }).to_string())
            } else {
                let dir = data_dir.as_ref();
                let _ = std::fs::write(dir.join("root-ca.pem"), &text);
                (
                    200,
                    "application/json",
                    serde_json::json!({
                        "ok": true,
                        "saved": dir.join("root-ca.pem").display().to_string(),
                        "fingerprint": crate::ca::sha256_fingerprint(&text),
                        "note": "已写入，重启核心后生效；P12 请先用 openssl 转成 PEM"
                    })
                    .to_string(),
                )
            }
        }
        ("GET", "/api/ca.pem") => (200, "application/x-pem-file", ca.ca_cert_pem.clone()),
        ("POST", "/api/send") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let method = v
                .get("method")
                .and_then(|x| x.as_str())
                .unwrap_or("GET")
                .to_uppercase();
            let url = v.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if !url.starts_with("http://") && !url.starts_with("https://") {
                (400, "application/json", serde_json::json!({ "ok": false, "error": "url 必须以 http:// 或 https:// 开头" }).to_string())
            } else {
                let body = v
                    .get("body")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .as_bytes()
                    .to_vec();
                let headers: Vec<(String, String)> = v
                    .get("headers")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|h| {
                                let a = h.as_array()?;
                                Some((
                                    a.first()?.as_str()?.to_string(),
                                    a.get(1)?.as_str()?.to_string(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let scheme = url.split("://").next().unwrap_or("http").to_string();
                let rest = url.splitn(2, "://").nth(1).unwrap_or("");
                let host = rest.split('/').next().unwrap_or("").to_string();
                let id = store.reserve_id();
                let started_at = crate::record::now_iso();
                let started = std::time::Instant::now();
                match crate::net::request(&method, &url, &headers, &body).await {
                    Ok(resp) => {
                        let mime = resp.header("content-type").unwrap_or("").to_string();
                        let ms = started.elapsed().as_secs_f64() * 1000.0;
                        store.push(crate::record::Record {
                            id,
                            method: method.clone(),
                            scheme: scheme.clone(),
                            host: host.clone(),
                            url: url.clone(),
                            http_version: "HTTP/1.1".into(),
                            status: resp.status,
                            reason: String::new(),
                            request_headers: headers.clone(),
                            response_headers: resp.headers.clone(),
                            request_body: crate::record::describe_body(&body, "", 64 * 1024),
                            response_body: crate::record::describe_body(&resp.body, &mime, 64 * 1024),
                            started_at,
                            duration_ms: ms,
                            tls: scheme == "https",
                            client: "rest".into(),
                            error: None,
                        });
                        (
                            200,
                            "application/json",
                            serde_json::json!({
                                "ok": true,
                                "id": id,
                                "status": resp.status,
                                "headers": resp.headers,
                                "mime": mime,
                                "body": resp.text(),
                                "bodyBase64": crate::net::base64(&resp.body),
                                "durationMs": ms,
                            })
                            .to_string(),
                        )
                    }
                    Err(e) => (
                        200,
                        "application/json",
                        serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string(),
                    ),
                }
            }
        }
        ("GET", "/api/prefs") => {
            let p = data_dir.join("prefs.json");
            let body = std::fs::read_to_string(&p).unwrap_or_else(|_| "{}".to_string());
            (200, "application/json", body)
        }
        ("POST", "/api/prefs") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) if v.is_object() => {
                    let _ = std::fs::write(data_dir.join("prefs.json"), &text);
                    (200, "application/json", serde_json::json!({ "ok": true }).to_string())
                }
                _ => (
                    400,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": "prefs 必须是 JSON 对象" }).to_string(),
                ),
            }
        }
        ("GET", "/api/notes") => {
            let p = data_dir.join("notes.json");
            let body = std::fs::read_to_string(&p).unwrap_or_else(|_| "{\"notes\":{}}".to_string());
            (200, "application/json", body)
        }
        ("POST", "/api/notes") => {
            let id: u64 = param("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            let text = String::from_utf8_lossy(&req_body).to_string();
            let p = data_dir.join("notes.json");
            let mut v: serde_json::Value = std::fs::read_to_string(&p)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| serde_json::json!({ "notes": {} }));
            if !v.get("notes").map(|n| n.is_object()).unwrap_or(false) {
                v = serde_json::json!({ "notes": {} });
            }
            if let Some(map) = v.get_mut("notes").and_then(|n| n.as_object_mut()) {
                if text.is_empty() {
                    map.remove(&id.to_string());
                } else {
                    map.insert(id.to_string(), serde_json::Value::String(text.clone()));
                }
            }
            let _ = std::fs::write(&p, v.to_string());
            (200, "application/json", serde_json::json!({ "ok": true, "id": id }).to_string())
        }
        ("GET", "/api/collections") => {
            let p = data_dir.join("collections.json");
            let body = std::fs::read_to_string(&p)
                .unwrap_or_else(|_| "{\"collections\":[]}".to_string());
            (200, "application/json", body)
        }
        ("POST", "/api/collections") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) if v.get("collections").is_some() => {
                    let _ = std::fs::write(data_dir.join("collections.json"), &text);
                    (200, "application/json", serde_json::json!({ "ok": true }).to_string())
                }
                _ => (
                    400,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": "需要 {\"collections\": [...]}" }).to_string(),
                ),
            }
        }
        ("GET", "/api/env") => {
            let p = data_dir.join("env.json");
            let body = std::fs::read_to_string(&p)
                .unwrap_or_else(|_| "{\"variables\":[]}".to_string());
            (200, "application/json", body)
        }
        ("POST", "/api/env") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) if v.get("variables").is_some() => {
                    let _ = std::fs::write(data_dir.join("env.json"), &text);
                    (200, "application/json", serde_json::json!({ "ok": true }).to_string())
                }
                _ => (
                    400,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": "需要 {\"variables\": [...]}" }).to_string(),
                ),
            }
        }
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
