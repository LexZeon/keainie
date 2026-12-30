# B180　批量摆窗的句柄用完了

微软 [BeginDeferWindowPos](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-begindeferwindowpos)
规定开不成一批时返回 NULL。真 Windows 2025 的 [Window/layout_defer_*](../../tools/nt-answers/window/windows-2025.tsv)
测了空批次、负数、无效窗口、反复结束、一起显隐和摆放次序。没测过同时开很多批、一直不结束。
[System Error Codes](https://learn.microsoft.com/windows/win32/debug/system-error-codes--1000-1299-)
把本进程的窗口管理器句柄用完列为 1158。真机 [two/full](../../tools/nt-answers/two/full.windows-2025.txt)
开满窗口时答 1158。底座自己的批次表满了也按这个错误报。Windows 同时能开几批、先碰到哪一种资源限制和实际错误码，
留[新题](questions-for-windows.md#self-a-019b180)核对。

## 复现和改动

[Deferred](../../base/crates/nt/src/window.rs) 给每份还没结束的批次留一个号码。高 16 位固定，低 16 位只用奇数，
同一进程一共 32768 个。旧代码从上一次的号码接着找，绕过 65535 从 1 继续。满了以后拿着锁找不到空号，
其他线程也就进不来交还号码。这里数的是同时在手的批次，和一批摆几扇窗、程序启动以来摆过几次无关。

在 715cbeed1 上先加 NT 单测。x86_64 调试版单独跑这一项，旧版两秒未返回，按启动时记录的 PID 停下。
改后先看表里有几份。满表连问两次都失败，只还最后一份再申请，绕过前面仍在用的 32767 份，
最后核对第一份、重开的一份和其余所有空批次。两秒是测试看门的期限。

~~~text
两秒未返回，停止本次测试 PID 81612
test window::tests::full_deferred_table_preserves_the_other_batches ...  退出码 -15
test window::tests::full_deferred_table_preserves_the_other_batches ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1153 filtered out; finished in 0.04s
~~~

[宿主](../../base/crates/host/src/calls/arrange.rs)把开批、追加、取出用的锁收在一处。
结束时先取走整批、放开锁，再问窗口过程。[SetWindowPos](../../base/crates/host/src/calls.rs)
与 DeferWindowPos 共用位置参数读取、标志检查和单位换算。两个入口仍先查窗口，后者多跳过一个批次句柄。
宿主单测把 x、y、宽、高和标志的高 32 位填上旧值，逐位核对 Window/out_bits 的第 10～31 位。
只给 SetWindowPos 用的第 10、13、14、17 位在批量入口答 87，两边都不收的答 1004，第 16 位都收。
另一项单测核对满表时的失败、负数、结束两次、再开一批。

## 单屏无头复测

x86_64 发布版配工作目录的 rt。两种位数各跑 [deferfull.c](../../tools/nt-answers/deferfull.c)
默认四批和 `--full`，各三行，逐字相同。满表组的底座输出如下。

~~~text
DeferFull/open	count=32768 stopped=1 error=1158
DeferFull/reuse	end=1 open=1 error=57005
DeferFull/first	end=1 ask=1 nested=1,57005,1 rect=1,70,80 failed=0
~~~

开第 32769 批失败。结束末批再开成功，结束第一批时，WM_WINDOWPOSCHANGING 里另开一批、结束它都成功。
57005 是调用前放进去的 0xdead。原窗落到 (70,80)，其余各批都结束成功。四批组第一行是
`DeferFull/open	count=4 stopped=0 error=0`，后两行相同。

按逐屏感知第二版运行 [probe_layout](../../tools/nt-answers/w_layout.h)，再用
[ow_begin、ow_bits、ow_end](../../tools/nt-answers/w_outside.h) 单问标志和已经销毁的窗口。
两种位数各 30 行，彼此完全相同。和真 Windows 2025 逐行比，每种位数的结果如下。

| 题 | 对上 | 还差 |
| --- | --- | --- |
| layout_defer | 12/12 | — |
| layout_move | 7/7 | — |
| layout_parent | 7/9 | popup 多 p2、p1 的 001c，moved 少三条 007f，和[上次](minpos.md)一样 |
| out_bits、out_after_gone_nozorder | 2/2 | — |

[同一批重复摆一个窗口](../../tools/nt-answers/handsbatch.c)五组两种位数相同。第 2 组分两次改位置和大小，
底座仍只留下大小，`final=10,5,80x65/130,40,70x55`。同批合并规则等[原题](hands.md)的真机答案。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程。
