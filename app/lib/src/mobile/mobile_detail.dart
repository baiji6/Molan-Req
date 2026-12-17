import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../api.dart';
import '../models.dart';
import '../session_detail.dart';
import '../theme.dart';

/// 手机上详情是整页：顶栏给方法/状态/主机，下面是复用桌面版的九个 Tab。
class MobileDetail extends StatelessWidget {
  const MobileDetail({super.key, required this.record, this.api});

  final CaptureRecord record;
  final CoreApi? api;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        backgroundColor: MolanTheme.inkSoft,
        titleSpacing: 4,
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('${record.method} ${record.status}',
                style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
            Text(record.host,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontSize: 10, color: MolanTheme.textDim)),
          ],
        ),
        actions: [
          IconButton(
            tooltip: '复制地址',
            icon: const Icon(Icons.link, size: 18),
            onPressed: () async {
              await Clipboard.setData(ClipboardData(text: record.url));
              if (context.mounted) {
                ScaffoldMessenger.of(context)
                    .showSnackBar(const SnackBar(content: Text('地址已复制')));
              }
            },
          ),
          IconButton(
            tooltip: '重放',
            icon: const Icon(Icons.replay, size: 18),
            onPressed: api == null
                ? null
                : () async {
                    try {
                      await api!.replay(record.id);
                      if (context.mounted) {
                        ScaffoldMessenger.of(context)
                            .showSnackBar(const SnackBar(content: Text('已重放，列表里看新记录')));
                      }
                    } catch (e) {
                      if (context.mounted) {
                        ScaffoldMessenger.of(context)
                            .showSnackBar(SnackBar(content: Text('重放失败：$e')));
                      }
                    }
                  },
          ),
        ],
      ),
      body: SessionDetail(record: record, api: api),
    );
  }
}
