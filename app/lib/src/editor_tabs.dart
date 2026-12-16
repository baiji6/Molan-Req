import 'package:flutter/material.dart';

import 'theme.dart';

class EditorTab {
  const EditorTab({required this.id, required this.title, required this.icon, this.closable = true});
  final String id;
  final String title;
  final IconData icon;
  final bool closable;
}

/// 主内容区的标签栏：每个标签是一个功能页，可关闭、可新建。
class EditorTabs extends StatelessWidget {
  const EditorTabs({
    super.key,
    required this.tabs,
    required this.activeId,
    required this.onSelect,
    required this.onClose,
    required this.onNew,
  });

  final List<EditorTab> tabs;
  final String activeId;
  final ValueChanged<String> onSelect;
  final ValueChanged<String> onClose;
  final ValueChanged<String> onNew;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 34,
      decoration: const BoxDecoration(
        color: MolanTheme.ink,
        border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: Row(
        children: [
          Expanded(
            child: ListView(
              scrollDirection: Axis.horizontal,
              children: [
                for (final t in tabs)
                  InkWell(
                    onTap: () => onSelect(t.id),
                    child: Container(
                      padding: const EdgeInsets.only(left: 12, right: 6),
                      decoration: BoxDecoration(
                        color: t.id == activeId ? MolanTheme.inkSoft : Colors.transparent,
                        border: Border(
                          top: BorderSide(
                            width: 2,
                            color: t.id == activeId ? MolanTheme.mint : Colors.transparent,
                          ),
                          right: const BorderSide(color: MolanTheme.inkLine),
                        ),
                      ),
                      child: Row(
                        children: [
                          Icon(t.icon, size: 14, color: MolanTheme.textDim),
                          const SizedBox(width: 6),
                          Text(t.title,
                              style: TextStyle(
                                fontSize: 12,
                                color: t.id == activeId ? MolanTheme.text : MolanTheme.textDim,
                              )),
                          if (t.closable)
                            IconButton(
                              onPressed: () => onClose(t.id),
                              icon: const Icon(Icons.close, size: 13),
                              constraints: const BoxConstraints(minWidth: 22, minHeight: 22),
                              padding: const EdgeInsets.only(left: 6),
                              tooltip: '关闭',
                            )
                          else
                            const SizedBox(width: 10),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          ),
          PopupMenuButton<String>(
            tooltip: '新建标签',
            icon: const Icon(Icons.add, size: 16),
            itemBuilder: (_) => const [
              PopupMenuItem(value: 'rest', child: Text('REST API 调试')),
              PopupMenuItem(value: 'toolbox', child: Text('工具箱（F6）')),
              PopupMenuItem(value: 'rules', child: Text('重写规则')),
              PopupMenuItem(value: 'breakpoints', child: Text('断点队列')),
              PopupMenuItem(value: 'settings', child: Text('设置')),
            ],
            onSelected: onNew,
          ),
          const Padding(
            padding: EdgeInsets.only(right: 10),
            child: Text('默认环境', style: TextStyle(fontSize: 11, color: MolanTheme.textDim)),
          ),
        ],
      ),
    );
  }
}
