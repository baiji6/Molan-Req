//! 响应体解压：`Content-Encoding` 支持 gzip / deflate / br（多层按顺序倒着解）。
//!
//! 抓包工具如果不解压，界面上就是一串不可读的二进制，HAR 里也没法读。
//! 这里只在**记录/展示**这一侧解压，转发给客户端的仍然是原始字节，
//! 所以不会破坏下游对 `Content-Encoding` 的预期。

use std::io::Read;

/// 解压上限，防压缩炸弹。超了就先停，后面 `describe_body` 还会按 `body_keep` 再截一次。
const MAX_DECODED: usize = 8 * 1024 * 1024;

fn read_limited<R: Read>(mut r: R) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() >= MAX_DECODED {
            break;
        }
    }
    Ok(out)
}

fn one_layer(layer: &str, cur: &[u8]) -> Option<Vec<u8>> {
    match layer {
        "gzip" | "x-gzip" => read_limited(flate2::read::GzDecoder::new(cur)).ok(),
        // 有些服务器把裸 deflate 也标成 deflate，先按 zlib 试，不行再按裸流
        "deflate" => read_limited(flate2::read::ZlibDecoder::new(cur))
            .ok()
            .or_else(|| read_limited(flate2::read::DeflateDecoder::new(cur)).ok()),
        "br" => read_limited(brotli::Decompressor::new(cur, 4096)).ok(),
        _ => None,
    }
}

/// 按 `Content-Encoding` 解压，返回（解压后的字节，实际用到的编码标签）。
///
/// 解不开、或者遇到不认识的编码，原样返回并且标签是 `None`——
/// 上层不用区分「没压缩」和「解压失败」，反正展示的都是拿到的字节。
pub fn decode(content_encoding: &str, bytes: &[u8]) -> (Vec<u8>, Option<String>) {
    let layers: Vec<String> = content_encoding
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "identity")
        .collect();
    if layers.is_empty() || bytes.is_empty() {
        return (bytes.to_vec(), None);
    }
    let label = layers.join(",");
    let mut cur = bytes.to_vec();
    // Content-Encoding: gzip, br 表示「先 gzip 再 br」，所以倒着解
    for layer in layers.iter().rev() {
        match one_layer(layer, &cur) {
            Some(next) => cur = next,
            None => return (bytes.to_vec(), None),
        }
    }
    (cur, Some(label))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn raw_deflate(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn br(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut w = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
            w.write_all(data).unwrap();
        }
        out
    }

    #[test]
    fn gzip_roundtrip() {
        let raw = "{\"code\":0,\"msg\":\"你好\"}".as_bytes();
        let (out, label) = decode("gzip", &gzip(raw));
        assert_eq!(out, raw);
        assert_eq!(label.as_deref(), Some("gzip"));
    }

    #[test]
    fn deflate_both_flavours() {
        let raw = "hello deflate".as_bytes();
        assert_eq!(decode("deflate", &zlib(raw)).0, raw);
        assert_eq!(decode("deflate", &raw_deflate(raw)).0, raw);
    }

    #[test]
    fn brotli_decodes() {
        let raw = "br payload 测试".as_bytes();
        let (out, label) = decode("br", &br(raw));
        assert_eq!(out, raw);
        assert_eq!(label.as_deref(), Some("br"));
    }

    #[test]
    fn layered_encodings_decode_in_reverse() {
        let raw = b"double wrapped".as_slice();
        let packed = br(&gzip(raw));
        let (out, label) = decode("gzip, br", &packed);
        assert_eq!(out, raw);
        assert_eq!(label.as_deref(), Some("gzip,br"));
    }

    #[test]
    fn identity_and_unknown_pass_through() {
        let raw = b"plain".as_slice();
        assert_eq!(decode("identity", raw).0, raw);
        assert_eq!(decode("", raw).0, raw);
        // 不认识的编码不应被破坏
        assert_eq!(decode("zstd", raw).0, raw);
    }

    #[test]
    fn garbage_is_not_fatal() {
        let junk = [0u8, 1, 2, 3, 4, 5];
        let (out, label) = decode("gzip", &junk);
        assert_eq!(out, junk);
        assert!(label.is_none());
    }
}
