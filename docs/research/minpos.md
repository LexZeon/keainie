# B180　已经最小化的窗口再挪一次

真 Windows 2025 的 [Window/zn_min_place、zn_min_place_rect](../../tools/nt-answers/window/windows-2025.tsv)
给已经最小化的窗口指定 (77,88)、210×190。WM_WINDOWPOSCHANGING 报请求值，接着问 WM_GETMINMAXINFO。
WM_WINDOWPOSCHANGED 仍报原来的 (-32000,-32000)、160×28，接着有 WM_MOVE。还原矩形保持 (60,50,360,250)。
所以既要记得程序要求移动，也要保留原矩形。[原题](../../tools/nt-answers/w_zoom2.h)的两行已加入
[窗口回归检查](../../base/tests/hands.py)。

微软 [SetWindowPos](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowpos)
规定 SWP_NOMOVE 忽略 x、y。[WM_WINDOWPOSCHANGING](https://learn.microsoft.com/windows/win32/winmsg/wm-windowposchanging)
允许程序改位置、大小和标志。子窗口位置相对父客户区，见 Window/layout_move_negative、layout_parent_moved。
Window/out_nosend_other、thr_reply_move_edits 还要区分这次挪动用不用等窗口线程、还会不会有下一条消息。

## 改前复现

在 f77ebe407 上先加单测。x86_64 调试版两处都报 `attempt to add with overflow`。

| 单测 | 原位置 | 算了什么 |
|---|---|---|
| child_position_compares_both_axes_without_overflow | nt/src/window.rs:306:37 | 判断是否已经摆好，父客户区原点加相对位置超出 i32 |
| minimized_move_keeps_the_rect_but_reports_the_request | host/src/calls.rs:9080:51 | 已最小化，取横坐标最大值加宽 210，算完右边才扔掉整个矩形 |

[WindowPos::same_position](../../base/crates/nt/src/window.rs)让两处提前答复和最小化时的比较共用一个判断。
只要一轴的和超出 i32，就无法与表中坐标相等。单测用 64 位加法作对照，每轴选最小值、-1、0、1、最大值，
父坐标、相对坐标和旧位置共 125 种组合，横纵各一遍，再各带一次 SWP_NOMOVE。
[准备摆窗](../../base/crates/host/src/calls.rs)仍然先问窗口过程和大小限制。
已最小化且这次不切换状态时，直接保留旧矩形，按位置比较决定是否报移动。刚进入最小化时仍要摆到新位置。
[宿主测试](../../base/crates/host/src/calls/zoom.rs)另用 (40,-60) 的父客户区核对三处判断。

## 单屏无头复测

用同一份 rt，按[原题](../../tools/nt-answers/window.c)设置逐屏感知第二版，依次执行 probe_layout 和 probe_zoom2，
后者略过末尾六次 zn_drag。32、64 位各 75 行，改前改后逐字相同。各对上真机 layout 26/28、zn 36/47。
差异仍是换父窗、最大化尺寸和消息、带主人的弹窗及工具窗。两行 zn_min_place 都对上。

[补题](../../tools/nt-answers/minpos.c)用四个位置，分别直接给或在窗口过程里写回，再组合不挪和不改大小两个标志。
改后两种位数的最小化组各 32 行完全相同。32 次都保持最小化，窗口矩形和还原矩形都没动。
允许挪动的 16 次都报 47 和 3，不带 SWP_NOSIZE 的 16 次都问了 24。下面先直接给横坐标最大值，再让窗口过程写回。

~~~text
MinPos/min_1_0_0	 46[2147483647,88 210x190 14] 24 47[-32000,-32000 160x28 815] 3 ok=1 iconic=1 same=1 normal=1 rect=-32000,-32000,-31840,-31972
MinPos/min_1_1_0	 46[11,12 210x190 14] 24 47[-32000,-32000 160x28 815] 3 ok=1 iconic=1 same=1 normal=1 rect=-32000,-32000,-31840,-31972
~~~

以上是底座观察。普通窗实际落位还要算父偏移、矩形边界和移动距离，极端值仍可能溢出。
没改它的落位规则，也没在底座运行 --normal。[真机补问和命令](questions-for-windows.md#self-a-015b180)。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、实屏和程序坞。
