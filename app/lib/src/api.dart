import 'dart:convert';

import 'package:http/http.dart' as http;

import 'models.dart';

/// 控制接口客户端：默认连本机 Rust 核心（127.0.0.1:9091）。
class CoreApi {
  CoreApi({String? baseUrl, http.Client? client})
      : baseUrl = baseUrl ?? 'http://127.0.0.1:9091',
        _client = client ?? http.Client();

  final String baseUrl;
  final http.Client _client;

  Future<Map<String, dynamic>> health() async {
    final r = await _client
        .get(Uri.parse('$baseUrl/api/health'))
        .timeout(const Duration(seconds: 3));
    return jsonDecode(r.body) as Map<String, dynamic>;
  }

  Future<({List<CaptureRecord> records, int latest})> fetch({
    int since = 0,
    int limit = 500,
  }) async {
    final r = await _client
        .get(Uri.parse('$baseUrl/api/records?since=$since&limit=$limit'))
        .timeout(const Duration(seconds: 5));
    final body = jsonDecode(r.body) as Map<String, dynamic>;
    final list = (body['records'] as List? ?? const [])
        .map((e) => CaptureRecord.fromJson((e as Map).cast<String, dynamic>()))
        .toList();
    return (records: list, latest: (body['latest'] as num?)?.toInt() ?? 0);
  }

  Future<String> har() async {
    final r = await _client
        .get(Uri.parse('$baseUrl/api/har'))
        .timeout(const Duration(seconds: 10));
    return r.body;
  }

  Future<String> caPem() async {
    final r = await _client
        .get(Uri.parse('$baseUrl/api/ca.pem'))
        .timeout(const Duration(seconds: 5));
    return r.body;
  }

  Future<void> clear() async {
    await _client
        .post(Uri.parse('$baseUrl/api/clear'))
        .timeout(const Duration(seconds: 5));
  }

  void close() => _client.close();
}
