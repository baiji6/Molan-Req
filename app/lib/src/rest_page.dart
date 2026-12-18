import 'dart:convert';

import 'package:flutter/material.dart';

import 'api.dart';
import 'body_codec.dart' as bc;
import 'curl.dart' as curl;
import 'highlight.dart';
import 'theme.dart';

/// REST API 调试页，布局对齐 Reqable 手机版：
///
/// ```text
/// ← REST API
/// [POST ▾] [ /path            ] (发送)
/// 请求头(8)  参数  授权  文档  设置
/// ┌ 勾选 │ 名称 │ 值 │ 删除 ┐
/// ↑ 请求            ↓ 响应
/// ```
///
/// 桌面端也用这一套，只是宽度更富裕，表格列会拉开。
class RestPage extends StatefulWidget {
  const RestPage({super.key, this.api, this.initial});

  final CoreApi? api;

  /// 从历史记录/集合「打开为请求」时带进来的初始值。
  final Map<String, dynamic>? initial;

  @override
  State<RestPage> createState() => _RestPageState();
}

/// 请求头/参数表格里的一行。
class _Row {
  _Row({String key = '', String value = ''})
      : key = TextEditingController(text: key),
        value = TextEditingController(text: value);

  final TextEditingController key;
  final TextEditingController value;
  bool enabled = true;

  void dispose() {
    key.dispose();
    value.dispose();
  }

  curl.CurlKv toKv() => curl.CurlKv(key.text, value.text, enabled: enabled);
}

class _RestPageState extends State<RestPage> {
  late final CoreApi _api = widget.api ?? CoreApi();

  static const methods = [
    'GET',
    'POST',
    'PUT',
    'PATCH',
    'DELETE',
    'HEAD',
    'OPTIONS',
    'CONNECT',
    'TRACE',
  ];

  static const bodyTypes = ['无', 'JSON', 'Text', 'XML', 'YAML', 'Raw', 'Form-data', 'Urlencode', '文件'];

  static const authTypes = ['继承', '无', 'Basic Auth', 'Bearer Token', 'API Key', 'Digest Auth'];

  final _url = TextEditingController(text: 'https://reqable.com/');
  final _body = TextEditingController();
  final _doc = TextEditingController();
  final _authUser = TextEditingController();
  final _authPass = TextEditingController();
  final _authToken = TextEditingController();
  final _authKeyName = TextEditingController(text: 'X-API-Key');
  final _authKeyValue = TextEditingController();
  final _curlIn = TextEditingController();

  final List<_Row> _headers = [
    _Row(key: 'Accept', value: 'application/json'),
  ];
  final List<_Row> _params = [];

  final Map<String, String> _vars = {};
  String _method = 'GET';
  String _bodyType = '无';
  String _authType = '继承';
  String _apiKeyIn = 'header';
  int _tab = 0;
  bool _respTab = false;
  bool _busy = false;
  bool _docPreview = false;
  bool _bodyPreview = false;
  String _error = '';
  Map<String, dynamic> _resp = const {};
  /// 响应体的二次解码方式：原样 / URL / 表单 / HTML 实体 / Base64 / 全试一遍
  String _decode = '原样';

  @override
  void initState() {
    super.initState();
    _loadEnv();
    final init = widget.initial;
    if (init != null) {
      _method = (init['method'] as String?)?.toUpperCase() ?? 'GET';
      _url.text = (init['url'] as String?) ?? _url.text;
      final body = init['body'];
      if (body is String && body.isNotEmpty) {
        _body.text = body;
        _bodyType = _guessType(body);
      }
      final headers = init['headers'];
      if (headers is List && headers.isNotEmpty) {
        _headers
          ..clear()
          ..addAll(headers.whereType<List>().map((h) => _Row(
                key: '${h.isNotEmpty ? h[0] : ''}',
                value: '${h.length > 1 ? h[1] : ''}',
              )));
      }
      final doc = init['doc'];
      if (doc is String) _doc.text = doc;
    }
  }

  @override
  void dispose() {
    for (final c in [
      _url,
      _body,
      _doc,
      _authUser,
      _authPass,
      _authToken,
      _authKeyName,
      _authKeyValue,
      _curlIn,
    ]) {
      c.dispose();
    }
    for (final r in [..._headers, ..._params]) {
      r.dispose();
    }
    super.dispose();
  }

  String _guessType(String body) {
    final t = body.trimLeft();
    if (t.startsWith('{') || t.startsWith('[')) return 'JSON';
    if (t.startsWith('<')) return 'XML';
    return 'Text';
  }

