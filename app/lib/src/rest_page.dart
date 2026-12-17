import 'package:flutter/material.dart';

import 'api.dart';
import 'highlight.dart';
import 'theme.dart';

/// REST API 调试页：方法 + URL + 参数/头部/请求体，发送后看响应。
class RestPage extends StatefulWidget {
  const RestPage({super.key, this.api, this.initial});

  final CoreApi? api;
  final Map<String, dynamic>? initial;

  @override
  State<RestPage> createState() => _RestPageState();
}

class _RestPageState extends State<RestPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final _url = TextEditingController(text: 'https://reqable.com/');
  final _params = TextEditingController();
  final _headers = TextEditingController(text: 'Accept: application/json');
  final _body = TextEditingController();

  final Map<String, String> _vars = {};
  String _method = 'GET';
  bool _busy = false;
  String _error = '';
  Map<String, dynamic> _resp = const {};

  @override
  void initState() {
    super.initState();
    _loadEnv();
    final init = widget.initial;
    if (init != null) {
      _method = (init['method'] as String?) ?? 'GET';
      _url.text = (init['url'] as String?) ?? _url.text;
      final body = init['body'];
      if (body is String) _body.text = body;
      final headers = init['headers'];
      if (headers is List) {
        _headers.text = headers
            .whereType<List>()
            .map((h) => '${h[0]}: ${h.length > 1 ? h[1] : ''}')
            .join('\n');
      }
    }
  }

  @override
  void dispose() {
    _url.dispose();
    _params.dispose();
    _headers.dispose();
    _body.dispose();
    super.dispose();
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

  List<(String, String)> _parseKv(String raw, {String sep = ':'}) {
    final out = <(String, String)>[];
    for (final line in raw.split('\n')) {
      final t = line.trim();
      if (t.isEmpty || t.startsWith('#')) continue;
      final i = t.indexOf(sep);
      if (i < 0) continue;
      out.add((t.substring(0, i).trim(), t.substring(i + 1).trim()));
    }
    return out;
  }

  String _composeUrl() {
    final base = _subst(_url.text.trim());
    final pairs = _parseKv(_params.text, sep: '=');
    if (pairs.isEmpty) return base;
    final q = pairs.map((p) => '${Uri.encodeQueryComponent(p.$1)}=${Uri.encodeQueryComponent(p.$2)}').join('&');
    return base.contains('?') ? '$base&$q' : '$base?$q';
  }

  Future<void> _send() async {
    setState(() {
      _busy = true;
      _error = '';
      _resp = const {};
    });
    try {
      final res = await _api.send({
        'method': _method,
        'url': _composeUrl(),
        'headers': [
          for (final h in _parseKv(_headers.text)) [h.$1, _subst(h.$2)]
        ],
        'body': _subst(_body.text),
      });
      if (!mounted) return;
      setState(() {
        if (res['ok'] == true) {
          _resp = res;
        } else {
          _error = (res['error'] ?? '发送失败').toString();
        }
      });
    } catch (e) {
      if (mounted) setState(() => _error = '调用核心失败：$e');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Container(
          padding: const EdgeInsets.all(10),
          decoration: const BoxDecoration(
            border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
          ),
          child: Row(
            children: [
              DropdownButton<String>(
                value: _method,
                style: const TextStyle(fontSize: 12, color: MolanTheme.text),
                items: const ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD']
                    .map((m) => DropdownMenuItem(value: m, child: Text(m)))
                    .toList(),
                onChanged: (v) => setState(() => _method = v ?? 'GET'),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: TextField(
                  controller: _url,
                  style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                  decoration: const InputDecoration(hintText: 'https://api.example.com/v1/users'),
                ),
              ),
              const SizedBox(width: 8),
              FilledButton.icon(
                onPressed: _busy ? null : _send,
                icon: const Icon(Icons.send, size: 15),
                label: Text(_busy ? '发送中…' : '发送', style: const TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          // 宽屏左右分栏，窄屏（手机）切成「请求 / 响应」两个页签，避免两栏都挤在半屏里
          child: LayoutBuilder(
            builder: (context, c) {
              if (c.maxWidth >= 720) {
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: _requestPane()),
                    const VerticalDivider(width: 1),
                    Expanded(child: _responsePane()),
                  ],
                );
              }
              return DefaultTabController(
                length: 2,
                child: Column(
                  children: [
                    const TabBar(
                      labelColor: MolanTheme.mint,
                      unselectedLabelColor: MolanTheme.textDim,
                      indicatorColor: MolanTheme.mint,
                      labelStyle: TextStyle(fontSize: 12),
                      tabs: [Tab(text: '请求'), Tab(text: '响应')],
                    ),
                    Expanded(
                      child: TabBarView(
                        children: [_requestPane(), _responsePane()],
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  Widget _requestPane() => ListView(
        padding: const EdgeInsets.all(10),
        children: [
          _label('查询参数（每行 key=value，可用 {{变量}}）'),
          _field(_params, 3, 'page=1\nsize=20'),
          const SizedBox(height: 10),
          _label('请求头（每行 Key: Value）'),
          _field(_headers, 3, 'Content-Type: application/json'),
          const SizedBox(height: 10),
          _label('请求体'),
          _field(_body, 4, '{"name":"molan"}'),
          if (_vars.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text('可用环境变量：${_vars.keys.join("、")}',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            ),
        ],
      );

  Widget _responsePane() => ListView(
        padding: const EdgeInsets.all(10),
        children: [
          if (_error.isNotEmpty)
            Text(_error, style: const TextStyle(fontSize: 12, color: Color(0xFFFF9AA8)))
          else if (_resp.isEmpty)
            const Text('点「发送」看响应',
                style: TextStyle(fontSize: 12, color: MolanTheme.textDim))
          else ...[
            Text(
              '${_resp['status']} · ${(_resp['durationMs'] as num?)?.toStringAsFixed(0) ?? '-'} ms · ${_resp['mime']}',
              style: const TextStyle(fontSize: 12, color: MolanTheme.mint),
            ),
            const SizedBox(height: 8),
            CodeView(
              source: ((_resp['headers'] as List?) ?? const [])
                  .whereType<List>()
                  .map((h) => '${h[0]}: ${h.length > 1 ? h[1] : ''}')
                  .join('\n'),
              lang: 'text',
              maxHeight: 140,
            ),
            const SizedBox(height: 8),
            CodeView(
              source: CodeHighlighter.pretty('${_resp['body'] ?? ''}'),
              lang: 'json',
              maxHeight: double.infinity,
            ),
          ],
        ],
      );

  Widget _label(String text) => Padding(
        padding: const EdgeInsets.only(bottom: 4),
        child: Text(text, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
      );

  Widget _field(TextEditingController c, int lines, String hint) => TextField(
        controller: c,
        maxLines: lines,
        style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
        decoration: InputDecoration(hintText: hint, hintStyle: const TextStyle(fontSize: 11)),
      );
}
