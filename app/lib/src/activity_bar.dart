import 'package:flutter/material.dart';

import 'theme.dart';

class ActivityItem {
  const ActivityItem(this.id, this.icon, this.label, [this.shortcut = '']);
  final String id;
  final IconData icon;
  final String label;
  final String shortcut;
}

const activityItems = <ActivityItem>[
  ActivityItem('workbench', Icons.dashboard_outlined, '工作台', 'F1'),
  ActivityItem('collection', Icons.folder_outlined, 'API 集合', 'F2'),
  ActivityItem('env', Icons.tune, '环境变量', 'F3'),
  ActivityItem('history', Icons.history, '历史记录', 'F4'),
  ActivityItem('device', Icons.phone_iphone, '设备', 'F5'),
  ActivityItem('toolbox', Icons.build_outlined, '工具箱', 'F6'),
];

/// 最左侧的活动栏：上部分功能入口，下部分账户与设置。
class ActivityBar extends StatelessWidget {
  const ActivityBar({
    super.key,
    required this.selected,
    required this.onSelect,
    required this.onSettings,
  });

  final String selected;
  final ValueChanged<String> onSelect;
  final VoidCallback onSettings;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 52,
      decoration: const BoxDecoration(
        color: MolanTheme.inkSoft,
        border: Border(right: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: Column(
        children: [
          const SizedBox(height: 8),
          for (final it in activityItems)
            _button(
              icon: it.icon,
              label: '${it.label}${it.shortcut.isEmpty ? '' : ' (${it.shortcut})'}',
              active: selected == it.id,
              onTap: () => onSelect(it.id),
            ),
          const Spacer(),
          _button(icon: Icons.person_outline, label: '账户', active: false, onTap: () {}),
          _button(
            icon: Icons.settings_outlined,
            label: '设置',
            active: selected == 'settings',
            onTap: onSettings,
          ),
          const SizedBox(height: 8),
        ],
      ),
    );
  }

  Widget _button({
    required IconData icon,
    required String label,
    required bool active,
    required VoidCallback onTap,
  }) =>
      Tooltip(
        message: label,
        waitDuration: const Duration(milliseconds: 200),
        child: InkWell(
          onTap: onTap,
          child: Container(
            height: 44,
            decoration: BoxDecoration(
              border: Border(
                left: BorderSide(
                  width: 2,
                  color: active ? MolanTheme.mint : Colors.transparent,
                ),
              ),
            ),
            child: Icon(icon, size: 20, color: active ? MolanTheme.mint : MolanTheme.textDim),
          ),
        ),
      );
}
