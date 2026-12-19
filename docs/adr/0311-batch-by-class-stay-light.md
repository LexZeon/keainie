# 0311 按类成批做，不把没做的调用转给 Wine：底座要轻、性能要放出来

- 状态：已采纳
- 日期：2026-12-18
- 靠的是：第一性 1（挡住软件的先做）、第一性 3（不把 Wine 那一层带回来）；用户 2026-12-18「尽量轻量又性能发挥好」
- 相关：[0310](0310-menus-and-accelerator-tables.md)（菜单做好，7zFM、SumatraPDF 都往前走了）、[0304](0304-target-list-any-windows-software.md)（目标清单）

## 背景

用户问：为什么不能「通用」，要一个一个补？答：底座已经是通用的——代码里不认软件名，做好一个调用，所有用到它的软件都受益
（菜单是为 SumatraPDF 做的，7zFM 当场往前走了一大截）。只是没做完：这一版 Wine 的系统调用，核心的约 500 个、窗口和画图的一千多个，
底座做了 282 个。前期每试一个新软件都会撞上几个没做的，看起来像在逐个修软件。

提了两条提速的路：

1. **按类成批做**：不等软件撞上才补，一类调用（比如挪窗口、一批排窗口、换父窗口）照文档和真 Windows 的答案一次做完。
2. **没做的先转给 Wine**：底座没做的调用交给现有 Wine 的 unix 侧去答，马上「什么都能跑」，再逐步换成底座自己的。

用户定的方向：**尽量轻量，性能发挥好**。

## 决定

- 走第 1 条。第 2 条不走：它要把 Wine 的 unix 侧和 wineserver 带回底座的进程，正是底座要去掉的那一层，和「轻」相反；
  两套实现同时管一个进程的状态（句柄、窗口、内存），出了错也难分是谁的。
- 新工具 `tools/base-round/missing.py`：几个软件一起在底座上跑，收底座打的「底座还没做…」，按类汇总（分类只看公开的调用名，
  代码里不认软件）。每组底座开头跑一次，定这一组做哪几类。
- 排先后的规矩：**先做挡住软件的**（软件因为它自己退出、崩），**再做撞上的软件多的**。撞上了但软件照样往下跑的（比如区域设置），
  攒成一批小件一起做。

## 第一次汇总（4 个软件：SumatraPDF、7zFM、7z.exe、Python）

| 类 | 没做的 | 撞上的软件 |
|---|---|---|
| 区域、语言 | 2（Query/SetDefaultLocale） | 4 |
| 进程、线程 | 4（SetInformationProcess、GetNextThread、SetInformationThread、OpenProcess） | 3 |
| 文件、卷 | 3（DeviceIoControlFile、AreMappedFilesTheSame、FsControlFile 的一种） | 3 |
| 位图、画刷、字体（GDI） | 6（CreatePatternBrushInternal、CreateDIBSection 的一种、GetCharABCWidthsW、GetDIBitsInternal 的一种、GetTextCharsetInfo、PolyPolyDraw 的多边形） | 2 |
| 令牌、权限 | 2 | 2 |
| 滚动条 | 2（ShowScrollBar、SetScrollInfo） | 2 |
| 摆窗口 | 5（MoveWindow、Begin/Defer/EndDeferWindowPos、SetParent） | 1 |
| 其他（CallHwnd 的子号、TranslateAccelerator、QueryInputContext） | 4 | 1 |

SumatraPDF 一开自己退出（退出码 5），7zFM 20 秒还在跑（进了消息循环），7z.exe、Python 跑完退出码 0。

## 接下来几组

1. **GDI 一批**（挡住 SumatraPDF）：CreateDIBSection 带文件映射的那种、CreatePatternBrushInternal、GetDIBitsInternal 的格式、
   GetTextCharsetInfo、GetCharABCWidthsW、PolyPolyDraw 的多边形。先查 SumatraPDF 退出码 5 是不是卡在这儿。
2. **摆窗口和滚动条一批**（7zFM 能用）：MoveWindow、DeferWindowPos 三个、SetParent、ShowScrollBar、SetScrollInfo（连带 GetScrollInfo）。
3. **系统小件一批**（4 个软件都撞上、不挡）：区域设置两个、进程线程信息、令牌权限、DeviceIoControlFile。

每批照旧：先出题问真 Windows，先写测试，故意弄坏几处，整轮检查比。软件多了再跑 `missing.py` 重排。

## 跳出框架：哪些路径值得越过借来的库（要量，还没定）

用户又问：为什么要拿 Wine 当参照，不能跳出框架找更好的解法？

- 参照其实是真 Windows：行为都拿题问真 Windows、照答案写。Wine 只当参数摆法的线索，再借它 Windows 一侧的库（user32、gdi32 这些），
  省得从头重写上层。
- 已经跳出去的：Wine 的 unix 侧和 wineserver 底座全部自己写；D3D11 经 DXMT 直接到 Metal，不走 Wine 的那条。
- 还借着的是 Windows 一侧的库。它们每做一件事要过几道系统调用（比如画一行字：user32 → gdi32 → win32u → 底座），
  高频的路径上这几道就是开销。越过它们直接对接 AppKit、Metal、Core Text 空间更大，但每越过一个就得自己担起那个库的全部行为。
- 要量的：拿底座的计数（每种系统调用次数、每帧指令）跑目标清单上的软件和游戏，看哪几种调用次数最多、占时间最多。
  只有「次数多、占得多、行为窄」的路径才值得越过（候选：画字、贴位图、窗口重画、消息循环取消息）。
  这一条后来并进 [ADR 0312](0312-plan-v5-explore-first.md) 的大路乙：不再「先量再定」，排成探路轮直接试。
