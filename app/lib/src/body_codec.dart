/// 响应体的二次解码：URL 百分号、表单、HTML 实体、Base64、hex。
///
/// 这些都是**看的时候**才做的事，不改原始字节：抓包记录里存的还是服务器
/// 发过来的东西，解码只是给人眼看的另一种视图。所以这里全是纯函数，
/// 不碰网络，也不碰文件。
library;

/// 逐字节做 URL 百分号解码。
///
/// 和 `Uri.decodeComponent` 的区别：
/// - 不把 `+` 当空格（那是表单规则，见 [formDecode]）；
/// - 遇到不合法转义（`%zz`、结尾单个 `%`）原样保留，不抛异常，
///   抓包场景里经常有半截被截断的串，抛异常就没法看了。
String urlDecode(String s) {
  final src = utf8Encode(s);
  final out = <int>[];
  for (var i = 0; i < src.length; i++) {
    final c = src[i];
    if (c == 0x25 && i + 2 < src.length) {
      final hi = _hexVal(src[i + 1]);
      final lo = _hexVal(src[i + 2]);
      if (hi >= 0 && lo >= 0) {
        out.add((hi << 4) | lo);
        i += 2;
        continue;
      }
    }
    out.add(c);
  }
  return safeUtf8(out);
}

/// `application/x-www-form-urlencoded`：`%XX` 之外还要把 `+` 当空格。
String formDecode(String s) => urlDecode(s.replaceAll('+', ' '));

/// 常见 HTML 实体。数字实体（`&#x1F600;` / `&#128512;`）也认。
String htmlEntityDecode(String s) {
  const named = {
    'amp': '&',
    'lt': '<',
    'gt': '>',
    'quot': '"',
    'apos': "'",
    'nbsp': ' ',
    'hellip': '…',
    'mdash': '—',
    'ndash': '–',
    'lsquo': '‘',
    'rsquo': '’',
    'ldquo': '“',
    'rdquo': '”',
    'copy': '©',
    'reg': '®',
    'trade': '™',
    'times': '×',
    'divide': '÷',
  };
  return s.replaceAllMapped(RegExp(r'&(#x?[0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*);'), (m) {
    final body = m.group(1)!;
    if (body.startsWith('#x') || body.startsWith('#X')) {
      final v = int.tryParse(body.substring(2), radix: 16);
      return v == null ? m.group(0)! : String.fromCharCode(v);
    }
    if (body.startsWith('#')) {
      final v = int.tryParse(body.substring(1));
      return v == null ? m.group(0)! : String.fromCharCode(v);
    }
    return named[body.toLowerCase()] ?? m.group(0)!;
  });
}

/// Base64 解码（顺手去掉换行和空白）。解不出来就返回 null。
String? base64Decode(String s) {
  final clean = s.replaceAll(RegExp(r'\s'), '');
  if (clean.isEmpty || clean.length % 4 == 1) return null;
  final out = <int>[];
  var buf = 0;
  var bits = 0;
  for (final ch in clean.codeUnits) {
    final v = _b64Val(ch);
    if (v < 0) {
      if (ch == 0x3d) break; // '=' 结束
      return null;
    }
    buf = (buf << 6) | v;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out.add((buf >> bits) & 0xff);
    }
  }
  return safeUtf8(out);
}

/// `48656c6c6f` -> `Hello`
String? hexDecode(String s) {
  final clean = s.replaceAll(RegExp(r'[^0-9a-fA-F]'), '');
  if (clean.isEmpty || clean.length.isOdd) return null;
  final out = <int>[];
  for (var i = 0; i < clean.length; i += 2) {
    out.add(int.parse(clean.substring(i, i + 2), radix: 16));
  }
  return safeUtf8(out);
}

