import 'package:flutter/material.dart';

import 'activity_bar.dart';
import 'api.dart';
import 'editor_tabs.dart';
import 'settings_page.dart';
import 'status_bar.dart';
import 'theme.dart';
import 'breakpoints_page.dart';
import 'collections_page.dart';
import 'device_page.dart';
import 'env_page.dart';
import 'history_page.dart';
import 'rest_page.dart';
import 'rules_page.dart';
import 'toolbox_page.dart';
import 'top_bar.dart';
import 'workbench_page.dart';

/// 整体框架按 Reqable / VS Code 的五段式布局：
/// 顶部操作栏 · 左侧活动栏 · 主内容标签栏 · 主内容区 · 底部状态栏。
class Shell extends StatefulWidget {
  const Shell({super.key, required this.platformLabel, this.version = '0.8.0'});

  final String platformLabel;
  final String version;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  final _api = CoreApi();
  final _search = TextEditingController();

  final List<EditorTab> _tabs = [
    const EditorTab(
        id: 'workbench', title: '调试列表', icon: Icons.dashboard_outlined, closable: false),
  ];
  String _active = 'workbench';
  String _activity = 'workbench';
  String _query = '';
  bool _paused = false;
  bool _online = false;
  String _address = '127.0.0.1:9090';
  String _message = '';
  int _total = 0;
  int _filtered = 0;
  int _selected = 0;
  Key _workbenchKey = UniqueKey();

  @override
  void initState() {
    super.initState();
    _search.addListener(() => setState(() => _query = _search.text));
    _ping();
  }

  @override
  void dispose() {
    _search.dispose();
    _api.close();
    super.dispose();
  }

  Future<void> _ping() async {
    try {
      final h = await _api.health();
      if (!mounted) return;
      // 核心可能绑在 0.0.0.0，界面要显示局域网 IP 而不是 0.0.0.0
      final lan = (h['lan'] as List? ?? const []).map((e) => '$e').toList();
      setState(() {
        _online = true;
        _total = (h['records'] as num?)?.toInt() ?? _total;
        _address = displayProxyAddress(h['proxy'] as String? ?? _address, lan);
      });
    } catch (_) {
      if (mounted) setState(() => _online = false);
    }
  }

  void _open(String id) {
    const meta = {
      'workbench': ('调试列表', Icons.dashboard_outlined),
      'toolbox': ('工具箱', Icons.build_outlined),
      'rules': ('重写规则', Icons.rule),
      'breakpoints': ('断点队列', Icons.pause_circle_outline),
      'rest': ('REST API', Icons.send_outlined),
      'collection': ('API 集合', Icons.folder_outlined),
      'env': ('环境变量', Icons.tune),
      'history': ('历史记录', Icons.history),
      'device': ('设备', Icons.phone_iphone),
      'settings': ('设置', Icons.settings_outlined),
    };
    if (!meta.containsKey(id)) {
      setState(() => _message = '「${_labelOf(id)}」还没有对应页面');
      return;
    }
    final m = meta[id]!;
    setState(() {
      if (!_tabs.any((t) => t.id == id)) {
        _tabs.add(EditorTab(id: id, title: m.$1, icon: m.$2));
      }
      _active = id;
      _activity = id == 'settings' ? 'settings' : _activity;
    });
  }

  String _labelOf(String id) {
    for (final it in activityItems) {
      if (it.id == id) return it.label;
    }
    return id;
  }

  void _close(String id) {
    setState(() {
      _tabs.removeWhere((t) => t.id == id);
      if (_active == id && _tabs.isNotEmpty) _active = _tabs.last.id;
    });
  }

  Future<void> _clear() async {
    try {
      await _api.clearAll();
      if (!mounted) return;
      setState(() {
        _workbenchKey = UniqueKey();
        _total = 0;
        _message = '列表已清空';
      });
    } catch (e) {
      if (mounted) setState(() => _message = '清空失败：$e');
    }
  }

  Future<void> _exportHar() async {
    try {
      final har = await _api.har();
      if (!mounted) return;
      setState(() => _message = 'HAR 已生成，${har.length} 字符（可从核心 /api/har 取回）');
    } catch (e) {
      if (mounted) setState(() => _message = '导出失败：$e');
    }
  }

  Widget _content() {
    switch (_active) {
      case 'toolbox':
        return ToolboxPage(api: _api);
      case 'rules':
        return const RulesTab();
      case 'breakpoints':
        return const BreakpointsTab();
      case 'rest':
        return RestPage(api: _api);
      case 'collection':
        return CollectionsPage(api: _api);
      case 'env':
        return EnvPage(api: _api);
      case 'history':
        return HistoryPage(api: _api);
      case 'device':
        return DevicePage(proxyAddress: _address);
      case 'settings':
        return SettingsPage(api: _api, currentVersion: widget.version);
      default:
        return WorkbenchPage(
          key: _workbenchKey,
          api: _api,
          query: _query,
          paused: _paused,
          onStats: (total, filtered, selected) {
            if (_total == total && _filtered == filtered && _selected == selected) return;
            setState(() {
              _total = total;
              _filtered = filtered;
              _selected = selected;
            });
          },
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: MolanTheme.ink,
      body: SafeArea(
        child: Column(
          children: [
            TopBar(
              address: _address,
              coreOnline: _online && !_paused,
              search: _search,
              onToggleCore: () {
                setState(() {
                  _paused = !_paused;
                  _message = _paused ? '已暂停抓取展示' : '已恢复抓取展示';
                  _workbenchKey = UniqueKey();
                });
                if (!_paused) _ping();
              },
              onProxyTap: () => setState(() => _message = '把设备代理指向 $_address，再装一次根证书'),
              onCertTap: () => setState(() => _message = '浏览器访问 https://reqable.com/cert 下载根证书'),
              onClear: _clear,
              onExport: _exportHar,
              onRefresh: _ping,
            ),
            Expanded(
              child: Row(
                children: [
                  ActivityBar(
                    selected: _activity,
                    onSelect: (id) {
                      setState(() => _activity = id);
                      _open(id);
                    },
                    onSettings: () => _open('settings'),
                  ),
                  Expanded(
                    child: Column(
                      children: [
                        EditorTabs(
                          tabs: _tabs,
                          activeId: _active,
                          onSelect: (id) => setState(() => _active = id),
                          onClose: _close,
                          onNew: _open,
                        ),
                        Expanded(child: _content()),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            StatusBar(
              version: widget.version,
              total: _total,
              filtered: _filtered,
              selected: _selected,
              message: _message,
            ),
          ],
        ),
      ),
    );
  }
}

/// 规则与断点的单页包装（标签里单独打开时用）。
class RulesTab extends StatelessWidget {
  const RulesTab({super.key});
  @override
  Widget build(BuildContext context) => const RulesPage();
}

class BreakpointsTab extends StatelessWidget {
  const BreakpointsTab({super.key});
  @override
  Widget build(BuildContext context) => const BreakpointsPage();
}
