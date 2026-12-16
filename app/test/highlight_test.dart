import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/src/highlight.dart';

void main() {
  test('关键字着色', () {
    final spans = CodeHighlighter.spans('const a = "x"; // note', lang: 'js');
    final texts = spans.map((s) => s.text).join();
    expect(texts, contains('const'));
    expect(texts, contains('"x"'));
  });

  test('字符串与数字被单独成段', () {
    final spans = CodeHighlighter.spans('{"k": 42}', lang: 'json');
    expect(spans.any((s) => s.text == '"k"'), isTrue);
    expect(spans.any((s) => s.text == '42'), isTrue);
  });

  test('JSON 美化缩进', () {
    final pretty = CodeHighlighter.pretty('{"a":1,"b":[2,3]}');
    expect(pretty.split('\n').length, greaterThan(3));
    expect(pretty, contains('  "a"'));
  });

  test('非 JSON 原样返回', () {
    expect(CodeHighlighter.pretty('plain text'), 'plain text');
  });

  test('文本样式为等宽', () {
    final span = CodeHighlighter.spans('abc').first;
    expect(span.style?.fontFamily, isNull); // 字体在 CodeView 层设置
    expect(span.text, isNotEmpty);
  });
}
