//! 断点：命中断点规则的请求会挂起，等控制接口放行（可以改头/改 body）或直接中止。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::oneshot;

#[derive(Debug)]
pub enum Decision {
    /// 放行。`headers`/`body` 为 `None` 表示「这一项不改，原样透传」；
    /// 以前用空 Vec 当「不改」，导致「清空所有请求头」和「不改」分不开，
    /// 也让控制接口没法表达「只改 body」。
    Resume {
        headers: Option<Vec<(String, String)>>,
        body: Option<Vec<u8>>,
    },
    Abort {
        status: u16,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingInfo {
    pub id: u64,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body_len: usize,
    /// body 前 8KB 的可读预览，让「断点可编辑」界面里能直接改
    pub body_preview: String,
}

struct Slot {
    info: PendingInfo,
    tx: Option<oneshot::Sender<Decision>>,
}

fn reg() -> &'static Mutex<HashMap<u64, Slot>> {
    static R: OnceLock<Mutex<HashMap<u64, Slot>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

/// 挂起一个请求，最多等 `wait`；超时按放行处理（不改动）。
pub async fn hold(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    wait: Duration,
) -> Decision {
    let id = next_id();
    let (tx, rx) = oneshot::channel();
    let info = PendingInfo {
        id,
        method: method.to_string(),
        url: url.to_string(),
        headers: headers.to_vec(),
        body_len: body.len(),
        body_preview: String::from_utf8_lossy(&body[..body.len().min(8192)]).to_string(),
    };
    if let Ok(mut m) = reg().lock() {
        m.insert(id, Slot { info: info.clone(), tx: Some(tx) });
    }
    println!("[bp] 挂起 #{id} {method} {url}");

    // 超时也原样透传
    let fallback = Decision::Resume { headers: None, body: None };
    let d = match tokio::time::timeout(wait, rx).await {
        Ok(Ok(d)) => d,
        _ => fallback,
    };
    if let Ok(mut m) = reg().lock() {
        m.remove(&id);
    }
    d
}

pub fn list() -> Vec<PendingInfo> {
    reg()
        .lock()
        .map(|m| m.values().map(|s| s.info.clone()).collect())
        .unwrap_or_default()
}

pub fn resolve(id: u64, decision: Decision) -> bool {
    let mut m = match reg().lock() {
        Ok(m) => m,
        Err(_) => return false,
    };
    match m.get_mut(&id).and_then(|s| s.tx.take()) {
        Some(tx) => {
            let _ = tx.send(decision);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    /// 待处理队列是全局的，测试并行跑会互相抢条目，这里串行一下。
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static M: OnceLock<Mutex<()>> = OnceLock::new();
        M.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn pending_for(url: &str) -> Option<PendingInfo> {
        list().into_iter().find(|p| p.url == url)
    }

    #[tokio::test]
    async fn resume_unblocks_holder() {
        let _g = serial();
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            // 等 hold 注册好再放行
            for _ in 0..50 {
                if let Some(p) = pending_for("https://x.test/") {
                    resolve(p.id, Decision::Abort { status: 204 });
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let d = hold("GET", "https://x.test/", &[], b"", Duration::from_secs(5)).await;
        match d {
            Decision::Abort { status } => assert_eq!(status, 204),
            _ => panic!("应当是 Abort"),
        }
        assert!(pending_for("https://x.test/").is_none(), "放行后要从待处理列表里消失");
    }

    #[tokio::test]
    async fn timeout_passes_through() {
        let d = hold("GET", "https://y.test/", &[("A".into(), "b".into())], b"hi", Duration::from_millis(50)).await;
        match d {
            // 超时是「不改」，所以两项都是 None
            Decision::Resume { headers, body } => {
                assert!(headers.is_none());
                assert!(body.is_none());
            }
            _ => panic!("超时应放行"),
        }
    }

    #[tokio::test]
    async fn resume_can_override_only_body() {
        let _g = serial();
        tokio::spawn(async {
            for _ in 0..50 {
                if let Some(p) = pending_for("https://z.test/") {
                    assert!(!p.body_preview.is_empty(), "断点界面要能读到 body");
                    resolve(
                        p.id,
                        Decision::Resume { headers: None, body: Some(b"EDITED".to_vec()) },
                    );
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let d = hold("POST", "https://z.test/", &[], b"orig", Duration::from_secs(5)).await;
        match d {
            Decision::Resume { headers, body } => {
                assert!(headers.is_none(), "没给 headers 就表示不改编请求头");
                assert_eq!(body.unwrap(), b"EDITED");
            }
            _ => panic!("应当放行"),
        }
    }
}
