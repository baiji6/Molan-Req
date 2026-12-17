/// cURL 导入 / 导出：兼容 Reqable 复制出来的 curl 命令与常见浏览器「Copy as cURL」。
///
/// 支持的形式：
/// ```text
/// curl -X POST 'https://api.example.com/v1/x' \
///   -H 'Accept: application/json' \
///   -H 'Content-Type: application/json' \
///   --data-raw '{"a":1}' \
///   --compressed
/// ```
/// 也支持 `curl "url" -d 'a=1' -b 'k=v' -u user:pass -A ua --proxy ...` 等写法的子集。
library;

import 'dart:convert';

/// k-v 一条（请求头 / 查询参数 / 表单字段都复用它）。
class CurlKv {
  CurlKv(this.key, this.value, {this.enabled = true});

  String key;
  String value;
  bool enabled;

  @override
  String toString() => '$key: $value';
}

/// 解析结果。
class CurlRequest {
  CurlRequest({
    this.method = 'GET',
    this.url = '',
    List<CurlKv>? headers,
    List<CurlKv>? query,
    this.body = '',
    this.bodyType = '无',
  })  : headers = headers ?? [],
        query = query ?? [];

  String method;
  String url;
  List<CurlKv> headers;
  List<CurlKv> query;
  String body;

  /// 无 / JSON / Text / XML / YAML / Raw / Form-data / Urlencode / 文件
  String bodyType;
}

/// 把一行 shell 拆成参数，处理单引号、双引号、反斜杠续行。
List<String> splitShell(String raw) {
  final out = <String>[];
  final buf = StringBuffer();
  var quote = '';
  var escaped = false;
  var has = false;

  void flush() {
    if (has) {
      out.add(buf.toString());
      buf.clear();
      has = false;
    }
  }

  for (var i = 0; i < raw.length; i++) {
    final c = raw[i];
    if (escaped) {
      // 续行：反斜杠 + 换行，直接吞掉
      if (c == '\n') {
        escaped = false;
        continue;
      }
      buf.write(c);
      has = true;
      escaped = false;
      continue;
    }
    if (quote.isNotEmpty) {
      if (c == quote) {
        quote = '';
      } else if (c == r'\' && quote == '"') {
        escaped = true;
      } else {
        buf.write(c);
      }
      has = true;
      continue;
    }
    switch (c) {
      case r'\':
        escaped = true;
        has = true;
      case "'":
      case '"':
        quote = c;
        has = true;
      case ' ':
      case '\t':
      case '\n':
      case '\r':
        flush();
      case '^': // Windows 的续行符
        has = true;
      default:
        buf.write(c);
        has = true;
    }
  }
  flush();
  return out;
}

String _guessBodyType(String body, List<CurlKv> headers) {
  if (body.isEmpty) return '无';
  final ct = headers
      .where((h) => h.key.toLowerCase() == 'content-type')
      .map((h) => h.value.toLowerCase())
      .join(' ');
  if (ct.contains('json') || (body.startsWith('{') || body.startsWith('['))) {
    return 'JSON';
  }
  if (ct.contains('xml') || body.startsWith('<')) return 'XML';
  if (ct.contains('x-www-form-urlencoded')) return 'Urlencode';
  if (ct.contains('multipart/form-data')) return 'Form-data';
  return 'Text';
}

