import 'models.dart';

/// 列表过滤：支持自由文本、`method:GET`、`status:2xx`、`host:` 与 `-` 取反。
bool matchesFilter(CaptureRecord r, String query) {
  final terms = query.trim().split(RegExp(r'\s+')).where((t) => t.isNotEmpty);
  for (final rawTerm in terms) {
    var term = rawTerm;
    var negate = false;
    while (term.startsWith('-') && term.length > 1) {
      negate = !negate;
      term = term.substring(1);
    }
    final hit = _matchTerm(r, term.toLowerCase());
    if (negate ? hit : !hit) return false;
  }
  return true;
}

bool _matchTerm(CaptureRecord r, String term) {
  final colon = term.indexOf(':');
  if (colon > 0) {
    final key = term.substring(0, colon);
    final value = term.substring(colon + 1);
    switch (key) {
      case 'method':
        return r.method.toLowerCase() == value;
      case 'status':
        if (value.endsWith('xx') && value.length == 3) {
          final base = int.tryParse(value[0]);
          return base != null && r.status ~/ 100 == base;
        }
        if (value.startsWith('>=')) {
          final n = int.tryParse(value.substring(2));
          return n != null && r.status >= n;
        }
        return r.status.toString() == value;
      case 'host':
        return r.host.toLowerCase().contains(value);
      case 'mime':
        return r.responseBody.mime.toLowerCase().contains(value);
    }
  }
  return r.url.toLowerCase().contains(term) ||
      r.method.toLowerCase().contains(term) ||
      r.status.toString().contains(term);
}
