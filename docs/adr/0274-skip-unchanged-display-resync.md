# ADR 0274：程序被激活时，显示器没变就不重查显示设备（Wine 补丁 0013，先放 patches/wine-pending）

- 状态：已采用（补丁写好、编过、强制重查那条路量过；激活那条路等屏幕解锁时实测，测过才进运行时）
- 日期：2026-12-14
- 靠的是：BACKLOG B119（[ADR 0214](0214-own-window-layer.md) 第三轮探路量到的「第一次开窗慢」）；第一性「把闲着的性能放出来」；
  Wine 源码（我们运行时自己的代码，LGPL）和苹果公开的 CoreGraphics、AppKit 接口

## 背景
主线轮。照顺序该做中文候选窗口（B95）、Chromium 黑窗口（B96），两个都要屏幕解锁、有人看窗口；这一轮屏幕锁着
（`CGSessionScreenIsLocked=Yes`，71 分钟没人动），照手册挑 BACKLOG 里不用用户、不用看屏幕、比值最高的 B119。
（手册里写的「主线轮搬 archive.rs、steam.rs 的界面文字」是旧的：ADR 0213 第八轮已经搬完，T-252 提的「文字检查扫到第一个 `cfg(test)` 就停」也修过了。）

## 先量（`tools/firstwin-probe`，k7 运行时，屏幕锁着）
最小开窗程序：注册类、建窗口、第一次显示加画、转消息 1.5 秒（记一次取完队列最久的那次）、第二扇窗口。每种 5 次：

| | 第一次建窗口 | 第一次显示 | 第二扇建 | 第二扇显示 |
|---|---|---|---|---|
| 照常 | 71～114 毫秒 | 63～71 毫秒 | 17～19 | 28～37 |
| 关掉输入法（`ImmDisableIME(0)`） | 72～79 毫秒 | 53～60 毫秒 | 17～23 | 30～44 |

- 输入法在锁屏时约占第一次显示的 10 毫秒（ADR 0214 屏幕解锁时那扇「Wine IME」窗的 Cocoa 窗口要 159 毫秒，解锁时再量）。
- 转消息时没有一次卡顿：锁着屏，程序不会被 macOS 激活（`+event` 日志里没有一个 `APP_ACTIVATED`、`DISPLAYS_CHANGED`）。

## 根源：每次激活都强制重查显示设备
- `winemac.drv/cocoa_app.m` 的 `applicationDidBecomeActive:` 每次都 `sendDisplaysChanged:TRUE`（注释说的理由：别的 Wine 进程改了分辨率后崩了，
  macOS 把分辨率改回去，其他进程不知道）。被激活的进程收到后 `NtUserCallNoParam(DisplayModeChanged)` → `display_mode_changed` →
  `update_display_cache(TRUE)`：列 Vulkan 和 Metal 显卡、列这块屏的全部 432 种模式、往注册表重写显示设备、把显示器序号加一
  （别的进程下次都要重读）、同步给桌面窗口发 `WM_DISPLAYCHANGE`。
- 程序第一次开窗、每次 Cmd-Tab 切回来、每次点进窗口，都在程序**自己的线程**上做一遍。游戏切回来时就是一下卡顿。
- 量法：探针的 `refresh` 参数直接调 Wine 的 `win32u!NtUserCallNoParam(6)`（和激活时同一个调用；6 是 Wine 自己定的号，和 Windows 不兼容，只在 Wine 上用）。
  **第一次 39～60 毫秒（含建 Vulkan 实例），之后每次 24～31 毫秒**。`+timestamp,+display,+system` 拆开第二次：写显卡约 7、显示源约 2、
  显示器约 6、列模式约 7、读回约 1 毫秒，桌面进程跟着再重读一遍。

## 决定
写 Wine 补丁 `0013-winemac-skip-unchanged-display-resync`：
1. Mac 驱动每次完整的 `macdrv_UpdateDisplayDevices` 先算一个**显示器指纹**，报完存进易失键
   `HKLM\Software\Wine\Mac Driver\Display Sync`（wineserver 一退就没，和 Wine 自己的显示设备键一样；Wine 已经在同一个键下放易失的「最初显示模式」）。
2. 被激活时先算一次指纹：和存的一样就跳过整套重查；不一样、读不到、上次没报全（存 0）照旧重查。
   系统真的改了显示器时，管桌面窗口的线程照旧重查（这条路没动）。
