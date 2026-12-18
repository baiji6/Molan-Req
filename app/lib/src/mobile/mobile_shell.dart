import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../api.dart';
import '../collections_page.dart';
import '../core_bridge.dart';
import '../device_page.dart';
import '../env_page.dart';
import '../history_page.dart';
import '../native.dart';
import '../rest_page.dart';
import '../settings_page.dart';
import '../theme.dart';
import 'mobile_tools.dart';
import 'mobile_workbench.dart';

/// 手机版外壳：底部四个页签（抓包 / 工具 / 集合 / 我的）+ 顶部状态条。
/// 电脑版那套五段式（活动栏 + 标签栏 + 状态栏）在手机上放不下，这里整套换成移动布局。
class MobileShell extends StatefulWidget {
  const MobileShell({super.key, this.version = '0.9.1'});

  final String version;

  @override
  State<MobileShell> createState() => _MobileShellState();
}

class _MobileShellState extends State<MobileShell> {
  final _api = CoreApi();
  int _index = 0;
  bool _online = false;
  bool _booting = true;
  String _bootMessage = '正在准备核心…';
  String _query = '';

  @override
  void initState() {
    super.initState();
    _boot();
  }

  @override
  void dispose() {
    _api.close();
    super.dispose();
  }

  /// 首次启动：先要权限，再拉核心，最后才让界面开始抓。
  Future<void> _boot() async {
    setState(() {
      _booting = true;
      _bootMessage = '正在申请权限…';
    });
    // 等首帧画完再要权限：Activity 还没 resume 时弹框，部分 ROM 会直接吞掉
    await WidgetsBinding.instance.endOfFrame;
    final perms = await NativeHost.ensurePermissions();
    if (!mounted) return;
    final denied = perms.entries.where((e) => !e.value).map((e) => e.key).toList();
    setState(() => _bootMessage = denied.isEmpty ? '权限已就绪，正在启动核心…' : '有权限没给，核心先照常启动…');

    // 「所有文件访问」是特殊权限，没法用弹框要到，只能问一句再跳系统页。
    // 只问一次，别每次启动都烦人。
    if (perms['special.ALL_FILES'] == false && !_askedAllFiles) {
      _askedAllFiles = true;
      final go = await _askAllFiles();
      if (go == true && mounted) {
        await NativeHost.requestAllFiles();
      }
    }

    // 电池优化白名单：不关的话息屏几分钟系统就把抓包前台服务掐了，
    // 用户只会看到「合上屏再打开就没流量」。同样是特殊权限，只能跳系统页。
    if (perms['special.BATTERY'] == false && !_askedBattery) {
      _askedBattery = true;
      final go = await _askBattery();
      if (go == true && mounted) {
        await NativeHost.requestIgnoreBattery();
      }
    }

    final ok = await CoreBridge.ensureStarted();
    if (!mounted) return;
    setState(() {
      _booting = false;
      _online = ok;
      _bootMessage = ok ? CoreBridge.status : '核心没起来：${CoreBridge.status}';
    });
  }

  bool _askedAllFiles = false;
  bool _askedBattery = false;

