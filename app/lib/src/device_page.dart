import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'theme.dart';

/// 设备接入页。手机版和电脑版讲的是两件不同的事，这里用 [local] 分开：
///  - 电脑版（local=false）：把手机流量导到这台电脑上的核心；
///  - 手机版（local=true）：这台手机自己就是抓包端，讲本机代理 + 证书。
class DevicePage extends StatelessWidget {
  const DevicePage({
    super.key,
    this.proxyAddress = '127.0.0.1:9090',
    this.local = false,
  });

  final String proxyAddress;

  /// true = 手机版（在这台手机上抓包）；false = 电脑版（把别的设备导过来）
  final bool local;

  @override
  Widget build(BuildContext context) {
    final steps = local ? _mobileSteps() : _desktopSteps();
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Text(local ? '本机抓包' : '设备接入',
            style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600)),
        const SizedBox(height: 4),
        Text(
          local ? '在这台手机上直接抓，不需要连电脑。' : '把手机、平板的流量导到这台电脑上的墨澜核心。',
          style: const TextStyle(fontSize: 11, color: MolanTheme.textDim),
        ),
        const SizedBox(height: 12),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
          decoration: BoxDecoration(
            color: MolanTheme.inkSoft,
            borderRadius: BorderRadius.circular(6),
            border: Border.all(color: MolanTheme.inkLine),
          ),
          child: Row(
            children: [
              const Text('代理地址',
                  style: TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const SizedBox(width: 10),
              Expanded(
                child: SelectableText(
                  proxyAddress,
                  style: const TextStyle(
                      fontSize: 13,
                      color: MolanTheme.mint,
                      fontFamily: 'monospace'),
                ),
              ),
              IconButton(
                tooltip: '复制',
                icon: const Icon(Icons.copy_all_outlined, size: 16),
                onPressed: () => _copy(context, proxyAddress),
              ),
            ],
          ),
        ),
        const SizedBox(height: 14),
        for (var i = 0; i < steps.length; i++) _step(i + 1, steps[i]),
        const SizedBox(height: 6),
        Container(
          padding: const EdgeInsets.all(10),
          decoration: BoxDecoration(
            color: MolanTheme.inkSoft,
            borderRadius: BorderRadius.circular(6),
            border: Border.all(color: MolanTheme.inkLine),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text('说明',
                  style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600)),
              const SizedBox(height: 4),
              Text(
                local
                    ? '证书装好后，本机上走代理的 HTTPS 才能解密。系统级 VPN 接管仍在复刻中，'
                        '目前是手动设代理（或配合 Wi-Fi 代理设置）。'
                    : '代理端口绑的是 0.0.0.0，端口 9090 对所有网卡开放；'
                        '只给自己用可以在启动参数里传 --proxy 127.0.0.1:9090。',
                style: const TextStyle(
                    fontSize: 11, height: 1.5, color: MolanTheme.textDim),
              ),
            ],
          ),
        ),
      ],
    );
  }

  List<String> _mobileSteps() {
    final host = proxyAddress.split(':').first;
    final port = proxyAddress.split(':').last;
    return [
      '回到「抓包」页确认顶部状态是「在线」，核心已在本机跑起来。',
      '系统 Wi-Fi 设置 → 当前网络 → 代理 → 手动，主机填 $host，端口 $port。',
      '浏览器打开 http://$proxyAddress/cert ，下载墨澜根证书并安装。',
      'Android 7 起用户证书默认不被应用信任：要么装进系统证书目录（root / Magisk 模块），'
          '要么只抓那些允许用户证书的 App。',
      '装好后回到「抓包」页，请求会实时出现在列表里。',
    ];
  }

  List<String> _desktopSteps() {
    final host = proxyAddress.split(':').first;
    final port = proxyAddress.split(':').last;
    return [
      '手机和电脑连同一个 Wi-Fi。上面显示的就是电脑的局域网 IP。',
      '手机 Wi-Fi 设置 → 代理 → 手动，主机填 $host，端口 $port。',
      '手机浏览器打开 http://$proxyAddress/cert ，下载并安装墨澜根证书。',
      'iOS 还要去「设置 → 通用 → 关于本机 → 证书信任设置」里手动打开信任。',
      '回到工作台，手机上的请求就会实时出现在列表里。',
    ];
  }

  Widget _step(int n, String text) {
    return Padding(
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
            child: Text('$n',
                style: const TextStyle(fontSize: 11, color: MolanTheme.mint)),
          ),
          const SizedBox(width: 10),
          Expanded(
            child:
                Text(text, style: const TextStyle(fontSize: 12, height: 1.6)),
          ),
        ],
      ),
    );
  }

  void _copy(BuildContext context, String text) {
    // 不引第三方包，直接用系统剪贴板
    Clipboard.setData(ClipboardData(text: text));
    ScaffoldMessenger.maybeOf(context)?.showSnackBar(const SnackBar(
        content: Text('地址已复制'), duration: Duration(seconds: 1)));
  }
}
