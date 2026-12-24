# 还没实测完的 Wine 补丁

`scripts/build-wine.sh` 只打 `patches/wine/*.patch`，**不打这里的**。这里放写好、编过、能测的都测了，
但还差一项要人在场（屏幕解锁、看窗口）才能实测的补丁：东西留在仓库里不会丢，也不会没测完就进下一版运行时。
实测通过后挪进 `patches/wine/`，在那边的 README 加一行，再进下一版运行时。

| 补丁 | 做什么 | 还差什么 |
|---|---|---|
| 0013-winemac-skip-unchanged-display-resync | 程序每次被激活（第一次开窗、Cmd-Tab 切回来、点进窗口），Mac 驱动都强制重查一遍显示设备，在程序自己的线程上花 24～46 毫秒；改成先比一个显示器指纹，没变就不重查，只花约 2 毫秒（B119，[ADR 0274](../../docs/adr/0274-skip-unchanged-display-resync.md)） | 2026-12-20 实测过了（改前卡 38.5～42.5 毫秒，改后 3.4～7.0；日志里有「displays unchanged」，见 ADR 0274「实测」）。还差：挪进 `patches/wine/` 要改那边的 README，那个文件有别的会话没提交的改动，等它提交了再挪 |
| 0014-shell32-cmd-delete-links-not-their-targets | 整棵删（SHFileOperation 的 FO_DELETE、`rd /s`、`del /s`）遇到指着文件夹的链接，原来当普通文件夹走进去，把链接那头的文件删光；改成只删链接（`del /s` 跳过它），和真 Windows Server 2025 一样 | 在底座上实测过（运行时副本里换上 64 位的 shell32、cmd：整棵删三种走法、单删一个链接，那头都在；不打的那份那头被删空）。还差：32 位的没编；默认运行时（Wine 自己的 ntdll、wineserver）上没试；要不要给补丁写一页 ADR |

LGPL-2.1-or-later，和它改的文件一样。
