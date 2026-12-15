# 还没实测完的 Wine 补丁

`scripts/build-wine.sh` 只打 `patches/wine/*.patch`，**不打这里的**。这里放写好、编过、能测的都测了，
但还差一项要人在场（屏幕解锁、看窗口）才能实测的补丁：东西留在仓库里不会丢，也不会没测完就进下一版运行时。
实测通过后挪进 `patches/wine/`，在那边的 README 加一行，再进下一版运行时。

| 补丁 | 做什么 | 还差什么 |
|---|---|---|
| 0013-winemac-skip-unchanged-display-resync | 程序每次被激活（第一次开窗、Cmd-Tab 切回来、点进窗口），Mac 驱动都强制重查一遍显示设备，在程序自己的线程上花 24～46 毫秒；改成先比一个显示器指纹，没变就不重查，只花约 2 毫秒（B119，[ADR 0274](../../docs/adr/0274-skip-unchanged-display-resync.md)） | 激活那条路要屏幕解锁时实测：`~/.keainie/build/b119/ab.sh before 5`、`ab.sh after 5` 比 `pump_longest`，再带 `WINEDEBUG=+display` 看到「displays unchanged」 |

LGPL-2.1-or-later，和它改的文件一样。
