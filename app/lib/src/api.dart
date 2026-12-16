import 'dart:convert';
import 'dart:io';

import 'models.dart';

/// 控制接口客户端：默认连本机 Rust 核心（127.0.0.1:9091）。
class CoreApi {
  CoreApi({String? baseUrl}) : baseUrl = baseUrl ?? 'http://127.0.0.1:9091';

  final String baseUrl;
  final HttpClient _client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 3);

  Future<String> _read(String method, String path) async {
    final req = await _client.openUrl(method, Uri.parse('$baseUrl$path'));
    final resp = await req.close();
    return resp.transform(utf8.decoder).join();
  }

  Future<Map<String, dynamic>> health() async =>
      jsonDecode(await _read('GET', '/api/health')) as Map<String, dynamic>;

  Future<({List<CaptureRecord> records, int latest})> fetch({
    int since = 0,
    int limit = 500,
  }) async {
    final body = jsonDecode(await _read('GET', '/api/records?since=$since&limit=$limit'))
        as Map<String, dynamic>;
    final list = (body['records'] as List? ?? const [])
        .map((e) => CaptureRecord.fromJson((e as Map).cast<String, dynamic>()))
        .toList();
    return (records: list, latest: (body['latest'] as num?)?.toInt() ?? 0);
  }

  Future<String> har() => _read('GET', '/api/har');

  Future<String> caPem() => _read('GET', '/api/ca.pem');

  Future<void> clear() async => _read('POST', '/api/clear');

  void close() => _client.close();
}
