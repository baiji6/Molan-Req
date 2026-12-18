/// 与 Rust 核心里 `record.rs` 的 JSON 结构一一对应。

class CaptureBody {
  final int size;
  final bool truncated;
  final String encoding;
  final String data;
  final String mime;
  /// 原始字节是哪种压缩（gzip / br / deflate），已经解压过了才有值
  final String? decodedFrom;

  const CaptureBody({
    required this.size,
    required this.truncated,
    required this.encoding,
    required this.data,
    required this.mime,
    this.decodedFrom,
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
        decodedFrom: json['decodedFrom'] as String? ?? json['decoded_from'] as String?,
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


/// 重写 / Mock / 断点规则，对应 core/src/rules.rs 的 Rule。
class RewriteRule {
  const RewriteRule({
    required this.id,
    required this.name,
    required this.url,
    required this.enabled,
    required this.action,
    this.method,
  });

  final int id;
  final String name;
  final String url;
  final bool enabled;
  final Map<String, dynamic> action;
  final String? method;

  String get type => (action['type'] as String?) ?? 'unknown';

  String get summary {
    switch (type) {
      case 'mock':
        return 'Mock ${action['status']} · ${action['content_type']}';
      case 'block':
        return '拦截 · ${action['status']}';
      case 'request_header':
        return '改请求头 ${action['name']}: ${action['value']}';
      case 'response_header':
        return '改响应头 ${action['name']}: ${action['value']}';
      case 'request_body':
        return '改请求体 /${action['find']}/ → ${action['replace']}';
      case 'response_body':
        return '改响应体 /${action['find']}/ → ${action['replace']}';
      case 'breakpoint':
        return '断点：命中后挂起';
      default:
        return type;
    }
  }

  factory RewriteRule.fromJson(Map<String, dynamic> json) => RewriteRule(
        id: (json['id'] as num?)?.toInt() ?? 0,
        name: json['name'] as String? ?? '',
        url: json['url'] as String? ?? '',
        enabled: json['enabled'] as bool? ?? true,
        method: json['method'] as String?,
        action: (json['action'] as Map?)?.cast<String, dynamic>() ?? const {},
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'url': url,
        'method': method,
        'enabled': enabled,
        'action': action,
      };

  RewriteRule copyWith({bool? enabled, String? name}) => RewriteRule(
        id: id,
        name: name ?? this.name,
        url: url,
        enabled: enabled ?? this.enabled,
        method: method,
        action: action,
      );
}

/// /api/pending 里挂起的会话。
class PendingSession {
  const PendingSession({
    required this.id,
    required this.method,
    required this.url,
    required this.bodyLen,
    this.headers = const [],
    this.bodyPreview = '',
  });

  final int id;
  final String method;
  final String url;
  final int bodyLen;

  /// 挂起时的请求头，断点编辑器打开就能改
  final List<List<String>> headers;

  /// 请求体前 8KB 的可读预览
  final String bodyPreview;

  factory PendingSession.fromJson(Map<String, dynamic> json) => PendingSession(
        id: (json['id'] as num?)?.toInt() ?? 0,
        method: json['method'] as String? ?? '',
        url: json['url'] as String? ?? '',
        bodyLen: (json['body_len'] as num?)?.toInt() ?? 0,
        headers: (json['headers'] as List? ?? const [])
            .map((e) => (e as List).map((v) => '$v').toList())
            .toList(),
        bodyPreview: json['body_preview'] as String? ?? '',
      );
}
