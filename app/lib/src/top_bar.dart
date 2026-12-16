import 'package:flutter/material.dart';

import 'theme.dart';

/// 顶部操作栏：设备地址、启动状态、系统代理、CA 证书、搜索与常用动作。
class TopBar extends StatelessWidget {
  const TopBar({
    super.key,
    required this.address,
    required this.coreOnline,
    required this.search,
    required this.onToggleCore,
    required this.onProxyTap,
    required this.onCertTap,
    required this.onClear,
    required this.onExport,
    required this.onRefresh,
  });

  final String address;
  final bool coreOnline;
  final TextEditingController search;
  final VoidCallback onToggleCore;
  final VoidCallback onProxyTap;
  final VoidCallback onCertTap;
  final VoidCallback onClear;
  final VoidCallback onExport;
  final VoidCallback onRefresh;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 44,
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: const BoxDecoration(
        color: MolanTheme.inkSoft,
        border: Border(bottom: BorderSide(color: MolanTheme.inkLine)),
      ),
      child: Row(
        children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(5),
            child: Image.asset('assets/icon/molan-req-96.png', width: 22, height: 22,
                errorBuilder: (_, __, ___) => const Icon(Icons.wifi_tethering, size: 20)),
          ),
          const SizedBox(width: 8),
          const Text('墨澜 Molan-Req',
              style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
          const SizedBox(width: 12),
          _chip(Icons.lan_outlined, address, MolanTheme.textDim),
          const SizedBox(width: 6),
          InkWell(
            onTap: onProxyTap,
            child: _chip(Icons.wifi, '系统代理', MolanTheme.mint),
          ),
          const SizedBox(width: 6),
          InkWell(
            onTap: onCertTap,
            child: _chip(Icons.verified_user_outlined, '根证书', MolanTheme.mint),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: SizedBox(
              height: 28,
              child: TextField(
                controller: search,
                style: const TextStyle(fontSize: 12),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: '筛选 URL / 方法 / 状态码',
                  hintStyle: const TextStyle(fontSize: 12, color: MolanTheme.textDim),
                  prefixIcon: const Icon(Icons.search, size: 16),
                  prefixIconConstraints: const BoxConstraints(minWidth: 30),
                  filled: true,
                  fillColor: MolanTheme.ink,
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(6),
                    borderSide: const BorderSide(color: MolanTheme.inkLine),
                  ),
                  enabledBorder: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(6),
                    borderSide: const BorderSide(color: MolanTheme.inkLine),
                  ),
                  contentPadding: const EdgeInsets.symmetric(vertical: 4, horizontal: 8),
                ),
              ),
            ),
          ),
          const SizedBox(width: 8),
          IconButton(
            tooltip: '清空列表',
            onPressed: onClear,
            icon: const Icon(Icons.delete_sweep_outlined, size: 18),
          ),
          IconButton(
            tooltip: '导出 HAR',
            onPressed: onExport,
            icon: const Icon(Icons.download_outlined, size: 18),
          ),
          IconButton(
            tooltip: '刷新',
            onPressed: onRefresh,
            icon: const Icon(Icons.refresh, size: 18),
          ),
          const SizedBox(width: 4),
          FilledButton.icon(
            onPressed: onToggleCore,
            style: FilledButton.styleFrom(
              backgroundColor: coreOnline ? const Color(0xFFB3261E) : MolanTheme.mint,
              foregroundColor: coreOnline ? Colors.white : MolanTheme.ink,
              padding: const EdgeInsets.symmetric(horizontal: 12),
              minimumSize: const Size(0, 30),
            ),
            icon: Icon(coreOnline ? Icons.stop_circle_outlined : Icons.play_circle_outline,
                size: 16),
            label: Text(coreOnline ? '停止' : '启动', style: const TextStyle(fontSize: 12)),
          ),
        ],
      ),
    );
  }

  Widget _chip(IconData icon, String text, Color color) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
        decoration: BoxDecoration(
          color: MolanTheme.ink,
          borderRadius: BorderRadius.circular(5),
          border: Border.all(color: MolanTheme.inkLine),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 12, color: color),
            const SizedBox(width: 4),
            Text(text, style: TextStyle(fontSize: 11, color: color)),
          ],
        ),
      );
}
