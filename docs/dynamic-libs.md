# 安装包里的动态运行库清点（v3.3.19）

数据来源：`dpkg-deb -x reqable-app-linux-x86_64.deb` 与 `unzip reqable-app-android-arm64.apk lib/*` 之后的 `readelf -h/-d`、`nm -D --defined-only`、`strings`。全部为本机实测，不是猜的。

## 结论先说

- **两端共用一套自研网络核**：`libreqable_netbare.so`（Android 9.9MB / Linux 12.1MB）通过 Dart FFI 暴露 15408–17788 个符号，内含 QUIC/BoringSSL、DNS 缓存、SOCKS5、证书处理，`strings` 里 `quic_*` 命中 614+ 处。
- **HTTP/2 来自 Chromium 的 Cronet**：`libreqable_cronet.so` 13.5MB（Linux）/ 9.1MB（arm64），导出 264–321 个 `Cronet_EngineParams_*`、`Cronet_HttpHeader_*`，`enable_http2` 是显式开关。
- **安卓的 VPN 抓包靠 tun2proxy**：只有 APK 里有 `libtun2proxy.so`（3.9MB，Rust 编译，`/rustc/` 标记），导出 `Java_com_github_shadowsocks_bg_Tun2proxy_run/_stop`、`tun2proxy_with_fd_run`，隔壁 `libnetbare-jni.so` 依赖它。桌面端没有这个库——桌面走系统代理，不需要 TUN。
- **桌面端多出来的都是 UI 壳插件**：menubar / tray / window_size / desktop_multi_window / desktop_drop / file_selector，APK 里一个都没有。
- **编解码是独立小库**：brotli、zstd、protobuf、chardet、avif，两端同名同版本，说明抓包内容的解压/解帧在原生层做。

## 逐库清单

