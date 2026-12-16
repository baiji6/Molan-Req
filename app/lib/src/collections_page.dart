import 'dart:convert';

import 'package:flutter/material.dart';

import 'api.dart';
import 'theme.dart';

/// API 集合：把请求按集合存进核心（collections.json），可复制成 curl。
class CollectionsPage extends StatefulWidget {
  const CollectionsPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<CollectionsPage> createState() => _CollectionsPageState();
}

class _CollectionsPageState extends State<CollectionsPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<Map<String, dynamic>> _collections = [];
  String _status = '';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final body = await _api.collections();
      final list = (body['collections'] as List? ?? const [])
          .map((e) => (e as Map).cast<String, dynamic>())
          .toList();
      if (!mounted) return;
      setState(() {
        _collections
          ..clear()
          ..addAll(list);
        _status = '${list.length} 个集合';
      });
    } catch (e) {
      if (mounted) setState(() => _status = '读取失败：$e');
    }
  }

  Future<void> _save() async {
    try {
      final res = await _api.saveCollections({'collections': _collections});
      if (mounted) {
        setState(() => _status = res['ok'] == true ? '已保存' : '保存失败：${res['error']}');
      }
    } catch (e) {
      if (mounted) setState(() => _status = '保存失败：$e');
    }
  }

  Future<void> _add() async {
    final controller = TextEditingController(
      text: const JsonEncoder.withIndent('  ').convert({
        'id': DateTime.now().millisecondsSinceEpoch % 100000,
        'name': '新集合',
        'requests': [
          {
            'method': 'GET',
            'url': 'https://reqable.com/',
            'headers': [
              ['Accept', 'application/json']
            ],
            'body': '',
          }
        ],
      }),
    );
    final ok = await showDialog<bool>(
      context: context,
      builder: (_) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('新增集合', style: TextStyle(fontSize: 14)),
        content: SizedBox(
          width: 520,
          height: 320,
          child: TextField(
            controller: controller,
            maxLines: null,
            expands: true,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('取消')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('保存')),
        ],
      ),
    );
    if (ok != true) return;
    try {
      final parsed = jsonDecode(controller.text) as Map<String, dynamic>;
      setState(() => _collections.add(parsed));
      await _save();
    } catch (e) {
      setState(() => _status = 'JSON 不合法：$e');
    }
  }

  String _curl(Map<String, dynamic> req) {
    final method = '${req['method'] ?? 'GET'}';
    final url = '${req['url'] ?? ''}';
    final headers = (req['headers'] as List? ?? const []);
    final body = '${req['body'] ?? ''}';
    final b = StringBuffer('curl -X $method \'$url\'');
    for (final h in headers) {
      if (h is List && h.length >= 2) {
        b.write(' \\\n  -H \'${h[0]}: ${h[1]}\'');
      }
    }
    if (body.isNotEmpty) b.write(' \\\n  --data-raw \'$body\'');
    return b.toString();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Container(
          height: 36,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: const BoxDecoration(
            border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
          ),
          child: Row(
            children: [
              const Text('API 集合', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              const SizedBox(width: 10),
              Text(_status, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const Spacer(),
              TextButton.icon(
                onPressed: _add,
                icon: const Icon(Icons.add, size: 15),
                label: const Text('新增集合', style: TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          child: _collections.isEmpty
              ? const Center(
                  child: Text('还没有集合，点「新增集合」写一个',
                      style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
              : ListView(
                  padding: const EdgeInsets.all(8),
                  children: [
                    for (final c in _collections)
                      ExpansionTile(
                        title: Text('${c['name']}',
                            style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
                        subtitle: Text('${(c['requests'] as List?)?.length ?? 0} 个请求',
                            style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
                        children: [
                          for (final r in (c['requests'] as List? ?? const []))
                            ListTile(
                              dense: true,
                              title: Text('${(r as Map)['method']} ${r['url']}',
                                  style: const TextStyle(fontSize: 12),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis),
                              trailing: IconButton(
                                tooltip: '复制 curl',
                                icon: const Icon(Icons.copy_all_outlined, size: 16),
                                onPressed: () {
                                  final text = _curl(r.cast<String, dynamic>());
                                  showDialog<void>(
                                    context: context,
                                    builder: (_) => AlertDialog(
                                      backgroundColor: MolanTheme.inkSoft,
                                      title: const Text('curl', style: TextStyle(fontSize: 14)),
                                      content: SelectableText(text,
                                          style: const TextStyle(
                                              fontFamily: 'monospace', fontSize: 11)),
                                      actions: [
                                        TextButton(
                                            onPressed: () => Navigator.pop(context),
                                            child: const Text('关闭')),
                                      ],
                                    ),
                                  );
                                },
                              ),
                            ),
                        ],
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}
