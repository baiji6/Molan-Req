---
title: 墨澜加固设计（SO 加密 / 自研虚拟机 / 反调试）
summary: 0.9.0 起的加固方案：构建期把 libmolan_core.so 用 AES-256-GCM 加密成 .pak，运行时由 libmolan_guard.so 解密到私有目录再 dlopen；附带自研字节码虚拟机、ptrace/环境检查、完整性摘要校验。含密钥派生、格式、失败码、与商业加固的差距说明。
---

# 墨澜加固设计

## 一、为什么要做

APK 里直接放 `libmolan_core.so`，任何人 `unzip` 一下就能拿去做二次分发或者找漏洞。
0.9.0 起核心 so **不再以明文进包**，改成密文 + 一个只做「解密+加载+自检」的小 so。

## 二、SO 加密打包

### 产物

| 文件 | 位置 | 说明 |
| --- | --- | --- |
| `molan_core-arm64-v8a.pak` | `assets/runtime/` | 核心密文，5.2 MB 左右 |
| `molan_core-armeabi-v7a.pak` | `assets/runtime/` | 32 位核心密文 |
| `libmolan_guard.so` | `jniLibs/<abi>/` | 解密加载器 + 虚拟机 + 环境检查 |

每个 APK 只带**自己 ABI** 的那份密文（CI 按 ABI 分别 `flutter build apk`），
不会出现「64 位包背 32 位核心」的浪费。

### 文件格式

```text
偏移   长度   内容
0      8      魔数 "MOLANPK1"
8      2      版本 u16 = 1
10     2      标志 u16（bit0 = 明文是 ELF）
12     8      明文长度 u64
20     32     明文 SHA-256
52     12     GCM nonce
64     ...   AES-256-GCM 密文（含 16 字节 tag）
```

头部整体作为 **AAD** 参与认证，所以改长度、改标志位、改版本都会让解密失败。

### 密钥派生

```text
seed  = $MOLAN_GUARD_SEED 或内置 "molan:guard:r3q-2026:so-pack"
key   = SHA-256^4096("molan-guard-v1" ‖ len(seed) ‖ seed ‖ 轮次)
```

4096 轮、每轮混入轮次序号，逆推没有意义。发布时可以用环境变量换一份种子，
让每次发版的密钥都不同（**换种子等于换密钥，老 `.pak` 立刻作废**，发布流程要记住这一点）。

### 运行时解密

```dart
// app/lib/src/core_bridge.dart
final guard = DynamicLibrary.open('libmolan_guard.so');
final unpack = guard.lookupFunction<...>('molan_unpack');
final rc = unpack(pPakPath, pOutPath);   // 0 = 成功
final lib = DynamicLibrary.open(outPath); // 再 dlopen 核心
```

`molan_unpack` 内部：

1. 读 `.pak`，校验魔数/版本/长度；
2. GCM 解密（失败 → `-3`）；
3. 重新算 SHA-256 比对（不符 → `-4`，防「密文没动但被替换」的下游篡改）；
4. 写临时文件 → `fsync` → `chmod 0700` → `rename`（避免半截 so 被 dlopen）；
5. 返回字节数。

### 失败码

| 返回 | 含义 |
| --- | --- |
| `0` | 成功 |
| `-1` | 参数是空指针 |
| `-2` | 文件头不合法（魔数/版本/长度） |
| `-3` | 解密失败（密钥不对或密文被改） |
| `-4` | 明文摘要不匹配 |
| `-5` | 文件读写错误 |

界面在「我的 → 关于」里显示 `加固层 guard 0.9 · 环境干净 / 可疑位 N`。

## 三、自研字节码虚拟机

`tools/molan-guard/src/vm.rs`：一个 32 位栈式解释器，指令 1 字节操作码 + 4 字节立即数。

- 指令：`Push/Drop/Dup/Swap/Add/Sub/Mul/Xor/And/Or/Shl/Shr/Rotl/Mod/Load/Store/In/Out/InIdx/InLen/Jz/Jmp/Eq/Lt/Halt`
- 保护：步数上限 100 万（死循环）、局部变量上限 64、越界读写返回错误而不是 panic
- 配套 `Asm` 极简汇编器，支持标签与跳转回填

