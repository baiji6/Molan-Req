import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/src/models.dart';
import 'package:rea_cross/src/session_detail.dart';
import 'package:rea_cross/src/status_bar.dart';
import 'package:rea_cross/src/theme.dart';

CaptureRecord _record() => const CaptureRecord(
      id: 7,
      method: 'GET',
      scheme: 'https',
      host: 'api.example.com',
      url: 'https://api.example.com/v1/ping?x=1',
      httpVersion: 'HTTP/1.1',
      status: 200,
      reason: 'OK',
      requestHeaders: {'accept': 'application/json'},
      responseHeaders: {'content-type': 'application/json'},
      requestBody: CaptureBody(size: 0, truncated: false, encoding: 'utf8', data: '', mime: ''),
      responseBody: CaptureBody(
        size: 12, truncated: false, encoding: 'utf8', data: '{"ok":true}', mime: 'application/json'),
      startedAt: '2026-12-17T00:00:00Z',
      durationMs: 42,
      tls: true,
      client: '127.0.0.1',
    );

void main() {
  testWidgets('会话详情按 Tab 展示，默认总览', (tester) async {
    await tester.pumpWidget(MaterialApp(
      theme: MolanTheme.dark(),
      home: Scaffold(body: SessionDetail(record: _record())),
    ));
    await tester.pump();

    expect(find.text('总览'), findsOneWidget);
    expect(find.text('头部'), findsOneWidget);
    expect(find.text('数据'), findsOneWidget);
    expect(find.textContaining('https://api.example.com/v1/ping'), findsOneWidget);
  });

  testWidgets('状态栏显示版本与统计', (tester) async {
    await tester.pumpWidget(MaterialApp(
      theme: MolanTheme.dark(),
      home: const Scaffold(
        body: StatusBar(version: '0.7.1', total: 9, filtered: 3, selected: 1, message: ''),
      ),
    ));
    await tester.pump();
    expect(find.text('v0.7.1'), findsOneWidget);
    expect(find.textContaining('总数 9'), findsOneWidget);
  });
}
