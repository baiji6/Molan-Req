import 'dart:convert';
import 'dart:io' show Platform;

// Uint8List 由 services.dart 一起导出，别重复 import
import 'package:flutter/services.dart';

/// 与 Android 原生层的小通道：拿私有目录、申请权限、跳系统设置。
/// 桌面端这些都不需要，一律走兜底值，调用方不用判断平台。
class NativeHost {
  static const MethodChannel _ch = MethodChannel('molan/native');
  static Map<String, dynamic>? _paths;

  static bool get isMobile => Platform.isAndroid || Platform.isIOS;

  static Future<Map<String, dynamic>> paths() async {
    if (!isMobile) {
      return const {'files': '.', 'package': 'molan', 'sdk': 0, 'model': 'desktop'};
    }
    if (_paths != null) return _paths!;
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('paths');
      _paths = r ?? const {};
    } on PlatformException {
      _paths = const {};
    } on MissingPluginException {
      _paths = const {};
    }
    return _paths!;
  }

  /// 首次启动会真的弹系统授权框；第二次起直接返回当前状态。
  /// force=true 时不管问过没问过都重新申请一遍。
  static Future<Map<String, bool>> ensurePermissions({bool force = false}) async {
    if (!isMobile) return const {};
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>(
        'ensurePermissions',
        {'force': force},
      );
      return _asBoolMap(r);
    } on PlatformException {
      return const {};
    } on MissingPluginException {
      return const {};
    }
  }

  static Future<Map<String, bool>> permissionState() async {
    if (!isMobile) return const {};
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('permissionState');
      return _asBoolMap(r);
    } on PlatformException {
      return const {};
    } on MissingPluginException {
      return const {};
    }
  }

  static Map<String, bool> _asBoolMap(Map<String, dynamic>? raw) {
    if (raw == null) return const {};
    return {
      for (final e in raw.entries) e.key: e.value == true,
    };
  }

  /// 权限名翻译成人话，界面上直接显示。
  static String label(String key) {
    switch (key) {
      case 'android.permission.POST_NOTIFICATIONS':
        return '通知（抓包状态常驻提示）';
      case 'android.permission.READ_EXTERNAL_STORAGE':
        return '读取存储（导出 HAR）';
      case 'android.permission.WRITE_EXTERNAL_STORAGE':
        return '写入存储（导出 HAR）';
      case 'android.permission.ACCESS_NETWORK_STATE':
        return '网络状态（判断是否有网）';
      case 'android.permission.REQUEST_INSTALL_PACKAGES':
        return '安装应用（检查更新后装新包）';
      case 'android.permission.INTERNET':
        return '网络（抓包核心监听与转发）';
      case 'special.ALL_FILES':
        return '所有文件访问（导出 HAR / 备份）';
      case 'special.OVERLAY':
        return '悬浮窗（常驻抓包状态球）';
      case 'android.permission.FOREGROUND_SERVICE_DATA_SYNC':
        return '前台服务·数据传输（常驻抓包）';
      case 'android.permission.FOREGROUND_SERVICE_SPECIAL_USE':
        return '前台服务·特殊用途（本地代理）';
      case 'android.permission.VIBRATE':
        return '震动（抓包告警）';
      case 'android.permission.RECEIVE_BOOT_COMPLETED':
        return '开机自启（按开关恢复监听）';
      case 'special.BATTERY':
        return '电池优化白名单（息屏后不被杀）';
      default:
        return key.split('.').last;
    }
  }

  /// 「管理所有文件」是特殊权限，只能跳系统页面由用户手动开。
  static Future<Map<String, bool>> requestAllFiles() async {
    if (!isMobile) return const {};
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('requestAllFiles');
      return _asBoolMap(r);
    } on PlatformException {
      return const {};
    } on MissingPluginException {
      return const {};
    }
  }

  /// 申请电池优化白名单。系统页面关掉后回到应用，`permissionState()` 会刷新。
  static Future<bool> requestIgnoreBattery() async {
    if (!isMobile) return false;
    try {
      return await _ch.invokeMethod<bool>('requestIgnoreBattery') ?? false;
    } on PlatformException {
      return false;
    } on MissingPluginException {
      return false;
    }
  }

  static Future<void> openAppSettings() async {
    if (!isMobile) return;
    try {
      await _ch.invokeMethod('openAppSettings');
    } catch (_) {}
  }

  /// 调系统文件选择器挑一个文件，返回文件名和原始字节。
  /// 用户取消返回 null。桌面上没有这个通道，直接返回 null。
  static Future<({String name, Uint8List bytes})?> openDocument({
    List<String> mimeTypes = const ['*/*'],
  }) async {
    if (!isMobile) return null;
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('openDocument', {
        'mimeTypes': mimeTypes,
      });
      if (r == null) return null;
      final b64 = (r['base64'] ?? '') as String;
      return (
        name: (r['name'] ?? 'file.bin') as String,
        bytes: base64Decode(b64),
      );
    } catch (_) {
      return null;
    }
  }

  /// 调系统「另存为」，把字节写到用户挑的位置；返回落盘路径（取消返回 null）。
  static Future<String?> saveDocument({
    required String name,
    required String mime,
    required Uint8List bytes,
  }) async {
    if (!isMobile) return null;
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('saveDocument', {
        'name': name,
        'mime': mime,
        'base64': base64Encode(bytes),
      });
      if (r == null) return null;
      return (r['name'] ?? name) as String;
    } catch (_) {
      return null;
    }
  }

  /// 把根证书写进「下载」并拉起系统证书安装器。
  /// 返回 (ok, 提示文字)。
  static Future<({bool ok, String message})> installCa(String pem) async {
    if (!isMobile) return (ok: false, message: '桌面端请手动导入到系统信任库');
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('installCa', {'pem': pem});
      if (r == null) return (ok: false, message: '系统没有响应');
      if (r['ok'] == true) {
        return (ok: true, message: '已存到 ${r['path']}，${r['note'] ?? ''}');
      }
      return (ok: false, message: (r['error'] ?? '安装失败').toString());
    } on PlatformException catch (e) {
      return (ok: false, message: e.message ?? '安装失败');
    } catch (e) {
      return (ok: false, message: '$e');
    }
  }

  static Future<void> openWifiSettings() async {
    if (!isMobile) return;
    try {
      await _ch.invokeMethod('openWifiSettings');
    } catch (_) {}
  }
}