3. 指纹里有：显卡（编号、名字、PCI 号）、显示源（编号、状态）、每块屏的编号、厂商号、型号、序列号、位置、工作区（菜单栏、程序坞）、HDR、
   当前模式的原始属性（宽高、像素宽高、刷新率、标志、模式号）、系统 DPI、Retina 开关。指纹在读要报的东西**之前**算：中间要是变了，下次比一定不一样。
4. 补丁先放 `patches/wine-pending/`（新建）：`build-wine.sh` 不打这里的。激活那条路实测通过再挪进 `patches/wine/`、进下一版运行时。

## 中途排除的（都量过）
- 指纹里用 Wine 的 `display_get_current_mode()`：开着 Retina 时它要在全部模式里找「最初的模式」，约 10 毫秒。
  改成记原始模式：Wine 怎么换算只看原始模式、Retina 开关和会话里不变的最初模式，信息一样多。
- 指纹里取 EDID（`macdrv_get_monitors` 经 IOKit 找）：算指纹本身不到 1 毫秒，但紧跟着的那次完整重查**慢了约 8 毫秒**
  （慢在 Wine 自己的 `add_gpu` 里）。对照编了四份：只存固定值不变慢、只算不存慢、只查显卡不变慢、查显示器（不含当前模式）慢。
  改成 `macdrv_get_monitors_without_edid`（同一套逻辑，不取 EDID）：换显示器时编号、厂商号、型号、序列号本来就会变。

## 结果
- 强制重查那条路（改前、改后交替各跑 6 次，每次取第二、三次重查，各 12 个数）：改前 26.3～30.4 毫秒（平均 28.8），
  改后 28.8～33.8 毫秒（平均 30.9），多约 2 毫秒，就是算一次指纹加存下来。
  激活时显示器没变，就只花这约 2 毫秒，原来是 24～46 毫秒的整套重查（第一次开窗那次是 39～60）。
- 指纹不是 0，同一个会话里两次一样，停掉 wineserver 开新会话也一样。
- 补丁在原文件上打得上，打出来和编过的三个文件一字不差；`patches/wine/` 里只有 0011 碰了同一个头文件，位置隔得远。
- 开发目录照旧（0011 第二版打着，`display.c`、`cocoa_display.m` 是原样）；k7 运行时没动，测用的是克隆 `keainie-wine-cx26.3.0-k7fp` 和环境 `fpprobe`。

## 实测：激活那条路（2026-12-20，屏幕解锁、电脑空闲两个多小时）
- `ab.sh before 5`、`ab.sh after 5` 交替各跑两组（共各 10 次），`pump_longest`（程序线程上最长的一次卡顿，都落在第一次显示那一刻）：
  改前 38.5～42.5 毫秒（中位约 40.5），改后 3.4～7.0 毫秒（中位约 4.9）。建窗口、显示、第二扇窗口的时间两边一样（在来回的范围里）。
- 带 `WINEDEBUG=+display` 跑改后的，日志里有 `macdrv_displays_changed displays unchanged since the last update, not resynchronizing`。
- 测完 `k7fp` 里的 `winemac.so` 和测之前一字不差（测之前装的就是改后那份）。
- 输入法窗（B119 剩下的一块）顺便量了：`run.sh fpprobe 5` 显示 131～152 毫秒，`noime` 63～93 毫秒，输入法让第一次显示多约 73 毫秒（ADR 0214 那时 159）。
- 还没测：换一次分辨率或插拔显示器后再切回来照旧重查（要人动显示器）。
- 挪进 `patches/wine/` 要在那边的 README 加一行；那个文件现在有别的会话没提交的改动，按规矩不碰，等它提交了再挪，`k7fp`、`fpprobe` 也等挪完再删。

## 还没做
- **激活那条路的实测（屏幕解锁时）**：`~/.keainie/build/b119/ab.sh before 5`、`ab.sh after 5` 比 `pump_longest`（改前应该有一次 25～45 毫秒的卡顿，改后没有）；
  再带 `WINEDEBUG=+display` 看到「displays unchanged since the last update」；换一次分辨率或插拔显示器后再切回来，应该照旧重查。
  过了把补丁挪进 `patches/wine/`，删掉 `k7fp`、`fpprobe`。
- B119 剩下的两块，都要屏幕解锁时量：第一次显示时的输入法窗（锁屏约 10 毫秒，解锁时 ADR 0214 量到 159 毫秒）；
  第一次建窗口比第二扇多约 60 毫秒（进程里第一扇窗口要起 Cocoa 那一套），先拆开看在哪。
- 底座自己的窗口层（ADR 0214）不照搬这一套：显示设备用 CoreGraphics 问，变了才更新。
