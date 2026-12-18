//! 第二层功能：重写 / Mock / 拦截规则。
//!
//! Reqable 桌面端的「重写」面板等价物：按 URL 正则 + 方法匹配，对请求或响应做
//! 改头、改 body、改状态码，或者直接返回本地 Mock / 403 拦截，不再连上游。

use std::sync::{Arc, OnceLock, RwLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::http1::Head;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// 直接返回本地构造的响应，不连上游
    Mock {
        status: u16,
        #[serde(default = "default_ct")]
        content_type: String,
        #[serde(default)]
        body: String,
    },
    /// 拦截并返回错误码
    Block {
        #[serde(default = "default_block")]
        status: u16,
    },
    /// 改写请求头
    RequestHeader { name: String, value: String },
    /// 改写响应头
    ResponseHeader { name: String, value: String },
    /// 正则替换请求 body
    RequestBody { find: String, replace: String },
    /// 正则替换响应 body
    ResponseBody { find: String, replace: String },
    /// 断点：命中后挂起，等 /api/pending 放行或中止
    Breakpoint,
}

fn default_ct() -> String {
    "application/json".to_string()
}
fn default_block() -> u16 {
    403
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub name: String,
    /// 对完整 URL 的正则
    pub url: String,
    /// 可选：只匹配某个方法
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub action: Action,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleSet {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// 命中后的处置
#[derive(Debug)]
pub enum Effect {
    Continue,
    /// 命中断点，交给 proxy 挂起等待
    Hold { rule: String },
    Respond {
        status: u16,
        content_type: String,
        body: Vec<u8>,
        reason: &'static str,
        rule: String,
    },
}

impl RuleSet {
    pub fn from_json(s: &str) -> Result<Self> {
        let mut set: RuleSet = serde_json::from_str(s).context("规则 JSON 解析失败")?;
        set.validate()?;
        Ok(set)
    }

    pub fn validate(&self) -> Result<()> {
        for r in &self.rules {
            regex::Regex::new(&r.url).with_context(|| format!("规则 {} 的 url 正则不合法", r.id))?;
            if let Action::RequestBody { find, .. } | Action::ResponseBody { find, .. } = &r.action {
                regex::Regex::new(find).with_context(|| format!("规则 {} 的 find 正则不合法", r.id))?;
            }
        }
        Ok(())
    }

    fn matched<'a>(&'a self, method: &'a str, url: &'a str) -> impl Iterator<Item = &'a Rule> + 'a {
        self.rules.iter().filter(move |r| {
            if !r.enabled {
                return false;
            }
            if let Some(m) = &r.method {
                if !m.eq_ignore_ascii_case(method) {
                    return false;
                }
            }
            regex::Regex::new(&r.url)
                .map(|re| re.is_match(url))
                .unwrap_or(false)
        })
    }

    /// 请求发出前：可能直接短路返回，也可能顺手改头和 body
    pub fn apply_request(&self, method: &str, url: &str, head: &mut Head, body: &mut Vec<u8>) -> Effect {
        for r in self.matched(method, url) {
            match &r.action {
                Action::Mock {
                    status,
                    content_type,
                    body: mock_body,
                } => {
                    return Effect::Respond {
                        status: *status,
                        content_type: content_type.clone(),
                        body: mock_body.as_bytes().to_vec(),
                        reason: "Mocked",
                        rule: r.name.clone(),
                    }
                }
                Action::Block { status } => {
                    return Effect::Respond {
                        status: *status,
                        content_type: "text/plain; charset=utf-8".into(),
                        body: format!("blocked by rule {}", r.name).into_bytes(),
                        reason: "Blocked",
                        rule: r.name.clone(),
                    }
                }
                Action::Breakpoint => return Effect::Hold { rule: r.name.clone() },
                Action::RequestHeader { name, value } => head.set(name, value),
                Action::RequestBody { find, replace } => {
                    if let (Ok(re), Ok(text)) = (
                        regex::Regex::new(find),
                        String::from_utf8(body.clone()),
                    ) {
                        *body = re.replace_all(&text, replace.as_str()).as_bytes().to_vec();
                    }
                }
                _ => {}
            }
        }
        Effect::Continue
    }

    /// 只改响应头，不动状态行和 body。
    ///
    /// WebSocket 的 101 握手不能换状态码，但「加/删响应头」是有意义的，
    /// 所以单独开一个入口，别让 Mock/Block 把 101 改成 200。
    pub fn apply_response_headers(&self, method: &str, url: &str, headers: &mut Vec<(String, String)>) {
        for r in self.matched(method, url) {
            if let Action::ResponseHeader { name, value } = &r.action {
                headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
                headers.push((name.clone(), value.clone()));
            }
        }
    }

    /// 响应回来之后：改状态码、改头、改 body
    pub fn apply_response(&self, method: &str, url: &str, status: &mut u16, head: &mut Head, body: &mut Vec<u8>) {
        for r in self.matched(method, url) {
            match &r.action {
                Action::ResponseHeader { name, value } => head.set(name, value),
                Action::ResponseBody { find, replace } => {
                    if let (Ok(re), Ok(text)) = (
                        regex::Regex::new(find),
                        String::from_utf8(body.clone()),
                    ) {
                        *body = re.replace_all(&text, replace.as_str()).as_bytes().to_vec();
                    }
                }
                Action::Mock { status: s, .. } | Action::Block { status: s } => *status = *s,
                _ => {}
            }
        }
    }
}

static GLOBAL: OnceLock<Arc<RwLock<RuleSet>>> = OnceLock::new();

pub fn global() -> Arc<RwLock<RuleSet>> {
    GLOBAL
        .get_or_init(|| Arc::new(RwLock::new(RuleSet::default())))
        .clone()
}

pub fn replace(set: RuleSet) {
    if let Ok(mut g) = global().write() {
        *g = set;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> Head {
        Head {
            line: "GET /x HTTP/1.1".into(),
            headers: vec![("Host".into(), "a".into())],
        }
    }

    #[test]
    fn mock_short_circuits() {
        let set = RuleSet::from_json(
            r#"{"rules":[{"id":1,"name":"m1","url":"^https://api\\.test/v1","action":{"type":"mock","status":201,"body":"{\"ok\":1}"}}]}"#,
        )
        .unwrap();
        let mut h = head();
        let mut b = vec![];
        match set.apply_request("GET", "https://api.test/v1/user", &mut h, &mut b) {
            Effect::Respond { status, body, .. } => {
                assert_eq!(status, 201);
                assert_eq!(String::from_utf8(body).unwrap(), "{\"ok\":1}");
            }
            _ => panic!("应当被 mock 命中"),
        }
        // 不匹配的 URL 继续走代理
        assert!(matches!(
            set.apply_request("GET", "https://other.test/v1", &mut h, &mut b),
            Effect::Continue
        ));
    }

    #[test]
    fn block_and_method_filter() {
        let set = RuleSet::from_json(
            r#"{"rules":[{"id":2,"name":"blk","url":"ads","method":"POST","action":{"type":"block","status":418}}]}"#,
        )
        .unwrap();
        let mut h = head();
        let mut b = vec![];
        assert!(matches!(
            set.apply_request("GET", "https://x/ads", &mut h, &mut b),
            Effect::Continue
        ));
        match set.apply_request("POST", "https://x/ads", &mut h, &mut b) {
            Effect::Respond { status, .. } => assert_eq!(status, 418),
            _ => panic!("应当被拦截"),
        }
    }

    #[test]
    fn header_and_body_rewrite() {
        let set = RuleSet::from_json(
            r#"{"rules":[
              {"id":3,"name":"hdr","url":"example","action":{"type":"request_header","name":"X-Test","value":"1"}},
              {"id":4,"name":"body","url":"example","action":{"type":"request_body","find":"secret","replace":"***"}}
            ]}"#,
        )
        .unwrap();
        let mut h = head();
        let mut b = b"token=secret".to_vec();
        assert!(matches!(
            set.apply_request("GET", "https://example.com/", &mut h, &mut b),
            Effect::Continue
        ));
        assert_eq!(h.get("x-test"), Some("1"));
        assert_eq!(String::from_utf8(b).unwrap(), "token=***");
    }

    #[test]
    fn bad_regex_is_rejected() {
        assert!(RuleSet::from_json(r#"{"rules":[{"url":"([","action":{"type":"block"}}]}"#).is_err());
    }
}
