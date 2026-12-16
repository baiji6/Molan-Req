import 'package:flutter/material.dart';

import 'api.dart';
import 'models.dart';
import 'session_detail.dart';
import 'theme.dart';

/// 历史记录：把核心里的全部记录列出来，右侧看详情。
class HistoryPage extends StatefulWidget {
  const HistoryPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<HistoryPage> createState() => _HistoryPageState();
}

class _HistoryPageState extends State<HistoryPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<CaptureRecord> _records = [];
  CaptureRecord? _selected;
  String _status = '';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final body = await _api.allRecords(limit: 500);
      final list = (body['records'] as List? ?? const [])
          .map((e) => CaptureRecord.fromJson((e as Map).cast<String, dynamic>()))
          .toList()
          .reversed
          .toList();
      if (!mounted) return;
      setState(() {
        _records
          ..clear()
          ..addAll(list);
        _status = '${list.length} 条记录';
      });
    } catch (e) {
      if (mounted) setState(() => _status = '读取失败：$e');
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
              const Text('历史记录', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              const SizedBox(width: 10),
              Text(_status, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const Spacer(),
              TextButton.icon(
                onPressed: _load,
                icon: const Icon(Icons.refresh, size: 15),
                label: const Text('刷新', style: TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          child: Row(
            children: [
              Expanded(
                flex: _selected == null ? 1 : 5,
                child: _records.isEmpty
                    ? const Center(
                        child: Text('还没有记录',
                            style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
                    : ListView.builder(
                        itemCount: _records.length,
                        itemBuilder: (_, i) {
                          final r = _records[i];
                          return InkWell(
                            onTap: () => setState(() => _selected = r),
                            child: Container(
                              height: 30,
                              padding: const EdgeInsets.symmetric(horizontal: 10),
                              color: _selected?.id == r.id
                                  ? MolanTheme.mint.withValues(alpha: 0.10)
                                  : Colors.transparent,
                              child: Row(
                                children: [
                                  SizedBox(
                                      width: 56,
                                      child: Text(r.method,
                                          style: const TextStyle(fontSize: 11))),
                                  SizedBox(
                                      width: 42,
                                      child: Text('${r.status}',
                                          style: const TextStyle(
                                              fontSize: 11, color: MolanTheme.textDim))),
                                  Expanded(
                                    child: Text(r.url,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: const TextStyle(fontSize: 11)),
                                  ),
                                  Text(r.startedAt,
                                      style: const TextStyle(
                                          fontSize: 10, color: MolanTheme.textDim)),
                                ],
                              ),
                            ),
                          );
                        },
                      ),
              ),
              if (_selected != null) ...[
                const VerticalDivider(width: 1),
                Expanded(flex: 6, child: SessionDetail(record: _selected!)),
              ],
            ],
          ),
        ),
      ],
    );
  }
}
