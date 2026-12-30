# 报窗口事件前查订阅（B209）

微软 [IsWinEventHookInstalled](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-iswineventhookinstalled)
供程序在 [NotifyWinEvent](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-notifywinevent) 前判断有没有人在听。
真 Windows 2025 的 [Events/errors](../../tools/nt-answers/events/windows-2025.tsv) 和
[32 位卷](../../tools/nt-answers/events32/windows-2025.tsv) 撤完再问名称变化都答 `there=0,777`。
[Window/we_kinds](../../tools/nt-answers/window/windows-2025.tsv) 有订阅时答 `there=1,dead`，撤完后问 0x7777 仍答 `none=1,dead`。
这几处都保留了查询前的错误码。原来 user32 对所有事件一律答真。

## 查询和送达

[补丁 0556](../../base/wine-patches/0556-user32-event-query.patch) 让两种位数都经 NtUserCallOneParam 的底座子号 0x4b4e0004 交一个 DWORD。
[本进程](../../base/crates/host/src/calls/events.rs)查每份订阅的起止号，包含两端。两份重叠，撤掉一份还查得到另一份。
查询不建消息队列、不等取消息、不调用程序。投递时仍按原有的进程号、线程号和跳过标志过滤。查询的结果不保证接下来一定有人收到。

[共享订阅](../../base/crates/host/src/shared/events.rs)沿用 [ADR 0328](../adr/0328-resident.md)。共享位为 1 时，再查别的打开是否还持有该种事件的读锁。
这样最后一个接收进程异常退出，未及清位，也不用等下一件事发生才知道没人听了。查询不改共享位、读写位置和记录，查锁失败保留有人的提示。
原来 13 位的次序不变。根据 [Event Constants](https://learn.microsoft.com/windows/win32/winauto/event-constants) 和 [原卷](../../tools/nt-answers/events.c)，
另把底座已经在报的九种事件接上共享表，避免只有另一个进程订阅时，发送方先查得到假，漏掉通知。

| 真机题 | 新增的共享种类 |
|---|---|
| loop_menu、kid | 菜单进入、退出，鼠标捕获、释放 |
| loop_dialog | 对话框结束 |
| top、kid | 顺序变化、父窗口变化 |
| listbox、button | 选择变化、状态变化 |

只对这 22 种按订阅查询。其余沿用原来的真值，不能推断所有未跟踪的号在 Windows 上都答真。
跨进程仍只转交表内种类的异步事件，不向其他进程装模块。另一个进程只订阅它自己的事件时，不会在当前进程登记共享位。

## 本机结果

基线 6bd2edc30，底座初编 20.34 秒。用工作树内已有的 wine/src，在 wine/build 里 make -j3 重编两种位数的 hook.o、user32.dll，去调试信息后临时换入 rt。
补丁在原文件副本上用 patch -F0 回放，cmp 和编译用的源码一致。收尾还原源码、目标文件和两处库共七件，逐个 cmp 相同。
[events.c](../../tools/nt-answers/events.c) 的临时副本只省 main 最后的 elsewhere()。按各自原卷去回车逐行比，64、32 位都是 16→17/23。
只变 Events/errors 末项。新增 errors 参数单跑该行，两份都对。edit 单跑各 1/1。完整卷下限调到 17，未在沙盒里跑最后两行。
仍差 top_state、button、loop_menu、loop_move 和两条 notify 的桌面线程号。两种位数另对上 focusgone 11、activating 185、guithread check 9、guiobjects check 3。

[补题 eventquery.c](../../tools/nt-answers/eventquery.c) 每种位数各跑三次，改后六份输出逐字相同。以下每组先旧后新。新题还没有真机答卷，没计分。

~~~text
Query/one	 800a=1,777 800b=1,777 800c=1,777 800e=1,777 800f=1,777 7777=1,777
Query/one	 800a=0,777 800b=0,777 800c=1,777 800e=0,777 800f=0,777 7777=1,777
Query/inside	 before=1 un=1 after=1
Query/inside	 before=1 un=1 after=0
Query/exit	 800a=1,777 800b=1,777 800c=1,777 800e=1,777 800f=1,777 7777=1,777
Query/exit	 800a=0,777 800b=0,777 800c=0,777 800e=0,777 800f=0,777 7777=1,777
~~~

单测先在未接入口时得 `left: Status(3221225474)`。改后查范围、撤订、线程退出均通过。
共享表由同进程打开三次，两个收听方撤掉一个，另一方仍在时逐项核对九件的号、孩子号和尾号。
最后一方直接关闭后，九次查询均为假，重新登记又能查到。没有模拟另一个进程实际取走记录。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

## 沙盒外复验

在有 wine、rt、night-tools 的独立 Mac 验收副本根跑。先核对两份单行，再跑双进程题和 events 完整卷。
pair 预期 child=0、received=9、wrong=0，仍待实测。真 Windows 及相邻号的命令见[补问](questions-for-windows.md#self-a-061b209)。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/event-query.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
run_query() {
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe" "${@:2}") | tr -d '\r'
}
for a in x86_64 i686; do
    ans=tools/nt-answers/events/windows-2025.tsv
    if [ "$a" = i686 ]; then ans=tools/nt-answers/events32/windows-2025.tsv; fi
    for t in events eventquery; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdi32 -luser32 -o "$d/$a-$t.exe"
    done
    run_query "$a-events" errors | grep -Fx -f "$ans"
    run_query "$a-eventquery"
    run_query "$a-eventquery" pair
    run_query "$a-events" > "$d/$a.txt"
    diff -u "$ans" "$d/$a.txt" || test "$?" = 1
done
~~~

两份 C 题都用上面的 C11 严格选项编过。外验命令通过 bash -n 和 ShellCheck，未整段执行。
根和底座的 cargo fmt --all --check 通过。底座 x86_64 和 aarch64 各过 cargo clippy --all-targets --target 对应目标 -- -D warnings。
两架构各过 NT 的 win_event、hook、queue、window 共 161 项（另略 far_child_cost 手动计时），
宿主订阅、共享事件和 GUI 线程共 6 项，window_calls、missing_window_calls 共 11 项。
x86_64 的 windows 略 stage_*、idle_window、placement_cost，63 项通过。
