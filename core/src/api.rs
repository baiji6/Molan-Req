//! 给 Flutter 端用的本地控制接口（只监听回环地址）。

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::ca::Ca;
use crate::http1;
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
    // 控制接口在 127.0.0.1 上，但本机任何 App 都能连；一条超长请求行
    // 足以把内存吃穿，所以首行和每行 header 都得先卡长度
    if line.len() > http1::MAX_LINE {
        return send_json(
            reader.into_inner(),
            431,
            serde_json::json!({ "ok": false, "error": format!("请求行超过 {} 字节", http1::MAX_LINE) }),
        )
        .await;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    // 读请求头，顺手记下 Content-Length，POST 的 body 要读掉
    let mut content_length = 0usize;
    let mut head_bytes = 0usize;
    // 浏览器发起的跨源请求一定带 Origin，而 Dart / curl 不会。
    // 控制接口没有鉴权，只要拦住浏览器就等于堵掉「恶意网页拿根 CA 私钥」这条路。
    let mut browser_origin: Option<String> = None;
    let mut confirmed = false;
    loop {
        let mut h = String::new();
        let n = reader.read_line(&mut h).await?;
        if n == 0 || h.trim().is_empty() {
            break;
        }
        head_bytes += n;
        if n > http1::MAX_LINE || head_bytes > http1::MAX_HEAD {
            return send_json(
                reader.into_inner(),
                431,
                serde_json::json!({
                    "ok": false,
                    "error": format!("请求头超过上限（单行 {n} / 合计 {head_bytes} 字节）"),
                }),
            )
            .await;
        }
        if let Some((k, v)) = h.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("origin") {
                browser_origin = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("x-molan-confirm") {
                confirmed = v == "1" || v.eq_ignore_ascii_case("true");
            }
        }
    }
    // 1 MiB 硬截断会把 >1MB 的 HAR 导入、大证书直接切成半截 JSON，
    // 解析失败还回 400，看起来像「格式不对」。真上限给到 32 MiB，超了明确回 413。
    const MAX_CTRL_BODY: usize = 32 << 20;
    if content_length > MAX_CTRL_BODY {
        return send_json(
            reader.into_inner(),
            413,
            serde_json::json!({
                "ok": false,
                "error": format!("请求体 {content_length} B 超过上限 {MAX_CTRL_BODY} B"),
            }),
        )
        .await;
    }
    let mut req_body = vec![0u8; content_length];
    if content_length > 0 {
        use tokio::io::AsyncReadExt;
        reader.read_exact(&mut req_body).await?;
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

    // 预检回 204 但不带 `Access-Control-Allow-Origin`：
    // 浏览器拿不到放行头就够不成跨源读取，别再用 `*` 把根 CA 私钥递出去。
    if method == "OPTIONS" {
        let mut sock = reader.into_inner();
        sock.write_all(
            b"HTTP/1.1 204 No Content\r\nVary: Origin\r\n\
              X-Content-Type-Options: nosniff\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await?;
        sock.flush().await?;
        return Ok(());
    }

    // 带 Origin 的一律拒绝：这个接口只给本机的 Dart / curl 用，
    // 任何网页都不该能通过它读记录、导私钥、恢复备份。
    if let Some(origin) = browser_origin {
        return send_json(
            reader.into_inner(),
            403,
            serde_json::json!({
                "ok": false,
                "error": format!("控制接口不接受浏览器跨源请求（Origin: {origin}）"),
            }),
        )
        .await;
    }

    let (status, ctype, body) = match (method.as_str(), path.as_str()) {
        ("GET", "/api/health") => {
            let kind = storage::load_config(&data_dir).kind;
            let body = serde_json::json!({
                "status": "ok",
                "program": "molan-req",
                "version": env!("CARGO_PKG_VERSION"),
                "records": store.len(),
                "storage": kind,
                "proxy": crate::listen::proxy_addr(),
                "api": crate::listen::api_addr(),
                "lan": crate::listen::lan_ipv4(),
            });
            (200, "application/json", body.to_string())
        }
        ("GET", "/api/records") => {
            let since: u64 = param("since").and_then(|v| v.parse().ok()).unwrap_or(0);
            let limit: usize = param("limit").and_then(|v| v.parse().ok()).unwrap_or(500);
            let (records, next, latest) = store.list(since, limit);
            (
                200,
                "application/json",
                serde_json::json!({ "latest": latest, "next": next, "records": records })
                    .to_string(),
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
            match store.get(id) {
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
            let text = String::from_utf8_lossy(&req_body).to_string();
            let v: serde_json::Value =
                serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let id: u64 = v
                .get("id")
                .and_then(|x| x.as_u64())
                .or_else(|| param("id").and_then(|x| x.parse().ok()))
                .unwrap_or(0);
            let act = v
                .get("action")
                .and_then(|x| x.as_str())
                .map(|x| x.to_string())
                .or_else(|| param("action"))
                .unwrap_or_else(|| "resume".to_string());
            let decision = if act == "abort" {
                let status = v
                    .get("status")
                    .and_then(|x| x.as_u64())
                    .map(|n| n as u16)
                    .or_else(|| param("status").and_then(|x| x.parse().ok()))
                    .unwrap_or(403);
                crate::bp::Decision::Abort { status }
            } else {
                // headers/body 只有真的传了才覆盖，没传就保持原样
                let headers = v.get("headers").and_then(|x| x.as_array()).map(|arr| {
                    arr.iter()
                        .filter_map(|h| {
                            let a = h.as_array()?;
                            Some((
                                a.first()?.as_str()?.to_string(),
                                a.get(1)?.as_str()?.to_string(),
                            ))
                        })
                        .collect::<Vec<(String, String)>>()
                });
                let body = v
                    .get("body")
                    .and_then(|x| x.as_str())
                    .map(|x| x.as_bytes().to_vec());
                crate::bp::Decision::Resume { headers, body }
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
            let current = param("current").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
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
            // 快照要的就是全量，别用分页接口捞（cap 已经 20000）
            let records = store.all();
            let rules_text = std::fs::read_to_string(data_dir.join("rules.json")).unwrap_or_default();
            let payload = serde_json::json!({
                "app": "molan-req",
                "version": env!("CARGO_PKG_VERSION"),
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
        // —— 全量备份：手机上没有「导出到文件」的入口，只能靠这一对接口把
        //    JSON 交给系统文件选择器写盘，或从用户挑的文件里读回来 ——
        ("GET", "/api/backup") => {
            let read_json = |name: &str| -> serde_json::Value {
                std::fs::read_to_string(data_dir.join(name))
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .unwrap_or(serde_json::Value::Null)
            };
            let payload = serde_json::json!({
                "app": "molan-req",
                "version": env!("CARGO_PKG_VERSION"),
                "savedAt": crate::record::now_iso(),
                "records": store.all(),
                "rules": read_json("rules.json"),
                "collections": read_json("collections.json"),
                "env": read_json("env.json"),
                "prefs": read_json("prefs.json"),
            });
            let text = serde_json::to_string_pretty(&payload).unwrap_or_default();
            (200, "application/json", text)
        }
        ("POST", "/api/backup") => {
            let v: serde_json::Value = match serde_json::from_slice(&req_body) {
                Ok(v) => v,
                Err(e) => {
                    return send_json(
                        reader.into_inner(),
                        400,
                        serde_json::json!({ "ok": false, "error": format!("不是合法 JSON: {e}") }),
                    )
                    .await
                }
            };
            let mut wrote = Vec::new();
            for name in ["rules", "collections", "env", "prefs"] {
                if let Some(v) = v.get(name) {
                    if !v.is_null() {
                        if std::fs::write(data_dir.join(format!("{name}.json")), v.to_string()).is_ok() {
                            wrote.push(name);
                        }
                    }
                }
            }
            // 规则是热加载的，写完立刻生效，别让用户重启核心
            if wrote.contains(&"rules") {
                if let Ok(text) = std::fs::read_to_string(data_dir.join("rules.json")) {
                    if let Ok(set) = rules::RuleSet::from_json(&text) {
                        rules::replace(set);
                    }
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
            (
                200,
                "application/json",
                serde_json::json!({ "ok": true, "imported": n, "files": wrote }).to_string(),
            )
        }
        ("GET", "/api/runtimes") => {
            let mut out = serde_json::Map::new();
            for (name, rel) in [
                ("node", "runtime/node/bin/node"),
                ("python", "runtime/python/bin/python3"),
            ] {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                    .unwrap_or_default();
                // 1) 核心旁边放了真解释器就用它（桌面版可以这么放）
                let candidate = exe_dir.join(rel);
                if candidate.exists() {
                    let ver = std::process::Command::new(&candidate)
                        .arg("--version")
                        .output()
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "版本未知".into());
                    out.insert(
                        name.to_string(),
                        serde_json::json!({
                            "source": "bundled",
                            "path": candidate.display().to_string(),
                            "version": ver,
                        }),
                    );
                    continue;
                }
                // 2) 进程内解释器：手机上没有可执行文件、也 exec 不了，只有这条路
                if crate::script::available(name) {
                    out.insert(
                        name.to_string(),
                        serde_json::json!({
                            "source": "embedded",
                            "path": "in-process",
                            "version": crate::script::version(name),
                        }),
                    );
                    continue;
                }
                out.insert(
                    name.to_string(),
                    serde_json::json!({ "source": "missing", "path": "", "version": "未内置" }),
                );
            }
            (200, "application/json", serde_json::Value::Object(out).to_string())
        }
        ("POST", "/api/script/run") => {
            // 进程内跑一小段 JS / Python，回传 handle() 的返回值。
            let text = String::from_utf8_lossy(&req_body).to_string();
            let req: serde_json::Value =
                serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let lang = req.get("lang").and_then(|x| x.as_str()).unwrap_or("js");
            let code = req.get("code").and_then(|x| x.as_str()).unwrap_or("");
            let input = req.get("input").and_then(|x| x.as_str()).unwrap_or("{}");
            if code.trim().is_empty() {
                (
                    400u16,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": "脚本是空的" }).to_string(),
                )
            } else if !crate::script::available(lang) {
                (
                    400u16,
                    "application/json",
                    serde_json::json!({
                        "ok": false,
                        "error": format!("这个构建没带 {lang} 解释器"),
                    })
                    .to_string(),
                )
            } else {
                let t0 = std::time::Instant::now();
                let ms = t0.elapsed().as_millis() as u64;
                match crate::script::run(lang, code, input) {
                    Ok(out) => (
                        200u16,
                        "application/json",
                        serde_json::json!({
                            "ok": true,
                            "output": out,
                            "durationMs": ms,
                            "engine": crate::script::version(lang),
                        })
                        .to_string(),
                    ),
                    Err(e) => (
                        400u16,
                        "application/json",
                        serde_json::json!({
                            "ok": false,
                            "error": e,
                            "durationMs": ms,
                        })
                        .to_string(),
                    ),
                }
            }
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
            // 支持三种请求：原始 PEM/DER 字节、{"pem": "..."}、{"path": "/sdcard/x.crt"}
            let raw = String::from_utf8_lossy(&req_body).to_string();
            let mut read_err: Option<String> = None;
            let bytes = if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(p) = v.get("path").and_then(|x| x.as_str()) {
                    match std::fs::read(p) {
                        Ok(b) => b,
                        Err(e) => {
                            read_err = Some(format!("读不到 {p}: {e}"));
                            Vec::new()
                        }
                    }
                } else if let Some(t) = v.get("pem").and_then(|x| x.as_str()) {
                    t.as_bytes().to_vec()
                } else {
                    v.get("base64")
                        .and_then(|x| x.as_str())
                        .and_then(|t| tools::b64_decode(t).ok())
                        .unwrap_or_else(|| raw.as_bytes().to_vec())
                }
            } else {
                req_body.clone()
            };
            let imported = match read_err {
                Some(e) => Err(anyhow::anyhow!(e)),
                None => ca.import_file(&bytes),
            };
            match imported.map(|o| {
                    if o.signing {
                        crate::listen::note_ca_imported();
                    }
                    o
                }) {
                Ok(o) => (
                    200,
                    "application/json",
                    serde_json::json!({
                        "ok": true,
                        "signing": o.signing,
                        "path": o.path,
                        "fingerprint": o.fingerprint,
                        "note": o.note,
                    })
                    .to_string(),
                ),
                Err(e) => (
                    400,
                    "application/json",
                    serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string(),
                ),
            }
        }
        ("POST", "/api/ca/generate") => {
            let text = String::from_utf8_lossy(&req_body).to_string();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let cn = v.get("commonName").and_then(|x| x.as_str()).unwrap_or("");
            let org = v.get("organization").and_then(|x| x.as_str()).unwrap_or("");
            let days = v.get("days").and_then(|x| x.as_i64()).unwrap_or(3650);
            // 0 = 用默认算法（ecdsa P-256）；否则只接受 2048/3072/4096，
            // 别再 `as u16` 悄悄截断成另一个合法位长
            let bits = match parse_rsa_bits(&v) {
                Ok(b) => b,
                Err(e) => {
                    return send_json(
                        reader.into_inner(),
                        400,
                        serde_json::json!({ "ok": false, "error": e }),
                    )
                    .await
                }
            };
            match ca.generate(cn, org, days, bits) {
                Ok(g) => {
                    crate::listen::note_ca_imported();
                    (
                        200,
                        "application/json",
                        serde_json::json!({
                            "ok": true,
                            "fingerprint": g.fingerprint,
                            "commonName": g.common_name,
                            "days": g.days,
                            "backup": g.backup,
                            "cert": ca.cert_pem(),
                            "note": "新根 CA 已生效，旧的那组备份在 backup/ 下；请重新安装到设备信任库",
                        })
                        .to_string(),
                    )
                }
                Err(e) => (400, "application/json", serde_json::json!({ "ok": false, "error": format!("{e:#}") }).to_string()),
            }
        }
        ("GET", "/api/ca.pem") => (200, "application/x-pem-file", ca.cert_pem()),
        // 这个响应里带着根 CA 私钥：能拿到它就等于能伪造任意 HTTPS 站点。
        // 必须显式二次确认（`?confirm=1` 或 `X-Molan-Confirm: 1`），
        // 免得某个只知道端口的本机进程顺手把它捞走。
        ("GET", "/api/ca/export") => {
            if !confirmed && param("confirm").as_deref() != Some("1") {
                return send_json(
                    reader.into_inner(),
                    409,
                    serde_json::json!({
                        "ok": false,
                        "error": "导出包含根 CA 私钥，请带 ?confirm=1 二次确认",
                        "fingerprint": crate::ca::sha256_fingerprint(&ca.cert_pem()),
                    }),
                )
                .await;
            }
            (200, "application/x-pem-file", format!("{}{}", ca.cert_pem(), ca.key_pem()))
        }
        ("GET", "/api/ca/info") => (
            200,
            "application/json",
            serde_json::json!({
                "cert": ca.dir().join("root-ca.pem").display().to_string(),
                "dir": ca.dir().display().to_string(),
                "fingerprint": crate::ca::sha256_fingerprint(&ca.cert_pem()),
                "pem": ca.cert_pem(),
            })
            .to_string(),
        ),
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
                        let enc = resp.header("content-encoding").unwrap_or("").to_string();
                        let (plain, applied) = crate::codec::decode(&enc, &resp.body);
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
                            response_body: crate::record::describe_response(
                                &resp.headers,
                                &resp.body,
                                &mime,
                                64 * 1024,
                            ),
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
                                // body 已经是解压后的；原始字节仍在 bodyBase64 里（压缩态）
                                "body": String::from_utf8_lossy(&plain).to_string(),
                                "bodyBytes": plain.len(),
                                "contentEncoding": applied,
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
        "HTTP/1.1 {status} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        reason_phrase(status),
        body.as_bytes().len()
    );
    let mut sock = reader.into_inner();
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.flush().await?;
    Ok(())
}

/// 直接回一段 JSON 就结束这次连接（早返回场景用，别跟主 match 的元组混）。
async fn send_json(sock: TcpStream, status: u16, value: serde_json::Value) -> Result<()> {
    let body = value.to_string();
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        reason_phrase(status),
        body.len()
    );
    let mut sock = sock;
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.flush().await?;
    Ok(())
}

/// `rsaBits` 只在 0（默认算法）/ 2048 / 3072 / 4096 里选，
/// 别再用 `as u16` 悄悄把 70000 截成 4464 这种怪值。
fn parse_rsa_bits(v: &serde_json::Value) -> Result<u16, String> {
    match v.get("rsaBits").and_then(|x| x.as_u64()).unwrap_or(0) {
        0 => Ok(0),
        b @ 2048..=4096 if b % 1024 == 0 => Ok(b as u16),
        b => Err(format!("rsaBits 只支持 2048/3072/4096，收到 {b}")),
    }
}

/// 状态行里的原因短语。以前一律写 `OK`，404/502 也显示成 200 OK，抓包看着很乱。
fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}

#[cfg(test)]
mod api_tests {
    use super::*;

    /// rsaBits 以前 `as u16` 会把 70000 截成 4464，生成出一把谁都不认识的密钥。
    #[test]
    fn rsa_bits_rejects_silly_values() {
        let v = serde_json::json!({ "rsaBits": 70000 });
        assert!(parse_rsa_bits(&v).is_err());
        let v = serde_json::json!({ "rsaBits": 1500 });
        assert!(parse_rsa_bits(&v).is_err());
    }

    #[test]
    fn rsa_bits_accepts_supported_lengths() {
        assert_eq!(parse_rsa_bits(&serde_json::json!({})), Ok(0));
        assert_eq!(parse_rsa_bits(&serde_json::json!({ "rsaBits": 2048 })), Ok(2048));
        assert_eq!(parse_rsa_bits(&serde_json::json!({ "rsaBits": 4096 })), Ok(4096));
    }
}
