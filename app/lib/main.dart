import 'dart:io' show Platform;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import 'src/traffic_page.dart';

void main() => runApp(const ReaCrossApp());

class ReaCrossApp extends StatelessWidget {
  const ReaCrossApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'rea-cross',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        colorSchemeSeed: const Color(0xFF4493F8),
        useMaterial3: true,
      ),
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

  @override
  Widget build(BuildContext context) {
    return TrafficPage(platformLabel: _platform);
  }
}
