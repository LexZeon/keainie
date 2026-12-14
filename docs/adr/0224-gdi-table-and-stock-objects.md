# ADR 0224：GDI 对象表和库存对象

- 状态：已采用（定型轮，ADR 0222「决定」1）
- 日期：2026-12-14
- 靠的是：真 Windows 2022、2025 答的 `Window/stock_*`、`Window/syscolor_*`、`Window/color_*`（`tools/nt-answers/window/`，两版一样）；
  文档「GetStockObject」「GetObject」「GetObjectType」「GetSysColorBrush」「LOGBRUSH」「LOGPEN」；
  Wine 11.0（CrossOver 26.3.0 源码包）的 `include/ntgdi.h`、`dlls/gdi32/objects.c`、`dlls/win32u/gdiobj.c`（LGPL，只当对接线索：表的布局）。

## 背景
- ADR 0222 探路时，底座上 window.exe 一调 GetStockObject 就崩：借来的 gdi32 从 PEB 的 GdiSharedHandleTable 拿 GDI 对象表认对象，
  底座没给（空指针），读 0x30e 出错。顾问提醒：表的布局（每项多大、类型号怎么编、库存在第几项）是 Wine 自己定的，
  和 NtUserCallOneParam 的子号一样算对接，进 `wine.rs` 那张表、受版本核对管；程序看得见的那层照真 Windows 的答案。

## 决定
- **两层分开**：
  - `base_nt::gdi`：程序看得见的——是哪一类、GetObject 答几个字节、放进来什么。库存对象 0～19（9 号没有）：
    0～4 白、浅灰、灰、深灰、黑实心画刷，5 空画刷，6、7 白、黑实线画笔，8 空画笔（宽 1），10～14、16、17 字体（GetObject 答 92），
    15 默认调色板（20 项），18、19 DC 画刷（白）、DC 画笔（黑）；1×1 的默认位图（答 32）；系统颜色画刷 0～30 号是纯色、颜色和系统颜色一样，超范围的没有。
    字体、位图放进来的内容没问过，给了地方答 0（以后问）。大小和字节都是 64 位程序的。
  - `base_host::wine`：表的布局——PEB 的 0xF8、0x10000 项每项 24 个字节、库存第 n 个在第 32 + n 项、默认位图在 20、
    Unique 的编法（低 7 位类型、库存标志、第几代）、类型号对照。
- **表在启动时放**（`Calls::place_gdi`，两条启动路都放）：程序内存里要 1.5 MB、库存对象写好、地址写进 PEB。借来的 win32u.dll 没核过不放。
- **对象**：NtGdiExtGetObjectW 照 `base_nt::gdi` 答；NtGdiDeleteObjectApp 对库存对象、系统颜色画刷答成功、什么都不变；
  NtUserCallOneParam 的 GetSysColorBrush（子号 7）第一次要时把画刷放进表，之后每次同一个；超范围的答 0。认不得的句柄都答 0。
- **改不了的**：GetStockObject(20)、(21) 是借来的 gdi32 自己答的（Wine 把默认位图放在 20、21 答 0），真 Windows 的 20 是类型 14、
  21 才是默认位图。这两道底座答不对，记着。

## 后果
- 新测试 `tests/gdi.rs` 6 道先编译不过，改完全过：库存对象两版逐行和真 Windows 一样、库存句柄带库存标志、删了照样在、
  系统颜色画刷 31 个各不一样且颜色对、超范围的没有、没核过不放表。单测：wine.rs 的布局、gdi.rs 的找法、LOGBRUSH/LOGPEN 的字节。
- 底座上跑 window.exe：库存对象、系统颜色画刷那 26 行和真 Windows 一样（只差上面说的 20、21），往下跑到屏幕的 DC（NtUserGetDCEx 还没做）、
  建窗口那一串；窗口题对上 130 → 158（答了 143 → 179），没对上的是 20、21、和屏幕有关的系统指标、DC、建窗口。
- 底座测试 35 组全过、clippy 过；整卷 1614 / 1679 不变（ratchet 过）；cmd 管道写文件 50 / 50。