| 端 | 库 | 大小 | 架构 | 导出符号 | JNI | Dart FFI | Rust | 依赖数 |
| --- | --- | ---: | --- | ---: | ---: | ---: | --- | ---: |
| deb | `libapp.so` | 27,902,896 | Advanced | 5 | 0 | 0 |  | 0 |
| deb | `libayatana-appindicator3.so.1` | 59,480 | Advanced | 31 | 0 | 0 |  | 9 |
| deb | `libayatana-indicator3.so.7` | 80,056 | Advanced | 40 | 0 | 0 |  | 8 |
| deb | `libdbusmenu-glib.so.4` | 126,552 | Advanced | 80 | 0 | 0 |  | 4 |
| deb | `libdbusmenu-gtk3.so.4` | 90,240 | Advanced | 35 | 0 | 0 |  | 10 |
| deb | `libdesktop_drop_plugin.so` | 23,920 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libdesktop_multi_window_plugin.so` | 63,680 | Advanced | 13 | 0 | 0 |  | 17 |
| deb | `libfile_selector_linux_plugin.so` | 29,888 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libflutter_avif.so` | 6,813,624 | Advanced | 54 | 0 | 0 | yes | 4 |
| deb | `libflutter_avif_linux_plugin.so` | 17,328 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libflutter_linux_gtk.so` | 14,849,832 | Advanced | 189 | 0 | 0 |  | 15 |
| deb | `libmenubar_plugin.so` | 29,592 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libobjectbox.so` | 2,204,376 | Advanced | 583 | 0 | 0 |  | 7 |
| deb | `libobjectbox_flutter_libs_plugin.so` | 23,072 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libplatform_device_id_linux_plugin.so` | 23,288 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libreqable_appdump_plugin.so` | 24,656 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libreqable_brotli.so` | 899,888 | Advanced | 38 | 0 | 0 |  | 2 |
| deb | `libreqable_chardet.so` | 175,856 | Advanced | 307 | 0 | 0 |  | 3 |
| deb | `libreqable_cronet.so` | 13,543,000 | Advanced | 321 | 0 | 0 |  | 12 |
| deb | `libreqable_flugin_plugin.so` | 23,048 | Advanced | 6 | 0 | 0 |  | 17 |
| deb | `libreqable_http.so` | 101,720 | Advanced | 101 | 0 | 34 |  | 4 |
| deb | `libreqable_netbare.so` | 12,121,536 | Advanced | 17788 | 0 | 34 |  | 2 |
| deb | `libreqable_protobuf.so` | 3,319,848 | Advanced | 1057 | 0 | 34 |  | 6 |
| deb | `libreqable_zstd.so` | 825,608 | Advanced | 406 | 0 | 0 |  | 1 |
| deb | `libtray_manager_plugin.so` | 24,960 | Advanced | 5 | 0 | 0 |  | 19 |
| deb | `liburl_launcher_linux_plugin.so` | 24,120 | Advanced | 5 | 0 | 0 |  | 17 |
| deb | `libwindow_size_plugin.so` | 40,608 | Advanced | 5 | 0 | 0 |  | 17 |
| apk | `libapp.so` | 23,790,512 | AArch64 | 5 | 0 | 0 |  | 0 |
| apk | `libflutter.so` | 10,554,680 | AArch64 | 3 | 0 | 0 |  | 8 |
| apk | `libflutter_avif.so` | 4,362,296 | AArch64 | 54 | 0 | 0 | yes | 3 |
| apk | `libnetbare-jni.so` | 2,632,832 | AArch64 | 513 | 0 | 0 |  | 6 |
| apk | `libobjectbox-jni.so` | 2,494,056 | AArch64 | 1383 | 191 | 0 |  | 4 |
| apk | `libreqable_brotli.so` | 866,720 | AArch64 | 38 | 0 | 0 |  | 3 |
| apk | `libreqable_chardet.so` | 376,608 | AArch64 | 589 | 0 | 0 |  | 3 |
| apk | `libreqable_cronet.so` | 9,110,512 | AArch64 | 264 | 0 | 0 |  | 5 |
| apk | `libreqable_http.so` | 915,992 | AArch64 | 2038 | 0 | 34 |  | 4 |
| apk | `libreqable_netbare.so` | 9,973,072 | AArch64 | 15408 | 0 | 34 |  | 3 |
| apk | `libreqable_protobuf.so` | 3,081,904 | AArch64 | 3054 | 0 | 34 |  | 4 |
| apk | `libreqable_zstd.so` | 620,328 | AArch64 | 406 | 0 | 0 |  | 3 |
| apk | `libtun2proxy.so` | 3,957,992 | AArch64 | 6 | 2 | 0 | yes | 4 |

## 关键库的依赖关系

- `libreqable_appdump_plugin.so`（deb）→ `libflutter_linux_gtk.so`, `libgtk-3.so.0`, `libgdk-3.so.0`, `libpangocairo-1.0.so.0`, `libpango-1.0.so.0`, `libharfbuzz.so.0` …
- `libreqable_brotli.so`（deb）→ `libm.so.6`, `libc.so.6`
- `libreqable_chardet.so`（deb）→ `libstdc++.so.6`, `libgcc_s.so.1`, `libc.so.6`
- `libreqable_cronet.so`（deb）→ `libdl.so.2`, `libpthread.so.0`, `libgobject-2.0.so.0`, `libglib-2.0.so.0`, `libnss3.so`, `libnssutil3.so` …
- `libreqable_flugin_plugin.so`（deb）→ `libflutter_linux_gtk.so`, `libgtk-3.so.0`, `libgdk-3.so.0`, `libpangocairo-1.0.so.0`, `libpango-1.0.so.0`, `libharfbuzz.so.0` …
- `libreqable_http.so`（deb）→ `libreqable_cronet.so`, `libstdc++.so.6`, `libgcc_s.so.1`, `libc.so.6`
- `libreqable_netbare.so`（deb）→ `libc.so.6`, `ld-linux-x86-64.so.2`
- `libreqable_protobuf.so`（deb）→ `libpthread.so.0`, `libstdc++.so.6`, `libm.so.6`, `libgcc_s.so.1`, `libc.so.6`, `ld-linux-x86-64.so.2`
- `libreqable_zstd.so`（deb）→ `libc.so.6`
- `libnetbare-jni.so`（apk）→ `libtun2proxy.so`, `liblog.so`, `libm.so`, `libz.so`, `libdl.so`, `libc.so`
- `libreqable_brotli.so`（apk）→ `libm.so`, `libdl.so`, `libc.so`
- `libreqable_chardet.so`（apk）→ `libm.so`, `libdl.so`, `libc.so`
- `libreqable_cronet.so`（apk）→ `libdl.so`, `libm.so`, `libandroid.so`, `liblog.so`, `libc.so`
- `libreqable_http.so`（apk）→ `libreqable_cronet.so`, `libm.so`, `libdl.so`, `libc.so`
- `libreqable_netbare.so`（apk）→ `libm.so`, `libdl.so`, `libc.so`
- `libreqable_protobuf.so`（apk）→ `liblog.so`, `libm.so`, `libdl.so`, `libc.so`
- `libreqable_zstd.so`（apk）→ `libm.so`, `libdl.so`, `libc.so`
- `libtun2proxy.so`（apk）→ `liblog.so`, `libdl.so`, `libm.so`, `libc.so`
