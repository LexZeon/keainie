# 0342 底座跟踪标题栏按钮

- 日期：2026-12-27
- 状态：试做

## 依据

真 Windows 2025 的 [CB 题](../../tools/nt-answers/chromium/caption.c)把窗口过程收到的消息和按下、松开记在一起。
`close_middle` 和 `close_click` 都交给同一个 DefWindowProc，前者先问程序命中，后者没有这次询问。
`close_turn_client` 改了程序的答案仍然关，`close_away` 移开就不关。
`close_whole`、`min_whole` 和 `max_whole` 还说明客户区盖住标题栏后，系统认的按钮位置也会变。

直接调用 DefWindowProc 问 WM_NCHITTEST 的 [Window/he_*](../../tools/nt-answers/w_edges.h) 测的是另一条路。
例如 96 DPI 下普通窗口右起第 44 个像素，这一问答最大化，CB/rect_full 给的关闭矩形还包括它。
微软的 [WM_CONTEXTMENU](https://learn.microsoft.com/windows/win32/menurc/wm-contextmenu) 说明标题栏右键的默认菜单，
[WM_SYSCOMMAND](https://learn.microsoft.com/windows/win32/menurc/wm-syscommand) 说明菜单命令交给窗口过程。

## 决定

- 实际鼠标输入在系统标题栏的按钮区先认系统矩形。程序把客户区伸进标题栏，还照原路问窗口。保留直接问边框的答案。
- WM_GETTITLEBARINFOEX、松手判定和底座自己画的按钮共用一处排法。跟踪复用拖窗口时的取消息循环。
  回调前放开锁，丢了捕获就退出。正常松开先发 WM_CAPTURECHANGED，命令带按下坐标，最后再看光标下面是谁。
- 延续 [0339](0339-per-monitor-dpi.md) 的坐标换算。按下和滑过只换底座自己画的框，不盖应用的客户区，不改 AppKit 标题栏的布局。

## 后果

不会为每个窗口提前装系统菜单。普通鼠标输入不另取窗口表去找按钮，画面只在状态改变时刷新。
像素配色是底座自己的，真机未答的边界和剩下一行见[实测](../research/caption-buttons.md)。
