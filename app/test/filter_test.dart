import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/src/filter.dart';
import 'package:rea_cross/src/models.dart';

CaptureRecord rec({
  int id = 1,
  String method = 'GET',
  String url = 'https://api.example.com/v1/user?id=7',
  int status = 200,
  String mime = 'application/json',
}) {
  return CaptureRecord(
    id: id,
    method: method,
    scheme: 'https',
    host: Uri.parse(url).host,
    url: url,
    httpVersion: 'HTTP/1.1',
    status: status,
    reason: 'OK',
    requestHeaders: const {},
    responseHeaders: const {},
    requestBody: const CaptureBody(
        size: 0, truncated: false, encoding: 'utf8', data: '', mime: ''),
    responseBody:
        CaptureBody(size: 2, truncated: false, encoding: 'utf8', data: '{}', mime: mime),
    startedAt: '2026-12-16T04:00:00Z',
    durationMs: 12,
    tls: true,
    client: '127.0.0.1:1',
  );
}

void main() {
  test('空查询命中全部', () {
    expect(matchesFilter(rec(), ''), isTrue);
  });

  test('自由文本匹配 url', () {
    expect(matchesFilter(rec(), 'example.com'), isTrue);
    expect(matchesFilter(rec(), 'baidu'), isFalse);
  });

  test('method 与 status 语法', () {
    expect(matchesFilter(rec(method: 'POST'), 'method:POST'), isTrue);
    expect(matchesFilter(rec(method: 'GET'), 'method:POST'), isFalse);
    expect(matchesFilter(rec(status: 404), 'status:404'), isTrue);
    expect(matchesFilter(rec(status: 503), 'status:5xx'), isTrue);
    expect(matchesFilter(rec(status: 503), 'status:2xx'), isFalse);
    expect(matchesFilter(rec(status: 503), 'status:>=500'), isTrue);
  });

  test('host 与 mime 语法', () {
    expect(matchesFilter(rec(), 'host:example'), isTrue);
    expect(matchesFilter(rec(mime: 'image/png'), 'mime:image'), isTrue);
  });

  test('取反与多条件', () {
    expect(matchesFilter(rec(method: 'GET'), '-method:GET'), isFalse);
    expect(matchesFilter(rec(method: 'POST', status: 500), 'method:POST status:5xx'), isTrue);
  });
}
