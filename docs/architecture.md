# 架构

```
┌──────────────┐   HTTP/1.1   ┌───────────────────────────┐   TLS   ┌──────────┐
│ 浏览器/App   │ ───────────► │ core（Rust，tokio+rustls）│ ──────► │ 上游站点 │
└──────────────┘   CONNECT    │  按 SNI 签发叶证书         │         └──────────┘
                             │  解析/转发/记录            │
                             └────────┬──────────────────┘
                                      │ 内存记录 + HAR
                             ┌────────▼──────────┐  HTTP  ┌──────────────┐
                             │ 控制接口 :9091     │ ◄───── │ Flutter 客户端│
                             └───────────────────┘        └──────────────┘
```

## 核心模块

| 文件 | 职责 |
| --- | --- |
| `core/src/ca.rs` | 根 CA 生成/复用（`root-ca.pem` + 600 私钥），按域名签发叶证书并按 SNI 缓存 |
| `core/src/proxy.rs` | 监听代理端口、处理 CONNECT、TLS 握手、转发上游、写回响应、落记录 |
| `core/src/http1.rs` | 极简 HTTP/1.1 报文读写（Content-Length / chunked / 连接关闭三种定界） |
| `core/src/record.rs` | 记录模型与内存环形存储；文本走 UTF-8、二进制走 base64 |
| `core/src/har.rs` | HAR 1.2 导出 |
| `core/src/api.rs` | 本地控制接口（health/records/har/ca/clear），带 CORS |

## 客户端模块

| 文件 | 职责 |
| --- | --- |
| `app/lib/src/api.dart` | 控制接口客户端（增量拉取 `since`） |
| `app/lib/src/models.dart` | 记录/body 模型与 JSON 解析、大小格式化 |
| `app/lib/src/filter.dart` | 过滤语法解析 |
| `app/lib/src/traffic_page.dart` | 列表、轮询、暂停、清空、HAR 导出到剪贴板 |
| `app/lib/src/detail_page.dart` | 概览 / 请求 / 响应 / 时间线，JSON 美化与图片预览 |

## 为什么是「Rust 核心 + Flutter 界面」

Reqable 自己就是 Flutter + C++（见 README 的自述）。代理、TLS、报文解析这类热路径放在原生层，界面用 Flutter 一份代码覆盖手机和桌面，两边通过本地 HTTP 控制接口解耦——核心可以单独跑成服务，也可以后续用 FFI 嵌进 App。
