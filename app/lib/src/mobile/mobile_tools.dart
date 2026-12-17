import 'package:flutter/material.dart';

import '../api.dart';
import '../breakpoints_page.dart';
import '../device_page.dart';
import '../env_page.dart';
import '../history_page.dart';
import '../rest_page.dart';
import '../rules_page.dart';
import '../theme.dart';
import '../toolbox_page.dart';

/// 手机版工具页：把桌面版活动栏里的东西排成一列卡片，点进去是整页。
class MobileTools extends StatelessWidget {
  const MobileTools({super.key, required this.api, required this.onOpen});

  final CoreApi api;
  final void Function(String title, Widget child) onOpen;

  @override
  Widget build(BuildContext context) {
    final items = <(IconData, String, String, Widget)>[
      (Icons.sync_alt, '编解码 / 解密', 'Base64、AES、Hash、UUID、时间戳', ToolboxPage(api: api)),
      (Icons.rule, '重写规则', '改头、改体、Mock、断点', RulesPage(api: api)),
      (Icons.pause_circle_outline, '断点队列', '拦住请求，改完再放行', BreakpointsPage(api: api)),
      (Icons.send_outlined, 'REST API', '发一个独立请求，支持 {{变量}}', RestPage(api: api)),
      (Icons.tune, '环境变量', '给 REST 和集合用的键值对', EnvPage(api: api)),
      (Icons.history, '历史记录', '关掉重开也还在', HistoryPage(api: api)),
      (Icons.phone_iphone, '设备接入', '代理地址与证书安装步骤', const DevicePage(local: true)),
    ];
    return ListView.separated(
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 24),
      itemCount: items.length,
      separatorBuilder: (_, __) => const SizedBox(height: 8),
      itemBuilder: (context, i) {
        final it = items[i];
        return InkWell(
          borderRadius: BorderRadius.circular(10),
          onTap: () => onOpen(it.$2, it.$4),
          child: Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: MolanTheme.inkSoft,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: MolanTheme.inkLine),
            ),
            child: Row(
              children: [
                Icon(it.$1, size: 18, color: MolanTheme.mint),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(it.$2,
                          style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
                      const SizedBox(height: 2),
                      Text(it.$3,
                          style:
                              const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
                    ],
                  ),
                ),
                const Icon(Icons.chevron_right, size: 18, color: MolanTheme.textDim),
              ],
            ),
          ),
        );
      },
    );
  }
}
