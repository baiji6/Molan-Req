//! 把记录导出为 HAR 1.2。

use serde_json::{json, Value};

use crate::record::{Body, Record, Store};
use anyhow::Context;

pub fn export(store: &Store) -> Value {
    let entries: Vec<Value> = store.snapshot().iter().map(entry).collect();
    json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "Molan-Req", "version": env!("CARGO_PKG_VERSION") },
            "pages": [],
            "entries": entries
        }
    })
}

fn entry(r: &Record) -> Value {
    let mut qs: Vec<Value> = Vec::new();
    if let Some((_, q)) = r.url.split_once('?') {
        for kv in q.split('&').filter(|s| !s.is_empty()) {
            match kv.split_once('=') {
                Some((k, v)) => qs.push(json!({ "name": k, "value": v })),
                None => qs.push(json!({ "name": kv, "value": "" })),
            }
        }
    }

    let headers = |h: &Vec<(String, String)>| -> Vec<Value> {
        h.iter()
            .map(|(k, v)| json!({ "name": k, "value": v }))
            .collect()
    };

    json!({
        "startedDateTime": r.started_at,
        "time": r.duration_ms,
        "request": {
            "method": r.method,
            "url": r.url,
            "httpVersion": r.http_version,
            "cookies": [],
            "headers": headers(&r.request_headers),
            "queryString": qs,
            "headersSize": -1,
            "bodySize": r.request_body.size,
            "postData": {
                "mimeType": r.request_body.mime,
                "text": body_text(&r.request_body),
                "encoding": if r.request_body.encoding == "base64" { "base64" } else { "" }
            }
        },
        "response": {
            "status": r.status,
            "statusText": r.reason,
            "httpVersion": r.http_version,
            "cookies": [],
            "headers": headers(&r.response_headers),
            "content": {
                "size": r.response_body.size,
                "mimeType": r.response_body.mime,
                "text": body_text(&r.response_body),
                "encoding": if r.response_body.encoding == "base64" { "base64" } else { "" }
            },
            "redirectURL": "",
            "headersSize": -1,
            "bodySize": r.response_body.size
        },
        "cache": {},
        "timings": { "send": 0, "wait": r.duration_ms, "receive": 0 },
        "serverIPAddress": "",
        "connection": if r.tls { "https" } else { "http" },
        "_reacross": { "id": r.id, "client": r.client, "error": r.error }
    })
}

