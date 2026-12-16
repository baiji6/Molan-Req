import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'api.dart';
import 'detail_page.dart';
import 'filter.dart';
import 'models.dart';

class TrafficPage extends StatefulWidget {
  const TrafficPage({super.key, this.platformLabel = ''});

  final String platformLabel;

  @override
  State<TrafficPage> createState() => _TrafficPageState();
}

class _TrafficPageState extends State<TrafficPage> {
  late final CoreApi _api;
  final _search = TextEditingController();
  Timer? _timer;
  int _latest = 0;
  bool _paused = false;
  String _query = '';
  final List<CaptureRecord> _records = [];
  String _status = '未连接核心';

  @override
  void initState() {
    super.initState();
    _api = CoreApi();
    _search.addListener(() => setState(() => _query = _search.text));
    _tick();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _tick());
  }

  @override
  void dispose() {
    _timer?.cancel();
    _api.close();
    _search.dispose();
    super.dispose();
  }

  Future<void> _tick() async {
    if (_paused) return;
    try {
      final page = await _api.fetch(since: _latest);
      if (!mounted) return;
      setState(() {
        if (page.records.isNotEmpty) {
          _records.insertAll(0, page.records.reversed);
          _latest = page.latest;
        }
        _status = '已连接 ${_api.baseUrl} · ${_records.length} 条';
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _status = '核心未就绪：$e');
    }
  }

  Future<void> _exportHar() async {
    try {
      final har = await _api.har();
      await Clipboard.setData(ClipboardData(text: har));
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('HAR 已复制到剪贴板（${har.length} 字符）')),
      );
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text('导出失败：$e')));
    }
  }

  @override
  Widget build(BuildContext context) {
    final visible = _records.where((r) => matchesFilter(r, _query)).toList();
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.platformLabel.isEmpty
            ? 'rea-cross 抓包'
            : 'rea-cross 抓包 · ${widget.platformLabel}'),
        actions: [
          IconButton(
            tooltip: _paused ? '继续' : '暂停',
            icon: Icon(_paused ? Icons.play_arrow : Icons.pause),
            onPressed: () => setState(() => _paused = !_paused),
          ),
          IconButton(
            tooltip: '导出 HAR',
            icon: const Icon(Icons.file_download),
            onPressed: _exportHar,
          ),
          IconButton(
            tooltip: '清空',
            icon: const Icon(Icons.delete_outline),
            onPressed: () async {
              await _api.clear();
              setState(() {
                _records.clear();
                _latest = 0;
              });
            },
          ),
        ],
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(96),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
            child: Column(
              children: [
                TextField(
                  controller: _search,
                  decoration: InputDecoration(
                    isDense: true,
                    prefixIcon: const Icon(Icons.search, size: 18),
                    hintText: '过滤：文本 / method:GET / status:2xx / host:  / -排除',
                    hintStyle: const TextStyle(fontSize: 12),
                    border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8)),
                  ),
                ),
                const SizedBox(height: 6),
                Align(
                  alignment: Alignment.centerLeft,
                  child: Text(_status,
                      style: const TextStyle(fontSize: 11, color: Colors.grey)),
                ),
              ],
            ),
          ),
        ),
      ),
      body: visible.isEmpty
          ? const Center(child: Text('还没有抓到流量'))
          : ListView.separated(
              itemCount: visible.length,
              separatorBuilder: (_, __) => const Divider(height: 1),
              itemBuilder: (context, i) => _tile(visible[i]),
            ),
    );
  }

  Widget _tile(CaptureRecord r) {
    final color = r.hasError
        ? Colors.red
        : r.status >= 500
            ? Colors.deepOrange
            : r.status >= 400
                ? Colors.orange
                : Colors.green;
    return ListTile(
      dense: true,
      onTap: () => Navigator.of(context).push(
        MaterialPageRoute(builder: (_) => DetailPage(record: r)),
      ),
      leading: SizedBox(
        width: 52,
        child: Text(r.method,
            style: const TextStyle(
                fontWeight: FontWeight.bold, fontSize: 12)),
      ),
      title: Text(r.path,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(fontSize: 13)),
      subtitle: Text('${r.host} · ${r.responseBody.mime}',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(fontSize: 11)),
      trailing: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Text('${r.status}',
              style: TextStyle(
                  color: color, fontWeight: FontWeight.bold, fontSize: 12)),
          Text('${r.durationMs.toStringAsFixed(0)}ms · ${r.sizeLabel}',
              style: const TextStyle(fontSize: 10, color: Colors.grey)),
        ],
      ),
    );
  }
}
