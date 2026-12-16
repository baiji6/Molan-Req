//! rea-cross 抓包核心：MITM 代理 + 结构化记录 + HAR 导出 + 本地控制接口。

mod api;
mod bp;
mod ca;
mod har;
mod http1;
mod net;
mod update;
mod proxy;
mod record;
mod replay;
mod rules;
mod storage;
mod tools;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;

use ca::Ca;
use proxy::{Proxy, Settings};
use record::Store;

fn arg(name: &str, default: &str) -> String {
    let args: Vec<String> = std::env::args().collect();
    for (i, a) in args.iter().enumerate() {
        if a == name {
            if let Some(v) = args.get(i + 1) {
                return v.clone();
            }
        }
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            return v.to_string();
        }
    }
    default.to_string()
}

#[tokio::main]
async fn main() -> Result<()> {
    let proxy_addr = arg("--proxy", "127.0.0.1:9090");
    let api_addr = arg("--api", "127.0.0.1:9091");
    let data_dir = PathBuf::from(arg("--data-dir", "./data"));
    let body_keep: usize = arg("--body-keep", "262144").parse().unwrap_or(262_144);

    std::fs::create_dir_all(&data_dir)?;
    let ca = Arc::new(Ca::load_or_create(&data_dir)?);
    println!("[core] 根 CA 就绪: {}", data_dir.join("root-ca.pem").display());
    println!("[core] 根 CA SHA-256 指纹请用 `openssl x509 -in data/root-ca.pem -noout -fingerprint -sha256` 查看");

    // 规则：data/rules.json 存在就加载（重写 / Mock / 拦截）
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
    let store = Arc::new(Store::new(5000));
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