**它现在做什么**：把一段「输入字节 → 32 位摘要」的混合算法编成字节码，
测试里和原生实现 `native_digest()` 逐字节对比，保证语义一致。

**它不做什么**（说实话）：这不是商业 VMP。真正的 VMP 要把 DEX 方法体翻译成
自定义指令集、并且处理反射/异常/GC 边界。这里的 VM 是**可用的原型 + 基础设施**，
用来承载关键校验逻辑（令牌推导、指纹混合），要扩到「整方法保护」还差一个 DEX 前端。

## 四、反调试与环境检查

`molan_check_env()` 返回位图：

| 位 | 含义 |
| --- | --- |
| `0x1` | 保留位（语义已并入 `0x2`，见下面的坑） |
| `0x2` | `/proc/self/status` 里 `TracerPid` 非 0 → 有调试器 attach |
| `0x4` | 存在 `MOLAN_DEBUG` / `FRIDA_INJECT` / `LD_PRELOAD` |
| `0x8` | 模拟器特征（`sdk_gphone` / `goldfish` / `ranchu` / `emulator` / `vbox`） |

> **踩过的坑**：最早用 `ptrace(PTRACE_TRACEME)` 直接探测（自己写 `syscall`，不引 libc）。
> 本机返回 `-1` 一切正常，但 GitHub Actions 的 runner 上它**成功**了——
> 于是测试进程被父进程 tie 住，之后收到任何信号（包括 `SIGCHLD`）都会停下来等 tracer，
> job 就这么挂了 18 分钟直到超时。`PTRACE_TRACEME` 是「设置状态」而不是「查询状态」，
> 放进长驻进程里是有毒的。现在只读 `TracerPid`，语义等价且无副作用。

只做「记录 + 界面提示」，**默认不因为检测到调试就退出**——自己人调 bug 也要能跑。
真要强对抗，改成返回非 0 就拒绝加载即可（一行的事）。

## 五、R8 与体积

```kotlin
release {
    isMinifyEnabled = true
    isShrinkResources = true
    proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
}
```

- R8 只管 Java/Kotlin 侧（Flutter 嵌入层、我们自己的 `MainActivity`），
  **Dart 代码 R8 管不到**，那部分靠 `--obfuscate --split-debug-info`。
- 符号表分离到 `build/symbols-<abi>/`，**别提交进仓库**，上线要自己留档，否则崩溃栈没法还原。
- `resConfigs` 只留 `zh`/`en`（如果脚手架生成了多余语言资源）。

## 六、和商业加固的差距（别被宣传骗了）

| 能力 | 墨澜 0.9.0 | 360 加固 / 梆梆 |
| --- | --- | --- |
| SO 加密 + 运行时解密 | ✅ 自研，AES-256-GCM | ✅ |
| 反调试 | ✅ TracerPid / 环境变量 / 模拟器 | ✅ 加上内联汇编花指令、SVC 直调 |
| 完整性校验 | ✅ 明文摘要 + AAD | ✅ 分段校验 + 自校验 |
| 代码虚拟化 | ⚠️ 原型（关键算法） | ✅ 方法级 VMP |
| DEX 整体加密壳 | ❌ 没做 | ✅ |
| 反内存 dump | ❌ 没做 | ✅（部分机型） |
| 防二次打包 | ⚠️ 只有签名校验预留 | ✅ |

要上架应用商店的正式包，建议再叠一层商业加固；自研这层的价值是
**不依赖第三方、代码可控、能改**，而不是「比商业方案强」。

## 七、验证命令

```bash
# 加固层单测（打包/解包/篡改/虚拟机语义）
cd tools/molan-guard && cargo test --locked

# 手工打包 + 校验
cargo run --release --manifest-path tools/molan-guard/Cargo.toml -- \
  pack --in core/target/aarch64-linux-android/release/libmolan_core.so \
       --out /tmp/core.pak
cargo run --release --manifest-path tools/molan-guard/Cargo.toml -- \
  verify --in /tmp/core.pak
# 期望：OK /tmp/core.pak: 5xxxxxx B 明文，flags=0x0001，ELF=true

# 环境检查
cargo run --release --manifest-path tools/molan-guard/Cargo.toml -- env
```
