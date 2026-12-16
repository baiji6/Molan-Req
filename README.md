# rea-cross

用 **Flutter + Rust** 复刻 [Reqable](https://github.com/reqable/reqable-app) 第一层的可运行骨架：

- **Rust 核心** `core/`：MITM 代理。自签根 CA、按 SNI 现场签发叶证书、HTTP/HTTPS 拦截、结构化记录、HAR 1.2 导出、本地控制接口。
- **Flutter 客户端** `app/`：流量列表（方法 / URL / 状态码 / 耗时 / 大小）、请求与响应详情（头、body、JSON 美化、图片预览）、过滤语法。

## 目录

```
rea-cross/
├── core/            Rust 抓包核心（tokio + rustls + rcgen）
│   └── src/         ca.rs 证书 / proxy.rs 代理 / http1.rs 报文 / record.rs 记录 / har.rs 导出 / api.rs 控制接口
├── app/             Flutter 客户端（手机 + 桌面同一套 Dart 代码）
│   ├── lib/src/     api.dart 客户端 / models.dart 模型 / filter.dart 过滤 / traffic_page.dart 列表 / detail_page.dart 详情
│   └── test/        过滤与模型单元测试
├── scripts/         bootstrap_platforms.sh（生成各平台脚手架）、dev-run.sh
└── docs/            架构与平台状态
```

## 跑起来

### 1. Rust 核心

```bash
cd core
cargo run -- --proxy 127.0.0.1:9090 --api 127.0.0.1:9091 --data-dir ./data
```

启动后：

- MITM 代理：`127.0.0.1:9090`
- 控制接口：`127.0.0.1:9091`（`/api/health`、`/api/records`、`/api/har`、`/api/ca.pem`、`POST /api/clear`）
- 根证书：`core/data/root-ca.pem`（首次启动生成，私钥 `root-ca.key` 权限 600）

### 2. 验证抓包

```bash
# 明文 + HTTPS 都能解
curl -sS --proxy http://127.0.0.1:9090 --cacert core/data/root-ca.pem https://example.com/ -o /dev/null -w '%{http_code}\n'
# 200
curl -sS --proxy http://127.0.0.1:9090 --cacert core/data/root-ca.pem \
  -X POST -H 'Content-Type: application/json' -d '{"hello":"reacross"}' \
  https://postman-echo.com/post -o /dev/null -w '%{http_code}\n'
# 200

curl -s http://127.0.0.1:9091/api/records | head -c 300
curl -s http://127.0.0.1:9091/api/har | python3 -m json.tool | head -20
```

把 `root-ca.pem` 装进系统/浏览器信任库后，浏览器与 App 的 HTTPS 流量即可被解密（仅限你拥有或已获授权的设备与流量）。

### 3. Flutter 客户端

```bash
cd app
flutter pub get
flutter create --platforms=android,ios,linux,macos,windows .   # 生成各平台脚手架（只需一次）
flutter run -d linux        # 或 -d windows / -d macos / -d <android 设备>
```

客户端默认连 `http://127.0.0.1:9091`。在模拟器/真机上需要把地址改成宿主机 IP（`CoreApi(baseUrl: ...)`）。

过滤语法（列表顶部输入框）：自由文本、`method:GET`、`status:2xx`、`status:>=500`、`host:example`、`mime:image`，前缀 `-` 取反，空格分隔多条件。

## 已知边界

- 只处理 HTTP/1.1；ALPN 只宣告 `http/1.1`，客户端会回落到 1.1，HTTP/2 上游请求走不通。
- body 默认只留 256KB（`--body-keep` 可调），超出标记 `truncated`。
- 记录只存在内存（上限 5000 条），重启即清空；HAR 导出靠 `GET /api/har`。
- 已实现第二层的一部分：**重写 / Mock / 拦截规则**（URL 正则匹配，改请求头、改响应头、正则替换 body、直接返回 Mock 或 403），见 `docs/rules.md`。
- 未实现：断点暂停、脚本、重放、WebSocket/gRPC 帧解析、证书固定绕过、移动端 VPN 拦截。

## 平台

| 平台 | 状态 |
| --- | --- |
| Rust 核心 | ✅ 实跑：HTTPS 解密、HAR 导出、`cargo test` 5/5 |
| Flutter 代码（全部平台） | ✅ `flutter analyze` 无 error、`flutter test` 8/8、`flutter build bundle --release` 通过（Flutter 3.50.3 / Dart 3.14.3） |
| Linux 桌面 | ⚠️ `flutter build linux` 卡在系统依赖：CMake 找不到 Ninja、无 C++ 编译器（本环境 apt 源 403，装不上 clang/ninja/libgtk-3-dev） |
| Windows / macOS 桌面 | ⚠️ 需在对应系统上 `scripts/bootstrap_platforms.sh` 后构建 |
| Android | ⚠️ 需 Android SDK + JDK；VPN 拦截未实现 |
| iOS | ⚠️ 与 Android 同一套 Dart 代码；需 macOS + Xcode |
| HarmonyOS | ❌ 官方 Flutter 不支持，需 OpenHarmony SIG 的 `flutter_flutter` 分支，详见 `docs/platforms.md` |

## 用 GitHub Actions 打包（已跑通）

仓库已转公开：https://github.com/baiji6/Molan-Req 。打包全交给 Actions，`.github/workflows/build.yml` 三个 job 实测全部 success：

| job | 产物 | 结果 |
| --- | --- | --- |
| `cargo test` | — | 11/11 通过 |
| Android APK（签名） | `molan-req-release.apk`（46MB） | `apksigner verify` 证书 SHA-256 `7A:F7:B3:50:…:53:78`，与 `白姬9527.jks` 一致 |
| Linux .deb + Flutter 桌面版 | `molan-req_0.3.0_amd64.deb`、`bundle/`（24MB） | 成功 |

手动触发：

```bash
curl -X POST -H "Authorization: Bearer $GITHUB_TOKEN" \
  -H "Accept: application/vnd.github+json" \
  -d '{"ref":"main"}' \
  https://api.github.com/repos/baiji6/Molan-Req/actions/workflows/build.yml/dispatches
```

签名密钥不在仓库里，放在 Actions Secrets：`ANDROID_KEYSTORE_BASE64`（jks 的 base64）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`。

## 图标

深墨底 `#0F1B2B` + 白色 M + 薄荷绿状态点，源文件与各尺寸见 `assets/icon/`，设计与接入说明见 `docs/icon.md`。
