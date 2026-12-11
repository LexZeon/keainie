# 0036 新环境的 Retina 模式和 DPI 按主屏定；`env set --retina`

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
ADR 0033 让新环境都开 Retina 模式、DPI 192。Wine 的 Retina 模式不看屏幕：开着时一律把主屏的分辨率报成点数的 2 倍、
按 2 倍画（源码确认，docs/research/dpi.md）。主屏是普通显示器（缩放系数 1）时，Windows 程序白白多画 4 倍像素，
全屏游戏默认也会选这个分辨率。用 Mac mini、Mac Studio 接普通显示器的人都会碰到。

## 决定
- 新环境按主屏当前的缩放系数（CoreGraphics：像素宽度 ÷ 点数宽度，公开接口，不要权限）定：
  ≥ 1.5 开 Retina、DPI 192；否则关 Retina、DPI 96。读不到（没有图形界面的会话）按 Retina：Apple 芯片的 Mac 自带的屏都是。
  `env create --retina`、`--dpi` 给了就照用户的。
- 加 `env set <名字> --retina on|off`。和 `--dpi` 一样只改配置，下次启动程序前写进环境（和 DPI 合成一次 `reg import`）；
  要先关掉环境里的程序。配置里新增 `retina_applied`，旧配置当作 true（它们建环境时都写过 Retina 开）。
- 不自动跟着主屏变：换了主屏，游戏的界面大小会跟着变，由用户决定。`doctor` 的 `display-dpi` 按当前主屏列出对不上的环境：
  普通显示器上开着 Retina 的（多画像素），Retina 屏上关着的（发糊），开着 Retina、DPI 还是 96 的（只有一半大）。
- 顺带修好：建完环境用 `wineserver -k` 结束初始化的会话。否则接着运行的程序拿到写 Retina 之前的屏幕大小
  （Retina 屏上 1280x720，应该是 2560x1440）。`env create` 多 0.2～0.4 秒，比等会话自己退出（3.5 秒）快。

## 后果
- 普通显示器上的新环境不再多画像素；Retina 屏上和以前一样。
- 缩放系数在 1.5 以下但不是 1 的情况（很少见）按普通显示器处理。
- Retina 主屏加普通副屏时，副屏上的窗口还是多画像素（Wine 的 Retina 模式是整个进程一个开关），先不管。