  /// 首次启动时问一次「要不要给所有文件访问」，给了理由再跳系统页。
  Future<bool?> _askAllFiles() async {
    if (!mounted) return null;
    return showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('还需要「所有文件访问」', style: TextStyle(fontSize: 15)),
        content: const Text(
          '导出 HAR、备份配置、从手机里挑证书文件都要读写任意目录。\n'
          '下一屏是系统设置，找到「所有文件访问」打开就行；不给也能用，只是导出会挑不了路径。',
          style: TextStyle(fontSize: 12, color: MolanTheme.textDim),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text('以后再说', style: TextStyle(color: MolanTheme.textDim)),
          ),
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text('去开启', style: TextStyle(color: MolanTheme.mint)),
          ),
        ],
      ),
    );
  }

  /// 首次启动问一次「要不要关掉电池优化」。
  Future<bool?> _askBattery() async {
    if (!mounted) return null;
    return showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('关掉电池优化？', style: TextStyle(fontSize: 15)),
        content: const Text(
          '抓包是靠前台服务常驻的：进了电池优化白名单，息屏后系统才不会把核心杀掉。\n'
          '不给也能用，只是合上屏几分钟再打开就要重新连一次核心。',
          style: TextStyle(fontSize: 12, color: MolanTheme.textDim),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text('以后再说', style: TextStyle(color: MolanTheme.textDim)),
          ),
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text('去关闭', style: TextStyle(color: MolanTheme.mint)),
          ),
        ],
      ),
    );
  }

  Future<void> _refreshHealth() async {
    try {
      await _api.health();
      if (mounted) setState(() => _online = true);
    } catch (_) {
      if (mounted) setState(() => _online = false);
    }
  }

  void _push(String title, Widget child, {bool bare = false}) {
    // bare = 这个页面自己已经是完整 Scaffold（比如 REST API 页），
    // 再套一层就会出现两个 AppBar，标题重复两遍。
    Navigator.of(context).push(MaterialPageRoute<void>(
      builder: (_) => bare
          ? child
          : Scaffold(
              appBar: AppBar(
                title: Text(title, style: const TextStyle(fontSize: 15)),
                backgroundColor: MolanTheme.inkSoft,
              ),
              body: child,
            ),
    ));
  }

  @override
  Widget build(BuildContext context) {
    if (_booting) {
      return Scaffold(
        body: Center(
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              const SizedBox(
                width: 26,
                height: 26,
                child: CircularProgressIndicator(strokeWidth: 2, color: MolanTheme.mint),
              ),
              const SizedBox(height: 14),
              Text(_bootMessage,
                  style: const TextStyle(fontSize: 12, color: MolanTheme.textDim)),
            ],
          ),
        ),
      );
    }
    final pages = [
      MobileWorkbench(
        api: _api,
        query: _query,
        online: _online,
        onSearch: (v) => setState(() => _query = v),
        onOpenSettings: () => setState(() => _index = 3),
      ),
      MobileTools(
        api: _api,
        onOpen: _push,
      ),
      CollectionsPage(api: _api),
      _profile(),
    ];
    return Scaffold(
      appBar: _appBar(),
      body: IndexedStack(index: _index, children: pages),
      bottomNavigationBar: NavigationBar(
        backgroundColor: MolanTheme.inkSoft,
        indicatorColor: MolanTheme.mint.withValues(alpha: 0.18),
        selectedIndex: _index,
        height: 58,
        labelBehavior: NavigationDestinationLabelBehavior.alwaysShow,
        onDestinationSelected: (i) => setState(() => _index = i),
        destinations: const [
          NavigationDestination(
              icon: Icon(Icons.list_alt_outlined, size: 20),
              selectedIcon: Icon(Icons.list_alt, size: 20, color: MolanTheme.mint),
              label: '抓包'),
          NavigationDestination(
              icon: Icon(Icons.handyman_outlined, size: 20),
              selectedIcon: Icon(Icons.handyman, size: 20, color: MolanTheme.mint),
              label: '工具'),
          NavigationDestination(
              icon: Icon(Icons.folder_outlined, size: 20),
              selectedIcon: Icon(Icons.folder, size: 20, color: MolanTheme.mint),
              label: '集合'),
          NavigationDestination(
              icon: Icon(Icons.person_outline, size: 20),
              selectedIcon: Icon(Icons.person, size: 20, color: MolanTheme.mint),
              label: '我的'),
        ],
      ),
    );
  }

  PreferredSizeWidget _appBar() => AppBar(
        backgroundColor: MolanTheme.inkSoft,
        elevation: 0,
        titleSpacing: 12,
        title: Row(
          children: [
            Container(
              width: 24,
              height: 24,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: MolanTheme.ink,
                borderRadius: BorderRadius.circular(6),
                border: Border.all(color: MolanTheme.mint),
              ),
              child: const Text('M',
                  style: TextStyle(
                      fontSize: 13, fontWeight: FontWeight.w700, color: MolanTheme.mint)),
            ),
            const SizedBox(width: 8),
            const Text('墨澜', style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
            const SizedBox(width: 8),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(
                color: MolanTheme.ink,
                borderRadius: BorderRadius.circular(4),
                border: Border.all(color: MolanTheme.inkLine),
              ),
              child: Text(
                _online ? '在线' : '离线',
                style: TextStyle(
                    fontSize: 10, color: _online ? MolanTheme.mint : MolanTheme.danger),
              ),
            ),
          ],
        ),
        actions: [
          IconButton(
            tooltip: '根证书',
            onPressed: () => _push('根证书', _CertPage(api: _api), bare: false),
            icon: const Icon(Icons.verified_user_outlined, size: 20),
          ),
          PopupMenuButton<String>(
            tooltip: '更多',
            onSelected: (v) {
              switch (v) {
                case 'rest':
                  // RestPage 自带 Scaffold + AppBar，不能再套
                  _push('REST API', RestPage(api: _api), bare: true);
                  break;
                case 'env':
                  _push('环境变量', EnvPage(api: _api));
                  break;
                case 'history':
                  _push('历史记录', HistoryPage(api: _api));
                  break;
                case 'device':
                  _push('设备接入',
                    DevicePage(proxyAddress: CoreBridge.proxyAddr, local: true));
                  break;
                case 'refresh':
                  _refreshHealth();
                  break;
              }
            },
            itemBuilder: (_) => const [
              PopupMenuItem(value: 'rest', child: Text('REST API 调试', style: TextStyle(fontSize: 13))),
              PopupMenuItem(value: 'env', child: Text('环境变量', style: TextStyle(fontSize: 13))),
              PopupMenuItem(value: 'history', child: Text('历史记录', style: TextStyle(fontSize: 13))),
              PopupMenuItem(value: 'device', child: Text('设备接入', style: TextStyle(fontSize: 13))),
              PopupMenuItem(value: 'refresh', child: Text('重新检查核心', style: TextStyle(fontSize: 13))),
            ],
          ),
        ],
      );

  Widget _profile() {
    return ListView(
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 24),
      children: [
        _card(
          icon: Icons.security_outlined,
          title: '权限',
          subtitle: '首次启动已自动申请，可以在这里补授',
          trailing: TextButton(
            onPressed: () async {
              await NativeHost.ensurePermissions(force: true);
              await _refreshHealth();
              if (mounted) setState(() {});
            },
            child: const Text('重新申请', style: TextStyle(fontSize: 12)),
          ),
          child: _permBlock(),
        ),
        const SizedBox(height: 10),
        _card(
          icon: Icons.settings_outlined,
          title: '设置',
          subtitle: '保存位置、检测更新、运行时、导入证书',
          // 抽空的高度会被裁掉最后一张卡片，给够空间让它自己滚
          child: SizedBox(
            height: 560,
            child: SettingsPage(api: _api, currentVersion: widget.version),
          ),
        ),
        const SizedBox(height: 10),
        _card(
          icon: Icons.info_outline,
          title: '关于',
          subtitle: '墨澜 Molan-Req v${widget.version} · 核心 ${CoreBridge.status}',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('代理 ${CoreBridge.proxyAddr} · 控制接口 ${CoreBridge.apiAddr}',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const SizedBox(height: 6),
              Text('加固层 ${CoreBridge.guardStatus}',
                  style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              const SizedBox(height: 6),
              // 核心没起来时（端口被占 / 解密失败 / 权限被拒）这里能重来一次，
              // 并且把真实原因显示出来，不用去翻 logcat
              TextButton.icon(
                onPressed: () async {
                  await CoreBridge.ensureStarted();
                  await _refreshHealth();
                  if (mounted) setState(() {});
                },
                icon: const Icon(Icons.restart_alt, size: 16),
                label: Text(
                  _online ? '重启核心' : '重试启动核心（${CoreBridge.status}）',
                  style: const TextStyle(fontSize: 11),
                ),
              ),
              // 核心 .so 被系统清理或写坏时，重试也是同一个坏文件；
              // 「重建核心」会把解出来的副本删掉重新解一次。
              if (!_online)
                TextButton.icon(
                  onPressed: () async {
                    await CoreBridge.rebuild();
                    await _refreshHealth();
                    if (mounted) setState(() {});
                  },
                  icon: const Icon(Icons.auto_fix_high, size: 16),
                  label: const Text('重建核心（重新解包）',
                      style: TextStyle(fontSize: 11)),
                ),
              const Text(
                '手机上没有系统级代理开关，需要在 Wi-Fi 设置里手动填代理地址；'
                'VPN 方式的应用内接管还没做（复刻中）。',
                style: TextStyle(fontSize: 11, color: MolanTheme.textDim),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _permBlock() {
    return FutureBuilder<Map<String, bool>>(
      future: NativeHost.permissionState(),
      builder: (context, snap) {
        final data = snap.data ?? const <String, bool>{};
        if (data.isEmpty) {
          return const Text('这台设备不需要额外权限',
              style: TextStyle(fontSize: 11, color: MolanTheme.textDim));
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final e in data.entries)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Row(
                  children: [
                    Icon(e.value ? Icons.check_circle_outline : Icons.error_outline,
                        size: 13,
                        color: e.value ? MolanTheme.mint : MolanTheme.danger),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(NativeHost.label(e.key),
                          style: const TextStyle(fontSize: 11)),
                    ),
                    Text(e.value ? '已授予' : '未授予',
                        style: TextStyle(
                            fontSize: 11,
                            color: e.value ? MolanTheme.mint : MolanTheme.danger)),
                  ],
                ),
              ),
            const SizedBox(height: 4),
            Row(
              children: [
                TextButton(
                  onPressed: NativeHost.openAppSettings,
                  child: const Text('去系统设置', style: TextStyle(fontSize: 12)),
                ),
                TextButton(
                  onPressed: NativeHost.openWifiSettings,
                  child: const Text('Wi-Fi 设置', style: TextStyle(fontSize: 12)),
                ),
                if (data['special.ALL_FILES'] == false)
                  TextButton(
                    onPressed: () async {
                      await NativeHost.requestAllFiles();
                      if (mounted) setState(() {});
                    },
                    child: const Text('开启所有文件访问',
                        style: TextStyle(fontSize: 12, color: MolanTheme.mint)),
                  ),
                if (data['special.BATTERY'] == false)
                  TextButton(
                    onPressed: () async {
                      await NativeHost.requestIgnoreBattery();
                      if (mounted) setState(() {});
                    },
                    child: const Text('关闭电池优化',
                        style: TextStyle(fontSize: 12, color: MolanTheme.mint)),
                  ),
              ],
            ),
          ],
        );
      },
    );
  }

  Widget _card({
    required IconData icon,
    required String title,
    String? subtitle,
    Widget? trailing,
    Widget? child,
  }) =>
      Container(
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(
          color: MolanTheme.inkSoft,
          borderRadius: BorderRadius.circular(10),
          border: Border.all(color: MolanTheme.inkLine),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(icon, size: 16, color: MolanTheme.mint),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(title,
                      style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
                ),
                if (trailing != null) trailing,
              ],
            ),
            if (subtitle != null)
              Padding(
                padding: const EdgeInsets.only(top: 2, left: 24),
                child: Text(subtitle,
                    style: const TextStyle(fontSize: 11, color: MolanTheme.textDim)),
              ),
            if (child != null)
              Padding(padding: const EdgeInsets.only(top: 10), child: child),
          ],
        ),
      );
}

