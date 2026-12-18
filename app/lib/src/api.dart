import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'models.dart';

/// 控制接口客户端：默认连本机 Rust 核心（127.0.0.1:9091）。
class CoreApi {
  CoreApi({String? baseUrl}) : baseUrl = baseUrl ?? 'http://127.0.0.1:9091';

  final String baseUrl;
  final HttpClient _client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 3);

  Future<String> _read(String method, String path, {String? body}) async {
    final req = await _client.openUrl(method, Uri.parse('$baseUrl$path'));
    if (body != null) {
      final bytes = utf8.encode(body);
      req.contentLength = bytes.length;
      req.add(bytes);
    }
    final resp = await req.close();
    return resp.transform(utf8.decoder).join();
  }

  Future<Map<String, dynamic>> health() async =>
      jsonDecode(await _read('GET', '/api/health')) as Map<String, dynamic>;

  /// 拉一批记录。游标 `next` 是本批最后一条的 id，下一次要接着用它当 since；
  /// 用 `latest` 当游标会一次跳过中间没取完的记录。
  Future<({List<CaptureRecord> records, int next, int latest})> fetch({
    int since = 0,
    int limit = 500,
  }) async {
    final body = jsonDecode(await _read('GET', '/api/records?since=$since&limit=$limit'))
        as Map<String, dynamic>;
    final list = (body['records'] as List? ?? const [])
        .map((e) => CaptureRecord.fromJson((e as Map).cast<String, dynamic>()))
        .toList();
    final latest = (body['latest'] as num?)?.toInt() ?? 0;
    final next = (body['next'] as num?)?.toInt() ?? since;
    return (records: list, next: next == 0 ? since : next, latest: latest);
  }

  Future<String> har() => _read('GET', '/api/har');

  Future<String> caPem() => _read('GET', '/api/ca.pem');

  Future<void> clear() async => _read('POST', '/api/clear');

  void close() => _client.close();
}