  Future<void> _loadEnv() async {
    try {
      final body = await _api.env();
      final list = body['variables'] as List? ?? const [];
      if (!mounted) return;
      setState(() {
        _vars.clear();
        for (final v in list) {
          final m = (v as Map).cast<String, dynamic>();
          if (m['enabled'] != false) _vars['${m['key']}'] = '${m['value']}';
        }
      });
    } catch (_) {
      // 环境变量拿不到不影响发送
    }
  }

  String _subst(String raw) {
    var out = raw;
    _vars.forEach((k, v) {
      out = out.replaceAll('{{$k}}', v);
    });
    return out;
  }

  String _composeUrl() {
    final base = _subst(_url.text.trim());
    final on = _params.where((p) => p.enabled && p.key.text.trim().isNotEmpty).toList();
    if (on.isEmpty) return base;
    final q = on
        .map((p) =>
            '${Uri.encodeQueryComponent(_subst(p.key.text.trim()))}=${Uri.encodeQueryComponent(_subst(p.value.text))}')
        .join('&');
    return base.contains('?') ? '$base&$q' : '$base?$q';
  }

  /// 授权方式映射成真实请求头。
  List<List<String>> _authHeaders() {
    switch (_authType) {
      case 'Basic Auth':
        final token = base64Encode(utf8.encode('${_authUser.text}:${_authPass.text}'));
        return [
          ['Authorization', 'Basic $token'],
        ];
      case 'Bearer Token':
        return [
          ['Authorization', 'Bearer ${_subst(_authToken.text)}'],
        ];
      case 'API Key':
        if (_apiKeyIn == 'header') {
          return [
            [_authKeyName.text.trim(), _subst(_authKeyValue.text)],
          ];
        }
        return const [];
      case 'Digest Auth':
        // Digest 要拿 401 的 nonce 才能算，这里先按 Basic 兜底并标注
        final token = base64Encode(utf8.encode('${_authUser.text}:${_authPass.text}'));
        return [
          ['Authorization', 'Basic $token'],
        ];
      default:
        return const [];
    }
  }

  String get _contentTypeHeader => switch (_bodyType) {
        'JSON' => 'application/json',
        'XML' => 'application/xml',
        'YAML' => 'application/yaml',
        'Urlencode' => 'application/x-www-form-urlencoded',
        'Form-data' => 'multipart/form-data',
        _ => '',
      };

