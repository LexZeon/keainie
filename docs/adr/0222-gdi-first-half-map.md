# ADR 0222：GDI 的前一半先探路（游戏窗口要的那些）

- 状态：已采用（一个探路轮）
- 日期：2026-12-14
- 靠的是：顾问的方向提醒（ADR 0214 第 1 条：按游戏那一片划范围，GDI 分两半，先问窗口类背景画刷、库存对象、GetDC/ReleaseDC、
  BeginPaint/EndPaint、擦背景的 FillRect；字体、文字、位图、DIB 等 D3D11 小程序在底座上画出三角形以后）；
  文档「GetStockObject」「GetObject」「LOGBRUSH」「LOGPEN」「DeleteObject」「GetSysColorBrush」「GetDC」「ReleaseDC」「GetDeviceCaps」
  「BeginPaint」「PAINTSTRUCT」「FillRect」；真 Windows 2022、2025 的实测（`tools/nt-answers/window/`）；
  Wine 11.0（CrossOver 26.3.0）的 `dlls/gdi32/objects.c`、`dlls/win32u/gdiobj.c`、`include/ntgdi.h`、`dlls/user32/uitools.c`（只当线索，LGPL）。
  Codex T-247 的题稿是位图、图案画刷那一半（记事本要的），这一轮没用，留到后一半。

## 问到的（两版一样，GitHub 那台 1024×768）
- **库存对象**（`Window/stock_N`）：0～5 是画刷（白、浅灰 C0C0C0、灰 808080、深灰 404040、黑、空画刷样式 1），6～8 是画笔
  （白、黑、空画笔样式 5 宽 1），10～14、16、17 是字体（GetObject 要 92 字节，就是 LOGFONTW），15 是调色板（20 项），
  18 是 DC 画刷（白）、19 是 DC 画笔（黑）；画刷、画笔 GetObject 都要 16 字节（64 位）。9、−1、255 没有。
  文档没写的 20、21：真 Windows 20 是第 14 类（GetObject 要 0 字节）、21 是位图（32 字节）；Wine 20 是位图、21 没有
  （Wine 的 gdi32 超过 20 直接答 0，底座用 Wine 的 gdi32 就跟着它，先不管）。
- **删库存对象、系统颜色画刷**：DeleteObject 答成功、不设错误码，删了以后照样是画刷、再要还是同一个。
- **屏幕的 DC**（GetDC(NULL)）：是 DC（第 3 类），DPI 96、1 个平面、32 位色，宽高和系统指标 0、1 号一样，选着的画刷是白的；ReleaseDC 答 1，
  **还了以后这个句柄就不是 DC 了**（GetObjectType 答 0）。窗口的 GetDC/ReleaseDC、没有要画的地方时的 BeginPaint/EndPaint 一样：
  用着时是 DC（3），没有要画的地方 rcPaint 是空的、不用擦，还了以后答 0。Wine 还了以后照样答 3（它把 DC 留着重用）。
- **窗口**：第一次 WM_PAINT 里 BeginPaint 给的是 DC，不用擦背景（类的背景画刷 COLOR_WINDOW+1 已经由 DefWindowProc 擦过），
  要画的地方就是整个客户区；FillRect 用系统颜色加 1、用库存白画刷都答 1；EndPaint 答 1。
  第一次问的题把「查是哪一类」和「还回去」写在同一个 printf 的参数里，参数谁先算没定，结果先还了再查（答 0）；
  改成分开写又问一次，才知道用着时是 3、还了是 0。
- 两次问之间 2025 的 `Window/pump`（收 200 毫秒消息那段）次序变了，`metric_93` 每次都变：答案文件里旧题留原来的，只加这次的 32 道新题。
- Wine k7 前 0～19 号和真 Windows 一字不差。

## 底座现在到哪
- 底座上跑 window.exe：会话、窗口站、桌面、系统指标、系统颜色答得出；**注册窗口类（`NtUserRegisterClassExWOW`）、建窗口
  （`NtUserCreateWindowEx`）、显示、收消息（`NtUserPeekMessage`、`NtUserMessageCall`）都还没做**，「建好了」是把还没做的状态码当成了窗口句柄。
  GDI 那边碰到的是 `NtGdiExtGetObjectW`（读画刷）、`NtGdiOpenDCW`、`NtUserCallOneParam` 子号 7（系统颜色画刷）。
  所以游戏窗口这条路上 GDI 排在建窗口后面；能先做的是不用窗口的那几样。
- 加了这批题以后，底座上 window.exe 在第一道 GDI 题（GetStockObject(0)）就崩：程序读地址 0x30e 出错。
  Wine 的 gdi32 从 PEB 拿 GDI 对象表的地址，底座没给、是 0；第 32 项在 32 × 24 = 0x300，项里的「类」在 0xE，正好 0x30e。

## Wine 那边要对接的（线索，对接表照 ADR 0218 的办法单放）
- **GDI 对象表**：Wine 的 gdi32 查对象是哪一类（GetObjectType、GetStockObject）不走系统调用，读 PEB 里
  `GdiSharedHandleTable`（64 位 0xF8）指着的一张表：0x10000 项、每项 24 字节（对象、属主、Unique（类、库存标志、代数）、类、标志、用户指针）。
  库存对象在第 32 + N 项（N 就是 GetStockObject 的号）。这张表 Wine 是 win32u 的 unix 那边建的，底座得自己建、自己填。
- 读对象内容走系统调用：GetObjectW → `NtGdiExtGetObjectW`；系统颜色画刷 → `NtUserCallOneParam` 子号 7；
  GetDC → `NtUserGetDCEx`、ReleaseDC → `NtUserReleaseDC`；BeginPaint/EndPaint → `NtUserBeginPaint`/`NtUserEndPaint`；
  GetDeviceCaps → `NtGdiGetDeviceCaps`；GetCurrentObject → `NtGdiGetDCObject`；
  FillRect 在 user32 里：系统颜色加 1 先换成 GetSysColorBrush，再 SelectObject、PatBlt（gdi32 → `NtGdiSelectBrush`、`NtGdiPatBlt`）。

## 决定：先后
1. **下一个定型轮**：GDI 对象表 + 库存对象（0～19，照上面问到的类、颜色、样式）+ 系统颜色画刷（子号 7，31 个，颜色照 ADR 0220）
   + `NtGdiExtGetObjectW` 读画刷、画笔、调色板，删库存的、系统的答成功不动。不用窗口，题已经问好（`Window/stock_*`、`Window/syscolor_*`）。
   对象表的布局、库存的位置是 Wine 私有的，进对接表，只在借来的 win32u 核过时用（ADR 0218）。
2. **再下一个探路轮**：建窗口那一串（注册类、建、显示、收消息），游戏窗口最大的一块；先列出 window.exe 走到的每个调用和次序。
3. 窗口有了以后：屏幕和窗口的 DC、BeginPaint/EndPaint、FillRect（DC 的属性、画到哪里，和 Mac 的窗口怎么接）。
4. 字体、文字、位图、DIB（Codex T-247）：D3D11 小程序在底座上画出三角形以后。

## 后来
- 2026-12-14 「决定」1 做了，见 [ADR 0224](0224-gdi-table-and-stock-objects.md)：GDI 对象表、库存对象、系统颜色画刷、NtGdiExtGetObjectW、删库存对象。
  底座上 window.exe 不在 GetStockObject 崩了，往下到屏幕的 DC 和建窗口那一串。
