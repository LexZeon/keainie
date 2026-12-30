# B172　查队列和等消息看到的是哪几种

微软《GetQueueStatus》把当前在队的种类放在高字，低字记新来的。问过一种，不该顺手清掉另一种。
《MsgWaitForMultipleObjectsEx》还要分两种等法。普通等只看新来的，加 MWMO_INPUTAVAILABLE 后，看过但没取走的也能叫醒线程。
[真 Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 Window/input_order 先查键盘再投一条，答 `status=90008`，先取到投递的，再取到按键。

## 一处算当前在队的种类

[队列](../../base/crates/nt/src/queue.rs)原先在 status 和 wakes 各算一遍投递、退出、计时、重画、同步来信和输入。
现在两边都从 pending_kinds 取，分别按要问的种类筛。查状态才清相应的变化记号。销毁窗口撤掉消息后，即使记号还在，也不能靠记号唤醒。
换前台等内部事务仍由 wakes 单独看，不能露进高字（Window/xsend_late）。

普通投递、[退出时试关窗口](../adr/0324-quit-closes-windows-first.md)和看过 VK_PACKET 后翻译出的字符共用 post_as，仍分别记来源。
布局一次翻出几格的只记一次变化。只看没取的 WM_TIMER 留在队里，不重新报成新投递（Window/timer_noremove_*、ADR 0273）。

## 哪些题能查出走样

- [w_seams.h](../../tools/nt-answers/w_seams.h) 的七组都先投一条再要求重画。原单测只查最后的状态，现在也核对 PeekMessage 看见的消息和紧接着等所有输入会不会醒。限定投递、范围没对上时，投递已算看过，重画仍是新的。限定重画、范围没对上时，两种都还算新。
- 新单测把 Window/input_order 的状态和取信次序连起来验。另在同一队列里销毁一扇窗口，核对计时器、热键、重画、鼠标和原始输入都不再叫醒，另一扇窗口的按键仍能叫醒。退出命令和翻译出的字符也查投递标记。
- [窗口调用](../../base/crates/host/tests/window_calls.rs)复用 waits::call，挂一个未触发的事件，等零毫秒。投递后等消息答下标 1，查过状态再等答 258，带 MWMO_INPUTAVAILABLE 答 1，只看没取仍答 1，取走后答 258。另有 [MsgAll](../../tools/nt-answers/msgall/windows-2025.tsv) 核对等齐时会不会提前取走事件。

## 同进程复核

以 1dcc310e9 为改前，使用同一份 rt，无头、单屏。窗口卷只取 [probe_queue](../../tools/nt-answers/w_queue.h) 的 9 行和 se_peeked 的 7 行，另跑完整 msgall.c。
两种位数改前、改后各 16/16 和 5/5，逐行相同。中断后重核留存的四对输出，随后增加的断言只在 Rust 测试中。摘录 64 位改后输出。

~~~text
Window/seam_peek_posted_none	got=0 woken=1 new=20
Window/seam_peek_paint_none	got=0 woken=1 new=28
Window/seam_peek_all	got=8001 woken=0 new=0
MsgAll/ready	0 258 258
MsgAll/zero	0
~~~

x86_64 的 idle_window 另测得「空窗口 5.003905125s，共享页走了 5016 毫秒，空闲唤醒 0，中断唤醒 2」。这里只核对等候行为，未量提速。
沙盒拒绝跨进程放句柄，没验跨进程、真实桌面。QS_ALLPOSTMESSAGE 在等待里仍按 QS_POSTMESSAGE 算，状态查询不单列它。
上面七组都没单问这两位。[另出题](questions-for-windows.md#self-a-007b172)，等真机答了再定。
