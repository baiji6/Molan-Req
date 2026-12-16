//! 断点：命中断点规则的请求会挂起，等控制接口放行（可以改头/改 body）或直接中止。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::oneshot;

#[derive(Debug)]
pub enum Decision {
    Resume {
        headers: Vec<(String, String)>,
        body: Vec<u8>,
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
    };
    if let Ok(mut m) = reg().lock() {
        m.insert(id, Slot { info: info.clone(), tx: Some(tx) });
    }
    println!("[bp] 挂起 #{id} {method} {url}");

    let fallback = Decision::Resume {
        headers: headers.to_vec(),
        body: body.to_vec(),
    };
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

    #[tokio::test]
    async fn resume_unblocks_holder() {
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            // 等 hold 注册好再放行
            for _ in 0..50 {
                if let Some(p) = list().first() {
                    let id = p.id;
                    resolve(id, Decision::Abort { status: 204 });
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
        assert!(list().is_empty());
    }

    #[tokio::test]
    async fn timeout_passes_through() {
        let d = hold("GET", "https://y.test/", &[("A".into(), "b".into())], b"hi", Duration::from_millis(50)).await;
        match d {
            Decision::Resume { headers, body } => {
                assert_eq!(headers[0].0, "A");
                assert_eq!(body, b"hi");
            }
            _ => panic!("超时应放行"),
        }
    }
}