/// 工具箱 / 保存 / 更新 / 运行时 这些新接口的薄封装。
extension CoreApiExtra on CoreApi {
  Future<Map<String, dynamic>> _postJson(String path, Map<String, dynamic> body) async {
    final req = await _client.openUrl('POST', Uri.parse('$baseUrl$path'));
    req.headers.contentType = ContentType.json;
    final bytes = utf8.encode(jsonEncode(body));
    req.contentLength = bytes.length;
    req.add(bytes);
    final resp = await req.close();
    final text = await resp.transform(utf8.decoder).join();
    return jsonDecode(text) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> tool(Map<String, dynamic> req0) => _postJson('/api/tools', req0);

  /// 在核心进程里跑一段 JS / Python，拿回 `handle()` 的返回值。
  Future<Map<String, dynamic>> script(String lang, String code, String input) =>
      _postJson('/api/script/run', {'lang': lang, 'code': code, 'input': input});

  /// 内置解释器状态：source 是 bundled / embedded / missing。
  Future<Map<String, dynamic>> runtimes() async =>
      jsonDecode(await _read('GET', '/api/runtimes')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> storageConfig() async =>
      jsonDecode(await _read('GET', '/api/storage')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> setStorage(Map<String, dynamic> cfg) =>
      _postJson('/api/storage', cfg);

  Future<Map<String, dynamic>> saveSnapshot() => _postJson('/api/storage/save', const {});

  Future<Map<String, dynamic>> loadSnapshot() => _postJson('/api/storage/load', const {});

  Future<Map<String, dynamic>> checkUpdate(String current) async =>
      jsonDecode(await _read('GET', '/api/update?current=$current')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> runtimes() async =>
      jsonDecode(await _read('GET', '/api/runtimes')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> importCa(String pem) => _postJsonBytes('/api/ca/import', pem);

  /// 直接丢原始字节（PEM 文本 / DER 二进制都行），走同一条导入通道。
  Future<Map<String, dynamic>> importCaBytes(List<int> bytes) async {
    final req = await _client.openUrl('POST', Uri.parse('$baseUrl/api/ca/import'));
    final data = bytes is Uint8List ? bytes : Uint8List.fromList(bytes);
    req.contentLength = data.length;
    req.add(data);
    final resp = await req.close();
    final text = await resp.transform(utf8.decoder).join();
    return jsonDecode(text) as Map<String, dynamic>;
  }

  /// 重新生成根 CA（旧的自动备份到 `backup/<时间戳>/`）。
  Future<Map<String, dynamic>> generateCa({
    String commonName = '',
    String organization = '',
    int days = 3650,
    int rsaBits = 0,
  }) =>
      _postJson('/api/ca/generate', {
        'commonName': commonName,
        'organization': organization,
        'days': days,
        'rsaBits': rsaBits,
      });

  /// 证书 + 私钥的 PEM 全文，用来「另存为」到手机里。
  /// 导出「证书 + 私钥」PEM。
  /// 核心侧要求二次确认（`?confirm=1`），所以这里必须带上；
  /// 界面上调用前应该先弹一个确认框。
  Future<String> caExportText() => _read('GET', '/api/ca/export?confirm=1');

  /// 全量备份（记录 + 规则 + 集合 + 环境变量 + 偏好）的 JSON 文本。
  Future<String> backupJson() => _read('GET', '/api/backup');

  /// 从一段备份 JSON 恢复。
  Future<Map<String, dynamic>> restoreBackup(String json) =>
      _postJsonBytes('/api/backup', json);

  Future<Map<String, dynamic>> _postJsonBytes(String path, String body) async {
    final req = await _client.openUrl('POST', Uri.parse('$baseUrl$path'));
    final bytes = utf8.encode(body);
    req.contentLength = bytes.length;
    req.add(bytes);
    final resp = await req.close();
    final text = await resp.transform(utf8.decoder).join();
    return jsonDecode(text) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> rules() async =>
      jsonDecode(await _read('GET', '/api/rules')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> saveRules(Map<String, dynamic> ruleSet) =>
      _postJson('/api/rules', ruleSet);

  Future<Map<String, dynamic>> pending() async =>
      jsonDecode(await _read('GET', '/api/pending')) as Map<String, dynamic>;

  /// 放行/中止一个断点请求。
  ///
  /// [headers] 给了就整包替换成编辑后的请求头，[body] 给了就替换请求体
  /// （空字符串表示清空 body）；不传则保持原样透传。
  Future<Map<String, dynamic>> resolvePending(
    int id, {
    String action = 'resume',
    int status = 200,
    List<List<String>>? headers,
    String? body,
  }) {
    final payload = <String, dynamic>{
      'id': id,
      'action': action,
      'status': status,
    };
    if (headers != null) payload['headers'] = headers;
    if (body != null) payload['body'] = body;
    return _postJson('/api/pending/resume', payload);
  }

  Future<Map<String, dynamic>> replay(int id) async =>
      jsonDecode(await _read('POST', '/api/replay?id=$id')) as Map<String, dynamic>;

  Future<void> clearAll() async => _read('POST', '/api/clear');

  Future<String> caPemText() => _read('GET', '/api/ca.pem');

  Future<Map<String, dynamic>> send(Map<String, dynamic> req) => _postJson('/api/send', req);

  Future<Map<String, dynamic>> collections() async =>
      jsonDecode(await _read('GET', '/api/collections')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> saveCollections(Map<String, dynamic> value) =>
      _postJson('/api/collections', value);

  Future<Map<String, dynamic>> env() async =>
      jsonDecode(await _read('GET', '/api/env')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> saveEnv(Map<String, dynamic> value) =>
      _postJson('/api/env', value);

  Future<Map<String, dynamic>> allRecords({int limit = 500}) async =>
      jsonDecode(await _read('GET', '/api/records?since=0&limit=$limit')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> notes() async =>
      jsonDecode(await _read('GET', '/api/notes')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> saveNote(int id, String text) async =>
      jsonDecode(await _read('POST', '/api/notes?id=$id', body: text)) as Map<String, dynamic>;

  Future<Map<String, dynamic>> prefs() async =>
      jsonDecode(await _read('GET', '/api/prefs')) as Map<String, dynamic>;

  Future<Map<String, dynamic>> savePrefs(Map<String, dynamic> value) =>
      _postJson('/api/prefs', value);
}

/// 核心绑 `0.0.0.0`（默认）时，界面不能直接把 `0.0.0.0:9090` 给用户看：
/// 手机要填的是电脑的局域网 IP，填 0.0.0.0 是连不上的。
String displayProxyAddress(String bound, List<String> lan) {
  final port = bound.split(':').last;
  final wildcard = bound.startsWith('0.0.0.0') ||
      bound.startsWith('[::]') ||
      bound.startsWith('::');
  if (!wildcard) return bound;
  if (lan.isEmpty) return '本机 IP:$port（没探到网卡地址，请看系统网络设置）';
  return '${lan.first}:$port';
}
