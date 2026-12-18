import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'api.dart';
import 'native.dart';
import 'theme.dart';

/// 设置页：保存位置（本地/WebDAV/FTP + 文件备份）、检测更新、内置运行时、证书。
///
/// 手机上几个「必须要系统参与」的动作用 `NativeHost` 走原生通道：
/// 导入证书 / 恢复备份要调系统文件选择器，导出证书 / 备份要调「另存为」，
/// 装根证书要交给系统证书安装器 —— 都不能自己写死路径。
class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key, this.api, this.currentVersion = '0.9.2'});

  final CoreApi? api;
  final String currentVersion;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  late final CoreApi _api = widget.api ?? CoreApi();
  final _url = TextEditingController();
  final _user = TextEditingController();
  final _pass = TextEditingController();
  final _path = TextEditingController(text: 'molan-req/backup.json');
  final _ca = TextEditingController();

  String _kind = 'local';
  String _status = '';
  Map<String, dynamic> _runtimes = const {};
  Map<String, dynamic> _update = const {};
  bool _busy = false;
  bool _loaded = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    for (final c in [_url, _user, _pass, _path, _ca]) {
      c.dispose();
    }
    super.dispose();
  }

  Future<void> _load() async {
    setState(() => _busy = true);
    try {
      final cfg = (await _api.storageConfig())['config'] as Map<String, dynamic>? ?? const {};
      final rt = await _api.runtimes();
      if (!mounted) return;
      setState(() {
        _kind = (cfg['kind'] ?? 'local').toString();
        _url.text = (cfg['url'] ?? '').toString();
        _user.text = (cfg['username'] ?? '').toString();
        _path.text = (cfg['path'] ?? 'molan-req/backup.json').toString();
        _runtimes = rt;
        _loaded = true;
        _status = '';
      });
    } catch (e) {
      // 以前这里只写一句「连不上核心」，卡里还是「读取中…」永远转圈
      if (mounted) {
        setState(() {
          _loaded = true;
          _status = '连不上核心：$e';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _saveCfg() async {
    setState(() => _busy = true);
    try {
      final res = await _api.setStorage({
        'kind': _kind,
        'url': _url.text.trim(),
        'username': _user.text.trim(),
        'password': _pass.text,
        'path': _path.text.trim(),
      });
      setState(() => _status = '配置已保存：${res['config']}');
    } catch (e) {
      setState(() => _status = '保存失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  Future<void> _snapshot(bool save) async {
    setState(() => _busy = true);
    try {
      final res = save ? await _api.saveSnapshot() : await _api.loadSnapshot();
      setState(() => _status = save
          ? '已备份 ${res['bytes']} 字节 → ${res['dest']}'
          : '已恢复：导入 ${res['imported']} 条');
    } catch (e) {
      setState(() => _status = '失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 备份到手机里任意位置：核心出 JSON，系统选择器负责落地。
  Future<void> _backupToFile() async {
    setState(() => _busy = true);
    try {
      final text = await _api.backupJson();
      final stamp = DateTime.now()
          .toIso8601String()
          .replaceAll(RegExp(r'[:.]'), '-')
          .substring(0, 19);
      final saved = await NativeHost.saveDocument(
        name: 'molan-req-backup-$stamp.json',
        mime: 'application/json',
        bytes: Uint8List.fromList(utf8.encode(text)),
      );
      setState(() => _status = saved == null
          ? '已取消'
          : '已备份 ${(text.length / 1024).toStringAsFixed(1)} KB → $saved');
    } catch (e) {
      setState(() => _status = '备份失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 从手机里挑一个备份 JSON 恢复。
  Future<void> _restoreFromFile() async {
    setState(() => _busy = true);
    try {
      final picked = await NativeHost.openDocument(
        mimeTypes: const ['application/json', 'text/plain', 'application/octet-stream'],
      );
      if (picked == null) {
        setState(() => _status = '已取消');
        return;
      }
      final res = await _api.restoreBackup(utf8.decode(picked.bytes, allowMalformed: true));
      setState(() => _status =
          '已从 ${picked.name} 恢复：${res['imported']} 条记录，${(res['files'] as List?)?.length ?? 0} 个配置文件');
    } catch (e) {
      setState(() => _status = '恢复失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  Future<void> _checkUpdate() async {
    setState(() => _busy = true);
    try {
      final res = await _api.checkUpdate(widget.currentVersion);
      setState(() => _update = res);
    } catch (e) {
      setState(() => _status = '检查更新失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 从系统文件选择器导入（PEM / CRT / DER 都吃）。
  Future<void> _importCaFromFile() async {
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
      final res = await _api.importCaBytes(picked.bytes);
      if (!mounted) return;
      setState(() => _status = res['ok'] == true
          ? '已导入 ${picked.name}（${picked.bytes.length} B）\n'
              '指纹 ${res['fingerprint']}\n'
              '${res['signing'] == true ? '可以签发叶证书' : '只有证书没有私钥，只能当受信证书用'}\n'
              '${res['note'] ?? ''}'
          : '导入失败：${res['error']}');
    } catch (e) {
      setState(() => _status = '导入失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 粘贴框里的 PEM。
  Future<void> _importCaText() async {
    if (_ca.text.trim().isEmpty) {
      setState(() => _status = '粘贴框是空的');
      return;
    }
    setState(() => _busy = true);
    try {
      final res = await _api.importCa(_ca.text);
      setState(() => _status = res['ok'] == true
          ? '证书已导入，指纹 ${res['fingerprint']}（重启核心生效）'
          : '导入失败：${res['error']}');
    } catch (e) {
      setState(() => _status = '导入失败：$e');
    } finally {
      setState(() => _busy = false);
    }
  }

  /// 一键重新生成根 CA。
  Future<void> _generateCa() async {
    final cn = TextEditingController(text: 'Molan-Req Root CA');
    final org = TextEditingController(text: 'Molan');
    var days = 3650;
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: MolanTheme.inkSoft,
        title: const Text('生成根证书', style: TextStyle(fontSize: 15)),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: cn,
              style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
              decoration: const InputDecoration(labelText: 'Common Name'),
            ),
            TextField(
              controller: org,
              style: const TextStyle(fontSize: 13, fontFamily: 'monospace'),
              decoration: const InputDecoration(labelText: '组织（可空）'),
            ),
            const SizedBox(height: 8),
            StatefulBuilder(
              builder: (ctx2, setLocal) => Row(
                children: [
                  const Text('有效期', style: TextStyle(fontSize: 12, color: MolanTheme.textDim)),
                  const SizedBox(width: 10),
                  DropdownButton<int>(
                    value: days,
                    dropdownColor: MolanTheme.inkSoft,
                    items: const [
                      DropdownMenuItem(value: 365, child: Text('1 年', style: TextStyle(fontSize: 12))),
                      DropdownMenuItem(value: 1095, child: Text('3 年', style: TextStyle(fontSize: 12))),
                      DropdownMenuItem(value: 3650, child: Text('10 年', style: TextStyle(fontSize: 12))),
                    ],
                    onChanged: (v) => setLocal(() => days = v ?? 3650),
                  ),
                ],
              ),
            ),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('取消')),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('生成')),
        ],
      ),
    );
    if (ok != true) return;
    setState(() => _busy = true);
    try {
      final res = await _api.generateCa(
        commonName: cn.text.trim(),
        organization: org.text.trim(),
        days: days,
      );
      setState(() => _status = res['ok'] == true
          ? '新根证书已生效\nCN ${res['commonName']} · ${res['days']} 天\n'
              '指纹 ${res['fingerprint']}\n旧的那组备份在 ${res['backup']}'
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

  /// 导出「证书 + 私钥」PEM 到手机里。
  Future<void> _exportCa() async {
    // 私钥一旦落到别人手里就能伪造任意 HTTPS 站点，先问一句再导
    if (!await _confirmPrivateKey()) return;
    setState(() => _busy = true);
    try {
      final pem = await _api.caExportText();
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

  /// 交给系统证书安装器。
  Future<void> _installCa() async {
    setState(() => _busy = true);
    try {
      final pem = await _api.caPemText();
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
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        _card('保存位置', [
          Row(children: [
            DropdownButton<String>(
              value: _kind,
              dropdownColor: MolanTheme.inkSoft,
              items: const [
                DropdownMenuItem(value: 'local', child: Text('本地', style: TextStyle(fontSize: 13))),
                DropdownMenuItem(
                    value: 'webdav',
                    child: Text('WebDAV（坚果云 / Nextcloud / 群晖）', style: TextStyle(fontSize: 13))),
                DropdownMenuItem(value: 'ftp', child: Text('FTP', style: TextStyle(fontSize: 13))),
              ],
              onChanged: (v) => setState(() => _kind = v ?? 'local'),
            ),
            const SizedBox(width: 12),
            if (_kind != 'local')
              Expanded(child: _field(_kind == 'ftp' ? 'host:port' : '服务器地址 (https://…)', _url)),
          ]),
          if (_kind != 'local') ...[
            const SizedBox(height: 10),
            Row(children: [
              Expanded(child: _field('用户名', _user)),
              const SizedBox(width: 10),
              Expanded(child: _field('密码 / 应用密码', _pass, obscure: true)),
            ]),
          ],
          const SizedBox(height: 10),
          _field('远端文件名', _path),
          const SizedBox(height: 12),
          Wrap(spacing: 10, runSpacing: 8, children: [
            FilledButton(onPressed: _busy ? null : _saveCfg, child: const Text('保存配置')),
            OutlinedButton(onPressed: _busy ? null : () => _snapshot(true), child: const Text('备份到远端')),
            OutlinedButton(onPressed: _busy ? null : () => _snapshot(false), child: const Text('从远端恢复')),
          ]),
          const Divider(height: 22),
          const Text(
            '存到手机里（走系统文件管理器，自己选目录）',
            style: TextStyle(fontSize: 11, color: MolanTheme.textDim),
          ),
          const SizedBox(height: 8),
          Wrap(spacing: 10, runSpacing: 8, children: [
            OutlinedButton.icon(
              onPressed: _busy ? null : _backupToFile,
              icon: const Icon(Icons.save_alt, size: 16),
              label: const Text('保存备份到文件'),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _restoreFromFile,
              icon: const Icon(Icons.settings_backup_restore, size: 16),
              label: const Text('从文件恢复'),
            ),
          ]),
        ]),
        _card('检测更新', [
          Row(children: [
            Text('当前版本 ${widget.currentVersion}',
                style: const TextStyle(color: MolanTheme.textDim, fontSize: 12)),
            const SizedBox(width: 12),
            FilledButton(onPressed: _busy ? null : _checkUpdate, child: const Text('检查更新')),
          ]),
          if (_update.isNotEmpty) ...[
            const SizedBox(height: 10),
            Text(
              _update['ok'] == true
                  ? '最新 ${_update['latest']}　${_update['needUpdate'] == true ? '有新版' : '已是最新'}'
                  : '检查失败：${_update['error']}',
              style: TextStyle(
                color: _update['needUpdate'] == true ? MolanTheme.mint : MolanTheme.textDim,
                fontSize: 12,
              ),
            ),
          ],
        ]),
        _card('内置运行时', [
          if (!_loaded)
            const Text('读取中…', style: TextStyle(color: MolanTheme.textDim, fontSize: 12))
          else if (_runtimes.isEmpty)
            Row(children: [
              const Expanded(
                child: Text('核心没连上，读不到运行时状态',
                    style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
              ),
              TextButton(onPressed: _busy ? null : _load, child: const Text('重试')),
            ])
          else ...[
            ..._runtimes.entries.map((e) {
              final m = e.value as Map;
              final src = '${m['source']}';
              final tag = switch (src) {
                'embedded' => '内置（进程内）',
                'bundled' => '随包可执行文件',
                _ => '未内置',
              };
              return Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Row(children: [
                  Icon(
                    src == 'missing' ? Icons.remove_circle_outline : Icons.check_circle_outline,
                    size: 13,
                    color: src == 'missing' ? MolanTheme.danger : MolanTheme.mint,
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Text('${e.key} · ${m['version']}　$tag',
                        style: const TextStyle(fontSize: 12)),
                  ),
                ]),
              );
            }),
            const SizedBox(height: 4),
            const Text(
              '两个解释器都编进了核心本身（JS 用 boa、Python 用 RustPython），'
              '手机上不需要任何外部程序；「工具 → 脚本 JS/Python」里可以直接跑。',
              style: TextStyle(fontSize: 11, color: MolanTheme.textDim),
            ),
          ],
        ]),
        _card('根证书', [
          const Text(
            '导入：PEM / .crt / DER 都行，直接调系统文件管理器挑；'
            '只有证书没有私钥时只会存成受信证书，不会拿它签叶证书。',
            style: TextStyle(color: MolanTheme.textDim, fontSize: 12),
          ),
          const SizedBox(height: 10),
          Wrap(spacing: 10, runSpacing: 8, children: [
            FilledButton.icon(
              onPressed: _busy ? null : _importCaFromFile,
              icon: const Icon(Icons.file_open_outlined, size: 16),
              label: const Text('从文件导入'),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _generateCa,
              icon: const Icon(Icons.autorenew, size: 16),
              label: const Text('生成根证书'),
            ),
          ]),
          const SizedBox(height: 8),
          Wrap(spacing: 10, runSpacing: 8, children: [
            OutlinedButton.icon(
              onPressed: _busy ? null : _exportCa,
              icon: const Icon(Icons.ios_share, size: 16),
              label: const Text('导出到文件'),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : _installCa,
              icon: const Icon(Icons.verified_user_outlined, size: 16),
              label: const Text('装进系统信任库'),
            ),
          ]),
          const SizedBox(height: 12),
          const Text('或者直接粘贴：',
              style: TextStyle(color: MolanTheme.textDim, fontSize: 11)),
          const SizedBox(height: 6),
          TextField(
            controller: _ca,
            maxLines: 4,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 11),
            decoration: const InputDecoration(
                hintText: 'PEM（BEGIN CERTIFICATE + PRIVATE KEY）'),
          ),
          const SizedBox(height: 8),
          OutlinedButton(onPressed: _busy ? null : _importCaText, child: const Text('导入粘贴内容')),
        ]),
        if (_status.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 12),
            child: SelectableText(_status,
                style: const TextStyle(color: MolanTheme.mint, fontSize: 12, height: 1.5)),
          ),
      ],
    );
  }

  Widget _card(String title, List<Widget> children) => Container(
        margin: const EdgeInsets.only(bottom: 14),
        padding: const EdgeInsets.all(14),
        decoration: BoxDecoration(
          color: MolanTheme.inkSoft,
          borderRadius: BorderRadius.circular(10),
          border: Border.all(color: MolanTheme.inkLine),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(title, style: const TextStyle(fontWeight: FontWeight.w600)),
            const SizedBox(height: 12),
            ...children,
          ],
        ),
      );

  Widget _field(String label, TextEditingController c, {bool obscure = false}) => TextField(
        controller: c,
        obscureText: obscure,
        style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
        decoration: InputDecoration(labelText: label),
      );
}
