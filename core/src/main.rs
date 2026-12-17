//! 命令行入口：解析参数后交给库里的 `run`。

use std::path::PathBuf;

use anyhow::Result;
use molan_core::{run, Config};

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
    let mut cfg = Config::new(
        &arg("--proxy", "127.0.0.1:9090"),
        &arg("--api", "127.0.0.1:9091"),
        PathBuf::from(arg("--data-dir", "./data")),
    );
    cfg.body_keep = arg("--body-keep", "262144").parse().unwrap_or(262_144);
    run(cfg).await
}
