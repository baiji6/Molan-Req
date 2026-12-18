import 'package:flutter/material.dart';

import 'api.dart';
import 'body_codec.dart' as bc;
import 'highlight.dart';
import 'models.dart';
import 'theme.dart';

/// 会话详情：按 Reqable 的 Tab 组织（总览 / 参数 / 头部 / 数据 / Cookie / Set-Cookie / 原始）。
class SessionDetail extends StatefulWidget {
  const SessionDetail({super.key, required this.record, this.api});

  final CaptureRecord record;
  final CoreApi? api;

  @override
  State<SessionDetail> createState() => _SessionDetailState();
}

class _SessionDetailState extends State<SessionDetail> {
  String _tab = '总览';
  late final CoreApi _api = widget.api ?? CoreApi();
  final _note = TextEditingController();
  List<RewriteRule> _rules = const [];
  String _noteStatus = '';
  /// 请求体 / 响应体各自的解码方式
  String _reqDecode = '原样';
  String _respDecode = '原样';

  @override
  void initState() {
    super.initState();
    _loadNote();
    _loadRules();
  }

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  Future<void> _loadNote() async {
    try {
      final body = await _api.notes();
      final map = (body['notes'] as Map?)?.cast<String, dynamic>() ?? const {};
      final text = '${map['${widget.record.id}'] ?? ''}';
      if (!mounted) return;
      setState(() => _note.text = text);
    } catch (_) {
      // 备注读不到不影响其他 Tab
    }
  }

  Future<void> _loadRules() async {
    try {
      final body = await _api.rules();
      final list = (body['rules'] as List? ?? const [])
          .map((e) => RewriteRule.fromJson((e as Map).cast<String, dynamic>()))
          .toList();
      if (!mounted) return;
      setState(() => _rules = list);
    } catch (_) {
      // 规则读不到就显示未命中
    }
  }

  Future<void> _saveNote() async {
    try {
      await _api.saveNote(widget.record.id, _note.text);
      if (mounted) setState(() => _noteStatus = '已保存');
    } catch (e) {
      if (mounted) setState(() => _noteStatus = '保存失败：$e');
    }
  }

  List<RewriteRule> get _matchedRules => _rules.where((r) {
        if (!r.enabled) return false;
        if (r.method != null &&
            r.method!.isNotEmpty &&
            r.method!.toUpperCase() != widget.record.method.toUpperCase()) {
          return false;
        }
        try {
          return RegExp(r.url).hasMatch(widget.record.url);
        } catch (_) {
          return false;
        }
      }).toList();

