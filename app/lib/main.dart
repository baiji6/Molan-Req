import 'dart:io' show Platform;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import 'src/mobile/mobile_shell.dart';
import 'src/shell.dart';
import 'src/theme.dart';

const kVersion = '0.9.1';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const ReaCrossApp());
}

class ReaCrossApp extends StatelessWidget {
  const ReaCrossApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: '墨澜 Molan-Req',
      debugShowCheckedModeBanner: false,
      theme: MolanTheme.dark(),
      home: const Home(),
    );
  }
}

class Home extends StatelessWidget {
  const Home({super.key});

  String get _platform {
    if (kIsWeb) return 'Web';
    if (Platform.isAndroid) return 'Android';
    if (Platform.isIOS) return 'iOS';
    if (Platform.isMacOS) return 'macOS';
    if (Platform.isWindows) return 'Windows';
    if (Platform.isLinux) return 'Linux';
    return '未知平台';
  }

  /// 手机走底部页签的移动布局；桌面继续用五段式工作台。
  bool get _isMobile => !kIsWeb && (Platform.isAndroid || Platform.isIOS);

  @override
  Widget build(BuildContext context) {
    if (_isMobile) return const MobileShell(version: kVersion);
    return Shell(platformLabel: _platform, version: kVersion);
  }
}
