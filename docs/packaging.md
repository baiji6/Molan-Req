# 打包与签名

## 签名密钥（已核验）

用户提供的 `白姬9527.jks` 实测（`keytool -list -v`，JDK 21）：

| 项 | 值 |
| --- | --- |
| Keystore type | JKS |
| Alias | `白姬9527` |
| Entry type | PrivateKeyEntry |
| Owner / Issuer | `CN=白姬9527, OU=白姬9527, O=白姬9527, L=通辽市, ST=内蒙古自治区, C=CN` |
| 有效期 | 2026-08-12 → 3024-12-13 |
| 签名算法 | SHA256withRSA |
| 证书 SHA-256 | `7A:F7:B3:50:7D:E2:02:D8:30:D6:D3:F5:F5:B3:7C:94:FE:28:BA:5B:AE:34:5C:AA:68:E1:8C:8D:72:49:53:78` |

口令不写进仓库，只在构建时用环境变量传（`MOLAN_STOREPASS`）。

## Linux 安装包（已产出并实机验证）

```bash
cd Molan-Req
dpkg-deb --build packaging/deb packaging/molan-req_0.2.0_amd64.deb
sudo dpkg -i packaging/molan-req_0.2.0_amd64.deb
molan-req                      # 数据目录默认 ~/.local/share/molan-req
curl -s http://127.0.0.1:9091/api/health
```

实测结果：`dpkg -i` 安装成功（`ii molan-req 0.2.0 amd64`），`molan-req` 启动后 `/api/health` 返回
`{"status":"ok","program":"rea-cross","version":"0.1.0","records":0,"storage":"memory"}`。

## Android APK（本环境做不出，给完整管线）

```bash
export ANDROID_HOME=~/Android/Sdk
export MOLAN_KEYSTORE=$PWD/sign/白姬9527.jks
export MOLAN_STOREPASS=<口令>
./scripts/build_apk.sh
```

卡点（原始报错与约束）：

1. 没有 Android SDK / JDK25 之外的构建链：Gradle 需要 Android Gradle Plugin + platform-36 + build-tools。
2. 磁盘只剩约 2GB：Flutter SDK 解包 1.8GB、Android SDK 约 1.5GB，装不下。
3. 上一轮 `flutter build linux` 已经证实本机缺少 C/C++ 工具链（`CMake Error: … Ninja …`，apt 源 403），Android 侧同样需要 clang（NDK）与 Gradle 缓存。

脚本已经把「生成 android 工程 → release 构建 → zipalign → apksigner 签名 → verify --print-certs」串好，在有 SDK 的机器上应能一次跑通。
