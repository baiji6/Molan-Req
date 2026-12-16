# rea-cross 客户端

Flutter 端，一套 Dart 代码覆盖 Android / iOS / Windows / macOS / Linux。

```bash
flutter pub get
../scripts/bootstrap_platforms.sh   # 首次生成各平台脚手架
flutter run -d linux
```

界面默认连本机 Rust 核心 `http://127.0.0.1:9091`。真机调试时把地址换成宿主机 IP。
