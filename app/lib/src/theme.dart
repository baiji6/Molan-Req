import 'package:flutter/material.dart';

/// 与图标一致的配色：深墨底 + 薄荷绿强调。
class MolanTheme {
  static const ink = Color(0xFF0F1B2B);
  static const inkSoft = Color(0xFF16263A);
  static const inkLine = Color(0xFF23364C);
  static const mint = Color(0xFF3EE0B0);
  static const text = Color(0xFFE8F0F8);
  static const textDim = Color(0xFF93A4B8);
  static const danger = Color(0xFFFF9AA8);

  static ThemeData dark() {
    final base = ThemeData.dark(useMaterial3: true);
    return base.copyWith(
      scaffoldBackgroundColor: ink,
      colorScheme: base.colorScheme.copyWith(
        primary: mint,
        secondary: mint,
        surface: inkSoft,
      ),
      dividerColor: inkLine,
      textTheme: base.textTheme.apply(
        bodyColor: text,
        displayColor: text,
        fontFamily: 'monospace',
      ),
      inputDecorationTheme: const InputDecorationTheme(
        isDense: true,
        border: OutlineInputBorder(borderSide: BorderSide(color: inkLine)),
        enabledBorder: OutlineInputBorder(borderSide: BorderSide(color: inkLine)),
        focusedBorder: OutlineInputBorder(borderSide: BorderSide(color: mint)),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(backgroundColor: mint, foregroundColor: ink),
      ),
    );
  }
}
