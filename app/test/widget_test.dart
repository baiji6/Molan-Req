import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/main.dart';

void main() {
  testWidgets('应用能构建出抓包首页骨架', (WidgetTester tester) async {
    await tester.pumpWidget(const ReaCrossApp());
    await tester.pump();

    // 顶栏用新名字，左侧抓包页给出空态而不是崩溃
    expect(find.textContaining('墨澜 Molan-Req'), findsOneWidget);
    expect(find.text('还没有抓到流量'), findsOneWidget);
  });
}
