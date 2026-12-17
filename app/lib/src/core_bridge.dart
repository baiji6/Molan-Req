import 'dart:convert';
import 'dart:ffi';
import 'dart:io' show Platform;

import 'api.dart';
import 'native.dart';

/// Android 上核心是 `libmolan_core.so`，用 FFI 直接在应用进程里跑，
/// 不需要再额外装一个可执行文件，也不受「不能 exec 二进制」的限制。
/// 桌面端仍然由外部进程提供核心，这里只做健康检查。
class CoreBridge {
  static const proxyAddr = '127.0.0.1:9090';
  static const apiAddr = '127.0.0.1:9091';

  static bool _started = false;
  static String _status = '未启动';

  static String get status => _status;

  static bool get embedded => Platform.isAndroid;

  /// 手机端：先把核心拉起来；已经在跑（热重启）就直接复用。
  static Future<bool> ensureStarted() async {
    if (!Platform.isAndroid) return _waitHealthy();
    if (_started && await _waitHealthy(seconds: 2)) return true;

    try {
      final lib = DynamicLibrary.open('libmolan_core.so');
      final start = lib.lookupFunction<
          Int32 Function(Pointer<Char>, Pointer<Char>, Pointer<Char>),
          int Function(Pointer<Char>, Pointer<Char>, Pointer<Char>)>('molan_start');

      final dirs = await NativeHost.paths();
      final dataDir = '${dirs['files'] ?? '.'}/core';
      final args = [_str(proxyAddr), _str(apiAddr), _str(dataDir)];
      final rc = start(args[0], args[1], args[2]);
      for (final p in args) {
        _free(p);
      }
      _started = rc == 0;
      _status = switch (rc) {
        0 => '核心已在进程内启动',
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
