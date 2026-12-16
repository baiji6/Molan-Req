import 'package:flutter/material.dart';

import 'api.dart';
import 'theme.dart';

/// 环境变量：键值表，REST 页面用 {{key}} 引用。
class EnvPage extends StatefulWidget {
  const EnvPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<EnvPage> createState() => _EnvPageState();
}

class _EnvPageState extends State<EnvPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<Map<String, dynamic>> _items = [];
  String _status = '';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final body = await _api.env();
      final list = (body['variables'] as List? ?? const [])
          .map((e) => (e as Map).cast<String, dynamic>())
          .toList();
      if (!mounted) return;
      setState(() {
        _items
          ..clear()
          ..addAll(list);
        _status = '${list.length} 个变量';
      });
    } catch (e) {
      if (mounted) setState(() => _status = '读取失败：$e');
    }
  }

  Future<void> _save() async {
    try {
      final res = await _api.saveEnv({'variables': _items});
      if (mounted) {
        setState(() => _status = res['ok'] == true ? '已保存 ${_items.length} 个变量' : '保存失败');
      }
    } catch (e) {
      if (mounted) setState(() => _status = '保存失败：$e');
    }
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
              const Text('环境变量', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              const SizedBox(width: 10),
              Text(_status, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const Spacer(),
              TextButton.icon(
                onPressed: () => setState(
                    () => _items.add({'key': '', 'value': '', 'enabled': true})),
                icon: const Icon(Icons.add, size: 15),
                label: const Text('新增', style: TextStyle(fontSize: 12)),
              ),
              const SizedBox(width: 6),
              FilledButton(
                onPressed: _save,
                child: const Text('保存', style: TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          child: ListView.builder(
            itemCount: _items.length,
            itemBuilder: (_, i) {
              final it = _items[i];
              return Padding(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                child: Row(
                  children: [
                    SizedBox(
                      width: 200,
                      child: TextField(
                        controller: TextEditingController(text: '${it['key']}'),
                        style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                        decoration: const InputDecoration(hintText: 'key'),
                        onChanged: (v) => it['key'] = v,
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: TextField(
                        controller: TextEditingController(text: '${it['value']}'),
                        style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                        decoration: const InputDecoration(hintText: 'value'),
                        onChanged: (v) => it['value'] = v,
                      ),
                    ),
                    Switch(
                      value: it['enabled'] != false,
                      onChanged: (v) => setState(() => it['enabled'] = v),
                    ),
                    IconButton(
                      onPressed: () => setState(() => _items.removeAt(i)),
                      icon: const Icon(Icons.delete_outline, size: 16),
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
}
