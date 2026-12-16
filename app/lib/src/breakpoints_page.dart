import 'dart:async';

import 'package:flutter/material.dart';

import 'api.dart';
import 'models.dart';
import 'theme.dart';

/// 断点队列：命中规则的请求会挂起在这里，等待放行或中止。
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

  Future<void> _resolve(PendingSession p, {String action = 'resume', int status = 200}) async {
    try {
      await _api.resolvePending(p.id, action: action, status: status);
      await _load();
      if (mounted) {
        setState(() => _status = action == 'resume' ? '已放行 #${p.id}' : '已中止 #${p.id}（$status）');
      }
    } catch (e) {
      if (mounted) setState(() => _status = '操作失败：$e');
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
              const Text('断点队列', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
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
          child: _pending.isEmpty
              ? const Center(
                  child: Text('没有挂起的请求。给请求加一条 type=breakpoint 的规则即可命中。',
                      style: TextStyle(fontSize: 12, color: MolanTheme.textDim)))
              : ListView.separated(
                  itemCount: _pending.length,
                  separatorBuilder: (_, __) => const Divider(height: 1, color: MolanTheme.inkLine),
                  itemBuilder: (_, i) {
                    final p = _pending[i];
                    return ListTile(
                      dense: true,
                      title: Text('${p.method}  ${p.url}',
                          style: const TextStyle(fontSize: 12),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis),
                      subtitle: Text('#${p.id} · 请求体 ${p.bodyLen} B',
                          style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          TextButton(
                            onPressed: () => _resolve(p),
                            child: const Text('放行', style: TextStyle(fontSize: 12)),
                          ),
                          TextButton(
                            onPressed: () => _resolve(p, action: 'abort', status: 403),
                            child: const Text('中止 403',
                                style: TextStyle(fontSize: 12, color: Color(0xFFFF9AA8))),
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
