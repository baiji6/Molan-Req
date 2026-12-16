import 'package:flutter/material.dart';

import 'theme.dart';

/// 极简语法高亮：JSON / JS / Python / 纯文本，不引三方依赖。
class CodeHighlighter {
  static const _jsKeywords = {
    'var', 'let', 'const', 'function', 'return', 'if', 'else', 'for', 'while',
    'new', 'class', 'import', 'export', 'await', 'async', 'try', 'catch',
    'null', 'undefined', 'true', 'false',
  };
  static const _pyKeywords = {
    'def', 'class', 'import', 'from', 'return', 'if', 'elif', 'else', 'for',
    'while', 'try', 'except', 'with', 'as', 'None', 'True', 'False', 'lambda',
    'yield', 'async', 'await',
  };

  static List<TextSpan> spans(String source, {String lang = 'json'}) {
    final keywords = switch (lang) {
      'js' || 'javascript' => _jsKeywords,
      'py' || 'python' => _pyKeywords,
      _ => const <String>{},
    };
    final out = <TextSpan>[];
    var i = 0;
    final buf = StringBuffer();

    void flush([Color? color]) {
      if (buf.isEmpty) return;
      out.add(TextSpan(text: buf.toString(), style: TextStyle(color: color ?? MolanTheme.text)));
      buf.clear();
    }

    while (i < source.length) {
      final c = source[i];
      // 注释
      if ((c == '#' && (lang == 'py' || lang == 'python')) ||
          (c == '/' && i + 1 < source.length && source[i + 1] == '/')) {
        flush();
        final end = source.indexOf('\n', i);
        final stop = end == -1 ? source.length : end;
        out.add(TextSpan(
          text: source.substring(i, stop),
          style: const TextStyle(color: MolanTheme.textDim, fontStyle: FontStyle.italic),
        ));
        i = stop;
        continue;
      }
      // 字符串
      if (c == '"' || c == "'") {
        flush();
        final quote = c;
        var j = i + 1;
        while (j < source.length && source[j] != quote) {
          if (source[j] == '\\') j++;
          j++;
        }
        final stop = (j + 1).clamp(0, source.length);
        out.add(TextSpan(
          text: source.substring(i, stop),
          style: const TextStyle(color: Color(0xFFF0B878)),
        ));
        i = stop;
        continue;
      }
      // 数字
      if (RegExp(r'[0-9]').hasMatch(c)) {
        flush();
        var j = i;
        while (j < source.length && RegExp(r'[0-9a-fA-FxX._]').hasMatch(source[j])) {
          j++;
        }
        out.add(TextSpan(text: source.substring(i, j), style: const TextStyle(color: Color(0xFF8FD6FF))));
        i = j;
        continue;
      }
      // 标识符 / 关键字
      if (RegExp(r'[A-Za-z_$]').hasMatch(c)) {
        flush();
        var j = i;
        while (j < source.length && RegExp(r'[A-Za-z0-9_$]').hasMatch(source[j])) {
          j++;
        }
        final word = source.substring(i, j);
        final isKey = keywords.contains(word);
        out.add(TextSpan(
          text: word,
          style: TextStyle(
            color: isKey ? MolanTheme.mint : MolanTheme.text,
            fontWeight: isKey ? FontWeight.w600 : FontWeight.normal,
          ),
        ));
        i = j;
        continue;
      }
      // JSON 的键（"..." 已处理），标点
      if ('{}[]:,'.contains(c)) {
        flush();
        out.add(TextSpan(text: c, style: const TextStyle(color: MolanTheme.textDim)));
        i++;
        continue;
      }
      buf.write(c);
      i++;
    }
    flush();
    return out;
  }

  /// 尝试把文本按 JSON 美化，失败就原样返回。
  static String pretty(String raw) {
    final trimmed = raw.trim();
    if (!(trimmed.startsWith('{') || trimmed.startsWith('['))) return raw;
    try {
      return const JsonPretty().format(trimmed);
    } catch (_) {
      return raw;
    }
  }
}

class JsonPretty {
  const JsonPretty();
  String format(String raw) {
    var depth = 0;
    final out = StringBuffer();
    var inStr = false;
    for (var i = 0; i < raw.length; i++) {
      final c = raw[i];
      if (c == '"' && (i == 0 || raw[i - 1] != '\\')) inStr = !inStr;
      if (!inStr && (c == '{' || c == '[')) {
        depth++;
        out.write(c);
        out.write('\n');
        out.write('  ' * depth);
      } else if (!inStr && (c == '}' || c == ']')) {
        depth--;
        out.write('\n');
        out.write('  ' * depth);
        out.write(c);
      } else if (!inStr && c == ',') {
        out.write(c);
        out.write('\n');
        out.write('  ' * depth);
      } else {
        out.write(c);
      }
    }
    return out.toString();
  }
}

/// 只读的高亮代码块。
class CodeView extends StatelessWidget {
  const CodeView({super.key, required this.source, this.lang = 'json', this.maxHeight = 320});

  final String source;
  final String lang;
  final double maxHeight;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: double.infinity,
      constraints: BoxConstraints(maxHeight: maxHeight),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: MolanTheme.inkSoft,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: MolanTheme.inkLine),
      ),
      child: SingleChildScrollView(
        child: SelectableText.rich(
          TextSpan(children: CodeHighlighter.spans(source, lang: lang)),
          style: const TextStyle(fontFamily: 'monospace', fontSize: 12, height: 1.5),
        ),
      ),
    );
  }
}
