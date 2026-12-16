import 'package:flutter/material.dart';

import 'theme.dart';

/// 设备页：手机怎么把流量导到桌面核心（代理 + 证书两步）。
class DevicePage extends StatelessWidget {
  const DevicePage({super.key, this.proxyAddress = '127.0.0.1:9090'});

  final String proxyAddress;

  @override
  Widget build(BuildContext context) {
    const steps = [
      '手机和电脑连同一个 Wi-Fi，记下电脑内网 IP。',
      '手机 Wi-Fi 设置里把代理改成手动，主机填电脑 IP，端口 9090。',
      '手机浏览器打开 https://reqable.com/cert ，下载并安装墨澜根证书。',
      'iOS 还要去「设置 → 通用 → 关于本机 → 证书信任设置」里手动打开信任。',
      '上一步完成后回到工作台，手机上的请求就会实时出现在列表里。',
    ];
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        const Text('设备', style: TextStyle(fontSize: 14, fontWeight: FontWeight.w600)),
        const SizedBox(height: 6),
        Text('当前代理地址：$proxyAddress',
            style: const TextStyle(fontSize: 12, color: MolanTheme.mint)),
        const SizedBox(height: 14),
        for (var i = 0; i < steps.length; i++)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Container(
                  width: 20,
                  height: 20,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: MolanTheme.mint.withValues(alpha: 0.18),
                    borderRadius: BorderRadius.circular(10),
                  ),
                  child: Text('${i + 1}',
                      style: const TextStyle(fontSize: 11, color: MolanTheme.mint)),
                ),
                const SizedBox(width: 8),
                Expanded(child: Text(steps[i], style: const TextStyle(fontSize: 12))),
              ],
            ),
          ),
        const SizedBox(height: 10),
        Container(
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: MolanTheme.inkSoft,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: MolanTheme.inkLine),
          ),
          child: const Text(
            '说明：Android 7 以后用户证书默认不被 App 信任，系统级安装需要 root 或 Magisk 模块；'
            '不想装证书的话，只能看到明文 HTTP 请求。',
            style: TextStyle(fontSize: 11, color: MolanTheme.textDim, height: 1.6),
          ),
        ),
      ],
    );
  }
}
