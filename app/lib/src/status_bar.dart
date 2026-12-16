import 'package:flutter/material.dart';

import 'theme.dart';

/// 底部栏：左边版本、中间统计与小技巧、右边常用入口。
class StatusBar extends StatelessWidget {
  const StatusBar({
    super.key,
    required this.version,
    required this.total,
    required this.filtered,
    required this.selected,
    required this.message,
  });

  final String version;
  final int total;
  final int filtered;
  final int selected;
  final String message;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 24,
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: const BoxDecoration(
        color: MolanTheme.inkSoft,
        border: Border(top: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: Row(
        children: [
          Text('v$version', style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
          const SizedBox(width: 12),
          Expanded(
            child: Text(
              message.isEmpty ? '总数 $total · 筛选后 $filtered · 选中 $selected' : message,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 11, color: MolanTheme.textDim),
            ),
          ),
          const Icon(Icons.chat_bubble_outline, size: 12, color: MolanTheme.textDim),
          const SizedBox(width: 10),
          const Icon(Icons.keyboard_outlined, size: 13, color: MolanTheme.textDim),
          const SizedBox(width: 10),
          const Icon(Icons.notifications_none, size: 13, color: MolanTheme.textDim),
        ],
      ),
    );
  }
}
