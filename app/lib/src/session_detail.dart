import 'package:flutter/material.dart';

import 'highlight.dart';
import 'models.dart';
import 'theme.dart';

/// 会话详情：按 Reqable 的 Tab 组织（总览 / 参数 / 头部 / 数据 / Cookie / Set-Cookie / 原始）。
class SessionDetail extends StatefulWidget {
  const SessionDetail({super.key, required this.record});

  final CaptureRecord record;

  @override
  State<SessionDetail> createState() => _SessionDetailState();
}

class _SessionDetailState extends State<SessionDetail> {
  String _tab = '总览';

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
          _bodyPane('请求体', r.requestBody, 'json'),
          _bodyPane('响应体', r.responseBody, r.responseBody.mime.contains('json') ? 'json' : 'json'),
        );
      case 'Cookie':
        return _kvList(_cookiePairs(r.requestHeaders['cookie'] ?? r.requestHeaders['Cookie'] ?? ''));
      case 'Set-Cookie':
        return _kvList([
          for (final e in r.responseHeaders.entries)
            if (e.key.toLowerCase() == 'set-cookie') MapEntry('Set-Cookie', e.value)
        ]);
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

  Widget _bodyPane(String title, CaptureBody body, String lang) {
    final text = body.isBase64
        ? (body.isImage ? '（图片 ${body.mime}，${body.size} B，base64 已省略）' : body.data)
        : body.data;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(bottom: 6),
          child: Text('$title · ${body.mime} · ${body.size} B${body.truncated ? ' · 已截断' : ''}',
              style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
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
