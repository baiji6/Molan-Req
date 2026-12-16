/// 与 Rust 核心里 `record.rs` 的 JSON 结构一一对应。

class CaptureBody {
  final int size;
  final bool truncated;
  final String encoding;
  final String data;
  final String mime;

  const CaptureBody({
    required this.size,
    required this.truncated,
    required this.encoding,
    required this.data,
    required this.mime,
  });

  bool get isBase64 => encoding == 'base64';
  bool get isImage => mime.startsWith('image/');
  bool get isEmpty => data.isEmpty;

  factory CaptureBody.fromJson(Map<String, dynamic> json) => CaptureBody(
        size: (json['size'] as num?)?.toInt() ?? 0,
        truncated: json['truncated'] as bool? ?? false,
        encoding: json['encoding'] as String? ?? 'utf8',
        data: json['data'] as String? ?? '',
        mime: json['mime'] as String? ?? '',
      );
}

class CaptureRecord {
  final int id;
  final String method;
  final String scheme;
  final String host;
  final String url;
  final String httpVersion;
  final int status;
  final String reason;
  final Map<String, String> requestHeaders;
  final Map<String, String> responseHeaders;
  final CaptureBody requestBody;
  final CaptureBody responseBody;
  final String startedAt;
  final double durationMs;
  final bool tls;
  final String client;
  final String? error;

  const CaptureRecord({
    required this.id,
    required this.method,
    required this.scheme,
    required this.host,
    required this.url,
    required this.httpVersion,
    required this.status,
    required this.reason,
    required this.requestHeaders,
    required this.responseHeaders,
    required this.requestBody,
    required this.responseBody,
    required this.startedAt,
    required this.durationMs,
    required this.tls,
    required this.client,
    this.error,
  });

  /// 头部在核心侧是 `[[k, v], ...]`，这里转成 map 便于展示。
  static Map<String, String> _headers(dynamic raw) {
    final out = <String, String>{};
    if (raw is List) {
      for (final entry in raw) {
        if (entry is List && entry.length >= 2) {
          out['${entry[0]}'] = '${entry[1]}';
        }
      }
    }
    return out;
  }

  factory CaptureRecord.fromJson(Map<String, dynamic> json) => CaptureRecord(
        id: (json['id'] as num?)?.toInt() ?? 0,
        method: json['method'] as String? ?? '',
        scheme: json['scheme'] as String? ?? 'https',
        host: json['host'] as String? ?? '',
        url: json['url'] as String? ?? '',
        httpVersion: json['http_version'] as String? ?? 'HTTP/1.1',
        status: (json['status'] as num?)?.toInt() ?? 0,
        reason: json['reason'] as String? ?? '',
        requestHeaders: _headers(json['request_headers']),
        responseHeaders: _headers(json['response_headers']),
        requestBody: CaptureBody.fromJson(
            (json['request_body'] as Map?)?.cast<String, dynamic>() ?? const {}),
        responseBody: CaptureBody.fromJson(
            (json['response_body'] as Map?)?.cast<String, dynamic>() ?? const {}),
        startedAt: json['started_at'] as String? ?? '',
        durationMs: (json['duration_ms'] as num?)?.toDouble() ?? 0,
        tls: json['tls'] as bool? ?? false,
        client: json['client'] as String? ?? '',
        error: json['error'] as String?,
      );

  String get path {
    final u = Uri.tryParse(url);
    if (u == null) return url;
    return u.hasQuery ? '${u.path}?${u.query}' : (u.path.isEmpty ? '/' : u.path);
  }

  String get sizeLabel {
    final b = responseBody.size;
    if (b < 1024) return '${b}B';
    if (b < 1024 * 1024) return '${(b / 1024).toStringAsFixed(1)}KB';
    return '${(b / (1024 * 1024)).toStringAsFixed(2)}MB';
  }

  bool get hasError => (error ?? '').isNotEmpty;
}
