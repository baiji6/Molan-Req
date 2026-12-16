import 'dart:async';

import 'package:flutter/material.dart';

import 'api.dart';
import 'filter.dart';
import 'models.dart';
import 'session_detail.dart';
import 'theme.dart';

const _colStyle =
    TextStyle(fontSize: 11, color: MolanTheme.textDim, fontWeight: FontWeight.w500);

/// 工作台：上半是筛选条，下面是「请求列表 + 会话详情」的分栏，布局对齐 Reqable。
class WorkbenchPage extends StatefulWidget {
  const WorkbenchPage({
    super.key,
    this.api,
    this.query = '',
    this.paused = false,
    this.onStats,
  });

  final CoreApi? api;
  final String query;
  final bool paused;
  final void Function(int total, int filtered, int selected)? onStats;

  @override
  State<WorkbenchPage> createState() => _WorkbenchPageState();
}

class _WorkbenchPageState extends State<WorkbenchPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<CaptureRecord> _records = [];
  Timer? _timer;
  int _latest = 0;
  int? _selected;
  String _filter = '全部';
  String _message = '';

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
    if (widget.paused) return;
    try {
      final page = await _api.fetch(since: _latest);
      if (!mounted) return;
      setState(() {
        if (page.records.isNotEmpty) {
          _records.insertAll(0, page.records.reversed);
          _latest = page.latest;
        }
        _message = '';
      });
      _report();
    } catch (e) {
      if (!mounted) return;
      setState(() => _message = '核心未就绪：$e');
    }
  }

  List<CaptureRecord> get _visible {
    final byText = _records.where((r) => matchesFilter(r, widget.query));
    switch (_filter) {
      case '仅错误':
        return byText.where((r) => r.hasError || r.status >= 400).toList();
      case '慢请求':
        return byText.where((r) => r.durationMs > 1000).toList();
      default:
        return byText.toList();
    }
  }

  void _report() {
    final list = _visible;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      widget.onStats?.call(_records.length, list.length, _selected == null ? 0 : 1);
    });
  }

  CaptureRecord? get _current {
    if (_selected == null) return null;
    for (final r in _records) {
      if (r.id == _selected) return r;
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final list = _visible;
    final current = _current;
    _report();
    return Column(
      children: [
        _filterBar(list.length),
        Expanded(
          child: Row(
            children: [
              Expanded(
                flex: current == null ? 1 : 5,
                child: Column(
                  children: [
                    _header(),
                    Expanded(
                      child: list.isEmpty
                          ? const Center(
                              child: Text('还没有抓到流量',
                                  style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
                          : ListView.builder(
                              itemCount: list.length,
                              itemBuilder: (_, i) => _row(list[i]),
                            ),
                    ),
                  ],
                ),
              ),
              if (current != null) ...[
                const VerticalDivider(width: 1),
                Expanded(flex: 6, child: SessionDetail(record: current)),
              ],
            ],
          ),
        ),
        if (_message.isNotEmpty)
          Container(
            width: double.infinity,
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
            color: const Color(0xFF3A1C22),
            child: Text(_message,
                style: const TextStyle(fontSize: 11, color: Color(0xFFFF9AA8))),
          ),
      ],
    );
  }

  Widget _filterBar(int count) {
    const chips = ['全部', '仅错误', '慢请求'];
    return Container(
      height: 34,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: Row(
        children: [
          for (final c in chips)
            Padding(
              padding: const EdgeInsets.only(right: 6),
              child: InkWell(
                onTap: () => setState(() => _filter = c),
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                  decoration: BoxDecoration(
                    color: _filter == c ? MolanTheme.mint.withValues(alpha: 0.18) : Colors.transparent,
                    borderRadius: BorderRadius.circular(5),
                    border: Border.all(
                        color: _filter == c ? MolanTheme.mint : MolanTheme.inkLine),
                  ),
                  child: Text(c,
                      style: TextStyle(
                        fontSize: 11,
                        color: _filter == c ? MolanTheme.mint : MolanTheme.textDim,
                      )),
                ),
              ),
            ),
          const Spacer(),
          Text('$count 条', style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
        ],
      ),
    );
  }

  Widget _header() => Container(
        height: 26,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        decoration: const BoxDecoration(
          color: MolanTheme.inkSoft,
          border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
        ),
        child: Row(
          children: [
            const SizedBox(width: 58, child: Text('方法', style: _colStyle)),
            const SizedBox(width: 48, child: Text('状态码', style: _colStyle)),
            const Expanded(child: Text('地址', style: _colStyle)),
            const SizedBox(width: 66, child: Text('大小', style: _colStyle)),
            const SizedBox(width: 66, child: Text('时间', style: _colStyle)),
            const SizedBox(width: 44, child: Text('协议', style: _colStyle)),
          ],
        ),
      );

  Widget _row(CaptureRecord r) {
    final active = r.id == _selected;
    return InkWell(
      onTap: () => setState(() => _selected = active ? null : r.id),
      child: Container(
        height: 30,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        color: active ? MolanTheme.mint.withValues(alpha: 0.10) : Colors.transparent,
        child: Row(
          children: [
            SizedBox(
              width: 58,
              child: Text(r.method,
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w600,
                    color: _methodColor(r.method),
                  )),
            ),
            SizedBox(
              width: 48,
              child: Text('${r.status}',
                  style: TextStyle(fontSize: 11, color: _statusColor(r.status))),
            ),
            Expanded(
              child: Text(r.url,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 11)),
            ),
            SizedBox(
              width: 66,
              child: Text(r.sizeLabel,
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            ),
            SizedBox(
              width: 66,
              child: Text('${r.durationMs.toStringAsFixed(0)}ms',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            ),
            SizedBox(
              width: 44,
              child: Text(r.tls ? 'h2' : 'h1',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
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
        return const Color(0xFFFF9AA8);
      default:
        return MolanTheme.text;
    }
  }

  Color _statusColor(int s) {
    if (s == 0) return MolanTheme.textDim;
    if (s < 300) return const Color(0xFF7CD4A2);
    if (s < 400) return const Color(0xFF8FD6FF);
    return const Color(0xFFFF9AA8);
  }
}
