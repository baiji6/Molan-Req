import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/main.dart';

void main() {
  testWidgets('应用能构建出抓包首页骨架', (WidgetTester tester) async {
    await tester.pumpWidget(const ReaCrossApp());
    await tester.pump();

    expect(find.textContaining('rea-cross 抓包'), findsOneWidget);
    expect(find.byType(TextField), findsOneWidget);
    // 核心未启动时列表为空，应给出空态提示而不是崩溃
    expect(find.text('还没有抓到流量'), findsOneWidget);
  });
}
