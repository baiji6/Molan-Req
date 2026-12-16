import 'dart:convert';

import 'package:flutter/material.dart';

import 'api.dart';
import 'models.dart';
import 'theme.dart';

/// 重写 / Mock / 断点规则列表，读写 /api/rules。
class RulesPage extends StatefulWidget {
  const RulesPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<RulesPage> createState() => _RulesPageState();
}

class _RulesPageState extends State<RulesPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<RewriteRule> _rules = [];
  String _status = '';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final body = await _api.rules();
      final list = (body['rules'] as List? ?? const [])
          .map((e) => RewriteRule.fromJson((e as Map).cast<String, dynamic>()))
          .toList();
      if (!mounted) return;
      setState(() {
        _rules
          ..clear()
          ..addAll(list);
        _status = '共 ${list.length} 条规则';
      });
    } catch (e) {
      if (mounted) setState(() => _status = '读取失败：$e');
    }
  }

  Future<void> _push(String note) async {
    try {
      final res = await _api.saveRules({'rules': _rules.map((r) => r.toJson()).toList()});
      if (!mounted) return;
      setState(() => _status = res['ok'] == true ? note : '保存失败：${res['error']}');
    } catch (e) {
      if (mounted) setState(() => _status = '保存失败：$e');
    }
  }

  Future<void> _edit([RewriteRule? rule]) async {
    final controller = TextEditingController(
      text: const JsonEncoder.withIndent('  ').convert(
        rule?.toJson() ??
            {
              'id': DateTime.now().millisecondsSinceEpoch % 100000,
              'name': '示例规则',
              'url': r'https://api\.example\.com/.*',
              'method': 'GET',
              'enabled': true,
              'action': {'type': 'mock', 'status': 200, 'content_type': 'application/json', 'body': '{"ok":true}'},
            },
      ),
    );
    final ok = await showDialog<bool>(
      context: context,
      builder: (_) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: Text(rule == null ? '新增规则' : '编辑规则',
            style: const TextStyle(fontSize: 14)),
        content: SizedBox(
          width: 560,
          height: 360,
          child: TextField(
            controller: controller,
            maxLines: null,
            expands: true,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
            decoration: const InputDecoration(
              hintText: 'action.type: mock / block / request_header / response_header / request_body / response_body / breakpoint',
            ),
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
      final r = RewriteRule.fromJson(parsed);
      setState(() {
        final i = _rules.indexWhere((x) => x.id == r.id);
        if (i >= 0) {
          _rules[i] = r;
        } else {
          _rules.add(r);
        }
      });
      await _push('已保存 ${_rules.length} 条规则');
    } catch (e) {
      setState(() => _status = 'JSON 不合法：$e');
    }
  }

  Future<void> _remove(RewriteRule r) async {
    setState(() => _rules.removeWhere((x) => x.id == r.id));
    await _push('已删除，剩 ${_rules.length} 条');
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
              const Text('重写规则', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              const SizedBox(width: 10),
              Text(_status, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const Spacer(),
              TextButton.icon(
                onPressed: _load,
                icon: const Icon(Icons.refresh, size: 15),
                label: const Text('刷新', style: TextStyle(fontSize: 12)),
              ),
              const SizedBox(width: 6),
              FilledButton.icon(
                onPressed: () => _edit(),
                icon: const Icon(Icons.add, size: 15),
                label: const Text('新增', style: TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          child: _rules.isEmpty
              ? const Center(
                  child: Text('还没有规则，点「新增」写一条',
                      style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
              : ListView.separated(
                  itemCount: _rules.length,
                  separatorBuilder: (_, __) => const Divider(height: 1, color: MolanTheme.inkLine),
                  itemBuilder: (_, i) {
                    final r = _rules[i];
                    return ListTile(
                      dense: true,
                      title: Text('${r.name}  ',
                          style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
                      subtitle: Text('${r.method ?? "ANY"}  ${r.url}  →  ${r.summary}',
                          style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Switch(
                            value: r.enabled,
                            onChanged: (v) async {
                              setState(() => _rules[i] = r.copyWith(enabled: v));
                              await _push(v ? '已启用 ${r.name}' : '已停用 ${r.name}');
                            },
                          ),
                          IconButton(
                            tooltip: '编辑',
                            onPressed: () => _edit(r),
                            icon: const Icon(Icons.edit_outlined, size: 16),
                          ),
                          IconButton(
                            tooltip: '删除',
                            onPressed: () => _remove(r),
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
