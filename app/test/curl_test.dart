import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/src/curl.dart';

void main() {
  test('解析 Reqable 导出格式', () {
    final r = parseCurl('''curl -X POST 'https://ut.y.qq.com/cgi-bin/musicu.fcg' \\
  -H 'Accept: application/json' \\
  -H 'Content-Type: application/json' \\
  --data-raw '{"req":{"module":"music"}}' \\
  --compressed''');
    expect(r, isNotNull);
    expect(r!.method, 'POST');
    expect(r.url, 'https://ut.y.qq.com/cgi-bin/musicu.fcg');
    expect(r.headers.length, 3);
    expect(r.body, '{"req":{"module":"music"}}');
    expect(r.bodyType, 'JSON');
  });

  test('GET 的查询串拆进参数', () {
    final r = parseCurl("curl 'https://a.b/c?x=1&y=2' -H 'A: b'");
    expect(r!.method, 'GET');
    expect(r.url, 'https://a.b/c');
    expect(r.query.length, 2);
  });

  test('-d 自动变 POST', () {
    final r = parseCurl("curl https://a.b/c -d 'a=1&b=2'");
    expect(r!.method, 'POST');
    expect(r.body, 'a=1&b=2');
  });

  test('-u 变 Basic 头', () {
    final r = parseCurl('curl -u user:pass https://a.b');
    expect(
      r!.headers.any((h) => h.key == 'Authorization' && h.value == 'Basic dXNlcjpwYXNz'),
      isTrue,
    );
  });

  test('非法输入返回 null', () {
    expect(parseCurl('wget http://x'), isNull);
    expect(parseCurl('   '), isNull);
  });

  test('导出再导入保持一致', () {
    final out = toCurl(
      method: 'POST',
      url: 'https://a.b/c',
      headers: [CurlKv('A', '1')],
      query: [CurlKv('q', '中 文')],
      body: '{"a":1}',
    );
    expect(out, contains('-X POST'));
    expect(out, contains("-H 'A: 1'"));
    final back = parseCurl(out)!;
    expect(back.method, 'POST');
    expect(back.body, '{"a":1}');
    expect(back.query.single.value, '中 文');
  });

  test('单引号转义往返', () {
    final out = toCurl(
      method: 'GET',
      url: "https://a.b/it's",
      headers: const [],
      query: const [],
      body: '',
    );
    expect(parseCurl(out)!.url, "https://a.b/it's");
  });
}
