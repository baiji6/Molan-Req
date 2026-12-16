//! 检测更新：读 GitHub Releases 最新 tag，和当前版本比。

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::net;

pub const DEFAULT_REPO: &str = "baiji6/Molan-Req";

fn parse_ver(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

pub fn newer(latest: &str, current: &str) -> bool {
    let a = parse_ver(latest);
    let b = parse_ver(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

pub async fn check(repo: &str, current: &str, api_base: &str) -> Result<Value> {
    let url = format!("{api_base}/repos/{repo}/releases/latest");
    let resp = net::request(
        "GET",
        &url,
        &[
            ("Accept".into(), "application/vnd.github+json".into()),
            ("X-GitHub-Api-Version".into(), "2022-11-28".into()),
        ],
        b"",
    )
    .await
    .with_context(|| format!("请求 {url} 失败"))?;

    if resp.status != 200 {
        return Ok(json!({
            "ok": false,
            "status": resp.status,
            "error": resp.text().chars().take(300).collect::<String>(),
        }));
    }
    let v: Value = serde_json::from_slice(&resp.body).context("返回不是 JSON")?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("");
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    Some(json!({
                        "name": x.get("name")?.as_str()?,
                        "size": x.get("size")?.as_u64()?,
                        "url": x.get("browser_download_url")?.as_str()?,
                    }))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(json!({
        "ok": true,
        "repo": repo,
        "current": current,
        "latest": tag,
        "needUpdate": newer(tag, current),
        "publishedAt": v.get("published_at").cloned().unwrap_or(Value::Null),
        "notes": v.get("body").and_then(|b| b.as_str()).unwrap_or(""),
        "page": v.get("html_url").cloned().unwrap_or(Value::Null),
        "assets": assets,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("v0.7.0", "0.6.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(!newer("v0.6.0", "0.6.0"));
        assert!(!newer("v0.5.9", "0.6.0"));
    }
}
