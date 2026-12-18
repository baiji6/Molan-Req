import 'dart:convert';
import 'dart:ffi';
import 'dart:io' show Directory, File, Platform;

import 'package:flutter/services.dart' show rootBundle;

import 'api.dart';
import 'native.dart';

/// Android 上核心是 `libmolan_core.so`，但**不直接进 APK**：
/// 构建期用自研加固工具把它 AES-256-GCM 加密成 `molan_core-<abi>.pak`，
/// 运行时先调 `libmolan_guard.so` 解到应用私有目录，再 `dlopen` 映射。
/// 这样静态解包只能拿到密文，改动一个字节就会因为 GCM 校验失败而拒载。
///
/// 桌面端仍然由外部进程提供核心，这里只做健康检查。
class CoreBridge {
  static const proxyAddr = '127.0.0.1:9090';
  static const apiAddr = '127.0.0.1:9091';

  static bool _started = false;
  static String _status = '未启动';
  static String _guardStatus = '未检查';

  static String get status => _status;

  /// 加固层自检结果（反调试 / 模拟器 / 摘要校验）。
  static String get guardStatus => _guardStatus;

  static bool get embedded => Platform.isAndroid;

  /// 当前 ABI 对应的核心密文路径（Flutter 资源里）。
  static String get _pakName {
    if (!Platform.isAndroid) return '';
    final abi = switch (Abi.current()) {
      Abi.androidArm => 'armeabi-v7a',
      _ => 'arm64-v8a',
    };
    return 'assets/runtime/molan_core-$abi.pak';
  }

  /// 手机端：解密核心 → 拉起核心；已经在跑（热重启）就直接复用。
  static Future<bool> ensureStarted() async {
    if (!Platform.isAndroid) return _waitHealthy();
    if (_started && await _waitHealthy(seconds: 2)) return true;

    try {
      final dirs = await NativeHost.paths();
      final dataDir = '${dirs['files'] ?? '.'}/core';

      final soPath = await _unpackCore(dataDir);
      if (soPath == null) {
        _status = '核心解密失败：$_guardStatus';
        return false;
      }

      final lib = DynamicLibrary.open(soPath);
      final start = lib.lookupFunction<
          Int32 Function(Pointer<Char>, Pointer<Char>, Pointer<Char>),
          int Function(Pointer<Char>, Pointer<Char>, Pointer<Char>)>('molan_start');

      final args = [_str(proxyAddr), _str(apiAddr), _str(dataDir)];
      final rc = start(args[0], args[1], args[2]);
      for (final p in args) {
        _free(p);
      }
      _started = rc == 0;
      _status = switch (rc) {
        0 => '核心已在进程内启动 · $_guardStatus',
        -1 => '核心启动失败：路径参数无效',
        -2 => '核心启动失败：线程创建失败',
        _ => '核心启动失败：返回 $rc',
      };
    } catch (e) {
      _started = false;
      _status = '核心加载失败：$e';
      return false;
    }
    return _waitHealthy();
  }

  /// 解出来的 `.so` 可疑（被截断、被系统清理、签名校验失败）时，
  /// 删掉磁盘上的副本让 [_unpackCore] 重新解一次。
  static Future<bool> rebuild() async {
    if (!Platform.isAndroid) return _waitHealthy();
    try {
      final dirs = await NativeHost.paths();
      final dir = Directory('${dirs['files'] ?? '.'}/core/lib');
      if (await dir.exists()) await dir.delete(recursive: true);
    } catch (_) {
      // 删不掉就照原路再试一次，别把失败原因盖掉
    }
    _started = false;
    return ensureStarted();
  }

  /// 把 assets 里的密文解到私有目录，返回 `.so` 路径；失败返回 null 并把原因写进 [_guardStatus]。
  static Future<String?> _unpackCore(String dataDir) async {
    final outDir = Directory('$dataDir/lib');
    await outDir.create(recursive: true);
    final soPath = '${outDir.path}/libmolan_core.so';

    final guard = DynamicLibrary.open('libmolan_guard.so');
    final unpack = guard.lookupFunction<
        Int32 Function(Pointer<Char>, Pointer<Char>),
        int Function(Pointer<Char>, Pointer<Char>)>('molan_unpack');
    final checkEnv = guard.lookupFunction<Int32 Function(), int Function()>('molan_check_env');
    final version = guard.lookupFunction<Uint32 Function(), int Function()>('molan_guard_version');

    final envFlags = checkEnv();
    _guardStatus = 'guard 0.${(version() >> 16) & 0xFFFF}'
        '${envFlags == 0 ? ' · 环境干净' : ' · 可疑位 $envFlags'}';

    final pak = await rootBundle.load(_pakName);
    final tmpPak = File('${outDir.path}/core.pak');
    // 已经解过一次就跳过（冷启动省一次 20 MB 写盘）。
    //
    // 这里以前是 `needUnpack || await tmpPak.length() != ...`：短路的 `||` 只在
    // **核心已存在**时才会去求右边，而 core.pak 在解包成功后会被删掉，于是
    // `File.length()` 对着不存在的文件抛 PathNotFoundException —— 表现就是
    // 「第一次装好能起，之后每次启动核心都加载失败、界面一直离线」。
    // 现在先 exists() 再取长度，不存在属于正常状态。
    final needUnpack = !await File(soPath).exists();
    var stalePak = false;
    if (!needUnpack && await tmpPak.exists()) {
      stalePak = await tmpPak.length() != pak.lengthInBytes;
    }
    if (needUnpack || stalePak) {
      await tmpPak.writeAsBytes(pak.buffer.asUint8List(), flush: true);
      final pPak = _str(tmpPak.path);
      final pOut = _str(soPath);
      final rc = unpack(pPak, pOut);
      _free(pPak);
      _free(pOut);
      if (rc != 0) {
        _guardStatus = '$_guardStatus · 解包失败码 $rc'
            '（-1 密文头不合法 / -2 解不开：种子不一致 / -3 摘要对不上）';
        return null;
      }
      // 解出来的密文副本没必要留
      await tmpPak.delete();
    }
    return soPath;
  }

  /// 轮询控制接口，确认能通再让界面开始拉数据。
  static Future<bool> _waitHealthy({int seconds = 15}) async {
    final api = CoreApi();
    try {
      final deadline = DateTime.now().add(Duration(seconds: seconds));
      while (DateTime.now().isBefore(deadline)) {
        try {
          await api.health();
          _status = '核心在线 · $apiAddr';
          return true;
        } catch (_) {
          await Future<void>.delayed(const Duration(milliseconds: 300));
        }
      }
      return false;
    } finally {
      api.close();
    }
  }

  // libc 的 malloc/free，用来把 Dart 字符串交给 C
  static final DynamicLibrary _libc =
      Platform.isAndroid ? DynamicLibrary.open('libc.so') : DynamicLibrary.process();
  static final _malloc = _libc.lookupFunction<
      Pointer<Void> Function(IntPtr), Pointer<Void> Function(int)>('malloc');
  static final _freeFn = _libc.lookupFunction<
      Void Function(Pointer<Void>), void Function(Pointer<Void>)>('free');

  static Pointer<Char> _str(String v) {
    final bytes = <int>[...utf8.encode(v), 0];
    final p = _malloc(bytes.length);
    p.cast<Uint8>().asTypedList(bytes.length).setAll(0, bytes);
    return p.cast<Char>();
  }

  static void _free(Pointer<Char> p) => _freeFn(p.cast<Void>());
}
