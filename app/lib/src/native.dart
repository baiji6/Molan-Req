import 'dart:io' show Platform;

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

  static Future<void> openAppSettings() async {
    if (!isMobile) return;
    try {
      await _ch.invokeMethod('openAppSettings');
    } catch (_) {}
  }

  static Future<void> openWifiSettings() async {
    if (!isMobile) return;
    try {
      await _ch.invokeMethod('openWifiSettings');
    } catch (_) {}
  }
}
