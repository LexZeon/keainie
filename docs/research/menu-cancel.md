# 菜单回调里当场取消（B139）

微软 [WM_CANCELMODE](https://learn.microsoft.com/windows/win32/winmsg/wm-cancelmode) 说明 DefWindowProc 会取消菜单。
[真机 Window/ended_again_cancel](../../tools/nt-answers/window/windows-2025.tsv) 在取消消息返回前已收到关闭子菜单、撤销选中和退出菜单循环的通知。
同卷 ended_again_select 调 [EndMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-endmenu) 后，原来排着的键仍能展开子菜单。
[Events/loop_menu](../../tools/nt-answers/events/windows-2025.tsv) 在菜单开始和释放捕获之间还收到一次桌面客户区换序。
[32 位卷](../../tools/nt-answers/events32/windows-2025.tsv) 也一样。

## 旧的按键还在往下走

[菜单循环](../../base/crates/host/src/calls/track.rs)把当前高亮、待执行的命令放在处理按键的那一层。
回调里取消时，另一层拿着同一个线程登记的菜单去收尾。回调回来，菜单项还在、也没变灰，原来的按键就能接着执行。
有时刚撤了高亮，外层又把它写回去，下一次在同一位置选中自绘项就漏画一遍。

[新题](../../tools/nt-answers/menucancel.c) 用同一窗口，先开自绘菜单栏，再试普通项，最后换回自绘项。
在 WM_MENUCHAR 里发 WM_CANCELMODE，回来仍答 MNC_EXECUTE。下面是 35d586e85 和改后，两个位数相同。
act 表示回调确实动过手，late 数退出后收到的进入、初始化、助记键和选项通知，cmd 数 WM_COMMAND。

~~~text
Cancel/bar_letter	act=1 events=Mm exits=1 late=1 cmd=1 ret=0 busy=0 failed=0
Cancel/bar_letter	act=1 events=Mm exits=1 late=0 cmd=0 ret=0 busy=0 failed=0
Cancel/bar_draw	act=0 events=Mm exits=1 late=0 cmd=1 ret=0 busy=0 failed=0
Cancel/bar_draw	act=1 events=Mm exits=1 late=0 cmd=0 ret=0 busy=0 failed=0
~~~

现在菜单栏、系统菜单和独立弹出菜单共用进循环的检查。窗口消息、事件钩子和自绘回调返回后，先查本线程的菜单有没有当场关掉。
已经关掉的，丢掉 WM_MENUCHAR 的答复，停止补高亮、再发选中通知、展开下一层或执行命令。
EndMenu 只登记了要关，仍按原来排队的条数走。核对时才取菜单锁，发送消息和事件时已经放开。

## 补回弹出菜单的换序通知

[events.c menu](../../tools/nt-answers/events.c) 沿用原题的向下、向下、退出。两种位数逐字对各自真机卷。下面先旧后新。

~~~text
Events/loop_menu	 popup: t:8:0:0 t:4:0:0 t:9:0:0 t:5:0:0
Events/loop_menu	 popup: t:8:0:0 t:4:0:0 D:8004:-4:0 t:9:0:0 t:5:0:0
~~~

普通 TrackPopupMenu 的第一层弹出成功后用已有的 announce_order，走原有的按进程、线程筛选和投递。
只在进入循环前报一次。回调里可以销毁主人、取消、撤订。关闭后不再取输入。没有给菜单栏、系统菜单或每层子菜单另加通知。
真机卷只给事件之间的先后，没有给出相对 WM_DRAWITEM 的时刻。捕获开始时就取消，本机从 CcmM 变成 Ccm，
不再在退出后报菜单开始。保留了收尾时的菜单结束通知，此时真机是否报结束还不知道。C、M 表示捕获和菜单开始，小写表示结束，R 表示桌面换序。

## 单屏无头实测

- 新题两位数各 27 组，改后各三遍，六份逐字相同。改前确实取消仍投递命令的各 3 组，退出后又来菜单通知的各 5 组。改后两项各 0 组。
  取消或销毁共 21 组，另有 4 组照常选、2 组在换序时撤订，后六组都只执行一次或交回命令 41。
  check 用[文档预期](../../tools/nt-answers/menucancel.expected.txt)检查上述取消和执行结果。完整事件顺序、返回值等留给[真机补问](questions-for-windows.md#self-a-065b139)。
- events.c local 同进程 23 行，随附 rt 两种位数各 18→19，只有 loop_menu 变了。
  用 night-tools/dll.sh user32 重建后各 20。原 rt 的 IsWinEventHookInstalled 固定答真，重建带上已有的 0556，errors 末项从 there=1,777 变成 there=0,777。
  剩 top_state、button、loop_move。order 补问中底座置顶窗最小化前为 [ot+]，最小化后为 [to]，还原为 [ot]，隐藏后为 [to]。没按事件数猜置顶规则。
- 以临时入口引入 [w_ended.h](../../tools/nt-answers/w_ended.h) 和 w_menubar.h 的 bar_pump，调用 probe_ended。
  各对上同一份 64 位 Window/ended_* 17 行。menupick 各 95 组 failed=0，menuchange 各 64 组 stale=0 failed=0。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只跑同进程，未验跨进程通知和可见画面。

## 在有 rt 的 Mac 验收副本根复验

下面重建 user32，含完整 events.c 的子进程两行。检查菜单行和取消题，另列出完整卷没对上的行。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menu-cancel.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
bash night-tools/dll.sh user32
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
run_case() {
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-$1.exe" "${@:2}") | tr -d '\r'
}
for a in x86_64 i686; do
    ans=tools/nt-answers/events/windows-2025.tsv
    if [ "$a" = i686 ]; then ans=tools/nt-answers/events32/windows-2025.tsv; fi
    for t in menucancel events; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdi32 -luser32 -o "$d/$a-$t.exe"
    done
    run_case menucancel check | diff -u tools/nt-answers/menucancel.expected.txt -
    run_case menucancel
    run_case events menu | diff -u <(grep '^Events/loop_menu' "$ans") -
    run_case events > "$d/$a-all"
    diff -u <(grep -E '^Events/(loop_menu|child|abroad)' "$ans") <(grep -E '^Events/(loop_menu|child|abroad)' "$d/$a-all")
    diff -u "$ans" "$d/$a-all" || test "$?" = 1
done
~~~
