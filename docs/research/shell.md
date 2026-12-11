# Windows 外壳（任务栏、开始菜单）在 Mac 上（B43，2026-12-11）

本机：M2 Max，主屏 2560x1440（Retina，点数 1280x720，Dock 在底部），副屏竖放 1692x3008。运行时 Keainie Wine k3，
环境开着 Retina、DPI 192。探针（MIT，没有进仓库）：打出 `GetSystemMetrics`、`EnumDisplayMonitors` 的显示器和工作区、
`EnumDisplaySettings` 的模式数，再 `ChangeDisplaySettings` 到 1280x720 看屏幕大小；另一个找 `Shell_TrayWnd`、点开始按钮。

## Wine 的 explorer 什么时候显示任务栏（源码）

- 进程按 `HKCU\Software\Wine\Explorer` 的 `Desktop` 值进桌面（win32u `get_default_desktop`），桌面进程 explorer
  按桌面名决定要不要外壳：名字是 `shell`，或者 `Explorer\Desktops\<名字>` 下 `EnableShell` 为 1。
- 只有 `Explorer\Desktops` 里写了这个桌面的尺寸，explorer 才建虚拟桌面（`DF_WINE_VIRTUAL_DESKTOP`）；
  否则 `using_root` 保持默认的真，`initialize_systray` 走「托盘图标交给系统」那条路，不显示任务栏。
- Mac 驱动没有实现 `CreateDesktop`：建了虚拟桌面也没有一个装着整个桌面的窗口，任务栏还是 Mac 桌面上的一个窗口。
- 改分辨率时（`WM_DISPLAYCHANGE`），开着外壳的 `show_systray` 是假的，任务栏会被藏起来。

## 虚拟桌面对程序的影响（实测）

| | 不建虚拟桌面 | 建虚拟桌面（`shell`，写 2560x1440 或 2048x1152 都一样） |
|---|---|---|
| `SM_CXSCREEN` | 2560x1440 | 2560x1440（写的尺寸没生效） |
| 虚拟屏幕 | 4252x3008（两个显示器） | 2560x1440（只剩一个） |
| 主屏工作区 | (0,60)-(2560,1320)，避开菜单栏和 Dock | (0,0)-(2560,1440)，整个屏幕 |
| 显示模式数 | 432 | 120 |
| `ChangeDisplaySettings` 到 1280x720 | 返回成功，屏幕还是 2560x1440 | 返回成功，屏幕变成 1280x720 |

最后一项对全屏游戏有害：游戏按 1280x720 画，在 Mac 上只占屏幕左上角四分之一。

## 补丁 0004 以后（实测，用 `KEAINIE_DXMT` 目录和换了 explorer 的运行时副本）

- `Desktop` 写 `shell`、不写尺寸：任务栏在主屏工作区底边，(0,1284)-(2560,1320)，正好在 Dock 上面；
  显示器、工作区、模式数、改分辨率的结果和不开外壳完全一样（上表左列）。
- 程序改分辨率再改回来以后，任务栏还在（`IsWindowVisible` 为真），没有补丁时会被藏起来。
- 开始按钮：弹出开始菜单。新环境里只有「控制面板」「运行…」「退出桌面」；装过程序的环境，开始菜单里有
  `ProgramData\Microsoft\Windows\Start Menu\Programs` 下的程序（steam 环境里有 Steam 文件夹）。
- 运行中的程序在任务栏上有按钮（截图：开始按钮旁边是「Untitled - Notepad」）。
- 记事本关掉后，会话 4.2 秒后结束，任务栏跟着退出。
- `keainie run <环境> cmd /c exit`：外壳开着 1.40 / 1.40 / 1.40 秒，关着 1.65（第一次要写注册表）/ 1.39 / 1.40 秒。
- `env set --shell on` 时环境里还有程序在运行：等 15 秒后报错，不改配置。
- 运行时没有补丁（k1～k3、官方构建）：`env create --shell on`、`env set --shell on` 报错，不建环境、不改配置。

## 还没做

- 最大化的窗口不给任务栏让位；任务栏不置顶。
- 一整块「Windows 桌面」的窗口（Mac 驱动里实现虚拟桌面）。
- 用鼠标实际点开始菜单里的程序（这次用 `WM_COMMAND` 模拟点开始按钮，菜单里的项没有点）。
