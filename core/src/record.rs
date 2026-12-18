//! 抓包记录的数据模型与内存存储。

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 单条 body 的落库形态：能按 UTF-8 解就用文本，否则给 base64（供 Flutter 预览图片等）。
#[derive(Debug, Clone, Serialize, Default, serde::Deserialize)]
pub struct Body {
    pub size: usize,
    pub truncated: bool,
    pub encoding: String,
    pub data: String,
    pub mime: String,
    /// 原始响应体的 `Content-Encoding`（gzip / br ...），展示的是解压后的内容。
    /// 没压缩或解压失败时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoded_from: Option<String>,
}

/// 记录响应体：先按 `Content-Encoding` 解压（gzip / deflate / br），再描述。
///
/// 抓包界面和 HAR 都希望看到能读的内容，而客户端拿到的仍是原始压缩字节，
/// 所以解压只发生在这里。
pub fn describe_response(
    headers: &[(String, String)],
    bytes: &[u8],
    mime: &str,
    keep: usize,
) -> Body {
    let enc = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let (plain, applied) = crate::codec::decode(enc, bytes);
    let mut body = describe_body(&plain, mime, keep);
    body.decoded_from = applied;
    body
}

pub fn describe_body(bytes: &[u8], mime: &str, keep: usize) -> Body {
    let total = bytes.len();
    let slice = if total > keep { &bytes[..keep] } else { bytes };
    let truncated = total > keep;
    match std::str::from_utf8(slice) {
        Ok(s) if looks_textual(s) => Body {
            size: total,
            truncated,
            encoding: "utf8".into(),
            data: s.to_string(),
            mime: mime.to_string(),
            decoded_from: None,
        },
        _ => Body {
            size: total,
            truncated,
            encoding: "base64".into(),
            data: base64(slice),
            mime: mime.to_string(),
            decoded_from: None,
        },
    }
}

fn looks_textual(s: &str) -> bool {
    let mut ctrl = 0usize;
    for b in s.bytes() {
        if b < 0x09 || (b > 0x0d && b < 0x20) {
            ctrl += 1;
        }
    }
    ctrl * 100 / s.len().max(1) < 2
}

/// 编码统一走 `tools::b64_encode`：同一项目里三份实现（标准表 / URL-safe 表）
/// 一旦分叉，同一条 body 在不同接口上的编码结果就不一致了。
pub fn base64(input: &[u8]) -> String {
    crate::tools::b64_encode(input)
}

#[derive(Debug, Clone, Serialize, Default, serde::Deserialize)]
pub struct Record {
    pub id: u64,
    pub method: String,
    pub scheme: String,
    pub host: String,
    pub url: String,
    pub http_version: String,
    pub status: u16,
    pub reason: String,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    pub request_body: Body,
    pub response_body: Body,
    pub started_at: String,
    pub duration_ms: f64,
    pub tls: bool,
    pub client: String,
    pub error: Option<String>,
}

pub fn now_iso() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

pub struct Store {
    cap: usize,
    inner: Mutex<VecDeque<Record>>,
    next_id: Mutex<u64>,
}

impl Store {
    pub fn new(cap: usize) -> Store {
        Store {
            cap,
            inner: Mutex::new(VecDeque::new()),
            next_id: Mutex::new(1),
        }
    }

    pub fn reserve_id(&self) -> u64 {
        let mut g = self.next_id.lock().unwrap();
        let id = *g;
        *g += 1;
        id
    }

    pub fn push(&self, rec: Record) {
        let mut g = self.inner.lock().unwrap();
        g.push_back(rec);
        while g.len() > self.cap {
            g.pop_front();
        }
    }

    /// 返回 id > since 的记录（最多 limit 条）、下一页游标、当前最新 id。
    ///
    /// `next` 必须是**本批最后一条**的 id，而不是全局最新 id：一次没取完时，
    /// 用最新 id 当游标会把中间那几千条直接跳过，永久看不到。
    pub fn list(&self, since: u64, limit: usize) -> (Vec<Record>, u64, u64) {
        let g = self.inner.lock().unwrap();
        let latest = g.back().map(|r| r.id).unwrap_or(0);
        let out: Vec<Record> = g
            .iter()
            .filter(|r| r.id > since)
            .take(limit.max(1))
            .cloned()
            .collect();
        let next = out.last().map(|r| r.id).unwrap_or(since);
        (out, next, latest)
    }

    pub fn snapshot(&self) -> Vec<Record> {
        self.inner.lock().unwrap().iter().cloned().collect()
    }

    /// 按 id 精确取一条：重放走这里，别再靠「捞 5000 条再 find」——
    /// 记录上限已经 20000，捞不到就是 404，跟「不存在」混一起了。
    pub fn get(&self, id: u64) -> Option<Record> {
        self.inner
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.id == id)
            .cloned()
    }

    /// 全量快照：导出/保存走这里，上限就是 Store 的 cap。
    pub fn all(&self) -> Vec<Record> {
        self.inner.lock().unwrap().iter().cloned().collect()
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().clear();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn text_body_is_utf8_and_binary_is_base64() {
        let t = describe_body("你好 reacross".as_bytes(), "text/plain", 1024);
        assert_eq!(t.encoding, "utf8");
        assert_eq!(t.data, "你好 reacross");
        assert!(!t.truncated);

        let png = [0x89u8, 0x50, 0x4e, 0x47, 0x00, 0x01, 0x02];
        let b = describe_body(&png, "image/png", 1024);
        assert_eq!(b.encoding, "base64");
        assert_eq!(b.mime, "image/png");
    }

    #[test]
    fn oversized_body_is_truncated_but_size_kept() {
        let big = "a".repeat(100);
        let b = describe_body(big.as_bytes(), "text/plain", 10);
        assert!(b.truncated);
        assert_eq!(b.size, 100);
        assert_eq!(b.data.len(), 10);
    }

    #[test]
    fn store_keeps_newest_and_respects_since() {
        let s = Store::new(2);
        for i in 1..=3u64 {
            s.push(Record {
                id: i,
                url: format!("https://h/{i}"),
                host: "h".into(),
                scheme: "https".into(),
                method: "GET".into(),
                http_version: "HTTP/1.1".into(),
                status: 200,
                reason: "OK".into(),
                started_at: "2026-01-01T00:00:00Z".into(),
                duration_ms: 1.0,
                tls: true,
                client: "x".into(),
                ..Default::default()
            });
        }
        // 游标递进：一次只取 1 条也不能跳过中间记录
        let (first, n1, _) = s.list(0, 1);
        assert_eq!(first.len(), 1);
        assert_eq!(n1, first[0].id);
        let (second, n2, _) = s.list(n1, 1);
        assert_eq!(second[0].id, n1 + 1);
        let (empty, n3, _) = s.list(n2, 1);
        assert!(empty.is_empty());
        assert_eq!(n3, n2, "没新数据时游标不能自己往前跳");

        let (all, next, latest) = s.list(0, 10);
        assert_eq!(all.len(), 2, "容量 2 只保留最新两条");
        assert_eq!(latest, 3);
        assert_eq!(next, 3, "游标本批最后一条");
        assert_eq!(all.last().unwrap().id, 3);
        let (after2, _, _) = s.list(2, 10);
        assert_eq!(after2.len(), 1);
        assert_eq!(after2[0].id, 3);
    }

}
