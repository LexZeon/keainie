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

## 普通显示器上的 Retina 模式（B36，2026-12-11）
本机没有缩放系数 1 的显示器，从 Wine Mac 驱动的源码（CrossOver 26.3.0 的 `dlls/winemac.drv`）确认：
- 开着 `RetinaMode` 时，`display.c` 把主屏当前显示模式（「初始模式」）的宽高一律乘 2 报给 Windows
  （`create_mode_dict`、`find_best_display_mode`、取当前模式的那段都是 `if (retina_enabled && is_original) width *= 2`），
  不看屏幕的缩放系数；`cocoa_window.m` 的图层 `contentsScale` 也一律是 2。
- 所以主屏是普通显示器（比如 Mac mini、Mac Studio 接 1080p 显示器）时，Windows 程序以为屏幕是 3840x2160，
  按 4 倍像素画，macOS 再缩小显示：白白多画 4 倍像素，全屏游戏默认也会选这个分辨率。

做法（ADR 0036）：新环境按主屏的缩放系数（CoreGraphics 的像素宽度 ÷ 点数宽度）定，Retina 屏开 Retina、DPI 192，
普通显示器关 Retina、DPI 96；加 `env set --retina on|off`；`doctor` 的 `display-dpi` 列出和主屏对不上的环境。

顺带发现：**新环境建好后马上运行的程序，拿到的屏幕大小是错的**（Retina 屏上 1280x720，应该是 2560x1440）。
初始化的会话在写 Retina 设置之前就启动了桌面进程，会话没结束前接着启动的程序沿用它的屏幕信息；等会话自己退出要 3.5 秒。
现在建完环境用 `wineserver -k` 结束这个会话（0.2 秒，注册表照常存盘），`env create` 7.12～7.30 秒（B35 时 6.82～6.91 秒），
接着运行的程序拿到 2560x1440。

| 实测（感知 DPI 的探针，400x300 逻辑大小的窗口） | DPI | 屏幕 | 客户区 |
|---|---|---|---|
| Retina 开、192 | 192 | 2560x1440 | 800x600 |
| `env set --retina off --dpi 96` 后 | 96 | 1280x720 | 400x300 |
| 再改回 `--retina on --dpi 192` | 192 | 2560x1440 | 800x600 |

## 还没做
- 换主屏（比如 MacBook 合上盖子接普通显示器）后不会自动跟着改，只在 `doctor` 里提示；要不要每次启动时跟着主屏变，
  等有用户反馈再定（变了游戏的界面大小也会变）。
- Retina 模式是整个进程一个开关：Retina 主屏加普通副屏时，副屏上的窗口还是多画像素。
