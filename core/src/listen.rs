//! 记录真实监听地址与局域网 IP，供 `/api/health` 和「设备接入」页展示。
//!
//! 代理绑 `0.0.0.0:9090` 时，界面里必须显示本机局域网 IP，
//! 否则用户照着「127.0.0.1:9090」去手机上填，外部设备永远连不上。

use std::sync::{Mutex, OnceLock};

struct State {
    proxy: Mutex<String>,
    api: Mutex<String>,
    ca_imported: Mutex<bool>,
}

fn state() -> &'static State {
    static S: OnceLock<State> = OnceLock::new();
    S.get_or_init(|| State {
        proxy: Mutex::new("127.0.0.1:9090".into()),
        api: Mutex::new("127.0.0.1:9091".into()),
        ca_imported: Mutex::new(false),
    })
}

pub fn set_addrs(proxy: String, api: String) {
    if let Ok(mut p) = state().proxy.lock() {
        *p = proxy;
    }
    if let Ok(mut a) = state().api.lock() {
        *a = api;
    }
}

pub fn proxy_addr() -> String {
    state().proxy.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn api_addr() -> String {
    state().api.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn note_ca_imported() {
    if let Ok(mut f) = state().ca_imported.lock() {
        *f = true;
    }
}

pub fn ca_imported() -> bool {
    state().ca_imported.lock().map(|f| *f).unwrap_or(false)
}

/// 本机对外 IPv4：连一下公网地址问内核要出口网卡，不真的发包。
pub fn lan_ipv4() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if s.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = s.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.starts_with("127.") {
                    out.push(ip);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addrs_are_remembered() {
        set_addrs("0.0.0.0:9090".into(), "127.0.0.1:9091".into());
        assert_eq!(proxy_addr(), "0.0.0.0:9090");
        assert_eq!(api_addr(), "127.0.0.1:9091");
    }
}
