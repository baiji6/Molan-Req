import 'package:flutter/material.dart';

import 'api.dart';
import 'breakpoints_page.dart';
import 'rules_page.dart';
import 'theme.dart';
import 'tools_page.dart';

/// 工具箱：编解码 / 重写规则 / 断点队列三合一。
class ToolboxPage extends StatelessWidget {
  const ToolboxPage({super.key, this.api});

  final CoreApi? api;

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 3,
      child: Column(
        children: [
          Container(
            height: 34,
            decoration: const BoxDecoration(
              color: MolanTheme.ink,
              border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
            ),
            child: const TabBar(
              isScrollable: true,
              indicatorColor: MolanTheme.mint,
              labelColor: MolanTheme.text,
              unselectedLabelColor: MolanTheme.textDim,
              labelStyle: TextStyle(fontSize: 12),
              tabs: [
                Tab(height: 32, text: '编解码 / 解密'),
                Tab(height: 32, text: '重写规则'),
                Tab(height: 32, text: '断点队列'),
              ],
            ),
          ),
          Expanded(
            child: TabBarView(
              children: [
                ToolsPage(api: api),
                RulesPage(api: api),
                BreakpointsPage(api: api),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
