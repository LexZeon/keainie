# 0291 第一个真游戏在底座上跑通截图模式：列显示器、显示器 DPI、显示模式、DPI 上下文、双击时间、按掩码存的 DIB

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0218](0218-system-metrics.md)（屏幕指标）、[0280](0280-borderless-fullscreen.md)（显示器、无边框全屏）、[0281](0281-memory-dc-bitblt.md)（内存 DC 和位图）、
  [0285](0285-system-parameters.md)（系统参数）、[0290](0290-disabled-windows-and-message-box-drawn.md)（上一轮）

## 背景

新一组底座第一轮：不再拿自己出的小程序当靶子，换真游戏。用户同意下载两个开源游戏（MIT、GPL，sha256 都对过发布页），
放在 Keainie 自己的 `targets` 文件夹，不进仓库。先拿甲：Crisp Game Lib Portable 的 SDL3 版（几十个小游戏，默认用 SDL3 的软件渲染，
画好的像素经 GDI 上屏；`-ms` 每个游戏截一张 BMP 就退出，正好不用人点）。

在底座上跑 `-ns -ms`：60 秒不崩也不动。用 `sample` 看主线程停在 `NtUserGetMessage`。加了临时追踪，每个系统调用进出各打一行，看最后几个：

1. `NtUserEnumDisplayMonitors` 底座没做。SDL 列不出显示器，弹了一个带 8 个子窗口的框（断言框），等人点。
2. 补上显示器那几个以后，SDL 说建不了渲染器：`GetDIBits` 第二次问格式时底座答了 `BI_BITFIELDS`，却没写三个掩码；
   SDL 照屏幕的格式要一张 32 位 `BI_BITFIELDS` 的 DIB section，底座的 `CreateDIBSection` 只认 `BI_RGB`。

## 先出题

`tools/nt-answers/w_monitor.h`（窗口题，键 `dm_*`），一版 38 道，2022、2025、两次运行答得一样：

- `EnumDisplayMonitors`：不给 DC、回调答 FALSE、给的一块、一块在外面、空的一块；屏幕 DC、窗口 DC（再给一块）、挪了原点的内存外窗口 DC、
  内存 DC、认不得的 DC。题里显示器个数跟着机器走（这台 Mac 两个，真 Windows 一个），只打主显示器那一次，坐标正好是屏幕宽高的打成记号。
- `GetDpiForMonitor` 三种 DPI、种类不对、显示器不对、空指针。
- `EnumDisplaySettingsW`：现在的、注册表里的、模式列表第 0 种和很后面的、按名字、名字不对、种类不对、`dmSize` 给 0。
- `GetDoubleClickTime`、`SetDoubleClickTime` 设 300、0、6000、1（最后改回原值）。
- `GetDIBits` 第二次问格式、读像素时 `BI_BITFIELDS` 的掩码写不写；`BI_RGB` 时掩码动不动。
- `CreateDIBSection` 32 位标准掩码、反过来的掩码、16 位 5-6-5、24 位 `BI_BITFIELDS`、掩码全 0；`GetObject` 的 `dsBitfields`，
  写一点再 `BitBlt` 到 32 位 `BI_RGB` 的、`GetPixel`。
- `SetProcessDpiAwarenessContext`：设以前、不合法的、第一次、第二次。

看出来的规矩：

- 给了 DC 时，回调收到的**不是**程序给的那个 DC（另给一个），矩形是那个 DC 的逻辑坐标里能画的那块和显示器交出来的；内存 DC 答 0、一次也不调。
- `GetDpiForMonitor`（shcore 把 FALSE 加错误码换成 HRESULT）：原始 DPI 写了 x、y 还答 `ERROR_NOT_SUPPORTED`；种类不对 `ERROR_BAD_ARGUMENTS`、
  空指针 `ERROR_INVALID_ADDRESS`、显示器不对 `ERROR_INVALID_HANDLE`，这三种不写。
- `EnumDisplaySettingsW` 把 `dmSize` 改成 188（不管程序给的是 220 还是 0），`dmSpecVersion` 0x401；现在的和注册表里的字段是 0x207c00a0
  （位置、方向、32 位、宽高、显示标志、刷新率、固定输出），现在的 `dmLogPixels` 96、注册表里的 0；模式列表的没有位置和固定输出（0x007c0080）。
  名字不对、种类不对答 0，不设错误码。
- 双击时间 0 是默认的 500，多过 5000 的当 5000，1 就是 1。
- `GetDIBits` 32 位 `BI_BITFIELDS`：问格式和读像素都把标准掩码写回去，像素和 `BI_RGB` 一样；`BI_RGB` 时后面 12 个字节不动。
- `CreateDIBSection` 的 `BI_BITFIELDS` 照给的掩码存，`GetObject` 答 `biCompression` 3 和那三个掩码；不到 8 位的颜色放大时高位补到低位
  （5-6-5 的 0x1234 是 0x1045A5）。24 位的答 0、不设错误码；掩码全 0 的答 0、错误码 87。
- DPI 上下文不合法的答 FALSE、87；第一次成功，之后 `GetAwarenessFromDpiAwarenessContext` 答 2；第二次答 FALSE、5（只能设一次）。

## 决定

