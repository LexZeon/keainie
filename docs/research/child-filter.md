# B133⑥　按父窗口取消息

微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew) 和
[GetMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmessagew) 的 hWnd 指定窗口时，
还收 [IsChild](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-ischild) 认出的各级子窗口的消息。
程序只等主窗，通知却投给里面的控件，旧代码会把通知一直留在队里。只有重画会看父子关系。

## 一次看，一次取

- [窗口表](../../base/crates/nt/src/window.rs)接过宿主原有的 IsChild 判定。沿父窗口往上看，每一层都得是子窗口。弹窗只有主人，不能算进去。
- [消息队列](../../base/crates/nt/src/queue.rs)先看消息号。指定了窗口，又碰到别的非零窗口，才问父子关系。投递、输入、重画、到点的计时器都用这条规则。重画仍只问轮到的那一扇，见真机 Window/last_filter_*。
- [宿主](../../base/crates/host/src/calls.rs)要先把 MSG 写进程序给的地方，写成功才取走。第二遍沿用看到的子窗口句柄。若把原来重画用的 Seen 原样套过来，前面不相干的消息也会通过筛选，导致取错一条，真正要取的却还在。
- 还有两处要带上窗口表。取投递消息以前，判断哪些内部事件该排在它后面。没有可取的消息时，算 GetMessage 最迟要在哪个计时器到点时醒来。[单测](../../base/crates/nt/src/window/paint_order.rs)给无关窗口、孙窗、父窗各设 10、30、60 毫秒，断言选 30，并用队列输入验按键和鼠标。

## 同进程实测

改前 240c5f5dd，改后沿用同一份 rt。无头、单屏，32、64 位各跑一遍[新题](../../tools/nt-answers/childfilter.c)。两种位数相同，先旧后新。

~~~text
ChildFilter/peek	look=PP take=P- other=- left=TXOCGC
ChildFilter/get	look=PP take=P- other=- left=TXOCGC
ChildFilter/timer	got=P id=2 left=-
END
ChildFilter/peek	look=GG take=GC other=C left=TXOP
ChildFilter/get	look=GG take=GC other=C left=TXOP
ChildFilter/timer	got=G id=1 left=-
END
~~~

T 是线程消息，X 是另一顶层窗，O 是有主人的弹窗，P、C、G 依次是父、子、孙。按 TXOCGCP 投递，第一条 C 用另一个消息号。
只看两次都看到 G，取走 G 后才是同号的 C，换号又能取到先投的 C。剩下 TXOP，顺序没变。
计时器题给孙窗设 30 毫秒，给父窗设 600 毫秒兜底，只记取到的是谁，不量耗时。

两种位数改前、改后各 84 行逐行相同，均对上仓库的 Windows 2025 答案。
[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)取 w_queue.h 的 probe_queue 9 行、w_seams.h 的 se_peeked 7 行和 w_paintlast.h 的 probe_paintlast 63 行。
另跑 [MsgAll](../../tools/nt-answers/msgall/windows-2025.tsv) 全部 5 行。
沙盒拒绝跨进程放句柄，未验跨进程、真实键鼠和实屏。[新题真机答卷待收](questions-for-windows.md#self-a-008b133)。