/// 解析一条 curl 命令。看不懂时返回 null（调用方提示「不是有效 curl」）。
CurlRequest? parseCurl(String raw) {
  final text = raw.trim();
  if (text.isEmpty) return null;
  var args = splitShell(text);
  if (args.isEmpty) return null;
  // 去掉开头的 curl / curl.exe / $ curl
  final first = args.first.toLowerCase();
  if (first == r'$') {
    args = args.sublist(1);
  }
  if (args.isEmpty) return null;
  if (!args.first.toLowerCase().startsWith('curl')) return null;
  args = args.sublist(1);

  final req = CurlRequest();
  String? dataRaw;
  String? dataForm;
  String? userAgent;

  for (var i = 0; i < args.length; i++) {
    final a = args[i];
    String? next() => i + 1 < args.length ? args[++i] : null;

    switch (a) {
      case '-X':
      case '--request':
        final v = next();
        if (v != null) req.method = v.toUpperCase();
      case '-H':
      case '--header':
        final v = next();
        if (v == null) break;
        final idx = v.indexOf(':');
        if (idx <= 0) break;
        req.headers.add(CurlKv(v.substring(0, idx).trim(), v.substring(idx + 1).trim()));
      case '--data-raw':
      case '--data':
      case '--data-binary':
      case '--data-ascii':
      case '-d':
        dataRaw = next() ?? dataRaw;
      case '--data-urlencode':
        dataRaw = next() ?? dataRaw;
      case '--form':
      case '-F':
        dataForm = next() ?? dataForm;
      case '-A':
      case '--user-agent':
        userAgent = next();
      case '-u':
      case '--user':
        final v = next();
        if (v != null) {
          final sep = v.indexOf(':');
          final user = sep < 0 ? v : v.substring(0, sep);
          final pass = sep < 0 ? '' : v.substring(sep + 1);
          // 简单 base64，避免引第三方依赖
          final token = base64Encode(utf8.encode('$user:$pass'));
          req.headers.add(CurlKv('Authorization', 'Basic $token'));
        }
      case '--compressed':
        req.headers.add(CurlKv('Accept-Encoding', 'gzip, deflate, br'));
      case '-b':
      case '--cookie':
        final v = next();
        if (v != null) req.headers.add(CurlKv('Cookie', v));
      case '-e':
      case '--referer':
        final v = next();
        if (v != null) req.headers.add(CurlKv('Referer', v));
      case '--url':
        final v = next();
        if (v != null) req.url = v;
      case '--proxy':
      case '-x':
        // 代理由应用自己接管，导入时忽略
        next();
      case '--insecure':
      case '-k':
      case '-s':
      case '--silent':
      case '-L':
      case '--location':
      case '-v':
      case '--verbose':
      case '--http1.1':
        break;
      default:
        if (a.startsWith('-')) break;
        if (req.url.isEmpty) req.url = a;
    }
  }

  if (userAgent != null) req.headers.add(CurlKv('User-Agent', userAgent));
  if (dataForm != null) {
    req.bodyType = 'Form-data';
    req.body = dataForm;
  } else if (dataRaw != null) {
    req.body = dataRaw;
    req.bodyType = _guessBodyType(dataRaw, req.headers);
  } else {
    req.bodyType = '无';
  }
  if (req.method == 'GET' && (dataRaw != null || dataForm != null)) {
    req.method = 'POST';
  }

  // URL 里的查询参数拆出来，方便在「查询」页里改
  final uri = Uri.tryParse(req.url);
  if (uri != null && uri.query.isNotEmpty) {
    req.query = [
      for (final e in uri.queryParametersAll.entries)
        for (final v in e.value) CurlKv(e.key, v),
    ];
    // 去掉查询串但保留 #fragment
    final frag = uri.hasFragment ? '#${uri.fragment}' : '';
    req.url = '${req.url.split('?').first}$frag';
  }
  return req;
}

String _sh(String v) => "'${v.replaceAll("'", r"'\''")}'";

/// 导出成 Reqable 能直接粘贴的 curl 命令。
String toCurl({
  required String method,
  required String url,
  required List<CurlKv> headers,
  required List<CurlKv> query,
  required String body,
}) {
  final b = StringBuffer('curl');
  if (method.toUpperCase() != 'GET') {
    b.write(' -X ${method.toUpperCase()}');
  }
  var full = url;
  final on = query.where((q) => q.enabled && q.key.isNotEmpty).toList();
  if (on.isNotEmpty) {
    final qs = on
        .map((e) => '${Uri.encodeQueryComponent(e.key)}=${Uri.encodeQueryComponent(e.value)}')
        .join('&');
    full = url.contains('?') ? '$url&$qs' : '$url?$qs';
  }
  b.write(' ${_sh(full)}');
  for (final h in headers.where((h) => h.enabled && h.key.isNotEmpty)) {
    b.write(' \\\n  -H ${_sh('${h.key}: ${h.value}')}');
  }
  if (body.isNotEmpty) {
    b.write(' \\\n  --data-raw ${_sh(body)}');
  }
  b.write(' \\\n  --compressed');
  return b.toString();
}
