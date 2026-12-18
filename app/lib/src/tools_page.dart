import 'package:flutter/material.dart';

import 'api.dart';
import 'highlight.dart';
import 'theme.dart';

class _ToolOp {
  const _ToolOp(this.id, this.label, {this.needsMode = true, this.extra = const []});
  final String id;
  final String label;
  final bool needsMode;
  final List<String> extra;
}

const _ops = <_ToolOp>[
  _ToolOp('base64', 'Base64'),
  _ToolOp('hex', 'Hex'),
  _ToolOp('url', 'URL 编码'),
  _ToolOp('html', 'HTML 实体'),
  _ToolOp('hash', 'Hash', needsMode: false, extra: ['md5', 'sha1', 'sha256', 'sha512']),
  _ToolOp('aes', 'AES', needsMode: false),
  _ToolOp('uuid', 'UUID', needsMode: false),
  _ToolOp('timestamp', '时间戳', needsMode: false),
  _ToolOp('jwt', 'JWT', needsMode: false),
  // 核心进程内自带的 JS / Python 解释器，当工具用
  _ToolOp('script', '脚本 JS/Python', needsMode: false),
];

/// 编解码 / 解密工具页，布局参考 Reqable 的转换面板。
class ToolsPage extends StatefulWidget {
  const ToolsPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<ToolsPage> createState() => _ToolsPageState();
}

