import 'package:flutter_test/flutter_test.dart';
import 'package:molan_req/src/body_codec.dart' as bc;

void main() {
  test('url 解码：中文、空格、加号', () {
    expect(bc.urlDecode('a%20b'), 'a b');
    expect(bc.urlDecode('%E4%BD%A0%E5%A5%BD'), '你好');
    // URL 里 + 就是加号
    expect(bc.urlDecode('1+2'), '1+2');
    // 表单里 + 才是空格
    expect(bc.formDecode('1+2'), '1 2');
  });

  test('url 解码：坏转义原样留着', () {
    expect(bc.urlDecode('100%'), '100%');
    expect(bc.urlDecode('%zz'), '%zz');
    expect(bc.urlDecode('%2'), '%2');
  });

  test('url 解码：已经是明文的直接过', () {
    expect(bc.urlDecode('plain'), 'plain');
    expect(bc.urlDecode(''), '');
  });

  test('html 实体', () {
    expect(bc.htmlEntityDecode('a &amp; b'), 'a & b');
    expect(bc.htmlEntityDecode('&lt;tag&gt;'), '<tag>');
    expect(bc.htmlEntityDecode('&#65;&#x42;'), 'AB');
    expect(bc.htmlEntityDecode('&unknown;'), '&unknown;');
  });

  test('base64 解码', () {
    expect(bc.base64Decode('aGVsbG8='), 'hello');
    expect(bc.base64Decode('aGVs\nbG8='), 'hello');
    expect(bc.base64Decode('!!!'), isNull);
    expect(bc.base64Decode('a'), isNull);
  });

  test('hex 解码', () {
    expect(bc.hexDecode('48656c6c6f'), 'Hello');
    expect(bc.hexDecode('48656c6c6'), isNull);
  });

  test('坏 UTF-8 不抛异常，用 \\x 标出来', () {
    final s = bc.safeUtf8([0x41, 0xff, 0x42]);
    expect(s.contains('A'), isTrue);
    expect(s.contains('B'), isTrue);
    expect(s.contains('\\xff'), isTrue);
    // 截断的三字节序列
    expect(() => bc.safeUtf8([0xe4, 0xbd]), returnsNormally);
  });

  test('全部：多层混杂也能解开', () {
    // "a=你好" 先 URL 编码，外面再包一层 base64
    const once = 'a%3D%E4%BD%A0%E5%A5%BD';
    expect(bc.decodeAll(once), 'a=你好');
    expect(bc.decodeAll('&amp;'), '&');
    expect(bc.decodeAll('普通文本'), '普通文本');
  });

  test('全部：不把普通文本误当 base64', () {
    const text = 'this is just a normal sentence for sure';
    expect(bc.decodeAll(text), text);
  });
}
