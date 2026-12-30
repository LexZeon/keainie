# 无窗口线程的消息队列（B209）

微软 [IsGUIThread](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-isguithread) 把查询和转换分开。
[PostThreadMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postthreadmessagew) 要接收方已有消息队列，
给出的做法是接收方先 PeekMessage，再用事件通知发送方。
[GetGUIThreadInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getguithreadinfo) 可以问另一个进程的线程，
[AttachThreadInput](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-attachthreadinput) 要求两边都有队列。
真 Windows 的 [Window/thr_first_post_thread、thr_first_quit](../../tools/nt-answers/window/windows-2025.tsv)
和 [XM2/gui_own_quiet、gui_own_gone](../../tools/nt-answers/firefox/xctl.windows.txt) 分别核对第一次投递给自己、投退出和查未建队列或已经退出的线程。

## 转换成功却收不到消息

导出桩清单（用 `tools/wine-checks/stubs.py` 生成）第二档的 IsGUIThread 在借来的 user32 中固定答真。
[guithread.c](../../tools/nt-answers/guithread.c) 每组只开一条工作线程。它做完第一步，通知主线程来查、投、接断输入，
再等主线程通知取信。主线程按宽、窄两版各投一条，工作线程再调一次 IsGUIThread(TRUE)，查新消息标记，按序核对两条消息的号、参数、窗口。
线程结束后再试一次。用事件交班，没用延时猜线程什么时候准备好。

从 1126aea6e 起，无头单屏，同进程，64 位和 32 位各得下面的结果。guarded 只在查询答否时要求转换。上行改前，下行改后。

~~~text
GuiThread/guarded first=1 after=1 info=0 post=0 link=0 again=1 got=0 extra=0 last=beef err=1444 new=0 gone=1 back=0
GuiThread/guarded first=0 after=1 info=1 post=2 link=1 again=1 got=2 extra=0 last=beef err=0 new=1 gone=1 back=0
~~~

| 工作线程第一步 | 查询或转换首答 | 另一线程查到 | 投递成功 | 能连输入 | 按序取到 |
| --- | --- | --- | --- | --- | --- |
| 什么也不做 | 未问 | 0→0 | 0→0 | 0→0 | 0→0 |
| 只问 | 1→0 | 0→0 | 0→0 | 0→0 | 0→0 |
| 直接转 | 1→1 | 0→1 | 0→2 | 0→1 | 0→2 |
| 先问再转 | 1→0 | 0→1 | 0→2 | 0→1 | 0→2 |
| 先 PeekMessage | 未问 | 1→1 | 2→2 | 1→1 | 2→2 |

[补丁 0553](../../base/wine-patches/0553-user32-gui-thread.patch) 借 NtUserCallOneParam 传转换标志，子号只和底座约定。
[宿主](../../base/crates/host/src/calls.rs) 在队列表锁里查当前线程，要求转换且还没有时才建，和 PeekMessage 用同一入口。
已有队列不重建，不取消息、不动查询时间和 QS_POSTMESSAGE 的新到位。表扩容失败按 IsGUIThread 答 8，未模拟内存不足。
工作线程退出沿用 thread_detach 清队列，16 组均有 gone=1。

## 另一个进程也可能只有队列

原来[转交](../../base/crates/host/src/calls/abroad.rs)只问领过窗口句柄段的进程。即使接收方先 PeekMessage 也可能漏掉。
[宿主](../../base/crates/host/src/peer.rs) 现在和 OpenThread 一样查[哪一个进程领了这批线程号](../../base/crates/host/src/shared/ranges.rs)，排除自己。
接收方仍按完整线程号查当前队列。GetGUIThreadInfo、事件订阅时的队列检查、PostThreadMessage 共用这个查法。没有增加共享表字段。
[双表测试](../../base/crates/host/src/calls/family.rs) 让对端有线程号、没有窗口，用原来的参数打包和回传。
转换后旧路查和投都答 0，新路都答 1，收信表里有一条。转换前、退出后都答 0。另测配额满时保留错误。

~~~text
test calls::tests::gui_thread_conversion_preserves_pending_post ... ok
test calls::tests::gui_thread_without_windows_in_another_table ... ok
test calls::tests::posting_to_another_table_preserves_quota_error ... ok
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~

双表用了替身，另测了实际共享表的线程号分批归属。沙盒里没跑真实进程间通信，尤其没核对服务启动和父子进程交班。
工作线程单查自己、只往主线程投递、只建内存 DC 或取屏宽后，底座查到的队列仍为空。哪些调用会隐式建队列、错误码和非标准 BOOL 的细节待[真机补问](questions-for-windows.md#self-a-057b209)，没有据此改这些入口。

## 复验

在现成的 wine/src 上用 patch -F0 应用 0553，wine/build 用 make -j3 重编两种位数 user32，去掉调试信息换进 rt。
新题以 MinGW-w64 的 -Wall -Wextra -Werror 编过。改后两种位数各跑完整 16 组两遍，四份逐字相同。
[清单](../../tools/nt-answers/small.txt) 的 check 每种位数跑三遍，各对上[九行文档预期](../../tools/nt-answers/guithread.expected.txt)，还没有新题的 Windows 卷。
旧题串行分别跑两种位数，各对上 msgall 5、activating 185、focusgone 11 行真机答案，keyshare 9 行预期。msgall 先核末行 END，去掉后再排序比。

根和底座 cargo fmt --all --check 通过，底座 x86_64、aarch64 各过全目标 Clippy 禁警告。
两架构各过 base-nt 的 queue、attach、duplicate 80 项，base-host 的双表、队列、线程号归属等 33 项，
missing_window_calls 5 项、window_calls 6 项。x86_64 另过 windows 62 项，略三项 stage_*、placement_cost 和 idle_window。
补丁重新应用后和编译用的 message.c 逐字相同。下面命令已用 bash -n 检查，未执行其中的跨进程题。

沙盒外在带 night-tools、Wine 和 rt 的 Mac 验收副本根运行。pair 让无窗口子进程分别先 PeekMessage、先转换，父进程查队列并投递。两行都应有 info=1 post=1 err=0 exit=0。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/gui-thread.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/guithread.c -luser32 -lgdi32 -o "$d/$a.exe"
    run_probe() {
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "$@") | tr -d '\r'
    }
    run_probe check > "$d/$a.check"
    cmp tools/nt-answers/guithread.expected.txt "$d/$a.check"
    run_probe
    run_probe pair
done
~~~
