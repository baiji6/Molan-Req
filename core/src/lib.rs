//! 墨澜抓包核心：MITM 代理 + 结构化记录 + HAR 导出 + 本地控制接口。
//!
//! 既作为可执行文件的库（`reacross`），也编译成 `libmolan_core.so` 供 Android
//! 用 Dart FFI 直接加载，从而在手机里把核心跑在进程内。

pub mod api;
pub mod bp;
pub mod ca;
pub mod codec;
pub mod har;
pub mod http1;
pub mod listen;
pub mod net;
pub mod update;
pub mod proxy;
pub mod record;
pub mod replay;
pub mod rules;
pub mod script;
pub mod storage;
pub mod tools;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;

use ca::Ca;
use proxy::{Proxy, Settings};
use record::Store;

pub struct Config {
    pub proxy_addr: String,
    pub api_addr: String,
    pub data_dir: PathBuf,
    pub body_keep: usize,
}

impl Config {
    pub fn new(proxy_addr: &str, api_addr: &str, data_dir: PathBuf) -> Self {
        Self {
            proxy_addr: proxy_addr.to_string(),
            api_addr: api_addr.to_string(),
            data_dir,
            body_keep: 262_144,
        }
    }
}

/// 起代理和控制接口，一直跑到进程结束（或任务出错）。
pub async fn run(cfg: Config) -> Result<()> {
    let Config {
        proxy_addr,
        api_addr,
        data_dir,
        body_keep,
    } = cfg;

    std::fs::create_dir_all(&data_dir)?;
    // 代理和控制接口的真实监听地址记下来，`/api/health` 与界面都从这里取
    crate::listen::set_addrs(proxy_addr.clone(), api_addr.clone());
    let ca = Arc::new(Ca::load_or_create(&data_dir)?);
    println!("[core] 根 CA 就绪: {}", data_dir.join("root-ca.pem").display());

    let rules_path = data_dir.join("rules.json");
    if let Ok(text) = std::fs::read_to_string(&rules_path) {
        match rules::RuleSet::from_json(&text) {
            Ok(set) => {
                println!("[rules] 已加载 {} 条规则: {}", set.rules.len(), rules_path.display());
                rules::replace(set);
            }
            Err(e) => eprintln!("[rules] 加载失败: {e:#}"),
        }
    }
    let store = Arc::new(Store::new(20_000));

    // 绑 0.0.0.0 时把局域网 IP 打出来：手机上要填的是这个，不是 127.0.0.1
    let lan = crate::listen::lan_ipv4();
    if proxy_addr.starts_with("0.0.0.0") || proxy_addr.starts_with("[::]") {
        let port = proxy_addr.rsplit(':').next().unwrap_or("9090");
        match lan.first() {
            Some(ip) => println!("[core] 手机接入地址: {ip}:{port}（同一局域网内）"),
            None => println!("[core] 没探到局域网 IP，手机接入请先看系统网络设置"),
        }
    }

    let settings = Arc::new(Settings {
        proxy_addr,
        api_addr: api_addr.clone(),
        body_keep,
    });
    let proxy = Arc::new(Proxy::new(ca.clone(), store.clone(), settings)?);
    let api_task = tokio::spawn(api::serve(api_addr, store.clone(), ca.clone(), Arc::new(data_dir.clone())));
    let proxy_task = tokio::spawn(proxy.run());
    tokio::select! {
        r = api_task => r??,
        r = proxy_task => r??,
    }
    Ok(())
}

#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn config_keeps_ports() {
        let c = Config::new("127.0.0.1:9090", "127.0.0.1:9091", PathBuf::from("/tmp/x"));
        assert_eq!(c.proxy_addr, "127.0.0.1:9090");
        assert_eq!(c.body_keep, 262_144);
    }
}

// ---- Android 用：Dart FFI 入口 -------------------------------------------------
// 参数是 UTF-8 的 C 字符串，传完由调用方负责释放（Dart 侧用 malloc 分配）。
// 返回 0 表示已启动；-1 参数为空；-2 线程创建失败。

use std::ffi::CStr;
use std::os::raw::{c_char, c_int};

fn cstr_arg(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// 在后台线程里跑一个 tokio runtime，把核心服务拉起来。
#[no_mangle]
pub extern "C" fn molan_start(
    proxy: *const c_char,
    api: *const c_char,
    data_dir: *const c_char,
) -> c_int {
    let (Some(proxy), Some(api), Some(data)) = (cstr_arg(proxy), cstr_arg(api), cstr_arg(data_dir)) else {
        return -1;
    };
    let spawned = std::thread::Builder::new()
        .name("molan-core".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("[core] 建 runtime 失败: {e:#}");
                    return;
                }
            };
            rt.block_on(async move {
                if let Err(e) = run(Config::new(&proxy, &api, PathBuf::from(data))).await {
                    eprintln!("[core] 核心退出: {e:#}");
                }
            });
        });
    match spawned {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

/// 版本号，方便 Dart 侧确认加载的是哪一版核心。
#[no_mangle]
pub extern "C" fn molan_core_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}
