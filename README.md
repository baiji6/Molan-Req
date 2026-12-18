# Molan-Req（墨澜）

用 **Flutter + Rust** 复刻 [Reqable](https://github.com/reqable/reqable-app) 的抓包调试工作台。
当前版本 **0.9.5**，界面按平台分两套：电脑版五段式工作台，手机版底部四页签。
0.9.0 起核心 so **不再明文进包**，改由自研加固层加密加载（见 `docs/hardening.md`）。

- **Rust 核心** `core/`：MITM 代理。自签根 CA、按 SNI 现场签叶证书、HTTP/1.1 与 HTTPS 拦截、重写/Mock/拦截规则、断点暂停与改包、WebSocket 透传、结构化记录、HAR 1.2 导出、本地控制接口。
- **Flutter 客户端** `app/`：电脑版工作台（活动栏 + 标签栏 + 列表 + 详情 9 个 Tab + 状态栏），手机版四页签（抓包 / 工具 / 集合 / 我的）。
- **手机端核心**：同一个核心编成 `libmolan_core.so`，用 **AES-256-GCM 加密成 `.pak`** 进包；运行时由 `libmolan_guard.so` 解密到私有目录再 dlopen，Dart 用 FFI 在应用进程内直接拉起，不需要外部进程。
- **加固层** `tools/molan-guard/`：`.pak` 打包/解包/校验 CLI + 自研栈式字节码虚拟机 + ptrace/环境反调试。

## 目录

```
Molan-Req/
├── core/                Rust 抓包核心（tokio + rustls + rcgen）
│   └── src/             14 个模块，见 docs/architecture.md
├── app/                 Flutter 客户端（手机 + 桌面同一套 Dart 代码，按平台分布局）
│   ├── lib/src/         电脑版页面
│   ├── lib/src/mobile/  手机版页面（四页签外壳、列表、详情、工具）
│   └── test/            过滤 / 模型 / curl 解析单元测试
├── tools/molan-guard/   加固层（SO 加密、字节码虚拟机、反调试）
├── packaging/           Android 清单 / MainActivity / deb 控制文件
├── scripts/             平台脚手架、Android 核心交叉编译、patch 脚本
└── docs/                架构、界面、加固、平台、打包、规则、工具说明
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
- 加固层是可运行的真实实现（加密、解密、虚拟机、反调试都跑通并有测试），但**不等于商业 VMP 强度**，差距表见 `docs/hardening.md`。

## 平台

| 平台 | 状态 |
| --- | --- |
| Rust 核心 | ✅ `cargo test` 36/36；本机实跑验证过 chunked 不依赖断连、断点改包、CA 导入、记录游标 |
| Flutter 代码（全部平台） | ✅ CI 上 `flutter analyze` + `flutter build apk` 通过（Flutter 3.50.x / Dart 3.14.x） |
| Android | ✅ 只出 `arm64-v8a` + `armeabi-v7a` 两个 ABI（x86_64 已去掉），每个包只带自己 ABI 的核心密文 |
| 加固层（Rust） | ✅ `cargo test` 16/16：打包/解包/篡改/摘要/虚拟机语义/越界/死循环 |
| Linux 桌面 | ⚠️ CI 不再构建 deb / bundle（按需本机 `cargo build --release` + `flutter build linux`） |
| Windows / macOS 桌面 | ⚠️ 需在对应系统上 `scripts/bootstrap_platforms.sh` 后构建 |
| iOS | ⚠️ 与 Android 同一套 Dart 代码；需 macOS + Xcode |
| HarmonyOS | ❌ 官方 Flutter 不支持，详见 `docs/platforms.md` |

## 用 GitHub Actions 打包

仓库：https://github.com/baiji6/Molan-Req 。`.github/workflows/build.yml` 现在**只出安卓包**：
`cargo test`（核心 + 加固）→ `flutter analyze` + `flutter test` → 交叉编译双 ABI 核心并加密 → 按 ABI 分别 `flutter build apk`（R8 + `--obfuscate` + `--split-debug-info`）→ 签名 → 打 `v*` tag 时发 Release。

产物：`molan-req-arm64-v8a-0.9.5.apk`、`molan-req-armeabi-v7a-0.9.5.apk`。

签名密钥不在仓库里，放在 Actions Secrets：`ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`。

## 图标

深墨底 `#0F1B2B` + 白色 M + 薄荷绿状态点，源文件与各尺寸见 `assets/icon/`，设计与接入说明见 `docs/icon.md`。

### 响应体解码

抓包记录和「发送」页看到的都是**解压后**的内容,原始压缩字节不变:

| 编码 | 处理 |
| --- | --- |
| gzip / x-gzip | 自动解 |
| deflate | 先按 zlib 解,不行再按裸流解 |
| br | 自动解 |
| 多层(如 `gzip, br`) | 按 `Content-Encoding` 倒序逐层解,上限 8 MiB 防压缩炸弹 |

界面上还能再做一层「看的时候才做」的解码,不影响原始数据:`原样 / URL 解码 / 表单解码(+ 当空格)/ HTML 实体 / Base64 / 全部`。

`POST /api/ca/import` 现在直接吃 PEM、`.crt`(裸 base64)、二进制 DER;只有证书没有私钥时会存成受信证书并明确告诉你「签不了叶证书」。
`POST /api/ca/generate` 可以重新生成根 CA(`commonName` / `organization` / `days` / `rsaBits`),旧的那组自动备份到 `backup/<时间戳>/`。

## 0.9.2 变更

手机端这一轮把「必须要系统参与」的几件事补齐了，同时清掉上一份复核报告里的 9 条：

**手机端**

- 根证书页 / 设置页新增四个入口：**从文件导入**（`ACTION_OPEN_DOCUMENT`，PEM / CRT / DER 都吃）、**生成根证书**（CN、组织、有效期可选）、**导出 PEM**（`ACTION_CREATE_DOCUMENT` 自己选目录）、**装进系统信任库**（写进「下载」再拉起系统证书安装器）。
- 备份新增 **保存备份到文件 / 从文件恢复**，落盘同样走系统文件管理器，不再写死路径。
- REST API 页把**请求体单独拆成一屏**（类型 + 编辑 / 语法高亮 + 格式化），并在标题栏加了 **保存到集合**（集合不存在会自动新建，同名同 URL 的请求会覆盖）。
- 页签栏改成可横滑，6 个页签在 1080 宽的手机上不再挤出屏幕。
- 修掉 REST API 页 **标题重复两遍**（外层 `_push` 又套了一层 `Scaffold`）。
- 修掉工具箱页 **`编码 | 解码` 右侧被裁**（`Row` → `Wrap`，窄屏自动换行）。
- 修掉设置卡 **「读取中…」永久转圈**：核心离线时直接显示「连不上核心」+ 重试，并把真实原因（端口占用 / 解密失败 / 权限被拒）摆在「关于」卡片里。
- 权限补全：`FOREGROUND_SERVICE_DATA_SYNC` / `FOREGROUND_SERVICE_SPECIAL_USE` / `SYSTEM_ALERT_WINDOW` / `VIBRATE` / `RECEIVE_BOOT_COMPLETED`，`permissionState()` 里同步查 `special.OVERLAY`。

**核心（Rust）**

- 新增 `GET /api/backup`（全量 JSON：记录 + 规则 + 集合 + 环境变量 + 偏好）与 `POST /api/backup`（从原始 body 恢复，规则写完立刻热加载）。
- 规则改写 body 后统一走 `sync_content_length`，不再出现「头里还是旧长度」（N1）。
- 重放 / 快照分别走 `Store::get(id)` 和 `Store::all()`，不再「捞 5000 条再 find」（N2）。
- 控制接口 body 上限 32 MiB，超限回 **413 + JSON**，不再静默截断（N3）。
- 随机数改用 `getrandom`，不再直读 `/dev/urandom`（N4）。
- WebSocket 响应侧也应用「改响应头」规则，但不换 101 状态码（N5）。
- `rsaBits` 只接受 0 / 2048 / 3072 / 4096，其余回 400（N6）。
- 单测从 41 涨到 **49 条全绿**（新增 `sync_content_length`、`parse_rsa_bits` 边界用例）。

> 加固强度仍需说明：这是**能真实跑起来的实现**，不等于商用量产加固。字符串加密、控制流混淆、DEX 虚拟化在界面上标「复刻中」。

## 0.9.5 变更

### JS / Python 真的内置了（进程内，不是塞个可执行文件）

先说为什么之前没有：Android 上应用进程 `exec` 私有目录里的二进制，API 29+
之后基本被 W^X + SELinux 堵死，系统镜像里也没有可用的 `libpython`。所以
「内置一个 node / python」这条路在手机上根本走不通，只能把解释器**编进核心自己**。

现在两条都是纯 Rust、编进 `libmolan_core.so`：

| 运行时 | 引擎 | 体积 |
|---|---|---|
| Node（JS） | `boa_engine` 0.20 | 约 +1.5 MB |
| Python | `RustPython` 0.4 | 约 +12 MB |

对比原来的两个候选：Chaquopy（CPython AAR）+ nodejs-mobile 约 +80 MB 且要 JNI；
现在是零 JNI、和现有 FFI 架构一致。

- 接口：`GET /api/runtimes` 的 `source` 现在会返回 `embedded`（进程内）；
  `POST /api/script/run`，body `{"lang":"js","code":"…","input":"{…}"}`，
  回 `output` / `durationMs` / `engine`。
- 脚本约定：`function handle(ctx)` / `def handle(ctx)`，`ctx` 是记录快照 JSON，
  返回值就是「要改的字段」。拿不到文件系统、网络、子进程，超时 1.5 s 直接丢弃。
- 界面：`工具 → 脚本 JS/Python`，左右两栏是上下文和输出，切语言会换示例代码；
  「我的 → 内置运行时」会显示 `内置（进程内）` 和版本。

编译上把 Python 单列成 `py` 特性：万一某个目标 ABI 编不过，可以只关它不影响出货。

## 0.9.4 变更

### 修：核心起不来的真凶

`core_bridge.dart` 的解包逻辑把「要不要重新解」写成了
`needUnpack || await tmpPak.length() != pak.lengthInBytes`。短路求值让右边只在
**核心 `.so` 已存在**时才被计算，而 `core.pak` 在解包成功后就被删了 ——
于是 `File.length()` 对着不存在的文件抛 `PathNotFoundException`：

```
PathNotFoundException: Cannot retrieve length of file,
path = '/data/user/0/<包名>/files/core/lib/core.pak'
```

结果就是「装好第一次能起，之后每次启动核心都加载失败、界面一直离线」，
所有 `Connection refused … 127.0.0.1:9091` 都是这个引起的。现在先 `exists()`
再取长度。

另外加了「重建核心（重新解包）」：`.so` 被系统清理或写坏时，删掉副本重解一次，
不用清应用数据。解包失败码现在也带人话（-1 密文头不合法 / -2 种子不一致 / -3 摘要对不上）。

## 0.9.3 变更

上一份复核报告剩下的高危 / 中危 / 低危全部清完。

**高危**

- **chunked 分块大小先校验再分配**：以前直接 `vec![0u8; size]`，一个 `7FFFFFFFFFFFFFFF` 就能把进程打到 OOM；现在先卡 `size > MAX_BODY` 和「已收 + 本块 > MAX_BODY」，长度行本身也限 128 字节，非十六进制直接报错（N7）。
- **控制接口不再给浏览器开门**：去掉所有通配 `Access-Control-Allow-Origin: *`；带 `Origin` 的请求一律 **403**（Dart / curl 不发这个头，浏览器一定发）；`OPTIONS` 回 204 但不下发放行头。根 CA 私钥导出额外要求 `?confirm=1` 或 `X-Molan-Confirm: 1`，界面侧先弹一次「导出私钥？」确认框。

**中危**

- **HTTP 行读取有上限**：请求行和每个 header 行都卡 8 KB，累计卡 256 KB，超了回 431（N8）。
- **上游读写有整体超时**：连接、TLS、写、读整包 120 秒上限，上游「只连不发」不会再永久挂住调用方（N9）。
- **加固种子支持构建期注入**：`MOLAN_GUARD_SEED` 走「运行期 → 编译期 `option_env!` → 兜底常量」三级；CI 从仓库 Secret 注入并打印用了哪一级。**说明**：密钥必须两端一致，所以它一定能从 `.so` 里抠出来，定位是「提高逆向成本」，不是保密。
- **反模拟器真的生效了**：以前 `android_prop()` 是 `let _ = name; String::new()`，判定恒不成立。现在 `dlopen("libc.so")` + `dlsym("__system_property_get")` 读 `ro.product.*` / `ro.hardware` / `ro.build.fingerprint` / `ro.kernel.qemu`，再退探 `/dev/qemu_pipe`、`/dev/socket/qemud`、`qemu-props` 等节点。

**低危**

- **叶证书缓存封顶 512 条 + LRU 淘汰**：长时间抓包撞大量域名不再稳定涨内存。
- **HAR 导入 body 按 `IMPORT_BODY_KEEP`（256 KB）截断**，base64 的 `content.text` 同样截断并打 `truncated` 标记，与实时抓包的 `--body-keep` 行为一致。

**测试**：核心 **58 条**（+9）、加固 **27 条**（+1）全绿；新增 chunked 越界、请求行超限、HAR 截断、叶证书 LRU、模拟器指纹、种子来源等用例。
