# 架构

```
┌──────────────┐   HTTP/1.1   ┌───────────────────────────┐   TLS   ┌──────────┐
│ 浏览器/App   │ ───────────► │ core（Rust，tokio+rustls）│ ──────► │ 上游站点 │
└──────────────┘   CONNECT    │  按 SNI 签发叶证书         │         └──────────┘
                              │  规则 → 断点 → 转发/记录    │
                              └────────┬──────────────────┘
                                       │ 内存记录 + HAR
                              ┌────────▼──────────┐  HTTP  ┌──────────────┐
                              │ 控制接口 :9091     │ ◄───── │ Flutter 客户端│
                              └───────────────────┘        └──────────────┘
```

进程形态有两种，核心代码同一份：

- **电脑版**：`core` 是独立进程（`molan --proxy … --api …`），Flutter 通过 `http://127.0.0.1:9091` 控制它。
- **手机版**：核心编成 `libmolan_core.so`（`crate-type = ["cdylib","rlib"]`），Dart 用 `dart:ffi` 调
  `molan_start(proxy, api, data_dir)`（0 成功 / -1 路径无效 / -2 线程失败），核心在应用进程里跑线程，界面仍走本地 HTTP。

## 核心模块（`core/src/`，14 个）

| 文件 | 职责 |
| --- | --- |
| `ca.rs` | 根 CA 生成/复用；`import()` 导入证书+私钥时拆开写 `root-ca.pem` / `root-ca.key`，导入后立即换新；`leaf_for()` 按域名签叶证书（有效期 397 天，苹果上限内） |
| `listen.rs` | 运行期记下代理/控制接口的真实监听地址与探测到的局域网 IPv4，`/api/health` 从这里取 |
| `proxy.rs` | 代理主循环：CONNECT（`Prepend` 保留已读缓冲）、TLS 握手、规则匹配 → 断点 → 转发/记录，WebSocket 帧透传 |
| `http1.rs` | HTTP/1.1 报文读写；`read_response_body` 统一处理 Content-Length / chunked / 连接关闭三种定界 |
| `net.rs` | 上游连接、TLS 客户端、请求组装 |
| `record.rs` | 记录模型与内存环形存储（上限 20000）；`list()` 返回 `(records, next, latest)` 供增量拉取 |
| `har.rs` | HAR 1.2 导出（creator `Molan-Req`） |
| `rules.rs` | 重写 / Mock / 拦截 / 断点规则（URL 正则 + 方法匹配） |
| `bp.rs` | 断点队列：挂起、列出（带 `headers` 与前 8KB `body_preview`）、放行（可改头改 body）、中止、超时透传 |
| `replay.rs` | 历史记录重放 |
| `tools.rs` | 工具箱：hex、base64、URL、JSON、时间戳、JWT、UUID、哈希 |
| `storage.rs` | 本地/WebDAV/FTP 配置存盘；密码 AES-256-CBC 加密（`enc:v1:`，密钥由 `.secret-key` 派生，文件 0600） |
| `update.rs` | 版本比较与检查更新 |
| `api.rs` | 控制接口（health/records/har/ca/rules/pending/replay/send/tools/collections/env/notes/prefs/storage/update），带 CORS 与 `OPTIONS` 204 |
| `lib.rs` / `main.rs` | 组装与启动；`main.rs` 只做参数解析 |

## 客户端模块

| 文件 | 职责 |
| --- | --- |
| `app/lib/src/api.dart` | 控制接口客户端；增量拉取用 `next` 游标；`displayProxyAddress()` 把 `0.0.0.0` 换成局域网 IP |
| `app/lib/src/models.dart` | 记录 / body / 断点模型 |
| `app/lib/src/native.dart` | Android 原生通道（目录、权限、跳系统设置） |
| `app/lib/src/core_bridge.dart` | 手机端 FFI 拉核心 + 健康轮询 |
| `app/lib/src/shell.dart` 等 | 电脑版五段式外壳与各页面 |
| `app/lib/src/mobile/` | 手机版四页签外壳、卡片列表、详情、工具页 |
| `app/lib/src/highlight.dart` | 代码高亮（零第三方依赖） |

## 2026-12-17 代码审查修复

| # | 级别 | 问题 | 修法 |
| --- | --- | --- | --- |
| 1 | 严重 | 叶证书有效期写死 2025-2027 | 改用常量 397 天，从签发时刻起算 |
| 2 | 严重 | CA 导入把证书+私钥写同一个 `root-ca.pem` | 拆成两份落盘（key 0600），返回指纹，导入即刻生效 |
| 3 | 严重 | 代理只监听 127.0.0.1，手机连不上 | 默认 `0.0.0.0:9090`，启动打印局域网地址，界面显示该地址 |
| 4 | 严重 | 记录 >500 条丢中间数据 | `/api/records` 返回 `next`（本批最后一条 id），客户端按它续拉 |
| 5 | 高危 | hex 解码遇非 ASCII 输入 panic | 按字节 + `chunks(2)` 校验，逐字节报 `{:02X}` 错误 |
| 6 | 高危 | UUID `count=0` 取 `list[0]` panic | `count.clamp(1, 50)`，取值兜底 |
| 7 | 高危 | 断点「改头/改 body」是空壳 | `Decision::Resume` 改 `Option` 字段；界面加编辑弹窗；覆盖 body 后重算 `Content-Length` |
| 8 | 高危 | WebSocket 完全绕过规则 | 规则匹配挪到 WebSocket 分支之前 |
| 9 | 高危 | 存储密码明文落盘 | AES-256-CBC + 随机 IV，`enc:v1:` 前缀，密钥文件 0600 |
| 10 | 中等 | chunked 依赖连接关闭 | `http1::read_response_body` 一处实现，三处调用 |
| 11 | 中等 | CONNECT 丢弃已缓冲字节 | `Prepend<T>` 把缓冲塞回读流 |
| 12 | 中等 | 版本号三处硬编码 | 全部改 `env!("CARGO_PKG_VERSION")` |
| 13 | 中等 | CORS 不处理 `OPTIONS` | 预检直接 204 + CORS 头 |
| 14 | 低 | health 的 storage 写死、品牌不一致 | 上报真实存储类型；品牌统一 `Molan-Req` |
| 15 | 低 | 备注文本 `"null"` 被误清空 | 只以「键不存在」判空 |
| 16 | 低 | base64 三份实现 | 统一走 `tools::b64_encode/decode` |
| 17 | 低 | 设置页默认版本号写死 0.7.0 | 默认值随版本走，调用方一律传 `kVersion` |
| 18 | 低 | 文档滞后 | README / 本文件 / `docs/ui.md` 按 0.8.1 重写 |

## 为什么是「Rust 核心 + Flutter 界面」

Reqable 自己就是 Flutter + C++。代理、TLS、报文解析这类热路径放在原生层，界面用 Flutter 一份代码覆盖手机和桌面，两边通过本地 HTTP 控制接口解耦——核心可以单独跑成服务，也可以编成 so 用 FFI 嵌进 App。