  @override
  void didUpdateWidget(covariant SessionDetail oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.record.id != widget.record.id) _tab = '总览';
  }

  List<String> get _tabs {
    final r = widget.record;
    final hasQuery = Uri.tryParse(r.url)?.queryParameters.isNotEmpty ?? false;
    final reqCookie = r.requestHeaders.keys.any((k) => k.toLowerCase() == 'cookie');
    final setCookie = r.responseHeaders.keys.any((k) => k.toLowerCase() == 'set-cookie');
    return [
      '总览',
      if (hasQuery) '参数',
      '头部',
      '数据',
      if (reqCookie) 'Cookie',
      if (setCookie) 'Set-Cookie',
      '拦截器',
      '备注',
      '原始',
    ];
  }

  @override
  Widget build(BuildContext context) {
    final r = widget.record;
    final tabs = _tabs;
    if (!tabs.contains(_tab)) _tab = tabs.first;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Container(
          height: 32,
          decoration: const BoxDecoration(
            color: MolanTheme.ink,
            border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
          ),
          child: ListView(
            scrollDirection: Axis.horizontal,
            children: [
              for (final t in tabs)
                InkWell(
                  onTap: () => setState(() => _tab = t),
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      border: Border(
                        bottom: BorderSide(
                          width: 2,
                          color: _tab == t ? MolanTheme.mint : Colors.transparent,
                        ),
                      ),
                    ),
                    child: Text(t,
                        style: TextStyle(
                          fontSize: 12,
                          color: _tab == t ? MolanTheme.text : MolanTheme.textDim,
                        )),
                  ),
                ),
            ],
          ),
        ),
        Expanded(child: _body(r)),
      ],
    );
  }

  Widget _body(CaptureRecord r) {
    switch (_tab) {
      case '参数':
        final q = Uri.tryParse(r.url)?.queryParameters ?? const {};
        return _kvList(q.entries.map((e) => MapEntry(e.key, e.value)).toList());
      case '头部':
        return _split(
          _headerTable('请求头', r.requestHeaders, r.method, r.path),
          _headerTable('响应头', r.responseHeaders, '${r.status}', r.reason),
        );
      case '数据':
        return _split(
          _bodyPane('请求体', r.requestBody, r.requestBody.mime.contains('json') ? 'json' : 'text',
              decode: _reqDecode, onDecode: (v) => setState(() => _reqDecode = v)),
          _bodyPane('响应体', r.responseBody, r.responseBody.mime.contains('json') ? 'json' : 'text',
              decode: _respDecode, onDecode: (v) => setState(() => _respDecode = v)),
        );
      case 'Cookie':
        return _kvList(_cookiePairs(r.requestHeaders['cookie'] ?? r.requestHeaders['Cookie'] ?? ''));
      case 'Set-Cookie':
        return _kvList([
          for (final e in r.responseHeaders.entries)
            if (e.key.toLowerCase() == 'set-cookie') MapEntry('Set-Cookie', e.value)
        ]);
      case '备注':
        return Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text('这条请求的备注（存到核心的 notes.json）',
                  style: TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const SizedBox(height: 8),
              Expanded(
                child: TextField(
                  controller: _note,
                  maxLines: null,
                  expands: true,
                  style: const TextStyle(fontSize: 12),
                  decoration: const InputDecoration(hintText: '写点什么，方便回头找'),
                ),
              ),
              const SizedBox(height: 8),
              Row(children: [
                FilledButton(onPressed: _saveNote, child: const Text('保存备注')),
                const SizedBox(width: 10),
                Text(_noteStatus,
                    style: const TextStyle(fontSize: 11, color: MolanTheme.mint)),
              ]),
            ],
          ),
        );
      case '拦截器':
        final matched = _matchedRules;
        return ListView(
          padding: const EdgeInsets.all(12),
          children: [
            Text(
              matched.isEmpty
                  ? '没有规则命中，这条请求直接走了上游'
                  : '命中 ${matched.length} 条规则（按顺序执行）',
              style: const TextStyle(fontSize: 12, color: MolanTheme.textDim),
            ),
            const SizedBox(height: 10),
            for (var i = 0; i < matched.length; i++)
              Container(
                margin: const EdgeInsets.only(bottom: 8),
                padding: const EdgeInsets.all(10),
                decoration: BoxDecoration(
                  color: MolanTheme.inkSoft,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: MolanTheme.inkLine),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('${i + 1}. ${matched[i].name}',
                        style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    Text('${matched[i].method ?? "ANY"}  ${matched[i].url}',
                        style: const TextStyle(
                            fontSize: 11, fontFamily: 'monospace', color: MolanTheme.textDim)),
                    const SizedBox(height: 4),
                    Text(matched[i].summary,
                        style: const TextStyle(fontSize: 11, color: MolanTheme.mint)),
                  ],
                ),
              ),
          ],
        );
      case '原始':
        return _split(
          CodeView(source: _raw(r, true), lang: 'json', maxHeight: double.infinity),
          CodeView(source: _raw(r, false), lang: 'json', maxHeight: double.infinity),
        );
      default:
        return _overview(r);
    }
  }

  Widget _split(Widget left, Widget right) => Padding(
        padding: const EdgeInsets.all(10),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: left),
            const SizedBox(width: 10),
            Expanded(child: right),
          ],
        ),
      );

  Widget _overview(CaptureRecord r) {
    final rows = <MapEntry<String, String>>[
      MapEntry('请求地址', r.url),
      MapEntry('请求方法', r.method),
      MapEntry('协议版本', r.httpVersion),
      MapEntry('响应状态', '${r.status} ${r.reason}'),
      MapEntry('服务器', r.host),
      MapEntry('TLS', r.tls ? '已加密（MITM 解密）' : '明文'),
      MapEntry('客户端', r.client),
      MapEntry('开始时间', r.startedAt),
      MapEntry('耗时', '${r.durationMs.toStringAsFixed(1)} ms'),
      MapEntry('响应大小', '${r.responseBody.size} B'),
      if (r.hasError) MapEntry('错误', r.error ?? ''),
    ];
    return _kvList(rows);
  }

  Widget _kvList(List<MapEntry<String, String>> rows) => ListView(
        padding: const EdgeInsets.all(12),
        children: [
          for (final e in rows)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(
                    width: 96,
                    child: Text(e.key,
                        style: const TextStyle(fontSize: 12, color: MolanTheme.textDim)),
                  ),
                  Expanded(
                    child: SelectableText(e.value,
                        style: const TextStyle(fontSize: 12, fontFamily: 'monospace')),
                  ),
                ],
              ),
            ),
        ],
      );

  Widget _headerTable(String title, Map<String, String> headers, String start, String tail) =>
      SizedBox(
        height: double.infinity,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Text('$title（${headers.length}）$start $tail',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            ),
            Expanded(
              child: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final e in headers.entries)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 4),
                        child: SelectableText.rich(
                          TextSpan(children: [
                            TextSpan(
                                text: '${e.key}: ',
                                style: const TextStyle(color: MolanTheme.mint, fontSize: 12)),
                            TextSpan(
                                text: e.value,
                                style: const TextStyle(color: MolanTheme.text, fontSize: 12)),
                          ]),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
      );

  Widget _bodyPane(String title, CaptureBody body, String lang,
      {required String decode, required ValueChanged<String> onDecode}) {
    final raw = body.isBase64
        ? (body.isImage ? '（图片 ${body.mime}，${body.size} B，base64 已省略）' : body.data)
        : body.data;
    final text = switch (decode) {
      'URL 解码' => bc.urlDecode(raw),
      '表单解码' => bc.formDecode(raw),
      'HTML 实体' => bc.htmlEntityDecode(raw),
      'Base64' => bc.base64Decode(raw) ?? raw,
      '全部' => bc.decodeAll(raw),
      _ => raw,
    };
    final from = body.decodedFrom;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(bottom: 6),
          child: Row(
            children: [
              Flexible(
                child: Text(
                    '$title · ${body.mime} · ${body.size} B${body.truncated ? ' · 已截断' : ''}',
                    style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              ),
              if (from != null && from.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(left: 6),
                  child: Text('已解压 $from',
                      style: const TextStyle(fontSize: 10, color: MolanTheme.mint)),
                ),
              const Spacer(),
              PopupMenuButton<String>(
                initialValue: decode,
                color: MolanTheme.inkSoft,
                tooltip: '解码方式',
                onSelected: onDecode,
                itemBuilder: (_) => [
                  for (final m in const ['原样', 'URL 解码', '表单解码', 'HTML 实体', 'Base64', '全部'])
                    PopupMenuItem(
                      value: m,
                      child: Text(m,
                          style: TextStyle(
                            fontSize: 11,
                            color: decode == m ? MolanTheme.mint : MolanTheme.text,
                          )),
                    ),
                ],
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(decode,
                        style: TextStyle(
                            fontSize: 10,
                            color: decode == '原样' ? MolanTheme.textDim : MolanTheme.mint)),
                    const Icon(Icons.arrow_drop_down, size: 14, color: MolanTheme.textDim),
                  ],
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: body.isEmpty
              ? const Center(
                  child: Text('没有数据', style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
              : CodeView(source: CodeHighlighter.pretty(text), lang: lang, maxHeight: double.infinity),
        ),
      ],
    );
  }

  String _raw(CaptureRecord r, bool request) {
    final b = StringBuffer();
    if (request) {
      b.writeln('${r.method} ${r.path} ${r.httpVersion}');
      r.requestHeaders.forEach((k, v) => b.writeln('$k: $v'));
      b.writeln();
      if (!r.requestBody.isEmpty) b.write(r.requestBody.data);
    } else {
      b.writeln('${r.httpVersion} ${r.status} ${r.reason}');
      r.responseHeaders.forEach((k, v) => b.writeln('$k: $v'));
      b.writeln();
      if (!r.responseBody.isEmpty) b.write(r.responseBody.data);
    }
    return b.toString();
  }

  List<MapEntry<String, String>> _cookiePairs(String raw) => raw
      .split(';')
      .map((s) => s.trim())
      .where((s) => s.isNotEmpty)
      .map((s) {
        final i = s.indexOf('=');
        return i < 0 ? MapEntry(s, '') : MapEntry(s.substring(0, i), s.substring(i + 1));
      })
      .toList();
}
