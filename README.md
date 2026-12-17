# Molan-Req（墨澜）

用 **Flutter + Rust** 复刻 [Reqable](https://github.com/reqable/reqable-app) 的抓包调试工作台。
当前版本 **0.8.1**，界面按平台分两套：电脑版五段式工作台，手机版底部四页签。

- **Rust 核心** `core/`：MITM 代理。自签根 CA、按 SNI 现场签叶证书、HTTP/1.1 与 HTTPS 拦截、重写/Mock/拦截规则、断点暂停与改包、WebSocket 透传、结构化记录、HAR 1.2 导出、本地控制接口。
- **Flutter 客户端** `app/`：电脑版工作台（活动栏 + 标签栏 + 列表 + 详情 9 个 Tab + 状态栏），手机版四页签（抓包 / 工具 / 集合 / 我的）。
- **手机端核心**：同一个核心编成 `libmolan_core.so`，Dart 用 FFI 在应用进程内直接拉起，不需要外部进程。

## 目录

```
Molan-Req/
├── core/                Rust 抓包核心（tokio + rustls + rcgen）
│   └── src/             14 个模块，见 docs/architecture.md
├── app/                 Flutter 客户端（手机 + 桌面同一套 Dart 代码，按平台分布局）
│   ├── lib/src/         电脑版页面
│   ├── lib/src/mobile/  手机版页面（四页签外壳、列表、详情、工具）
│   └── test/            过滤与模型单元测试
├── packaging/           Android 清单 / MainActivity / deb 控制文件
├── scripts/             平台脚手架、Android 核心交叉编译、patch 脚本
└── docs/                架构、界面、平台、打包、规则、工具说明
```

## 跑起来

### 1. Rust 核心

```bash
cd core
cargo run -- --proxy 0.0.0.0:9090 --api 127.0.0.1:9091 --data-dir ./data
```

启动会打印两行关键信息：

```
[core] 手机接入地址: 192.168.1.23:9090（同一局域网内）
[api] 控制接口监听 http://127.0.0.1:9091
```

- MITM 代理默认绑 `0.0.0.0:9090`（手机才能从局域网连上）；只给自己用可传 `--proxy 127.0.0.1:9090`
- 控制接口：`/api/health`、`/api/records`、`/api/har`、`/api/ca.pem`、`/api/ca/import`、`/api/rules`、`/api/pending(/resume)`、`/api/replay`、`/api/send`、`/api/tools`、`/api/collections`、`/api/env`、`/api/notes`、`/api/prefs`、`/api/storage`、`/api/update`
- 根证书：`core/data/root-ca.pem`（首次启动生成，私钥 `root-ca.key` 权限 600）
- WebDAV / FTP 的密码落盘是 `enc:v1:` 前缀的 AES-256-CBC 密文，密钥由 `.secret-key`（0600，32 字节随机）派生

### 2. 验证抓包

```bash
# 明文 + HTTPS 都能解
curl -sS --proxy http://127.0.0.1:9090 --cacert core/data/root-ca.pem https://example.com/ -o /dev/null -w '%{http_code}\n'
# 200
curl -sS --proxy http://127.0.0.1:9090 --cacert core/data/root-ca.pem \
  -X POST -H 'Content-Type: application/json' -d '{"hello":"molan"}' \
  https://postman-echo.com/post -o /dev/null -w '%{http_code}\n'
# 200

curl -s 'http://127.0.0.1:9091/api/records?since=0&limit=20' | head -c 300
curl -s http://127.0.0.1:9091/api/har | python3 -m json.tool | head -20
```

`/api/records` 返回 `{latest, next, records}`：`next` 是本批最后一条的 id，下一次把它当 `since` 传回来就能接着取，不会跳过中间记录。

### 3. Flutter 客户端

```bash
cd app
flutter pub get
flutter create --platforms=android,ios,linux,macos,windows .   # 生成各平台脚手架（只需一次）
flutter run -d linux        # 或 -d windows / -d macos / -d <android 设备>
```

客户端默认连 `http://127.0.0.1:9091`。手机版在应用进程内跑核心，地址固定 `127.0.0.1:9090/9091`；电脑版显示核心上报的局域网 IP，不再是 `0.0.0.0`。

过滤语法（列表顶部输入框）：自由文本、`method:GET`、`status:2xx`、`status:>=500`、`host:example`、`mime:image`，前缀 `-` 取反，空格分隔多条件。

## 两套界面

| | 电脑版 | 手机版 |
| --- | --- | --- |
| 骨架 | 活动栏 + 顶部标签 + 主工作区 + 状态栏 | 顶部状态条 + 内容区 + 底部四页签 |
| 列表 | 表格列 + 右键菜单 + 断点/规则面板 | 卡片式列表，点开整页详情 |
| 详情 | 9 个 Tab（概览/请求/响应/时间线/…） | 分 Tab 的滑页，窄屏自动换行 |
| 权限 | 不需要 | 首次启动自动申请（通知 / 存储 / 网络状态） |
| 设备页 | 教你把手机流量导到这台电脑 | 讲本机代理 + 证书安装 |

手机版首次启动的顺序是「申请权限 → 拉起核心 → 轮询 `/api/health` 就绪 → 开始抓包」，权限框在首帧之后、Activity resumed 之后才弹（提前弹在 vivo / MIUI 上会被静默丢弃）。没给的权限可以在「我的 → 权限 → 重新申请」补授。

## 已知边界

- 只处理 HTTP/1.1；ALPN 只宣告 `http/1.1`。
- body 默认只留 256KB（`--body-keep` 可调），超出标记 `truncated`。
- 记录只存在内存（上限 20000 条），重启即清空；HAR 导出靠 `GET /api/har`。
- 手机端系统级 VPN 接管、抓包前台服务、分应用抓包、脚本引擎、gRPC 帧解析、证书固定绕过仍在复刻中，界面上已标注「复刻中」。

## 平台

| 平台 | 状态 |
| --- | --- |
| Rust 核心 | ✅ `cargo test` 36/36；本机实跑验证过 chunked 不依赖断连、断点改包、CA 导入、记录游标 |
| Flutter 代码（全部平台） | ✅ CI 上 `flutter analyze` + `flutter build apk` 通过（Flutter 3.50.x / Dart 3.14.x） |
| Android | ✅ `libmolan_core.so` 三个 ABI（arm64-v8a / armeabi-v7a / x86_64），签名包由 Actions 产出 |
| Linux 桌面 | ✅ deb + bundle 由 Actions 产出 |
| Windows / macOS 桌面 | ⚠️ 需在对应系统上 `scripts/bootstrap_platforms.sh` 后构建 |
| iOS | ⚠️ 与 Android 同一套 Dart 代码；需 macOS + Xcode |
| HarmonyOS | ❌ 官方 Flutter 不支持，详见 `docs/platforms.md` |

## 用 GitHub Actions 打包

仓库：https://github.com/baiji6/Molan-Req 。`.github/workflows/build.yml` 负责 `cargo test`、Android APK（签名）、Linux deb + 桌面 bundle，打 `v*` tag 时自动发 Release。

签名密钥不在仓库里，放在 Actions Secrets：`ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`。

## 图标

深墨底 `#0F1B2B` + 白色 M + 薄荷绿状态点，源文件与各尺寸见 `assets/icon/`，设计与接入说明见 `docs/icon.md`。
