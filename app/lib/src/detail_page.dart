import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'models.dart';

class DetailPage extends StatelessWidget {
  const DetailPage({super.key, required this.record});

  final CaptureRecord record;

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 4,
      child: Scaffold(
        appBar: AppBar(
          title: Text('${record.method} ${record.host}',
              style: const TextStyle(fontSize: 16)),
          bottom: const TabBar(
            tabs: [
              Tab(text: '概览'),
              Tab(text: '请求'),
              Tab(text: '响应'),
              Tab(text: '时间线'),
            ],
          ),
        ),
        body: TabBarView(
          children: [
            _overview(),
            _bodyPane(record.requestHeaders, record.requestBody),
            _bodyPane(record.responseHeaders, record.responseBody),
            _timeline(),
          ],
        ),
      ),
    );
  }

  Widget _overview() {
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        _kv('URL', record.url),
        _kv('状态', '${record.status} ${record.reason}'),
        _kv('HTTP', record.httpVersion),
        _kv('耗时', '${record.durationMs.toStringAsFixed(1)} ms'),
        _kv('响应体', '${record.sizeLabel}（${record.responseBody.mime.isEmpty ? "未知类型" : record.responseBody.mime}）'),
        _kv('客户端', record.client),
        _kv('开始时间', record.startedAt),
        if (record.hasError) _kv('错误', record.error!),
      ],
    );
  }

  Widget _kv(String k, String v) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 88,
              child: Text(k, style: const TextStyle(color: Colors.grey)),
            ),
            Expanded(child: SelectableText(v)),
          ],
        ),
      );

  Widget _bodyPane(Map<String, String> headers, CaptureBody body) {
    final chunks = <Widget>[
      _section('Headers'),
      ...headers.entries
          .map((e) => SelectableText('${e.key}: ${e.value}',
              style: const TextStyle(fontFamily: 'monospace', fontSize: 12))),
      if (body.truncated)
        const Padding(
          padding: EdgeInsets.only(top: 8),
          child: Text('（body 已截断，仅保留前一段）',
              style: TextStyle(color: Colors.orange)),
        ),
    ];

    if (body.isEmpty) {
      chunks.add(const Padding(
        padding: EdgeInsets.only(top: 12),
        child: Text('（无 body）', style: TextStyle(color: Colors.grey)),
      ));
    } else if (body.isImage && body.isBase64) {
      chunks.add(_section('图片预览'));
      chunks.add(Padding(
        padding: const EdgeInsets.all(8),
        child: Image.memory(
          Uint8List.fromList(base64Decode(body.data)),
          errorBuilder: (_, __, ___) => const Text('图片解码失败'),
        ),
      ));
    } else if (!body.isBase64) {
      chunks.add(_section('Body'));
      final text = _pretty(body.data, body.mime);
      chunks.add(Container(
        width: double.infinity,
        padding: const EdgeInsets.all(12),
        color: Colors.black12,
        child: SelectableText(text,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
      ));
    } else {
      chunks.add(_section('Body（base64，前 512 字节）'));
      chunks.add(SelectableText(body.data.substring(0, body.data.length.clamp(0, 512)),
          style: const TextStyle(fontFamily: 'monospace', fontSize: 12)));
    }
    return ListView(padding: const EdgeInsets.all(16), children: chunks);
  }

  Widget _section(String t) => Padding(
        padding: const EdgeInsets.only(top: 16, bottom: 8),
        child: Text(t, style: const TextStyle(fontWeight: FontWeight.bold)),
      );

  Widget _timeline() {
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        _kv('发起', record.startedAt),
        _kv('总耗时', '${record.durationMs.toStringAsFixed(1)} ms'),
        _kv('连接', record.tls ? 'TLS（已解密）' : '明文 HTTP'),
        _kv('记录 ID', '#${record.id}'),
      ],
    );
  }

  String _pretty(String text, String mime) {
    if (!mime.contains('json')) return text;
    try {
      return const JsonEncoder.withIndent('  ').convert(jsonDecode(text));
    } catch (_) {
      return text;
    }
  }
}
