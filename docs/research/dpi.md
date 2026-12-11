# Retina 和 DPI（B34，2026-12-11）

## 问题
Keainie 的环境默认打开 Wine Mac 驱动的 Retina 模式（`RetinaMode=y`），程序按屏幕的实际像素画，清楚。但 Windows 的 DPI
还是默认的 96（100%），所以 Windows 程序的窗口和字只有 Mac 上的一半大：Steam 的登录窗口 700x440 像素只占 350x220 点。

Wine 的 Retina 模式是全局的：打开以后，在所有屏幕上 Windows 的一个像素都是半个点（`cocoa_window.m` 里
`layer.contentsScale = retina_on ? 2.0 : 1.0`，`display.c` 把原始显示模式的宽高乘 2）。所以 DPI 应该跟着它设成 192（200%）。

## 测量
本机：M2 Max，主屏 AW2726DL 2560x1440，「看起来像」1280x720（缩放系数 2）。
探针 `tools/dpi-probe`：一个 400x300（96 DPI 下的逻辑大小）客户区的窗口。`aware` 按拿到的 DPI 放大自己（像现代程序、
Chrome 内核那样），`unaware` 不声明 DPI 感知（像老程序那样）。用 `CGWindowListCopyWindowInfo` 量窗口在 macOS 上占多少点。

| 设置 | 程序类型 | 程序看到的 DPI | 程序看到的屏幕 | 客户区（像素） | 窗口在 Mac 上（点） | 清晰度 |
|---|---|---|---|---|---|---|
| Retina 开，DPI 96（以前的默认） | 两种都一样 | 96 | 2560x1440 | 400x300 | 200x178 | 清楚，但**只有一半大** |
| Retina 开，DPI 192（新默认） | aware | 192 | 2560x1440 | 800x600 | 400x328 | 清楚，大小对 |
| Retina 开，DPI 192（新默认） | unaware | 96（Wine 替它缩放） | 1280x720 | 400x300 | 400x328 | 放大的，和关掉 Retina 一样 |
| Retina 关，DPI 96 | 两种都一样 | 96 | 1280x720 | 400x300 | 400x328 | 放大的 |

- DPI 192 下，不声明 DPI 感知的老程序由 Wine 缩放（`win32u/dce.c` 的 scaled surface）：它以为屏幕是 1280x720、DPI 96，
  窗口大小对，画面和关掉 Retina 时一样。声明了 DPI 感知的程序拿到实际像素，画得清楚。所以「Retina 开 + DPI 192」
  对两类程序都不比关掉 Retina 差。
- D3D 窗口（d3d9、d3d11 探针都不声明 DPI 感知，窗口 1280x720）：DPI 192 下画面正确铺满窗口，帧率不变：

| 探针（64 位，窗口模式） | DPI 96 | DPI 192 |
|---|---|---|
| d3d11（受垂直同步限制） | 118.5 / 118.5 fps | 118.3 / 114.3 fps |
| d3d9 | 2748 / 2803 fps | 2686 / 2821 fps |

- 本机冒烟测试（DPI 192 的新环境）全部通过。
- `env create` 多写一次注册表：7.39 / 7.35 秒 → 7.85 / 7.78 秒（多约 0.45 秒）。
  B35 把初始化时的三次注册表写入（Retina、关崩溃对话框、DPI）合成一次 `reg import`：7.74 / 7.77 秒 → 6.91 / 6.83 / 6.82 秒。

## 做法（ADR 0033）
- 环境配置加 `dpi`（想要的）和 `dpi_applied`（已经写进环境的）。新环境 `dpi` 为 192；旧配置没有这两个字段，读出来都是 96，
  和它们一直以来的一样，不会被改。
- `env create --dpi <96～480>`、`env set <名字> --dpi <96～480>`。`env set` 只改配置（要先关掉环境里的程序），
  下次启动程序前写进 `HKCU\Control Panel\Desktop\LogPixels`（和 winecfg 写的是同一个值）。
- `doctor` 的 `display-dpi`（信息）列出开着 Retina、DPI 还是 96 的环境，改不改由用户决定：游戏的界面大小会跟着变，
  不声明 DPI 感知的老游戏看到的屏幕会变成「看起来像」的大小（这台机器上是 1280x720）。

## 还没做
- 主屏不是 Retina（缩放系数 1，比如 Mac mini 接普通显示器）时，Wine 的 Retina 模式会不会把宽高乘 2、白白多画 4 倍像素，
  没有验证；如果会，新环境应该按主屏的缩放系数决定开不开 Retina（B36）。
