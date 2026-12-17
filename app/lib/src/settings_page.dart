import 'package:flutter/material.dart';

import 'api.dart';
import 'theme.dart';

/// 设置页：保存位置（本地/WebDAV/FTP）、检测更新、内置运行时、导入证书。
class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key, this.api, this.currentVersion = '0.8.1'});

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

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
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
      });
    } catch (e) {
      if (mounted) setState(() => _status = '连不上核心：$e');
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

  Future<void> _importCa() async {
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

  @override
  Widget build(BuildContext context) {
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        _card('保存位置', [
          Row(children: [
            DropdownButton<String>(
              value: _kind,
              items: const [
                DropdownMenuItem(value: 'local', child: Text('本地')),
                DropdownMenuItem(value: 'webdav', child: Text('WebDAV（坚果云 / Nextcloud / 群晖）')),
                DropdownMenuItem(value: 'ftp', child: Text('FTP')),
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
          Wrap(spacing: 10, children: [
            FilledButton(onPressed: _busy ? null : _saveCfg, child: const Text('保存配置')),
            OutlinedButton(onPressed: _busy ? null : () => _snapshot(true), child: const Text('立即备份')),
            OutlinedButton(onPressed: _busy ? null : () => _snapshot(false), child: const Text('从云端恢复')),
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
          if (_runtimes.isEmpty)
            const Text('读取中…', style: TextStyle(color: MolanTheme.textDim, fontSize: 12))
          else
            ..._runtimes.entries.map((e) => Padding(
                  padding: const EdgeInsets.only(bottom: 6),
                  child: Text(
                    '${e.key}：${(e.value as Map)['version']}（${(e.value as Map)['source']}）',
                    style: const TextStyle(fontSize: 12),
                  ),
                )),
        ]),
        _card('根证书', [
          const Text('把手机代理指到本机 9090 端口，浏览器打开 https://reqable.com/cert 即可下载证书。',
              style: TextStyle(color: MolanTheme.textDim, fontSize: 12)),
          const SizedBox(height: 10),
          TextField(
            controller: _ca,
            maxLines: 5,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 11),
            decoration: const InputDecoration(hintText: '粘贴自己的 PEM（BEGIN CERTIFICATE + PRIVATE KEY）'),
          ),
          const SizedBox(height: 10),
          OutlinedButton(onPressed: _busy ? null : _importCa, child: const Text('导入证书')),
        ]),
        if (_status.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 12),
            child: SelectableText(_status,
                style: const TextStyle(color: MolanTheme.mint, fontSize: 12)),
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
