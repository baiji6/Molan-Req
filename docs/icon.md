---
title: 墨澜（Molan-Req）图标设计与接入
summary: 图标设计说明与各平台接入方式：深墨底 + 白色 M + 薄荷绿状态点，1024 主图与各尺寸 PNG、Android 自适应前景/背景、单色版、Linux 桌面图标均已生成。
---

# 图标设计

## 概念

- **底色 `#0F1B2B`**：接近墨水的深靛蓝，和抓包工具的暗色界面一致，白字对比度 > 15:1，小尺寸也清楚。
- **白色 M**：单笔画、圆头圆角，中间凹谷做成缓曲线，既像字母 M，也像水面下沉的一道波纹（呼应「墨澜」的澜）。
- **薄荷绿点 `#3EE0B0`**：右上角一颗小圆点，代表「正在抓包」的活状态，也是整套 UI 的强调色。

## 几何规格（1024 × 1024 画布）

| 元素 | 参数 |
| --- | --- |
| 圆角矩形 | `x=0 y=0 w=1024 h=1024 rx=228`，填充 `#0F1B2B` |
| M 路径 | 起点 `(268,712)`，竖干到 `y=344`，`Q` 圆肩后斜下至谷底 `(512,~600)`，再对称回到 `(756,712)` |
| 描边 | `stroke-width=92`，`stroke-linecap=round`，`stroke-linejoin=round`，颜色 `#F7FCFF` |
| 状态点 | 圆心 `(806,196)`，半径 `44`，填充 `#3EE0B0` |
| 光学留白 | 左右各 222px、上 262px、下 266px（实测像素统计） |

## 文件清单（`assets/icon/`）

| 文件 | 用途 |
| --- | --- |
| `molan-req.svg` | 源文件，改色/放大都从这里出 |
| `molan-req-1024.png` / `512` / `256` / `192` / `144` / `128` / `96` / `72` / `48` | 商店主图、启动器、favicon 等 |
| `molan-req-foreground-432.png` | Android 自适应图标前景（内容缩到 64% 安全区） |
| `molan-req-background-432.png` | Android 自适应图标背景（纯色） |
| `molan-req-monochrome-432.png` | Android 13+ 主题图标用的单色版 |

## 接入

### Android（自适应图标）

`android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml`：

```xml
<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@mipmap/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
    <monochrome android:drawable="@mipmap/ic_launcher_monochrome" />
</adaptive-icon>
```

把三个 `*-432.png` 分别按密度放进 `mipmap-mdpi`(108)/`hdpi`(162)/`xhdpi`(216)/`xxhdpi`(324)/`xxxhdpi`(432)，
或用 `flutter_launcher_icons` 指定 `assets/icon/molan-req-1024.png` 一次生成。

### Linux 桌面

`.deb` 里已带：

- `/usr/share/icons/hicolor/256x256/apps/molan-req.png`
- `/usr/share/icons/hicolor/128x128/apps/molan-req.png`
- `/usr/share/applications/molan-req.desktop`（`Icon=molan-req`，分类 `Development;Network;`）

### Flutter 内使用

```dart
// pubspec.yaml
flutter:
  assets:
    - assets/icon/

// 关于页
Image.asset('assets/icon/molan-req-192.png', width: 72, height: 72)
```

## 换色

只改两处：底色 `#0F1B2B`、强调色 `#3EE0B0`。M 用 `#F7FCFF` 而不是纯白，是为了在深底上不刺眼。