- 新文件 `base/crates/host/src/calls/monitor.rs`：`NtUserEnumDisplayMonitors`（每个显示器经 user32 的第 1 号回调
  `User32CallEnumDisplayMonitor` 调一次，参数 48 个字节，带回 4 字节的 BOOL）、`NtUserGetDpiForMonitor`、`NtUserEnumDisplaySettings`、
  `NtUserSetProcessDpiAwarenessContext`、`NtUserGetDoubleClickTime`。给了 DC 的，回调用一个新 DC：画在同一个窗口上、只画在那块里，回调完放掉。
- 答什么放在纯算法里（`base_nt::monitor::enumerate`、`dpi_for`、`devmode`、`valid_dpi_context`，`base_nt::params::double_click_time`），先写测试。
  DPI 上下文的格式照借来的 user32 交过来的那种数（Wine 的 `include/ntuser.h`，只当接口线索），合不合法照真 Windows 的答案。
- 刷新率问苹果公开的 `CGDisplayCopyDisplayMode`、`CGDisplayModeGetRefreshRate`，问不到、答 0 的当 60。
- `SetDoubleClickTime` 是 user32 经 `SPI_SETDOUBLECLICKTIME` 交过来的，系统参数那里接。
- 位图对象 `Object::Bitmap` 加 `masks`（`BI_RGB` 的是 0）；DIB section 的像素读写在 16 位和非标准掩码的 32 位时按掩码换
  （`base_nt::dib::pack`、`unpack`），32 位标准掩码的照旧整行拷。也就顺带支持了 16 位 `BI_RGB`（5-5-5）的 DIB section。
- 跑窗口题时用 `KEAINIE_BASE_ONE_DISPLAY=1` 只当有主显示器一台：用户的竖屏副屏接着时，虚拟屏幕的上边、显示器个数这几道老题跟着变，
  和出答案的真 Windows（一台显示器）比不公平。`round.sh` 跑窗口题时带上它；不跑分的时候照 Mac 实际的显示器答。
- 临时追踪留成编译开关：`base-host` 的 feature `trace`（`cargo build --release --features trace`），编进去的每个系统调用进出各打一行。
  先试过运行时开关（`KEAINIE_BASE_TRACE`，建分派表时读一次环境变量、闭包里看一个捕获的 bool）：`compare.py` 交替 7 轮，
  读性能计数器、等已触发的事件这几种几十纳秒的调用慢 7%～9%，`pair.py` 成对 16 轮再量还是慢 7.6%～7.9%、16 轮里一次也没快过；
  同时做的排布对照（不带开关的那版只在名字表里多塞一项什么都不做的名字）是 0.98～1.06。超出了排布噪声，照规矩退回，改成编译开关。

## 结果

- 甲的截图模式在底座上跑完：SDL 初始化成功、用软件渲染、建好缓冲，写了 263 张 BMP，程序自己正常退出。和游戏自带的截图比，布局、颜色对得上
  （位置不一样是游戏里的随机数）。
- 窗口题新加的 38 道全对，715 / 836 → 753 / 874，老题没有新错（不带 `KEAINIE_BASE_ONE_DISPLAY` 跑，接着副屏时 3 道老题会错，就是上面说的）。
- 测试：`base_nt` 的 `monitor_dpi_answers`、`display_settings_follow_windows`、`dpi_contexts_follow_windows`、`enumerating_monitors`、
  `double_click_time_follows_windows`、`packs_by_masks`，`gdi` 的 DIBSECTION 掩码；显示器的 `every_monitor_has_a_refresh_rate`；
  宿主 `monitors_and_masks_follow_windows`。故意让回调拿程序给的那个 DC，测试抓到了。
- 性能：默认编出来的（没有 `trace`）和不带追踪的那版成对 16 轮，那几项 0.98～1.03，在排布对照的范围里；
  画图几项（1080p 的 BitBlt、StretchDIBits、LineTo、TextOut）`compare.py` 交替 7 轮 1.00～1.03。和上一轮的底座成对 12 轮（`ROUND_TIME`）：
  编号不存在 0.97、读性能计数器 1.01、等已触发的事件 1.00、1080p 的 BitBlt 1.00、TextOut 0.99。
- 别的分数不变：整卷 2078 / 2137、按调用 63 / 73、三角形 12 / 12、小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47，棘轮过。

## 没做的

甲在底座上还说「还没做」的（截图模式用不上，窗口模式、声音、手柄会碰到），下一轮起照这张单子补：

- `NtSetDefaultLocale`、`NtQueryDefaultLocale`、`NtGetNextThread`、`NtSetInformationThread`、`NtSetInformationProcess` 第 0x1c 类、
  `NtSetThreadExecutionState`、`NtFsControlFile` 的一种用法、`NtCreateTimer`、`NtSetTimer`。
- `NtUserGetDisplayConfigBufferSizes`、`NtUserQueryDisplayConfig`、`NtUserEnumDisplayDevices`、`NtUserGetKeyboardLayout`、`NtUserMapVirtualKeyEx`、
  `NtUserGetRawInputDeviceInfo`、`NtUserGetClipboardSequenceNumber`、`NtGdiCreatePatternBrushInternal`（图案画刷，ADR 0290 的滚动条也等它）。
- `opengl32.so` 要 `win32u.so`、Unix 库号 0（SDL 先试 OpenGL，没有再退回软件渲染）。
- 每个显示器各自的 DPI、DPI 感知以后画面跟着缩放（底座按点画，系统 DPI 一直是 96）。
- 显示模式只有现在这一种：模式列表只有第 0 种，换分辨率（`ChangeDisplaySettings`）没做。
- 16 位 `BI_BITFIELDS` 的 `GetDIBits` 写什么掩码没出题。