fn body_text(b: &crate::record::Body) -> String {
    b.data.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{describe_body, Record, Store};

    #[test]
    fn har_has_one_entry_per_record_with_query_and_body() {
        let s = Store::new(10);
        s.push(Record {
            id: 1,
            method: "POST".into(),
            scheme: "https".into(),
            host: "postman-echo.com".into(),
            url: "https://postman-echo.com/post?a=1&b=2".into(),
            http_version: "HTTP/1.1".into(),
            status: 200,
            reason: "OK".into(),
            request_headers: vec![("Host".into(), "postman-echo.com".into())],
            response_headers: vec![("Content-Type".into(), "application/json".into())],
            request_body: describe_body(br#"{"a":1}"#, "application/json", 1024),
            response_body: describe_body(b"{}", "application/json", 1024),
            started_at: "2026-12-16T04:50:00Z".into(),
            duration_ms: 12.5,
            tls: true,
            client: "127.0.0.1:1".into(),
            error: None,
        });
        let v = export(&s);
        assert_eq!(v["log"]["version"], "1.2");
        let entries = v["log"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["request"]["queryString"].as_array().unwrap().len(), 2);
        assert_eq!(entries[0]["request"]["postData"]["text"], "{\"a\":1}");
        assert_eq!(entries[0]["response"]["status"], 200);
    }

    fn har_with_response_body(body: &str) -> String {
        serde_json::json!({
            "log": { "version": "1.2", "entries": [{
                "startedDateTime": "2026-12-18T07:00:00Z",
                "time": 3.0,
                "request": {
                    "method": "GET",
                    "url": "https://a.b/c",
                    "httpVersion": "HTTP/1.1",
                    "headers": [],
                    "postData": { "mimeType": "text/plain", "text": "req" }
                },
                "response": {
                    "status": 200,
                    "statusText": "OK",
                    "httpVersion": "HTTP/1.1",
                    "headers": [],
                    "content": { "mimeType": "text/plain", "size": 0, "text": body }
                }
            }]}
        })
        .to_string()
    }

    /// 导入的 body 要按 keep 截断，别把整个 HAR 常驻内存。
    #[test]
    fn har_import_truncates_body_to_keep() {
        let text = har_with_response_body(&"x".repeat(1000));
        let recs = import_with(&text, 128).unwrap();
        assert_eq!(recs.len(), 1);
        assert!(recs[0].response_body.truncated, "应标记为已截断");
        assert_eq!(recs[0].response_body.size, 1000);
        assert!(recs[0].response_body.data.len() <= 128);
    }

    /// base64 的 content 也要截，且同样打截断标记。
    #[test]
    fn har_import_truncates_base64_body() {
        let text = serde_json::json!({
            "log": { "version": "1.2", "entries": [{
                "startedDateTime": "2026-12-18T07:00:00Z",
                "time": 1.0,
                "request": { "method": "GET", "url": "https://a.b/c", "headers": [] },
                "response": {
                    "status": 200,
                    "headers": [],
                    "content": { "mimeType": "application/octet-stream", "encoding": "base64", "text": "A".repeat(500) }
                }
            }]}
        })
        .to_string();
        let recs = import_with(&text, 64).unwrap();
        assert!(recs[0].response_body.truncated);
        assert_eq!(recs[0].response_body.size, 500);
        assert_eq!(recs[0].response_body.data.len(), 64);
    }

    /// 不传上限时用默认值，别退化成 usize::MAX。
    #[test]
    fn har_import_default_keep_is_bounded() {
        let text = har_with_response_body(&"y".repeat(IMPORT_BODY_KEEP + 10));
        let recs = import(&text).unwrap();
        assert!(recs[0].response_body.truncated);
        assert_eq!(recs[0].response_body.data.len(), IMPORT_BODY_KEEP);
    }
}

/// 导入外部 HAR（Reqable / Chrome / Charles 导出的都能吃），转成本地记录。
/// 只保留内容，不重放；用于离线查看别人的抓包。
/// 导入时单条 body 的上限，和实时抓包的 `--body-keep` 默认值一致。
/// 以前用 `usize::MAX`，一个 500 MB 的 HAR 会把整个文件常驻内存。
pub const IMPORT_BODY_KEEP: usize = 262_144;

pub fn import(text: &str) -> anyhow::Result<Vec<Record>> {
    import_with(text, IMPORT_BODY_KEEP)
}

/// 指定上限的版本，方便测试和「我想全量导入」的调用方。
pub fn import_with(text: &str, keep: usize) -> anyhow::Result<Vec<Record>> {
    use crate::record::describe_body;

    let v: serde_json::Value = serde_json::from_str(text).context("HAR JSON 解析失败")?;
    let entries = v
        .get("log")
        .and_then(|l| l.get("entries"))
        .and_then(|e| e.as_array())
        .context("HAR 里没有 log.entries")?;

    let get_str = |o: &serde_json::Value, path: &[&str]| -> String {
        let mut cur = o;
        for k in path {
            match cur.get(k) {
                Some(next) => cur = next,
                None => return String::new(),
            }
        }
        cur.as_str().unwrap_or("").to_string()
    };

    let headers = |h: Option<&serde_json::Value>| -> Vec<(String, String)> {
        h.and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|kv| {
                        Some((
                            kv.get("name")?.as_str()?.to_string(),
                            kv.get("value")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut out = Vec::new();
    for e in entries {
        let req = e.get("request").cloned().unwrap_or_default();
        let resp = e.get("response").cloned().unwrap_or_default();
        let url = get_str(&req, &["url"]);
        if url.is_empty() {
            continue;
        }
        let (scheme, host) = match url.split_once("://") {
            Some((s, rest)) => (s.to_string(), rest.split('/').next().unwrap_or("").to_string()),
            None => ("http".to_string(), String::new()),
        };
        let req_text = get_str(&req, &["postData", "text"]);
        let req_ct = get_str(&req, &["postData", "mimeType"]);
        let resp_text = get_str(&resp, &["content", "text"]);
        let resp_ct = get_str(&resp, &["content", "mimeType"]);
        let resp_enc = get_str(&resp, &["content", "encoding"]);
        let resp_body = if resp_enc.eq_ignore_ascii_case("base64") {
            // base64 也要按 keep 截：先按原文长度算，再折算成截断点
            let truncated = resp_text.len() > keep;
            Body {
                size: resp_text.len(),
                truncated,
                encoding: "base64".into(),
                data: if truncated {
                    resp_text.chars().take(keep).collect()
                } else {
                    resp_text
                },
                mime: resp_ct,
                decoded_from: None,
            }
        } else {
            describe_body(resp_text.as_bytes(), &resp_ct, keep)
        };
        out.push(Record {
            id: 0,
            method: {
                let m = get_str(&req, &["method"]);
                if m.is_empty() { "GET".to_string() } else { m }
            },
            scheme,
            host,
            url,
            http_version: {
                let v = get_str(&req, &["httpVersion"]);
                if v.is_empty() { "HTTP/1.1".to_string() } else { v }
            },
            status: resp.get("status").and_then(|s| s.as_u64()).unwrap_or(0) as u16,
            reason: get_str(&resp, &["statusText"]),
            request_headers: headers(req.get("headers")),
            response_headers: headers(resp.get("headers")),
            request_body: describe_body(req_text.as_bytes(), &req_ct, keep),
            response_body: resp_body,
            started_at: get_str(e, &["startedDateTime"]),
            duration_ms: e.get("time").and_then(|t| t.as_f64()).unwrap_or(0.0),
            tls: get_str(&req, &["url"]).starts_with("https://"),
            client: "har-import".to_string(),
            error: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod import_tests {
    use super::*;

    const SAMPLE: &str = r#"{"log":{"version":"1.2","entries":[
      {"startedDateTime":"2026-12-16T10:00:00Z","time":12.5,
       "request":{"method":"POST","url":"https://api.test/v1/user?x=1","httpVersion":"HTTP/1.1",
         "headers":[{"name":"Content-Type","value":"application/json"}],
         "postData":{"mimeType":"application/json","text":"{\"a\":1}"}},
       "response":{"status":201,"statusText":"Created",
         "headers":[{"name":"Content-Type","value":"application/json"}],
         "content":{"mimeType":"application/json","text":"{\"ok\":true}","encoding":"base64"}}}
    ]}}"#;

    #[test]
    fn imports_entries() {
        let recs = import(SAMPLE).unwrap();
        assert_eq!(recs.len(), 1);
        let r = &recs[0];
        assert_eq!(r.method, "POST");
        assert_eq!(r.host, "api.test");
        assert_eq!(r.status, 201);
        assert!(r.tls);
        assert_eq!(r.request_headers[0].0, "Content-Type");
        // 样例里的 content 声明了 base64，导入时原样保留，交给客户端解码
        assert_eq!(r.response_body.encoding, "base64");
        assert_eq!(r.response_body.data, "{\"ok\":true}");
        assert_eq!(r.request_body.data, "{\"a\":1}");
    }

    #[test]
    fn rejects_non_har() {
        assert!(import("{\"foo\":1}").is_err());
    }
}
