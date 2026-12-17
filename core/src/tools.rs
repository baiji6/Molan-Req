//! 编解码工具箱：Base64 / Hex / URL / HTML / JWT / Hash / AES / UUID / 时间戳。
//! 对齐 Reqable 右侧「工具」面板里那套常用转换。

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;
type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;
type Aes128EcbEnc = ecb::Encryptor<aes::Aes128>;
type Aes128EcbDec = ecb::Decryptor<aes::Aes128>;
type Aes256EcbEnc = ecb::Encryptor<aes::Aes256>;
type Aes256EcbDec = ecb::Decryptor<aes::Aes256>;

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18 & 63) as usize] as char);
        out.push(B64[(n >> 12 & 63) as usize] as char);
        out.push(if c.len() > 1 { B64[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { B64[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() || ch == b'\n' || ch == b'\r' {
            continue;
        }
        let v = if ch == b'-' {
            62
        } else if ch == b'_' {
            63
        } else {
            B64.iter()
                .position(|&x| x == ch)
                .ok_or_else(|| anyhow!("不是合法 base64 字符: {}", ch as char))?
                as u32
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>> {
    // 逐字节处理：按 char 边界切 `&s[i..i + 2]` 时，字符串里混入中文等非 ASCII
    // 字符会切在字符中间直接 panic，把整个 API 连接打挂。
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 2 != 0 {
        bail!("hex 长度必须是偶数（去掉空白后是 {} 个字符）", clean.len());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.chunks(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| anyhow!("不是合法的 hex 字符: {:02X}", pair[0]))?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| anyhow!("不是合法的 hex 字符: {:02X}", pair[1]))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(s: &str) -> Result<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let h = std::str::from_utf8(&bytes[i + 1..i + 3])?;
                out.push(u8::from_str_radix(h, 16).map_err(|_| anyhow!("非法 % 转义: %{h}"))?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8_lossy(&out).to_string())
}

fn html_encode(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn html_decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn hash(algo: &str, data: &[u8]) -> Result<String> {
    use sha2::Digest;
    Ok(match algo {
        "md5" => hex_encode(&md5::Md5::digest(data)),
        "sha1" => hex_encode(&sha1::Sha1::digest(data)),
        "sha256" => hex_encode(&sha2::Sha256::digest(data)),
        "sha512" => hex_encode(&sha2::Sha512::digest(data)),
        other => bail!("不支持的哈希算法: {other}"),
    })
}

fn aes_run(req: &Value) -> Result<Value> {
    let mode = req.get("mode").and_then(|v| v.as_str()).unwrap_or("encrypt");
    let cipher = req.get("cipher").and_then(|v| v.as_str()).unwrap_or("cbc");
    let key = hex_decode(req.get("key").and_then(|v| v.as_str()).unwrap_or(""))?;
    let iv = hex_decode(req.get("iv").and_then(|v| v.as_str()).unwrap_or(""))?;
    let text = req.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let input_is_b64 = req.get("inputBase64").and_then(|v| v.as_bool()).unwrap_or(false);

    if key.len() != 16 && key.len() != 32 {
        bail!("key 需要 16 或 32 字节（当前 {}）", key.len());
    }
    if cipher == "cbc" && iv.len() != 16 {
        bail!("CBC 的 iv 需要 16 字节（当前 {}）", iv.len());
    }

    if mode == "encrypt" {
        let plain = text.as_bytes();
        let out = match (key.len(), cipher) {
            (16, "cbc") => Aes128CbcEnc::new_from_slices(&key, &iv)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
            (32, "cbc") => Aes256CbcEnc::new_from_slices(&key, &iv)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
            (16, "ecb") => Aes128EcbEnc::new_from_slice(&key)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
            (32, "ecb") => Aes256EcbEnc::new_from_slice(&key)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
            _ => bail!("不支持的组合: {cipher} / key {} 字节", key.len()),
        };
        Ok(json!({
            "ok": true,
            "algo": format!("aes-{}-{cipher}", key.len() * 8),
            "base64": b64_encode(&out),
            "hex": hex_encode(&out),
        }))
    } else {
        let raw = if input_is_b64 { b64_decode(text)? } else { hex_decode(text)? };
        let out = match (key.len(), cipher) {
            (16, "cbc") => Aes128CbcDec::new_from_slices(&key, &iv)?.decrypt_padded_vec_mut::<Pkcs7>(&raw),
            (32, "cbc") => Aes256CbcDec::new_from_slices(&key, &iv)?.decrypt_padded_vec_mut::<Pkcs7>(&raw),
            (16, "ecb") => Aes128EcbDec::new_from_slice(&key)?.decrypt_padded_vec_mut::<Pkcs7>(&raw),
            (32, "ecb") => Aes256EcbDec::new_from_slice(&key)?.decrypt_padded_vec_mut::<Pkcs7>(&raw),
            _ => bail!("不支持的组合: {cipher} / key {} 字节", key.len()),
        }
        .map_err(|e| anyhow!("解密失败（key/iv 不对或填充错误）: {e}"))?;
        Ok(json!({ "ok": true, "text": String::from_utf8_lossy(&out).to_string(), "hex": hex_encode(&out) }))
    }
}

fn timestamp(req: &Value) -> Result<Value> {
    use time::{format_description::well_known::Rfc3339, OffsetDateTime};
    let v = req.get("value").cloned().unwrap_or(Value::Null);
    let now = OffsetDateTime::now_utc();
    let dt = match &v {
        Value::Null => now,
        Value::Number(n) => {
            let raw = n.as_i64().ok_or_else(|| anyhow!("时间戳必须是整数"))?;
            let secs = if raw.abs() > 100_000_000_000 { raw / 1000 } else { raw };
            OffsetDateTime::from_unix_timestamp(secs).map_err(|e| anyhow!("时间戳越界: {e}"))?
        }
        Value::String(s) => {
            let s = s.trim();
            if let Ok(raw) = s.parse::<i64>() {
                let secs = if raw.abs() > 100_000_000_000 { raw / 1000 } else { raw };
                OffsetDateTime::from_unix_timestamp(secs).map_err(|e| anyhow!("时间戳越界: {e}"))?
            } else {
                OffsetDateTime::parse(s, &Rfc3339)
                    .map_err(|e| anyhow!("时间解析失败（要 RFC3339，如 2026-12-16T10:00:00Z）: {e}"))?
            }
        }
        _ => bail!("value 支持数字时间戳或 RFC3339 字符串"),
    };
    Ok(json!({
        "ok": true,
        "seconds": dt.unix_timestamp(),
        "milliseconds": dt.unix_timestamp() * 1000 + dt.millisecond() as i64,
        "rfc3339": dt.format(&Rfc3339).unwrap_or_default(),
    }))
}

fn jwt(req: &Value) -> Result<Value> {
    let token = req.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        bail!("不是 JWT（至少要 header.payload）");
    }
    let decode = |p: &str| -> Value {
        b64_decode(p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or(Value::Null)
    };
    Ok(json!({
        "ok": true,
        "header": decode(parts[0]),
        "payload": decode(parts[1]),
        "signature": parts.get(2).map(|s| s.to_string()),
    }))
}

pub fn run(req: &Value) -> Result<Value> {
    let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
    let text = req.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let mode = req.get("mode").and_then(|v| v.as_str()).unwrap_or("encode");
    match op {
        "base64" => Ok(if mode == "decode" {
            json!({ "ok": true, "text": String::from_utf8_lossy(&b64_decode(text)?).to_string() })
        } else {
            json!({ "ok": true, "text": b64_encode(text.as_bytes()) })
        }),
        "hex" => Ok(if mode == "decode" {
            json!({ "ok": true, "text": String::from_utf8_lossy(&hex_decode(text)?).to_string() })
        } else {
            json!({ "ok": true, "text": hex_encode(text.as_bytes()) })
        }),
        "url" => Ok(if mode == "decode" {
            json!({ "ok": true, "text": url_decode(text)? })
        } else {
            json!({ "ok": true, "text": url_encode(text) })
        }),
        "html" => Ok(if mode == "decode" {
            json!({ "ok": true, "text": html_decode(text) })
        } else {
            json!({ "ok": true, "text": html_encode(text) })
        }),
        "hash" => {
            let algo = req.get("algo").and_then(|v| v.as_str()).unwrap_or("sha256");
            Ok(json!({ "ok": true, "algo": algo, "hex": hash(algo, text.as_bytes())? }))
        }
        "aes" => aes_run(req),
        "uuid" => {
            // count=0 时会得到空数组，再取 list[0] 就 panic；夹到 1..=50
            let n = req
                .get("count")
                .and_then(|v| v.as_u64())
                .unwrap_or(1)
                .clamp(1, 50) as usize;
            let list: Vec<String> = (0..n).map(|_| uuid::Uuid::new_v4().to_string()).collect();
            Ok(json!({ "ok": true, "uuid": list.first().cloned().unwrap_or_default(), "list": list }))
        }
        "timestamp" => timestamp(req),
        "jwt" => jwt(req),
        other => bail!("未知操作: {other}（支持 base64/hex/url/html/hash/aes/uuid/timestamp/jwt）"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_non_ascii_is_error_not_panic() {
        // 复现：`&clean[i..i+2]` 切在中文字符中间会 panic
        let r = run(&json!({"op":"hex","mode":"decode","text":"你好"}));
        assert!(r.is_err(), "非 hex 输入应当返回错误");
        assert!(r.unwrap_err().to_string().contains("hex"));
        let ok = run(&json!({"op":"hex","mode":"decode","text":"e4 bd a0"})).unwrap();
        assert_eq!(ok["text"], "你");
    }

    #[test]
    fn uuid_count_zero_does_not_panic() {
        let v = run(&json!({"op":"uuid","count":0})).unwrap();
        let list = v["list"].as_array().unwrap();
        assert_eq!(list.len(), 1, "count=0 夹到 1，避免 list[0] 越界");
        assert_eq!(v["uuid"], list[0]);
        let big = run(&json!({"op":"uuid","count":999})).unwrap();
        assert_eq!(big["list"].as_array().unwrap().len(), 50);
    }

    #[test]
    fn base64_roundtrip() {
        let enc = run(&json!({"op":"base64","mode":"encode","text":"墨澜 water"})).unwrap();
        let s = enc["text"].as_str().unwrap().to_string();
        let dec = run(&json!({"op":"base64","mode":"decode","text":s})).unwrap();
        assert_eq!(dec["text"], "墨澜 water");
    }

    #[test]
    fn hex_and_url_and_html() {
        assert_eq!(run(&json!({"op":"hex","text":"hi"})).unwrap()["text"], "6869");
        assert_eq!(run(&json!({"op":"url","mode":"encode","text":"a b&c"})).unwrap()["text"], "a%20b%26c");
        assert_eq!(run(&json!({"op":"url","mode":"decode","text":"a%20b%26c"})).unwrap()["text"], "a b&c");
        assert_eq!(run(&json!({"op":"html","text":"<a>&"})).unwrap()["text"], "&lt;a&gt;&amp;");
    }

    #[test]
    fn hashes_match_known_values() {
        assert_eq!(hash("md5", b"abc").unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hash("sha256", b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash("sha1", b"abc").unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn aes_cbc_roundtrip() {
        let key = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        let iv = "0f0e0d0c0b0a09080706050403020100";
        let enc = run(&json!({"op":"aes","mode":"encrypt","cipher":"cbc","key":key,"iv":iv,"text":"墨澜"})).unwrap();
        let b64 = enc["base64"].as_str().unwrap().to_string();
        let dec = run(&json!({"op":"aes","mode":"decrypt","cipher":"cbc","key":key,"iv":iv,"text":b64,"inputBase64":true})).unwrap();
        assert_eq!(dec["text"], "墨澜");
    }

    #[test]
    fn aes_ecb_roundtrip_128() {
        let key = "000102030405060708090a0b0c0d0e0f";
        let enc = run(&json!({"op":"aes","mode":"encrypt","cipher":"ecb","key":key,"text":"hello"})).unwrap();
        let b64 = enc["base64"].as_str().unwrap().to_string();
        let dec = run(&json!({"op":"aes","mode":"decrypt","cipher":"ecb","key":key,"text":b64,"inputBase64":true})).unwrap();
        assert_eq!(dec["text"], "hello");
    }

    #[test]
    fn uuid_and_timestamp_and_jwt() {
        let u = run(&json!({"op":"uuid","count":3})).unwrap();
        assert_eq!(u["list"].as_array().unwrap().len(), 3);
        assert_eq!(u["uuid"].as_str().unwrap().len(), 36);

        let t = run(&json!({"op":"timestamp","value":1766000000})).unwrap();
        assert_eq!(t["seconds"], 1766000000i64);
        assert_eq!(t["milliseconds"], 1766000000000i64);
        assert!(t["rfc3339"].as_str().unwrap().starts_with("2025-"));

        let tok = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.sig";
        let j = run(&json!({"op":"jwt","text":tok})).unwrap();
        assert_eq!(j["header"]["alg"], "HS256");
        assert_eq!(j["payload"]["sub"], "123");
    }
}