class _ToolsPageState extends State<ToolsPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final _input = TextEditingController(text: 'hello 墨澜');
  final _key = TextEditingController(
      text: '000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f');
  final _iv = TextEditingController(text: '0f0e0d0c0b0a09080706050403020100');

  String _op = 'base64';
  String _lang = 'js';
  String _engine = '';
  final _code = TextEditingController(text: _sampleJs);
  String _mode = 'encode';
  String _algo = 'sha256';
  String _cipher = 'cbc';
  String _output = '';
  String _error = '';
  bool _busy = false;

  static const _sampleJs = 'function handle(ctx) {\n'
      '  // ctx 是这条记录的 JSON 快照，返回什么就改什么\n'
      '  return { url: ctx.url + "&from=script" };\n'
      '}';
  static const _samplePy = 'def handle(ctx):\n'
      '    # ctx 是这条记录的 JSON 快照，返回什么就改什么\n'
      '    return {"from": "script"}\n';

  _ToolOp get _current => _ops.firstWhere((o) => o.id == _op);

  Future<void> _run() async {
    setState(() {
      _busy = true;
      _error = '';
    });
    final body = <String, dynamic>{'op': _op};
    if (_current.needsMode) body['mode'] = _mode;
    if (_op == 'hash') body['algo'] = _algo;
    if (_op == 'aes') {
      body['mode'] = _mode == 'decode' ? 'decrypt' : 'encrypt';
      body['cipher'] = _cipher;
      body['key'] = _key.text.trim();
      if (_cipher == 'cbc') body['iv'] = _iv.text.trim();
      body['text'] = _input.text;
      if (_mode == 'decode') body['inputBase64'] = true;
    } else {
      body['text'] = _input.text;
    }
    if (_op == 'script') {
      try {
        final res = await _api.script(_lang, _code.text, _input.text);
        setState(() {
          if (res['ok'] == true) {
            _output = (res['output'] as String?)?.trim() ?? '';
            if (_output.isEmpty) _output = '（脚本没有返回值，相当于没改）';
            _engine = '${res['engine']} · ${res['durationMs']}ms';
          } else {
            _error = (res['error'] ?? '执行失败').toString();
          }
        });
      } catch (e) {
        setState(() => _error = '调用失败：$e');
      } finally {
        setState(() => _busy = false);
      }
      return;
    }
    try {
      final res = await _api.tool(body);
      setState(() {
        if (res['ok'] == true) {
          _output = (res['text'] ?? res['hex'] ?? res['base64'] ?? res['rfc3339'] ?? res).toString();
          if (res['uuid'] != null) _output = (res['list'] as List).join('\n');
          if (_op == 'jwt') _output = CodeHighlighter.pretty('${res['payload']}');
          if (_op == 'timestamp') {
            _output = '秒: ${res['seconds']}\n毫秒: ${res['milliseconds']}\nRFC3339: ${res['rfc3339']}';
          }
        } else {
          _error = (res['error'] ?? '失败').toString();
        }
      });
    } catch (e) {
      setState(() => _error = '调用失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // 手机屏放不下一行（工具 + 下拉 + 编码/解码 + 执行 会溢出去被裁），
          // 改成 Wrap：宽屏一行排下，窄屏自动换行，谁也不挤谁。
          Wrap(
            spacing: 12,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              const Text('工具', style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600)),
              DropdownButton<String>(
                value: _op,
                items: _ops
                    .map((o) => DropdownMenuItem(value: o.id, child: Text(o.label)))
                    .toList(),
                onChanged: (v) => setState(() => _op = v ?? 'base64'),
              ),
              if (_current.needsMode) ...[
                const SizedBox(width: 12),
                SegmentedButton<String>(
                  segments: const [
                    ButtonSegment(value: 'encode', label: Text('编码')),
                    ButtonSegment(value: 'decode', label: Text('解码')),
                  ],
                  selected: {_mode},
                  onSelectionChanged: (s) => setState(() => _mode = s.first),
                ),
              ],
              if (_op == 'hash') ...[
                const SizedBox(width: 12),
                DropdownButton<String>(
                  value: _algo,
                  items: _current.extra
                      .map((a) => DropdownMenuItem(value: a, child: Text(a)))
                      .toList(),
                  onChanged: (v) => setState(() => _algo = v ?? 'sha256'),
                ),
              ],
              if (_op == 'aes') ...[
                const SizedBox(width: 12),
                DropdownButton<String>(
                  value: _cipher,
                  items: const [
                    DropdownMenuItem(value: 'cbc', child: Text('AES-CBC')),
                    DropdownMenuItem(value: 'ecb', child: Text('AES-ECB')),
                  ],
                  onChanged: (v) => setState(() => _cipher = v ?? 'cbc'),
                ),
              ],
              if (_op == 'script') ...[
                const SizedBox(width: 12),
                SegmentedButton<String>(
                  segments: const [
                    ButtonSegment(value: 'js', label: Text('JS')),
                    ButtonSegment(value: 'py', label: Text('Python')),
                  ],
                  selected: {_lang},
                  onSelectionChanged: (s) => setState(() {
                    _lang = s.first;
                    _code.text = _lang == 'js' ? _sampleJs : _samplePy;
                    _engine = '';
                  }),
                ),
              ],
              FilledButton.icon(
                onPressed: _busy ? null : _run,
                icon: const Icon(Icons.play_arrow, size: 18),
                label: Text(_busy ? '计算中…' : '执行'),
              ),
            ],
          ),
          const SizedBox(height: 12),
          if (_op == 'script')
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(
                    height: 160,
                    child: TextField(
                      controller: _code,
                      maxLines: null,
                      expands: true,
                      textAlignVertical: TextAlignVertical.top,
                      style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                      decoration: const InputDecoration(
                        hintText: 'function handle(ctx) { return {...} }',
                      ),
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.only(top: 6),
                    child: Text(
                      _engine.isEmpty
                          ? '脚本在核心进程内跑，拿不到文件系统和网络，只能读上下文改这一条记录'
                          : _engine,
                      style: const TextStyle(fontSize: 11, color: MolanTheme.textDim),
                    ),
                  ),
                ],
              ),
            ),
          if (_op == 'aes')
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: Row(
                children: [
                  Expanded(child: _field('Key (hex)', _key)),
                  const SizedBox(width: 10),
                  if (_cipher == 'cbc') Expanded(child: _field('IV (hex)', _iv)),
                ],
              ),
            ),
          Expanded(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('输入', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
                      const SizedBox(height: 6),
                      Expanded(
                        child: TextField(
                          controller: _input,
                          maxLines: null,
                          expands: true,
                          textAlignVertical: TextAlignVertical.top,
                          style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                          decoration: const InputDecoration(hintText: '粘贴要处理的文本'),
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('输出', style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
                      const SizedBox(height: 6),
                      Expanded(
                        child: _error.isNotEmpty
                            ? Container(
                                padding: const EdgeInsets.all(12),
                                decoration: BoxDecoration(
                                  color: const Color(0xFF3A1C22),
                                  borderRadius: BorderRadius.circular(8),
                                ),
                                child: SelectableText(_error,
                                    style: const TextStyle(color: Color(0xFFFF9AA8), fontSize: 12)),
                              )
                            : CodeView(source: _output, lang: 'json', maxHeight: double.infinity),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _field(String label, TextEditingController c) => TextField(
        controller: c,
        style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
        decoration: InputDecoration(labelText: label),
      );
}
