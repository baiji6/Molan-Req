import 'dart:async';

import 'package:flutter/material.dart';

import '../api.dart';
import '../models.dart';
import '../theme.dart';
import 'mobile_detail.dart';

/// 手机版抓包页：搜索 + 三个筛选 + 单列列表，点一条进全屏详情。
class MobileWorkbench extends StatefulWidget {
  const MobileWorkbench({
    super.key,
    required this.api,
    required this.query,
    required this.online,
    required this.onSearch,
    this.onOpenSettings,
  });

  final CoreApi api;
  final String query;
  final bool online;
  final ValueChanged<String> onSearch;
  final VoidCallback? onOpenSettings;

  @override
  State<MobileWorkbench> createState() => _MobileWorkbenchState();
}

class _MobileWorkbenchState extends State<MobileWorkbench> {
  final List<CaptureRecord> _records = [];
  Timer? _timer;
  int _latest = 0;
  String _filter = '全部';
  String _error = '';

  @override
  void initState() {
    super.initState();
    _tick();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _tick());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _tick() async {
    if (!widget.online) return;
    try {
      final page = await widget.api.fetch(since: _latest);
      if (!mounted) return;
      setState(() {
        if (page.records.isNotEmpty) {
          _records.insertAll(0, page.records.reversed);
          _latest = page.latest;
        }
        _error = '';
      });
    } catch (e) {
      if (mounted) setState(() => _error = '$e');
    }
  }

  List<CaptureRecord> get _visible {
    final q = widget.query.trim().toLowerCase();
    Iterable<CaptureRecord> list = _records;
    if (q.isNotEmpty) {
      list = list.where((r) =>
          r.url.toLowerCase().contains(q) || r.method.toLowerCase().contains(q));
    }
    switch (_filter) {
      case '仅错误':
        return list.where((r) => r.hasError || r.status >= 400).toList();
      case '慢请求':
        return list.where((r) => r.durationMs > 1000).toList();
      default:
        return list.toList();
    }
  }

  @override
  Widget build(BuildContext context) {
    final list = _visible;
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 8, 10, 4),
          child: TextField(
            onChanged: widget.onSearch,
            style: const TextStyle(fontSize: 12),
            decoration: const InputDecoration(
              hintText: '按地址、方法筛选',
              prefixIcon: Icon(Icons.search, size: 16),
              contentPadding: EdgeInsets.symmetric(vertical: 8),
            ),
          ),
        ),
        SizedBox(
          height: 38,
          child: ListView(
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.symmetric(horizontal: 10),
            children: [
              for (final f in const ['全部', '仅错误', '慢请求'])
                Padding(
                  padding: const EdgeInsets.only(right: 6),
                  child: ChoiceChip(
                    label: Text(f, style: const TextStyle(fontSize: 11)),
                    selected: _filter == f,
                    onSelected: (_) => setState(() => _filter = f),
                    visualDensity: VisualDensity.compact,
                    selectedColor: MolanTheme.mint.withValues(alpha: 0.2),
                    backgroundColor: MolanTheme.inkSoft,
                    side: const BorderSide(color: MolanTheme.inkLine),
                    labelStyle: TextStyle(
                        fontSize: 11,
                        color: _filter == f ? MolanTheme.mint : MolanTheme.textDim),
                    showCheckmark: false,
                  ),
                ),
              Padding(
                padding: const EdgeInsets.only(left: 4),
                child: Center(
                  child: Text('${list.length} 条',
                      style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
                ),
              ),
            ],
          ),
        ),
        if (!widget.online)
          Container(
            width: double.infinity,
            color: const Color(0xFF3A1C22),
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            child: Row(
              children: [
                const Icon(Icons.wifi_off, size: 14, color: MolanTheme.danger),
                const SizedBox(width: 6),
                const Expanded(
                  child: Text('核心没连上，抓不到流量',
                      style: TextStyle(fontSize: 11, color: MolanTheme.danger)),
                ),
                if (widget.onOpenSettings != null)
                  TextButton(
                    onPressed: widget.onOpenSettings,
                    child: const Text('去看', style: TextStyle(fontSize: 11)),
                  ),
              ],
            ),
          ),
        Expanded(
          child: list.isEmpty
              ? Center(
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      const Icon(Icons.inbox_outlined, size: 34, color: MolanTheme.textDim),
                      const SizedBox(height: 8),
                      Text(_error.isEmpty ? '还没有抓到流量' : '拉取失败：$_error',
                          style:
                              const TextStyle(fontSize: 12, color: MolanTheme.textDim)),
                    ],
                  ),
                )
              : RefreshIndicator(
                  onRefresh: _tick,
                  color: MolanTheme.mint,
                  child: ListView.separated(
                    itemCount: list.length,
                    separatorBuilder: (_, __) =>
                        const Divider(height: 1, color: MolanTheme.inkLine),
                    itemBuilder: (_, i) => _tile(list[i]),
                  ),
                ),
        ),
      ],
    );
  }

  Widget _tile(CaptureRecord r) {
    return InkWell(
      onTap: () => Navigator.of(context).push(MaterialPageRoute<void>(
        builder: (_) => MobileDetail(record: r, api: widget.api),
      )),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Text(r.method,
                    style: TextStyle(
                        fontSize: 11,
                        fontWeight: FontWeight.w700,
                        color: _methodColor(r.method))),
                const SizedBox(width: 8),
                Expanded(
                  child: Text('${r.host}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 12)),
                ),
                const SizedBox(width: 6),
                Text('${r.status}',
                    style: TextStyle(fontSize: 11, color: _statusColor(r.status))),
              ],
            ),
            const SizedBox(height: 3),
            Row(
              children: [
                Expanded(
                  child: Text(r.url,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 10, color: MolanTheme.textDim)),
                ),
                const SizedBox(width: 8),
                Text('${r.durationMs.toStringAsFixed(0)}ms · ${r.sizeLabel}',
                    style: const TextStyle(fontSize: 10, color: MolanTheme.textDim)),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Color _methodColor(String m) {
    switch (m.toUpperCase()) {
      case 'GET':
        return const Color(0xFF7CD4A2);
      case 'POST':
        return const Color(0xFFF0B878);
      case 'PUT':
      case 'PATCH':
        return const Color(0xFF8FD6FF);
      case 'DELETE':
        return MolanTheme.danger;
      default:
        return MolanTheme.text;
    }
  }

  Color _statusColor(int s) {
    if (s == 0) return MolanTheme.textDim;
    if (s < 300) return const Color(0xFF7CD4A2);
    if (s < 400) return const Color(0xFF8FD6FF);
    return MolanTheme.danger;
  }
}