/// 手机上的根证书页：看内容、复制、导出。
class _CertPage extends StatefulWidget {
  const _CertPage({required this.api});

  final CoreApi api;

  @override
  State<_CertPage> createState() => _CertPageState();
}

class _CertPageState extends State<_CertPage> {
  String _pem = '';
  String _status = '';
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final pem = await widget.api.caPemText();
      if (mounted) setState(() => _pem = pem);
    } catch (e) {
      if (mounted) setState(() => _pem = '读取失败：$e');
    }
  }

  /// 从系统文件管理器挑 PEM / CRT / DER 导入。
  Future<void> _import() async {
    setState(() => _busy = true);
    try {
      final picked = await NativeHost.openDocument(
        mimeTypes: const [
          'application/x-pem-file',
          'application/x-x509-ca-cert',
          'application/pkix-cert',
          'application/octet-stream',
          'text/plain',
        ],
      );
      if (picked == null) {
        setState(() => _status = '已取消');
        return;
      }
      final res = await widget.api.importCaBytes(picked.bytes);
      await _load();
      if (!mounted) return;
      setState(() => _status = res['ok'] == true
          ? '已导入 ${picked.name}（${picked.bytes.length} B）\n指纹 ${res['fingerprint']}\n'
              '${res['signing'] == true ? '可以签发叶证书' : '只有证书没有私钥，只能当受信证书'}'
          : '导入失败：${res['error']}');
    } catch (e) {
      setState(() => _status = '导入失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 重新生成一把（旧的自动备份）。
  Future<void> _generate() async {
    setState(() => _busy = true);
    try {
      final res = await widget.api.generateCa(
        commonName: 'Molan-Req Root CA',
        organization: 'Molan',
        days: 3650,
      );
      await _load();
      if (!mounted) return;
      setState(() => _status = res['ok'] == true
          ? '新根证书已生效\nCN ${res['commonName']} · ${res['days']} 天\n指纹 ${res['fingerprint']}'
          : '生成失败：${res['error']}');
    } catch (e) {
      setState(() => _status = '生成失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 私钥导出的二次确认。
  Future<bool> _confirmPrivateKey() async {
    if (!mounted) return false;
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('导出根 CA 私钥？', style: TextStyle(fontSize: 15)),
        content: const Text(
          '导出的 PEM 里包含私钥。任何拿到这个文件的人都能伪造任意 HTTPS 站点，'
          '装到别的设备上就等于把中间人能力交出去。\n\n'
          '只在换机迁移时导出，用完记得删掉。',
          style: TextStyle(fontSize: 12, color: MolanTheme.textDim),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('算了')),
          TextButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('确认导出', style: TextStyle(color: MolanTheme.danger)),
          ),
        ],
      ),
    );
    return ok ?? false;
  }

  /// 导出「证书 + 私钥」到手机里（自己选目录）。
  Future<void> _export() async {
    if (!await _confirmPrivateKey()) return;
    setState(() => _busy = true);
    try {
      final pem = await widget.api.caExportText();
      final saved = await NativeHost.saveDocument(
        name: 'molan-req-ca.pem',
        mime: 'application/x-pem-file',
        bytes: Uint8List.fromList(utf8.encode(pem)),
      );
      setState(() => _status = saved == null ? '已取消' : '已导出 $saved');
    } catch (e) {
      setState(() => _status = '导出失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 交给系统证书安装器（写到「下载」再拉起安装界面）。
  Future<void> _install() async {
    setState(() => _busy = true);
    try {
      final pem = await widget.api.caPemText();
      final r = await NativeHost.installCa(pem);
      setState(() => _status = r.ok ? r.message : '安装失败：${r.message}');
    } catch (e) {
      setState(() => _status = '安装失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            '手机上装根证书：点「装进系统信任库」后按系统提示确认即可；'
            'Android 7 起应用默认不信任用户证书，第三方应用抓包要在目标应用里单独放行。',
            style: TextStyle(fontSize: 11, color: MolanTheme.textDim, height: 1.6),
          ),
          const SizedBox(height: 10),
          Wrap(spacing: 8, runSpacing: 8, children: [
            FilledButton.icon(
              onPressed: _busy ? null : _import,
              icon: const Icon(Icons.file_open_outlined, size: 16),
              label: const Text('从文件导入', style: TextStyle(fontSize: 12)),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _generate,
              icon: const Icon(Icons.autorenew, size: 16),
              label: const Text('生成根证书', style: TextStyle(fontSize: 12)),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _export,
              icon: const Icon(Icons.ios_share, size: 16),
              label: const Text('导出 PEM', style: TextStyle(fontSize: 12)),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _install,
              icon: const Icon(Icons.verified_user_outlined, size: 16),
              label: const Text('装进系统信任库', style: TextStyle(fontSize: 12)),
            ),
          ]),
          if (_status.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: SelectableText(_status,
                  style: const TextStyle(fontSize: 11, color: MolanTheme.mint, height: 1.5)),
            ),
          const SizedBox(height: 10),
          Expanded(
            child: Container(
              width: double.infinity,
              padding: const EdgeInsets.all(8),
              decoration: BoxDecoration(
                color: MolanTheme.ink,
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: MolanTheme.inkLine),
              ),
              child: SingleChildScrollView(
                child: SelectableText(
                  _pem.isEmpty ? '加载中…' : _pem,
                  style: const TextStyle(fontSize: 10, fontFamily: 'monospace'),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}