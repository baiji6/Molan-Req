import 'dart:async';

import 'package:flutter/material.dart';

import 'api.dart';
import 'filter.dart';
import 'models.dart';
import 'session_detail.dart';
import 'theme.dart';

const _colStyle =
    TextStyle(fontSize: 11, color: MolanTheme.textDim, fontWeight: FontWeight.w500);

/// 列定义：key 用于持久化，label 是表头，width 为 null 表示占满剩余宽度。
const _columns = <(String, String, double?)>[
  ('method', '方法', 58),
  ('status', '状态码', 52),
  ('url', '地址', null),
  ('size', '大小', 66),
  ('time', '时间', 66),
  ('proto', '协议', 44),
];

/// 工作台：筛选条 + 请求列表 + 会话详情，列与布局可按偏好持久化。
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

  /// 列显示开关与布局方向，读 /api/prefs 后覆盖默认值。
  final Map<String, bool> _cols = {for (final c in _columns) c.$1: true};
  bool _verticalSplit = false;

  @override
  void initState() {
    super.initState();
    _loadPrefs();
    _tick();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _tick());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _loadPrefs() async {
    try {
      final prefs = await _api.prefs();
      if (!mounted) return;
      final cols = (prefs['columns'] as Map?)?.cast<String, dynamic>();
      setState(() {
        if (cols != null) {
          for (final key in _cols.keys.toList()) {
            if (cols.containsKey(key)) _cols[key] = cols[key] == true;
          }
        }
        _verticalSplit = prefs['verticalSplit'] == true;
      });
    } catch (_) {
      // 偏好读不到就用默认列
    }
  }

  Future<void> _savePrefs() async {
    try {
      await _api.savePrefs({
        'columns': _cols,
        'verticalSplit': _verticalSplit,
      });
    } catch (_) {
      // 保存失败不影响当前显示
    }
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
    final listPane = Column(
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
    );
    final body = current == null
        ? listPane
        : _verticalSplit
            ? Column(
                children: [
                  Expanded(flex: 5, child: listPane),
                  const Divider(height: 1),
                  Expanded(flex: 6, child: SessionDetail(record: current, api: _api)),
                ],
              )
            : Row(
                children: [
                  Expanded(flex: 5, child: listPane),
                  const VerticalDivider(width: 1),
                  Expanded(flex: 6, child: SessionDetail(record: current, api: _api)),
                ],
              );
    return Column(
      children: [
        _filterBar(list.length),
        Expanded(child: body),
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
                    color: _filter == c
                        ? MolanTheme.mint.withValues(alpha: 0.18)
                        : Colors.transparent,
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
        padding: const EdgeInsets.only(left: 8),
        decoration: const BoxDecoration(
          color: MolanTheme.inkSoft,
          border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
        ),
        child: Row(
          children: [
            for (final c in _columns)
              if (_cols[c.$1] == true)
                c.$3 == null
                    ? const Expanded(child: Text('地址', style: _colStyle))
                    : SizedBox(width: c.$3, child: Text(c.$2, style: _colStyle)),
            _columnMenu(),
          ],
        ),
      );

  /// 表头右侧的列设置：勾选显示哪些列、切换详情布局方向。
  Widget _columnMenu() => PopupMenuButton<String>(
        tooltip: '列设置',
        padding: EdgeInsets.zero,
        icon: const Icon(Icons.view_column_outlined, size: 14, color: MolanTheme.textDim),
        onSelected: (value) async {
          if (value == '__layout') {
            setState(() => _verticalSplit = !_verticalSplit);
          } else {
            setState(() => _cols[value] = !(_cols[value] ?? true));
          }
          await _savePrefs();
        },
        itemBuilder: (_) => [
          for (final c in _columns)
            PopupMenuItem(
              value: c.$1,
              height: 32,
              child: Row(
                children: [
                  Icon(
                    _cols[c.$1] == true ? Icons.check_box : Icons.check_box_outline_blank,
                    size: 14,
                    color: MolanTheme.mint,
                  ),
                  const SizedBox(width: 6),
                  Text(c.$2, style: const TextStyle(fontSize: 12)),
                ],
              ),
            ),
          const PopupMenuDivider(),
          PopupMenuItem(
            value: '__layout',
            height: 32,
            child: Text(_verticalSplit ? '详情改为右侧' : '详情改为下方',
                style: const TextStyle(fontSize: 12)),
          ),
        ],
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
            if (_cols['method'] == true)
              SizedBox(
                width: 58,
                child: Text(r.method,
                    style: TextStyle(
                      fontSize: 11,
                      fontWeight: FontWeight.w600,
                      color: _methodColor(r.method),
                    )),
              ),
            if (_cols['status'] == true)
              SizedBox(
                width: 52,
                child: Text('${r.status}',
                    style: TextStyle(fontSize: 11, color: _statusColor(r.status))),
              ),
            if (_cols['url'] == true)
              Expanded(
                child: Text(r.url,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 11)),
              ),
            if (_cols['size'] == true)
              SizedBox(
                width: 66,
                child: Text(r.sizeLabel,
                    style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              ),
            if (_cols['time'] == true)
              SizedBox(
                width: 66,
                child: Text('${r.durationMs.toStringAsFixed(0)}ms',
                    style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              ),
            if (_cols['proto'] == true)
              SizedBox(
                width: 44,
                child: Text(r.tls ? 'h2' : 'h1',
                    style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              ),
            const SizedBox(width: 22),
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
