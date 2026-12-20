# 0313 外壳自己写：只用文档里的 Win32，不借 Wine 的 explorer

- 状态：已采纳
- 日期：2026-12-19
- 靠的是：第一性 2（唯一的标准是真 Windows 的回答）、第一性 3（每一层凭什么不能少）；用户 2026-12-19 定的「单体安装、全开源、能重写的自己重写」
- 相关：[0312](0312-plan-v5-explore-first.md)（总纲 v5，里程碑 M7）

## 背景

M7 要「有界面的 Windows 系统 v0」：桌面、任务栏、开始菜单，从开始菜单开软件。现成的是 Wine 的 `explorer.exe /desktop`。
在底座上起它，第一步就停在 `NtUserCreateDesktopEx`：它靠 Wine 私有的桌面标志（`DF_WINE_VIRTUAL_DESKTOP`、`DF_WINE_ROOT_DESKTOP`）起桌面，
真 Windows 没有这些；让底座答它，就是照 Wine 做而不是照真 Windows 做。

## 决定

外壳自己写，放 `base/shell/`（`keainie-shell.c`，MIT）：

- 只用文档里的 Win32：桌面窗口类 `Progman` 铺满主屏、放最底下，`SetShellWindow`；任务栏类 `Shell_TrayWnd` 置顶，「开始」按钮和时钟；
  开始菜单用 `CreatePopupMenu`、`TrackPopupMenu`，列两个开始菜单文件夹里的 `.lnk`，子文件夹做子菜单；
  点了先 `ShellExecuteExW`，不成就照公开的 [MS-SHLLINK] 自己读目标，`CreateProcessW`。
- 界面文字放资源里（中、英两份），不写死。
- 同一个 exe 在真 Windows、默认运行时、底座上都能跑：外壳自己也拿真 Windows 当标准。
- 底座只补通用的调用（这次是 `NtUserTrackPopupMenuEx` 和多层弹出菜单，20 道新题先问真 Windows），不为外壳开私有的口子。

## 结果

- v5-27：外壳在底座上开出桌面、任务栏、开始菜单；v5-28：`tools/milestones/M7.sh` 过，从开始菜单开出 7-Zip（子菜单里）、DOOM Retro、
  Everything、Notepad++、SumatraPDF，连跑三遍。
- 没做的：外壳窗口登记、工作区（`SPI_SETWORKAREA`）在真 Windows 上是整个系统一份，底座现在每个进程各一份，要等几个进程共用的窗口表；
  命令行程序从开始菜单开要控制台窗口；文件管理、任务栏上的窗口按钮、托盘还没有。

## 没选的

- 借 Wine 的 explorer：要底座答 Wine 私有的桌面调用，违反第一性 2；它在默认运行时里已经有（`keainie env set --shell on`），不用底座再背一份。
