import 'package:flutter_test/flutter_test.dart';
import 'package:rea_cross/src/models.dart';

void main() {
  test('解析核心返回的 record JSON', () {
    final json = {
      'id': 7,
      'method': 'POST',
      'scheme': 'https',
      'host': 'postman-echo.com',
      'url': 'https://postman-echo.com/post?a=1',
      'http_version': 'HTTP/1.1',
      'status': 200,
      'reason': 'OK',
      'request_headers': [
        ['Host', 'postman-echo.com'],
        ['Content-Type', 'application/json']
      ],
      'response_headers': [
        ['Content-Type', 'application/json']
      ],
      'request_body': {
        'size': 10,
        'truncated': false,
        'encoding': 'utf8',
        'data': '{"a": 1}',
        'mime': 'application/json'
      },
      'response_body': {
        'size': 2,
        'truncated': false,
        'encoding': 'utf8',
        'data': '{}',
        'mime': 'application/json'
      },
      'started_at': '2026-12-16T04:50:00Z',
      'duration_ms': 12.5,
      'tls': true,
      'client': '127.0.0.1:5555',
      'error': null,
    };
    final r = CaptureRecord.fromJson(json);
    expect(r.method, 'POST');
    expect(r.status, 200);
    expect(r.requestHeaders['Content-Type'], 'application/json');
    expect(r.path, '/post?a=1');
    expect(r.hasError, isFalse);
    expect(r.sizeLabel, '2B');
  });

  test('二进制 body 标记为 base64 与图片', () {
    const b = CaptureBody(
        size: 3, truncated: false, encoding: 'base64', data: 'iVBO', mime: 'image/png');
    expect(b.isBase64, isTrue);
    expect(b.isImage, isTrue);
  });
}
