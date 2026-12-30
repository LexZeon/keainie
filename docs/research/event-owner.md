# 替窗口报事件时算谁的（B139⑩）

[真机 64 位卷](../../tools/nt-answers/events/windows-2025.tsv)和[32 位卷](../../tools/nt-answers/events32/windows-2025.tsv)
的 Events/abroad，父进程替子进程窗口报值变化，结果都是 `theirs=0,1,777,them`。按父进程号订阅的没收，按子进程号订阅的收了一次，
错误码没变，回调拿到子进程的线程号。两份 notify_at_once_thread、notify_later_thread 的桌面都答 other。
同一扇本进程窗口只给低 16 位，32 位答 `low=me,1,1,777`，64 位答 `low=-,0,0,1400`。
[出题](../../tools/nt-answers/events.c)在 inside、elsewhere，前者各装一份只听自己和一份全听的订阅。

## 两套进程号

微软 [SetWinEventHook](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook)
的 idProcess 是程序看到的进程号。[底座](../../base/crates/nt/src/process.rs)给它的是 Mac 号乘四。
原来 [NotifyWinEvent 的入口](../../base/crates/host/src/calls/events.rs)查别的进程时直接把共享表的 Mac 号写进事件，
所以即使拿到了正确的窗口和线程，订阅也会落空，甚至送给恰好用了那个数的另一份订阅。桌面则一直用两个零。

现在完整窗口句柄走 [maker_of](../../base/crates/host/src/calls/abroad.rs)，和 GetWindowThreadProcessId 查同一份归属，
桌面也有自己的进程和线程。只改程序主动报的事。底座自己报告桌面上窗口前后变了，仍按 Events/top 的 lift 交给本进程订阅者。
没有订阅仍不查窗口，拿到归属后放开窗口表的锁再分送。调用回调前也已放开订阅锁。

[窗口表](../../base/crates/nt/src/window.rs)另给 32 位 NotifyWinEvent 一个只查本进程线程的入口。
按低字定位后还要有活窗口。携带非零高字的仍核对使用次数，完整旧句柄不能碰到同格新窗口。
没有放宽别的窗口调用、64 位调用或跨进程短句柄。回调参数沿用原来的传法，未把低字改写成完整句柄。
回调看到的数值、投递后先销毁、桌面低字还没有真机答案，见[补问](questions-for-windows.md#self-a-062b139)。

## 本机对照

基线 1e0f7785a。先给两张窗口表接同一块桌面，第一张分别按全部、本进程、对端的 Windows 号和 Mac 号订阅。
第二张表的 Mac 号是 1。改前按 1 订阅的收到了，按 4 订阅的没收到。下面四个数依次是订阅句柄、窗口句柄、进程号、线程号。

~~~text
  left: (524297, 65696, 1, 428)
 right: (524295, 65696, 4, 428)
~~~

改后另加订阅桌面进程的，核对对端、本地、桌面依次入队，删除对端窗口后再报不入队。两张表共用一个测试进程，没起第二个进程。

[原题](../../tools/nt-answers/events.c)的 local 只略过最后的 elsewhere，notify 单跑 inside。按各自真机卷去回车、整行计数。
随附 rt 的 user32 缺上轮 0556，先不动库对比，再对工作目录里的 hook.c 用 patch -F0 补 0556，make -j3 重编两个 user32。
收尾还原源文件、两份 hook.o、两份构建的库和两份 rt 库，七件 cmp 都相同。

| 跑法 | 64 位 | 32 位 |
|---|---:|---:|
| 改前，随附 rt，同进程 | 16/23 | 16/23 |
| 改后，同一 rt，local | 18/23 | 18/23 |
| 改后，加 0556，local，复跑相同 | 19/23 | 19/23 |
| 改后，两套库各自单跑 notify | 6/6 | 6/6 |

同一 rt 只变两条 notify 的线程行。0556 另补 errors 末项 `there=0,777`。还差 top_state、button、loop_menu、loop_move。
整卷的底只提到已对上的 19。加 0556 后两种位数各对上 errors 1、edit 1、guithread check 9、guiobjects check 3、focusgone 11、activating 185。
[补题](../../tools/nt-answers/eventowner.c)两种位数各跑三次，各自逐字相同。下面两行取自 32 位，没计分。

~~~text
Owner/low	 error=777 own=1 desk=0 all=1 thread=owner hwnd=low
Owner/desktop	 error=777 own=0 desk=1 all=1 thread=owner hwnd=full
~~~

## 沙盒外验收

在带 rt、night-tools 的一次性 Mac 验收副本根目录运行，会重建 user32。核对完整卷的 child、abroad 两行，尤其是 notify 和 theirs。
本机沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未跑这两行。
单测筛选 event_ 还误带了网络测试，listen 被拒，最后一行留在沙盒外单独核对。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/event-owner.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
run_owner() {
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe" "${@:2}") | tr -d '\r'
}
for a in x86_64 i686; do
    ans=tools/nt-answers/events/windows-2025.tsv
    if [ "$a" = i686 ]; then ans=tools/nt-answers/events32/windows-2025.tsv; fi
    for t in events eventowner; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdi32 -luser32 -o "$d/$a-$t.exe"
    done
    run_owner "$a-eventowner"
    run_owner "$a-events" notify > "$d/$a-notify"
    diff -u <(sed -n '/^Events\/unhook_inside_0/,/^Events\/notify_later_thread/p' "$ans") "$d/$a-notify"
    run_owner "$a-events" > "$d/$a-all"
    diff -u <(grep -E '^Events/(child|abroad)' "$ans") <(grep -E '^Events/(child|abroad)' "$d/$a-all")
done
(cd base && cargo test --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib net::tests::an_event_is_told_once_until_the_program_reads -- --exact)
~~~