  Future<void> _send() async {
    setState(() {
      _busy = true;
      _error = '';
      _resp = const {};
      _respTab = true;
    });
    try {
      final extra = _authHeaders();
      if (_apiKeyIn == 'query' && _authType == 'API Key' && _authKeyName.text.trim().isNotEmpty) {
        _params.add(_Row(key: _authKeyName.text.trim(), value: _authKeyValue.text));
      }
      final headers = <List<String>>[
        for (final h in _headers.where((h) => h.enabled && h.key.text.trim().isNotEmpty))
          [_subst(h.key.text.trim()), _subst(h.value.text)],
        ...extra,
      ];
      if (_contentTypeHeader.isNotEmpty &&
          !headers.any((h) => h[0].toLowerCase() == 'content-type')) {
        headers.add(['content-type', _contentTypeHeader]);
      }
      final res = await _api.send({
        'method': _method,
        'url': _composeUrl(),
        'headers': headers,
        'body': _subst(_body.text),
      });
      if (!mounted) return;
      setState(() {
        _resp = res;
        if (res['ok'] == false) _error = '${res['error'] ?? '发送失败'}';
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _importCurl() {
    final req = curl.parseCurl(_curlIn.text);
    if (req == null) {
      setState(() => _error = '这不是一条能识别的 curl 命令');
      return;
    }
    setState(() {
      _error = '';
      _method = req.method;
      _url.text = req.url;
      _bodyType = req.bodyType;
      _body.text = req.body;
      _headers
        ..clear()
        ..addAll(req.headers.map((h) => _Row(key: h.key, value: h.value)));
      _params
        ..clear()
        ..addAll(req.query.map((q) => _Row(key: q.key, value: q.value)));
      _tab = 0;
    });
  }

  void _exportCurl() {
    final text = curl.toCurl(
      method: _method,
      url: _url.text.trim(),
      headers: _headers.map((h) => h.toKv()).toList(),
      query: _params.map((p) => p.toKv()).toList(),
      body: _body.text,
    );
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('cURL（Reqable 可直接粘贴）'),
        content: SizedBox(
          width: 560,
          child: SingleChildScrollView(
            child: SelectableText(
              text,
              style: const TextStyle(fontFamily: 'monospace', fontSize: 12, height: 1.5),
            ),
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('关闭')),
        ],
      ),
    );
  }

  Color _methodColor(String m) => switch (m) {
        'GET' => const Color(0xFF4ADE80),
        'POST' => const Color(0xFFFBBF24),
        'PUT' => const Color(0xFF60A5FA),
        'PATCH' => const Color(0xFFF472B6),
        'DELETE' => const Color(0xFFF87171),
        'HEAD' => const Color(0xFFC084FC),
        'OPTIONS' => const Color(0xFFA5B4FC),
        'CONNECT' => const Color(0xFF94A3B8),
        'TRACE' => const Color(0xFF9CA3AF),
        _ => MolanTheme.mint,
      };

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: MolanTheme.ink,
      appBar: AppBar(
        backgroundColor: MolanTheme.ink,
        title: const Text('REST API'),
        actions: [
          IconButton(
            tooltip: '保存到集合',
            onPressed: _saveToCollection,
            icon: const Icon(Icons.bookmark_add_outlined),
          ),
          IconButton(
            tooltip: '导入 cURL',
            onPressed: () => setState(() => _tab = 5),
            icon: const Icon(Icons.download_outlined),
          ),
          IconButton(
            tooltip: '导出 cURL',
            onPressed: _exportCurl,
            icon: const Icon(Icons.upload_outlined),
          ),
        ],
      ),
      body: Column(
        children: [
          _urlBar(),
          _tabBar(),
          Expanded(
            child: Column(
              children: [
                Expanded(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                    child: _tabBody(),
                  ),
                ),
                if (_respTab || _error.isNotEmpty) _responsePane(),
              ],
            ),
          ),
          _bottomBar(),
        ],
      ),
    );
  }

  Widget _urlBar() {
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 4),
      child: Row(
        children: [
          PopupMenuButton<String>(
            initialValue: _method,
            color: MolanTheme.inkSoft,
            tooltip: '请求方法',
            onSelected: (v) async {
              if (v == '自定义') {
                final custom = await _askCustomMethod();
                if (custom != null && custom.isNotEmpty) {
                  setState(() => _method = custom.toUpperCase());
                }
                return;
              }
              setState(() => _method = v);
            },
            itemBuilder: (_) => [
              for (final m in methods)
                PopupMenuItem(
                  value: m,
                  child: Text(m, style: TextStyle(color: _methodColor(m), fontWeight: FontWeight.w600)),
                ),
              const PopupMenuItem(
                value: '自定义',
                child: Text('自定义', style: TextStyle(color: MolanTheme.text)),
              ),
            ],
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    _method,
                    style: TextStyle(color: _methodColor(_method), fontWeight: FontWeight.w700),
                  ),
                  const Icon(Icons.arrow_drop_down, color: MolanTheme.textDim),
                ],
              ),
            ),
          ),
          const SizedBox(width: 4),
          Expanded(
            child: Container(
              height: 40,
              padding: const EdgeInsets.symmetric(horizontal: 10),
              decoration: BoxDecoration(
                color: MolanTheme.inkSoft,
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: MolanTheme.inkLine),
              ),
              child: Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _url,
                      style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
                      decoration: const InputDecoration(
                        border: InputBorder.none,
                        isDense: true,
                        hintText: 'https://example.com/path',
                        hintStyle: TextStyle(color: MolanTheme.textDim, fontSize: 13),
                      ),
                    ),
                  ),
                  const Icon(Icons.swap_horiz, size: 16, color: MolanTheme.textDim),
                ],
              ),
            ),
          ),
          const SizedBox(width: 8),
          FilledButton(
            onPressed: _busy ? null : _send,
            style: FilledButton.styleFrom(
              backgroundColor: MolanTheme.mint,
              foregroundColor: MolanTheme.ink,
              padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 14),
            ),
            child: _busy
                ? const SizedBox(
                    width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))
                : const Text('发送', style: TextStyle(fontWeight: FontWeight.w700)),
          ),
        ],
      ),
    );
  }

  Future<String?> _askCustomMethod() async {
    final c = TextEditingController();
    final v = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('自定义方法'),
        content: TextField(controller: c, autofocus: true, decoration: const InputDecoration(hintText: '例如 PROPFIND')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('取消')),
          TextButton(onPressed: () => Navigator.pop(ctx, c.text.trim()), child: const Text('确定')),
        ],
      ),
    );
    c.dispose();
    return v;
  }

  Widget _tabBar() {
    final tabs = [
      '请求头(${_headers.where((h) => h.enabled && h.key.text.isNotEmpty).length})',
      '参数(${_params.where((p) => p.enabled && p.key.text.isNotEmpty).length})',
      '请求体${_body.text.isEmpty ? '' : '·'}',
      '授权',
      '文档',
      '设置',
    ];
    // 手机屏宽塞不下 6 个等分，改成可横滑；桌面端照样一行排开
    return Container(
      height: 42,
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(
          children: [
            for (var i = 0; i < tabs.length; i++)
              InkWell(
                onTap: () => setState(() => _tab = i),
                child: Container(
                  alignment: Alignment.center,
                  constraints: const BoxConstraints(minWidth: 72),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  decoration: BoxDecoration(
                    border: Border(
                      bottom: BorderSide(
                        color: _tab == i ? MolanTheme.mint : Colors.transparent,
                        width: 2,
                      ),
                    ),
                  ),
                  child: Text(
                    tabs[i],
                    style: TextStyle(
                      fontSize: 13,
                      color: _tab == i ? MolanTheme.mint : MolanTheme.textDim,
                      fontWeight: _tab == i ? FontWeight.w600 : FontWeight.w400,
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _tabBody() {
    switch (_tab) {
      case 1:
        return _kvTable(_params, '查询参数（每行 key=value，可用 {{变量}}）');
      case 2:
        return _bodyPane();
      case 3:
        return _authPane();
      case 4:
        return _docPane();
      case 5:
        return _settingsPane();
      default:
        return _kvTable(_headers, '请求头（每行 Key: Value）');
    }
  }

  Widget _kvTable(List<_Row> rows, String title) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 6),
          child: Row(
            children: [
              Expanded(
                child: Text(title, style: const TextStyle(color: MolanTheme.textDim, fontSize: 12)),
              ),
              IconButton(
                tooltip: '加一行',
                onPressed: () => setState(() => rows.add(_Row())),
                icon: const Icon(Icons.add, size: 18, color: MolanTheme.mint),
              ),
              IconButton(
                tooltip: '清空',
                onPressed: () => setState(() {
                  for (final r in rows) {
                    r.dispose();
                  }
                  rows.clear();
                }),
                icon: const Icon(Icons.delete_sweep_outlined, size: 18, color: MolanTheme.textDim),
              ),
            ],
          ),
        ),
        Container(
          decoration: BoxDecoration(
            border: Border.all(color: MolanTheme.inkLine),
            borderRadius: BorderRadius.circular(8),
          ),
          child: Column(
            children: [
              for (var i = 0; i < rows.length; i++)
                Container(
                  decoration: BoxDecoration(
                    border: Border(
                      bottom: BorderSide(
                        color: i == rows.length - 1 ? Colors.transparent : MolanTheme.inkLine,
                      ),
                    ),
                  ),
                  child: Row(
                    children: [
                      Checkbox(
                        value: rows[i].enabled,
                        onChanged: (v) => setState(() => rows[i].enabled = v ?? true),
                        visualDensity: VisualDensity.compact,
                        side: const BorderSide(color: MolanTheme.textDim),
                        activeColor: MolanTheme.mint,
                      ),
                      Expanded(
                        child: TextField(
                          controller: rows[i].key,
                          style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
                          decoration: const InputDecoration(
                            border: InputBorder.none,
                            isDense: true,
                            hintText: '名称',
                            hintStyle: TextStyle(color: MolanTheme.textDim, fontSize: 12),
                          ),
                        ),
                      ),
                      const SizedBox(
                        height: 28,
                        child: VerticalDivider(color: MolanTheme.inkLine, width: 1),
                      ),
                      Expanded(
                        flex: 2,
                        child: TextField(
                          controller: rows[i].value,
                          style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
                          decoration: const InputDecoration(
                            border: InputBorder.none,
                            isDense: true,
                            hintText: '值',
                            hintStyle: TextStyle(color: MolanTheme.textDim, fontSize: 12),
                          ),
                        ),
                      ),
                      IconButton(
                        onPressed: () => setState(() {
                          rows.removeAt(i).dispose();
                        }),
                        icon: const Icon(Icons.remove_circle_outline,
                            size: 18, color: MolanTheme.textDim),
                      ),
                    ],
                  ),
                ),
              if (rows.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(16),
                  child: Text('还没有内容，点右上角 + 加一行',
                      style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _authPane() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 4),
        const Text('授权方式', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
        const SizedBox(height: 6),
        DropdownButtonFormField<String>(
          initialValue: _authType,
          dropdownColor: MolanTheme.inkSoft,
          decoration: const InputDecoration(
            isDense: true,
            border: OutlineInputBorder(),
          ),
          items: [
            for (final a in authTypes) DropdownMenuItem(value: a, child: Text(a)),
          ],
          onChanged: (v) => setState(() => _authType = v ?? '继承'),
        ),
        const SizedBox(height: 12),
        if (_authType == '继承' || _authType == '无')
          Text(
            _authType == '继承'
                ? '从集合/环境继承授权；单条请求覆盖时选具体方式。'
                : '不加任何 Authorization 头。',
            style: const TextStyle(color: MolanTheme.textDim, fontSize: 12),
          ),
        if (_authType == 'Basic Auth' || _authType == 'Digest Auth') ...[
          _field(_authUser, '用户名'),
          _field(_authPass, '密码', obscure: true),
          if (_authType == 'Digest Auth')
            const Padding(
              padding: EdgeInsets.only(top: 8),
              child: Text(
                'Digest 需要服务端 401 的 nonce，当前先按 Basic 发送（复刻中）',
                style: TextStyle(color: MolanTheme.danger, fontSize: 11),
              ),
            ),
        ],
        if (_authType == 'Bearer Token') _field(_authToken, 'Token'),
        if (_authType == 'API Key') ...[
          Row(
            children: [
              const Text('放到', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
              const SizedBox(width: 8),
              DropdownButton<String>(
                value: _apiKeyIn,
                dropdownColor: MolanTheme.inkSoft,
                items: const [
                  DropdownMenuItem(value: 'header', child: Text('请求头')),
                  DropdownMenuItem(value: 'query', child: Text('查询参数')),
                ],
                onChanged: (v) => setState(() => _apiKeyIn = v ?? 'header'),
              ),
            ],
          ),
          _field(_authKeyName, '参数名'),
          _field(_authKeyValue, '参数值'),
        ],
        const SizedBox(height: 12),
        OutlinedButton.icon(
          onPressed: () => setState(() => _tab = 0),
          icon: const Icon(Icons.link, size: 16),
          label: const Text('查看生成的请求头'),
        ),
      ],
    );
  }

  Widget _field(TextEditingController c, String hint, {bool obscure = false}) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: TextField(
        controller: c,
        obscureText: obscure,
        style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
        decoration: InputDecoration(
          isDense: true,
          hintText: hint,
          hintStyle: const TextStyle(color: MolanTheme.textDim, fontSize: 12),
          border: const OutlineInputBorder(),
        ),
      ),
    );
  }

  Widget _docPane() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Expanded(
              child: Text('接口文档（Markdown）',
                  style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
            ),
            SegmentedButton<bool>(
              segments: const [
                ButtonSegment(value: false, label: Text('编辑'), icon: Icon(Icons.edit, size: 14)),
                ButtonSegment(value: true, label: Text('预览'), icon: Icon(Icons.visibility, size: 14)),
              ],
              selected: {_docPreview},
              onSelectionChanged: (v) => setState(() => _docPreview = v.first),
              style: ButtonStyle(
                textStyle: WidgetStateProperty.all(const TextStyle(fontSize: 11)),
                visualDensity: VisualDensity.compact,
              ),
            ),
          ],
        ),
        const SizedBox(height: 8),
        if (_docPreview)
          Container(
            width: double.infinity,
            constraints: const BoxConstraints(minHeight: 200),
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: MolanTheme.inkSoft,
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: MolanTheme.inkLine),
            ),
            child: _MarkdownView(_doc.text),
          )
        else
          TextField(
            controller: _doc,
            maxLines: 16,
            minLines: 12,
            style: const TextStyle(fontSize: 12, fontFamily: 'monospace', height: 1.5),
            decoration: InputDecoration(
              hintText: '# 接口说明\n\n- 请求地址\n- 参数表\n- 返回示例\n\n```json\n{"code":0}\n```',
              hintStyle: const TextStyle(color: MolanTheme.textDim, fontSize: 12),
              border: const OutlineInputBorder(),
              filled: true,
              fillColor: MolanTheme.inkSoft,
            ),
            onChanged: (_) => setState(() {}),
          ),
      ],
    );
  }

  /// 请求体单独一屏：类型 + 编辑/高亮 + 格式化。
  /// 以前塞在「设置」里，改个 body 要先翻两屏，手机上尤其难用。
  Widget _bodyPane() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Text('类型', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
            const SizedBox(width: 10),
            Expanded(
              child: DropdownButtonFormField<String>(
                initialValue: _bodyType,
                dropdownColor: MolanTheme.inkSoft,
                decoration: const InputDecoration(isDense: true, border: OutlineInputBorder()),
                items: [for (final t in bodyTypes) DropdownMenuItem(value: t, child: Text(t))],
                onChanged: (v) => setState(() => _bodyType = v ?? '无'),
              ),
            ),
            const SizedBox(width: 8),
            if (_bodyType != '无')
              IconButton(
                tooltip: '格式化',
                onPressed: _formatBody,
                icon: const Icon(Icons.auto_fix_high, size: 18),
              ),
            if (_bodyType != '无')
              IconButton(
                tooltip: _bodyPreview ? '改成编辑' : '语法高亮',
                onPressed: () => setState(() => _bodyPreview = !_bodyPreview),
                icon: Icon(_bodyPreview ? Icons.edit_outlined : Icons.code, size: 18),
              ),
          ],
        ),
        const SizedBox(height: 10),
        if (_bodyType == '无')
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 24),
            child: Text(
              '当前请求没有请求体。选一个类型（JSON / 表单 / XML / 文本 / 二进制）就能写内容。',
              style: TextStyle(fontSize: 12, color: MolanTheme.textDim, height: 1.6),
            ),
          )
        else if (_bodyPreview)
          CodeView(
            source: _body.text.isEmpty ? ' ' : _body.text,
            lang: _bodyType == 'JSON' ? 'json' : (_bodyType == 'XML' ? 'xml' : 'text'),
            maxHeight: 320,
          )
        else
          TextField(
            controller: _body,
            maxLines: 16,
            minLines: 10,
            style: const TextStyle(fontSize: 12, fontFamily: 'monospace', height: 1.5),
            decoration: const InputDecoration(
              border: OutlineInputBorder(),
              filled: true,
              fillColor: MolanTheme.inkSoft,
              hintText: '请求体内容，支持 {{变量}}',
              hintStyle: TextStyle(color: MolanTheme.textDim, fontSize: 12),
            ),
            onChanged: (_) => setState(() {}),
          ),
        if (_bodyType != '无')
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(
              '发送时会自动带上 ${_contentTypeHeader.split(':').first}，不用手填；'
              '${_body.text.length} 字符',
              style: const TextStyle(fontSize: 11, color: MolanTheme.textDim),
            ),
          ),
      ],
    );
  }

  Widget _settingsPane() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 16),
        const Divider(color: MolanTheme.inkLine),
        const SizedBox(height: 8),
        const Text('cURL 导入', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
        const SizedBox(height: 6),
        TextField(
          controller: _curlIn,
          maxLines: 5,
          style: const TextStyle(fontSize: 11, fontFamily: 'monospace'),
          decoration: const InputDecoration(
            border: OutlineInputBorder(),
            filled: true,
            fillColor: MolanTheme.inkSoft,
            hintText: "curl -X POST 'https://a.b/c' -H 'A: 1' --data-raw '{}'",
            hintStyle: TextStyle(color: MolanTheme.textDim, fontSize: 11),
          ),
        ),
        const SizedBox(height: 8),
        Row(
          children: [
            FilledButton.tonal(onPressed: _importCurl, child: const Text('导入')),
            const SizedBox(width: 8),
            OutlinedButton(onPressed: _exportCurl, child: const Text('导出当前请求')),
          ],
        ),
        const SizedBox(height: 12),
        const Text(
          '注：导入会覆盖当前方法/地址/头/参数/请求体；导出是 Reqable 可直贴的格式。',
          style: TextStyle(color: MolanTheme.textDim, fontSize: 11),
        ),
      ],
    );
  }

  /// 把「当前请求」存进 API 集合（collections.json），
  /// 之后在集合页能一键复制成 curl 或重放。
  Future<void> _saveToCollection() async {
    if (_url.text.trim().isEmpty) {
      setState(() => _error = '地址是空的，先填个 URL');
      return;
    }
    final name = TextEditingController(text: '我的集合');
    final reqName = TextEditingController(
      text: '${_method} ${Uri.tryParse(_url.text)?.path ?? _url.text}'.trim(),
    );
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('保存到集合', style: TextStyle(fontSize: 15)),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: name,
              style: const TextStyle(fontSize: 13),
              decoration: const InputDecoration(labelText: '集合名（不存在会自动新建）'),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: reqName,
              style: const TextStyle(fontSize: 13),
              decoration: const InputDecoration(labelText: '请求名'),
            ),
            const SizedBox(height: 8),
            Text(
              '${_method} ${_url.text}',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 11, fontFamily: 'monospace', color: MolanTheme.textDim),
            ),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('取消')),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('保存')),
        ],
      ),
    );
    if (ok != true) return;
    try {
      final body = await _api.collections();
      final list = (body['collections'] as List? ?? const [])
          .map((e) => (e as Map).cast<String, dynamic>())
          .toList();
      final headers = <List<String>>[
        for (final h in _headers)
          if (h.enabled && h.key.text.isNotEmpty) [h.key.text, h.value.text],
      ];
      if (body['ok'] == false) {
        setState(() => _error = '读集合失败：${body['error']}');
        return;
      }
      final entry = <String, dynamic>{
        'name': reqName.text.trim().isEmpty ? '${_method} ${_url.text}' : reqName.text.trim(),
        'method': _method,
        'url': _subst(_url.text),
        'headers': headers,
        'body': _subst(_body.text),
        'bodyType': _bodyType,
        'savedAt': DateTime.now().toIso8601String(),
      };
      final target = list.firstWhere(
        (c) => '${c['name']}' == name.text.trim(),
        orElse: () {
          final created = <String, dynamic>{'name': name.text.trim(), 'requests': <dynamic>[]};
          list.add(created);
          return created;
        },
      );
      final requests = ((target['requests'] as List?) ?? const []).toList()
        ..removeWhere((r) =>
            r is Map && '${r['method']}' == _method && '${r['url']}' == entry['url'])
        ..add(entry);
      target['requests'] = requests;
      final saved = await _api.saveCollections({'collections': list});
      setState(() => _error = saved['ok'] == true
          ? ''
          : '保存失败：${saved['error']}');
      if (saved['ok'] == true && mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('已存进「${name.text.trim()}」'),
            behavior: SnackBarBehavior.floating,
            duration: const Duration(seconds: 2),
          ),
        );
      }
    } catch (e) {
      setState(() => _error = '保存失败：$e');
    }
  }

  void _formatBody() {
    if (_bodyType != 'JSON') return;
    try {
      final v = jsonDecode(_body.text);
      _body.text = const JsonEncoder.withIndent('  ').convert(v);
      setState(() {});
    } catch (e) {
      setState(() => _error = 'JSON 解析失败：$e');
    }
  }

  Widget _responsePane() {
    final status = (_resp['status'] as num?)?.toInt() ?? 0;
    final ms = (_resp['durationMs'] as num?)?.toInt() ?? 0;
    final headers = _resp['headers'] as List? ?? const [];
    final raw = '${_resp['body'] ?? ''}';
    final body = switch (_decode) {
      'URL 解码' => bc.urlDecode(raw),
      '表单解码' => bc.formDecode(raw),
      'HTML 实体' => bc.htmlEntityDecode(raw),
      'Base64' => bc.base64Decode(raw) ?? raw,
      '全部' => bc.decodeAll(raw),
      _ => raw,
    };
    final encoding = '${_resp['contentEncoding'] ?? ''}';
    return Container(
      constraints: const BoxConstraints(maxHeight: 340),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: MolanTheme.inkLine)),
        color: MolanTheme.inkSoft,
      ),
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Text(
                  status == 0 ? '未发送' : '$status',
                  style: TextStyle(
                    color: status >= 200 && status < 300 ? MolanTheme.mint : MolanTheme.danger,
                    fontWeight: FontWeight.w700,
                  ),
                ),
                const SizedBox(width: 10),
                Text('$ms ms', style: const TextStyle(color: MolanTheme.textDim, fontSize: 12)),
                const SizedBox(width: 10),
                Text('${body.length} B',
                    style: const TextStyle(color: MolanTheme.textDim, fontSize: 12)),
                if (encoding.isNotEmpty) ...[
                  const SizedBox(width: 8),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                    decoration: BoxDecoration(
                      color: MolanTheme.mint.withValues(alpha: 0.14),
                      borderRadius: BorderRadius.circular(4),
                    ),
                    child: Text(
                      '已解压 $encoding',
                      style: const TextStyle(color: MolanTheme.mint, fontSize: 10),
                    ),
                  ),
                ],
                const Spacer(),
                PopupMenuButton<String>(
                  initialValue: _decode,
                  color: MolanTheme.inkSoft,
                  tooltip: '解码方式',
                  onSelected: (v) => setState(() => _decode = v),
                  itemBuilder: (_) => [
                    for (final m in const ['原样', 'URL 解码', '表单解码', 'HTML 实体', 'Base64', '全部'])
                      PopupMenuItem(
                        value: m,
                        child: Text(m,
                            style: TextStyle(
                              color: _decode == m ? MolanTheme.mint : MolanTheme.text,
                              fontSize: 12,
                            )),
                      ),
                  ],
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(_decode,
                            style: TextStyle(
                                color: _decode == '原样' ? MolanTheme.textDim : MolanTheme.mint,
                                fontSize: 11)),
                        const Icon(Icons.arrow_drop_down, size: 16, color: MolanTheme.textDim),
                      ],
                    ),
                  ),
                ),
                IconButton(
                  onPressed: () => setState(() => _respTab = false),
                  icon: const Icon(Icons.close, size: 16, color: MolanTheme.textDim),
                ),
              ],
            ),
            if (_error.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Text(_error, style: const TextStyle(color: MolanTheme.danger, fontSize: 12)),
              ),
            if (headers.isNotEmpty) ...[
              const Text('响应头', style: TextStyle(color: MolanTheme.textDim, fontSize: 11)),
              for (final h in headers.whereType<List>())
                Text(
                  '${h.isNotEmpty ? h[0] : ''}: ${h.length > 1 ? h[1] : ''}',
                  style: const TextStyle(fontSize: 11, fontFamily: 'monospace', color: MolanTheme.textDim),
                ),
              const SizedBox(height: 8),
            ],
            if (body.isNotEmpty)
              CodeView(
                source: body,
                lang: body.trimLeft().startsWith('{') || body.trimLeft().startsWith('[') ? 'json' : 'text',
                maxHeight: 200,
              ),
          ],
        ),
      ),
    );
  }

  Widget _bottomBar() {
    return Container(
      height: 46,
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: MolanTheme.inkLine)),
        color: MolanTheme.ink,
      ),
      child: Row(
        children: [
          Expanded(
            child: InkWell(
              onTap: () => setState(() => _respTab = false),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  const Icon(Icons.arrow_upward, size: 16, color: MolanTheme.mint),
                  const SizedBox(width: 6),
                  Text(
                    '请求',
                    style: TextStyle(
                      color: _respTab ? MolanTheme.textDim : MolanTheme.mint,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ],
              ),
            ),
          ),
          Expanded(
            child: InkWell(
              onTap: () => setState(() => _respTab = true),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  const Icon(Icons.arrow_downward, size: 16, color: MolanTheme.mint),
                  const SizedBox(width: 6),
                  Text(
                    '响应',
                    style: TextStyle(
                      color: _respTab ? MolanTheme.mint : MolanTheme.textDim,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// 极简 Markdown 渲染：标题、列表、代码块、粗体、行内代码。
/// 不引三方包（Flutter 端零依赖是硬约束）。
class _MarkdownView extends StatelessWidget {
  const _MarkdownView(this.source);

  final String source;

  @override
  Widget build(BuildContext context) {
    final lines = source.split('\n');
    final widgets = <Widget>[];
    var inCode = false;
    final code = StringBuffer();

    for (final line in lines) {
      if (line.trimLeft().startsWith('```')) {
        if (inCode) {
          widgets.add(CodeView(source: code.toString(), lang: 'text', maxHeight: 240));
          code.clear();
          inCode = false;
        } else {
          inCode = true;
        }
        continue;
      }
      if (inCode) {
        code.writeln(line);
        continue;
      }
      final t = line.trimRight();
      if (t.isEmpty) {
        widgets.add(const SizedBox(height: 6));
      } else if (t.startsWith('######') || t.startsWith('#####') || t.startsWith('####')) {
        widgets.add(_h(t, 13));
      } else if (t.startsWith('###')) {
        widgets.add(_h(t, 14));
      } else if (t.startsWith('##')) {
        widgets.add(_h(t, 16));
      } else if (t.startsWith('#')) {
        widgets.add(_h(t, 18));
      } else if (t.startsWith('- ') || t.startsWith('* ')) {
        widgets.add(Padding(
          padding: const EdgeInsets.only(left: 8, bottom: 2),
          child: Text('· ${t.substring(2)}',
              style: const TextStyle(fontSize: 12.5, color: MolanTheme.text, height: 1.5)),
        ));
      } else if (t.startsWith('> ')) {
        widgets.add(Container(
          padding: const EdgeInsets.only(left: 8),
          decoration: const BoxDecoration(
            border: Border(left: BorderSide(color: MolanTheme.mint, width: 2)),
          ),
          child: Text(t.substring(2),
              style: const TextStyle(fontSize: 12.5, color: MolanTheme.textDim, height: 1.5)),
        ));
      } else {
        widgets.add(Text(
          t,
          style: const TextStyle(fontSize: 12.5, color: MolanTheme.text, height: 1.6),
        ));
      }
    }
    if (inCode && code.isNotEmpty) {
      widgets.add(CodeView(source: code.toString(), lang: 'text', maxHeight: 240));
    }
    if (widgets.isEmpty) {
      return const Text('（文档是空的）', style: TextStyle(color: MolanTheme.textDim, fontSize: 12));
    }
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: widgets);
  }

  Widget _h(String line, double size) {
    final text = line.replaceFirst(RegExp(r'^#+\s*'), '');
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: Text(
        text,
        style: TextStyle(fontSize: size, fontWeight: FontWeight.w700, color: MolanTheme.text),
      ),
    );
  }
}

