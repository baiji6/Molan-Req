//! 把记录导出为 HAR 1.2。

use serde_json::{json, Value};

use crate::record::{Record, Store};

pub fn export(store: &Store) -> Value {
    let entries: Vec<Value> = store.snapshot().iter().map(entry).collect();
    json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "rea-cross", "version": env!("CARGO_PKG_VERSION") },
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
}
