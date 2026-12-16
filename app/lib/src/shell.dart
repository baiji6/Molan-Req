import 'package:flutter/material.dart';

import 'api.dart';
import 'settings_page.dart';
import 'theme.dart';
import 'tools_page.dart';
import 'traffic_page.dart';

/// 整体框架：左侧导航 + 右侧内容，配色与图标一致（参考 Reqable 的三栏结构）。
class Shell extends StatefulWidget {
  const Shell({super.key, required this.platformLabel});

  final String platformLabel;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int _index = 0;
  String _health = '未连接';

  @override
  void initState() {
    super.initState();
    _ping();
  }

  Future<void> _ping() async {
    try {
      final h = await CoreApi().health();
      if (!mounted) return;
      setState(() => _health = '核心 ${h['status']} · 记录 ${h['records']}');
    } catch (_) {
      if (mounted) setState(() => _health = '核心未启动');
    }
  }

  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.of(context).size.width >= 900;
    final items = <({IconData icon, String label})>[
      (icon: Icons.swap_vert, label: '抓包'),
      (icon: Icons.build_outlined, label: '工具'),
      (icon: Icons.settings_outlined, label: '设置'),
    ];

    final pages = <Widget>[
      TrafficPage(platformLabel: widget.platformLabel),
      const ToolsPage(),
      const SettingsPage(),
    ];

    return Scaffold(
      appBar: AppBar(
        backgroundColor: MolanTheme.inkSoft,
        elevation: 0,
        titleSpacing: 16,
        title: Row(
          children: [
            ClipRRect(
              borderRadius: BorderRadius.circular(6),
              child: Image.asset('assets/icon/molan-req-96.png', width: 24, height: 24,
                  errorBuilder: (_, __, ___) => const Icon(Icons.wifi_tethering, size: 22)),
            ),
            const SizedBox(width: 10),
            const Text('墨澜 Molan-Req', style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
            const SizedBox(width: 12),
            Text(widget.platformLabel,
                style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
          ],
        ),
        actions: [
          Center(
            child: Padding(
              padding: const EdgeInsets.only(right: 12),
              child: Text(_health, style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
            ),
          ),
          IconButton(onPressed: _ping, icon: const Icon(Icons.refresh, size: 18), tooltip: '刷新状态'),
        ],
      ),
      body: Row(
        children: [
          if (wide)
            NavigationRail(
              backgroundColor: MolanTheme.inkSoft,
              selectedIndex: _index,
              onDestinationSelected: (i) => setState(() => _index = i),
              labelType: NavigationRailLabelType.all,
              indicatorColor: MolanTheme.mint.withValues(alpha: 0.18),
              destinations: [
                for (final it in items)
                  NavigationRailDestination(
                    icon: Icon(it.icon, size: 20),
                    label: Text(it.label, style: const TextStyle(fontSize: 11)),
                  ),
              ],
            ),
          const VerticalDivider(width: 1),
          Expanded(child: pages[_index]),
        ],
      ),
      bottomNavigationBar: wide
          ? null
          : NavigationBar(
              backgroundColor: MolanTheme.inkSoft,
              selectedIndex: _index,
              onDestinationSelected: (i) => setState(() => _index = i),
              destinations: [
                for (final it in items) NavigationDestination(icon: Icon(it.icon), label: it.label),
              ],
            ),
    );
  }
}