/// 按顺序把能解的都解一遍：URL → HTML 实体 → Base64（只在看起来像 base64 时）。
///
/// 「看起来像」的判据很保守：全是 base64 字符、长度 ≥ 16、长度是 4 的倍数，
/// 而且解出来的东西大部分是可打印字符。这样正常文本不会被莫名其妙地解坏。
String decodeAll(String s) {
  var cur = s;
  for (var round = 0; round < 3; round++) {
    final before = cur;
    if (cur.contains('%')) cur = urlDecode(cur);
    if (cur.contains('&') && cur.contains(';')) cur = htmlEntityDecode(cur);
    if (_looksBase64(cur)) {
      final d = base64Decode(cur.trim());
      if (d != null && _mostlyPrintable(d)) cur = d;
    }
    if (cur == before) break;
  }
  return cur;
}

bool _looksBase64(String s) {
  final t = s.trim();
  if (t.length < 16 || t.length % 4 != 0) return false;
  return RegExp(r'^[A-Za-z0-9+/]+={0,2}$').hasMatch(t);
}

bool _mostlyPrintable(String s) {
  if (s.isEmpty) return false;
  var ok = 0;
  for (final c in s.runes) {
    if (c == 0x09 || c == 0x0a || c == 0x0d || (c >= 0x20 && c != 0x7f)) ok++;
  }
  return ok / s.runes.length > 0.9;
}

/// 宽松的 UTF-8 还原：坏字节用 `\xNN` 表示，绝不丢内容、也不抛异常。
String safeUtf8(List<int> bytes) {
  final sb = StringBuffer();
  var i = 0;
  while (i < bytes.length) {
    final b = bytes[i];
    int? cp;
    int need = 0;
    if (b < 0x80) {
      cp = b;
    } else if (b >= 0xc2 && b <= 0xdf) {
      cp = b & 0x1f;
      need = 1;
    } else if (b >= 0xe0 && b <= 0xef) {
      cp = b & 0x0f;
      need = 2;
    } else if (b >= 0xf0 && b <= 0xf4) {
      cp = b & 0x07;
      need = 3;
    }
    if (cp == null) {
      sb.write(_esc(b));
      i++;
      continue;
    }
    if (i + need > bytes.length - 1) {
      // 后面没跟上后续字节（截断了）
      sb.write(_esc(b));
      i++;
      continue;
    }
    var ok = true;
    for (var k = 1; k <= need; k++) {
      final c = bytes[i + k];
      if (c & 0xc0 != 0x80) {
        ok = false;
        break;
      }
      cp = (cp! << 6) | (c & 0x3f);
    }
    if (!ok) {
      sb.write(_esc(b));
      i++;
      continue;
    }
    sb.write(String.fromCharCode(cp!));
    i += need + 1;
  }
  return sb.toString();
}

String _esc(int b) => '\\x${b.toRadixString(16).padLeft(2, '0')}';

int _hexVal(int c) {
  if (c >= 0x30 && c <= 0x39) return c - 0x30;
  if (c >= 0x41 && c <= 0x46) return c - 0x41 + 10;
  if (c >= 0x61 && c <= 0x66) return c - 0x61 + 10;
  return -1;
}

int _b64Val(int c) {
  if (c >= 0x41 && c <= 0x5a) return c - 0x41;
  if (c >= 0x61 && c <= 0x7a) return c - 0x61 + 26;
  if (c >= 0x30 && c <= 0x39) return c - 0x30 + 52;
  if (c == 0x2b) return 62;
  if (c == 0x2f) return 63;
  if (c == 0x2d) return 62; // url-safe
  if (c == 0x5f) return 63;
  return -1;
}

/// 把一个 rune 编码成 UTF-8 字节（不依赖 dart:convert，纯算术）。
List<int> utf8Encode(String ch) {
  final out = <int>[];
  for (final cp in ch.runes) {
    if (cp < 0x80) {
      out.add(cp);
    } else if (cp < 0x800) {
      out.add(0xc0 | (cp >> 6));
      out.add(0x80 | (cp & 0x3f));
    } else if (cp < 0x10000) {
      out.add(0xe0 | (cp >> 12));
      out.add(0x80 | ((cp >> 6) & 0x3f));
      out.add(0x80 | (cp & 0x3f));
    } else {
      out.add(0xf0 | (cp >> 18));
      out.add(0x80 | ((cp >> 12) & 0x3f));
      out.add(0x80 | ((cp >> 6) & 0x3f));
      out.add(0x80 | (cp & 0x3f));
    }
  }
  return out;
}
