import 'dart:async';

import 'package:flutter/material.dart';

import 'api.dart';
import 'models.dart';
import 'theme.dart';

/// 断点队列：命中断点规则的请求会挂起在这里，等放行或中止。
/// 「编辑放行」可以把请求头和请求体改掉再发给上游。
class BreakpointsPage extends StatefulWidget {
  const BreakpointsPage({super.key, this.api});

  final CoreApi? api;

  @override
  State<BreakpointsPage> createState() => _BreakpointsPageState();
}

class _BreakpointsPageState extends State<BreakpointsPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final List<PendingSession> _pending = [];
  Timer? _timer;
  String _status = '';

  @override
  void initState() {
    super.initState();
    _load();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _load());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final body = await _api.pending();
      final list = (body['pending'] as List? ?? const [])
          .map((e) => PendingSession.fromJson((e as Map).cast<String, dynamic>()))
          .toList();
      if (!mounted) return;
      setState(() {
        _pending
          ..clear()
          ..addAll(list);
        _status = list.isEmpty ? '当前没有挂起的请求' : '${list.length} 个请求在等';
      });
    } catch (e) {
      if (mounted) setState(() => _status = '读取失败：$e');
    }
  }

  Future<void> _resolve(
    PendingSession p, {
    String action = 'resume',
    int status = 200,
    List<List<String>>? headers,
    String? body,
  }) async {
    try {
      await _api.resolvePending(
        p.id,
        action: action,
        status: status,
        headers: headers,
        body: body,
      );
      await _load();
      if (mounted) {
        setState(() => _status = action == 'resume'
            ? (headers == null && body == null
                ? '已放行 #${p.id}'
                : '已按编辑内容放行 #${p.id}')
            : '已中止 #${p.id}（$status）');
      }
    } catch (e) {
      if (mounted) setState(() => _status = '操作失败：$e');
    }
  }

  Future<void> _edit(PendingSession p) async {
    final result = await showDialog<_EditResult>(
      context: context,
      builder: (_) => _EditDialog(pending: p),
    );
    if (result == null) return;
    await _resolve(p, headers: result.headers, body: result.body);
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
              const Text('断点队列',
                  style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              const SizedBox(width: 10),
              Expanded(
                child: Text(_status,
                    style:
                        const TextStyle(fontSize: 11, color: MolanTheme.textDim),
                    overflow: TextOverflow.ellipsis),
              ),
              TextButton.icon(
                onPressed: _load,
                icon: const Icon(Icons.refresh, size: 15),
                label: const Text('刷新', style: TextStyle(fontSize: 12)),
              ),
            ],
          ),
        ),
        Expanded(
          child: _pending.isEmpty
              ? const Center(
                  child: Text('没有挂起的请求。给请求加一条 type=breakpoint 的规则即可命中。',
                      style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
              : ListView.separated(
                  itemCount: _pending.length,
                  separatorBuilder: (_, __) =>
                      const Divider(height: 1, color: MolanTheme.inkLine),
                  itemBuilder: (_, i) {
                    final p = _pending[i];
                    return ListTile(
                      dense: true,
                      title: Text('${p.method}  ${p.url}',
                          style: const TextStyle(fontSize: 12),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis),
                      subtitle: Text('#${p.id} · 请求体 ${p.bodyLen} B',
                          style: const TextStyle(
                              fontSize: 11, color: MolanTheme.textDim)),
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          TextButton(
                            onPressed: () => _edit(p),
                            child: const Text('编辑放行',
                                style: TextStyle(
                                    fontSize: 12, color: MolanTheme.mint)),
                          ),
                          TextButton(
                            onPressed: () => _resolve(p),
                            child: const Text('放行',
                                style: TextStyle(fontSize: 12)),
                          ),
                          TextButton(
                            onPressed: () =>
                                _resolve(p, action: 'abort', status: 403),
                            child: const Text('中止 403',
                                style: TextStyle(
                                    fontSize: 12, color: MolanTheme.danger)),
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

class _EditResult {
  const _EditResult(this.headers, this.body);

  final List<List<String>> headers;
  final String body;
}

/// 编辑弹窗：上半改请求头（可增删行），下半改 body。
class _EditDialog extends StatefulWidget {
  const _EditDialog({required this.pending});

  final PendingSession pending;

  @override
  State<_EditDialog> createState() => _EditDialogState();
}

class _EditDialogState extends State<_EditDialog> {
  late final List<List<String>> _rows = [
    for (final h in widget.pending.headers)
      [h.isNotEmpty ? h[0] : '', h.length > 1 ? h[1] : ''],
  ];
  late final TextEditingController _body =
      TextEditingController(text: widget.pending.bodyPreview);

  @override
  void dispose() {
    _body.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = widget.pending;
    final size = MediaQuery.of(context).size;
    final width = size.width < 720 ? size.width - 32 : 640.0;
    final height = size.height < 560 ? size.height - 60 : 480.0;

    return AlertDialog(
      backgroundColor: MolanTheme.inkSoft,
      contentPadding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
      title: Text('编辑 ${p.method} #${p.id}',
          style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600)),
      content: SizedBox(
        width: width,
        height: height,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('请求头',
                style: TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            const SizedBox(height: 4),
            SizedBox(
              height: 140,
              child: Container(
                decoration: BoxDecoration(
                  border: Border.all(color: MolanTheme.inkLine),
                  borderRadius: BorderRadius.circular(4),
                ),
                child: ListView.builder(
                  itemCount: _rows.length,
                  itemBuilder: (_, i) => Row(
                    children: [
                      Expanded(
                        child: TextFormField(
                          initialValue: _rows[i][0],
                          onChanged: (v) => _rows[i][0] = v,
                          style: const TextStyle(
                              fontSize: 11, fontFamily: 'monospace'),
                          decoration: const InputDecoration(
                            isDense: true,
                            border: InputBorder.none,
                            contentPadding: EdgeInsets.symmetric(
                                horizontal: 8, vertical: 8),
                            hintText: '名称',
                          ),
                        ),
                      ),
                      const SizedBox(width: 6),
                      Expanded(
                        flex: 2,
                        child: TextFormField(
                          initialValue: _rows[i][1],
                          onChanged: (v) => _rows[i][1] = v,
                          style: const TextStyle(
                              fontSize: 11, fontFamily: 'monospace'),
                          decoration: const InputDecoration(
                            isDense: true,
                            border: InputBorder.none,
                            contentPadding: EdgeInsets.symmetric(
                                horizontal: 8, vertical: 8),
                            hintText: '值',
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: '删掉这一行',
                        icon: const Icon(Icons.remove_circle_outline, size: 15),
                        onPressed: () => setState(() => _rows.removeAt(i)),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton.icon(
                onPressed: () => setState(() => _rows.add(['', ''])),
                icon: const Icon(Icons.add, size: 14),
                label: const Text('加一行', style: TextStyle(fontSize: 11)),
              ),
            ),
            const SizedBox(height: 4),
            Text('请求体（${p.bodyLen} B${p.bodyLen > 8192 ? '，只显示前 8KB' : ''}）',
                style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            const SizedBox(height: 4),
            Expanded(
              child: Container(
                decoration: BoxDecoration(
                  border: Border.all(color: MolanTheme.inkLine),
                  borderRadius: BorderRadius.circular(4),
                ),
                child: TextField(
                  controller: _body,
                  maxLines: null,
                  expands: true,
                  textAlignVertical: TextAlignVertical.top,
                  style:
                      const TextStyle(fontSize: 11, fontFamily: 'monospace'),
                  decoration: const InputDecoration(
                    border: InputBorder.none,
                    isDense: true,
                    contentPadding: EdgeInsets.all(8),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('取消', style: TextStyle(fontSize: 12)),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(_EditResult(
            [
              for (final r in _rows)
                if (r[0].trim().isNotEmpty) [r[0].trim(), r[1]],
            ],
            _body.text,
          )),
          child: const Text('按此放行',
              style: TextStyle(fontSize: 12, color: MolanTheme.mint)),
        ),
      ],
    );
  }
}
