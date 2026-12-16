# 各平台构建状态与鸿蒙路径

本轮实际环境：Debian 12、x86_64、2 核、约 1GB 内存、磁盘剩余约 3.9GB，出口流量走运行时 MITM 代理。

| 目标 | 本轮状态 | 缺什么 |
| --- | --- | --- |
| Rust 核心（主机） | ✅ `cargo build` 通过，`cargo test` 5/5，实跑抓包验证 | — |
| Flutter 界面（任意平台） | ⚠️ 代码完成，未编译 | Flutter SDK 未装成（见下）；桌面构建另需 clang/cmake/ninja/pkg-config/libgtk-3-dev |
| Linux 桌面 | ⚠️ 未构建 | 同上 |
| Windows 桌面 | ⚠️ 未构建 | 需 Windows + Visual Studio C++ 工具链 |
| macOS 桌面 | ⚠️ 未构建 | 需 macOS + Xcode |
| Android | ⚠️ 未构建 | 需 Android SDK + JDK；Gradle 建议 ≥4GB 内存 |
| iOS | ⚠️ 未构建 | 需 macOS + Xcode + 签名 |
| HarmonyOS | ❌ 不在本轮构建范围 | 需 OpenHarmony Flutter 分支 + DevEco Studio |

## Flutter SDK 为什么没装上

`flutter_linux_3.50.3-stable.tar.xz`（1,521,211,048 字节）在本沙箱反复中断：

```
curl: (18) HTTP/2 stream 1 was not closed cleanly before end of the underlying stream
curl: (52) Empty reply from server          # 换 --http1.1 后
Alibaba FC invocation failed with status 502  # 大流量重试时沙箱运行时自身报错
```

此外磁盘只剩约 3.9GB，而该 SDK 解包后约 2.5–3.5GB，加上 pub 缓存和构建产物余量很紧。所以 `flutter analyze` / `flutter test` / `flutter build` 本轮都没有实际执行，不能声称通过。

补上的方式（任一有网络的正常机器）：

```bash
git clone https://github.com/flutter/flutter.git -b stable ~/flutter
export PATH=$HOME/flutter/bin:$PATH
cd rea-cross/app && ./../scripts/bootstrap_platforms.sh
flutter analyze && flutter test && flutter build linux --release
```

## 鸿蒙（HarmonyOS NEXT）

官方 Flutter 不支持鸿蒙，**没有 `flutter create --platforms=ohos`**。可行路径是 OpenHarmony SIG 维护的 `flutter_flutter` 分支（Flutter 3.7.12 为稳定基线，后续有 3.22 基线分支），配合 DevEco Studio 与 OpenHarmony SDK：

1. 用该分支的 Flutter SDK 替换官方 SDK，`flutter doctor` 里出现 ohos 设备才算通。
2. `flutter create --platforms=ohos .` 生成 `ohos/` 工程（ArkTS 壳 + Flutter 引擎）。
3. Rust 核心在鸿蒙上不能像桌面那样起独立进程监听端口，需要改成 **FFI/napi 方式嵌进 App**：把 `core` 编成 `cdylib`，用 `flutter_rust_bridge` 或手写 napi 绑定，由 Dart 直接调代理核心。
4. 抓包方式也要换：鸿蒙没有 `VpnService` 这套接口，需要走系统提供的 VPN/网络扩展能力，这部分得单独验证。

也就是说：Dart 界面层可以复用，`ohos/` 工程和 Rust 绑定层要另做，不是一次 `flutter build` 能覆盖的。
