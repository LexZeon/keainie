# 菜单和拖窗时的线程状态（B139）

微软 [GetGUIThreadInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getguithreadinfo)
按线程号查询。给 0 查前台线程。[GUITHREADINFO](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-guithreadinfo)
有两个独立的窗口字段，hwndMenuOwner 指菜单的主人，hwndMoveSize 指正在移动或调整大小的窗口。
原来[查询入口](../../base/crates/host/src/calls/find.rs)只填活动窗口、焦点、捕获和插入符。程序若在处理快捷键前问有没有人正在选菜单，总会看到没有。

## 从循环里取

- 按 [WM_ENTERMENULOOP](https://learn.microsoft.com/windows/win32/menurc/wm-entermenuloop) 和
  [WM_EXITMENULOOP](https://learn.microsoft.com/windows/win32/menurc/wm-exitmenuloop)，从[菜单表](../../base/crates/host/src/calls/track.rs)找指定线程还开着的菜单。
  GUI_INMENUMODE 是 4。系统菜单另有 8，菜单实际弹出一层或多层另有 0x10。单选菜单栏时还没有弹层。
  TPM_NONOTIFY 不改变查询。已经关掉、外层函数还没返回的菜单不再算。菜单主人始终取跟踪的窗口，不把临时菜单窗交给调用方。
- 按 [WM_ENTERSIZEMOVE](https://learn.microsoft.com/windows/win32/winmsg/wm-entersizemove) 和
  [WM_EXITSIZEMOVE](https://learn.microsoft.com/windows/win32/winmsg/wm-exitsizemove)，[移动和调整大小](../../base/crates/host/src/calls/drag.rs)
  进循环时把完整窗口号放到[本线程的队列](../../base/crates/nt/src/queue.rs)，查询带 GUI_INMOVESIZE（2）。单独抓住鼠标不算。
  取消和确认共用出口。回调里再进一层，退回时只恢复还属于这条线程的外层窗口。销毁时清掉记录，线程退出后不为清理重建队列。
- 查询分别读队列和菜单表，放锁后核对句柄和线程。标志与插入符位合并，仍写原来的 72 字节。32 位沿用已有的转交，没改共享格式。
  双表单测还检验有插入符、同线程再开菜单失败、窗口表刚收走窗口但队列还没清理这三种情况。

## 单屏无头对照

基线 a68e20ecd。真 Windows 的 [keydrag](../../tools/nt-answers/keydrag/windows-2025.tsv) 和
[Events/loop_menu、loop_move](../../tools/nt-answers/events/windows-2025.tsv) 说明怎样给本线程投键进循环。原题没查这两个字段。
[新题](../../tools/nt-answers/guimode.c)的 [19 行预期](../../tools/nt-answers/guimode.expected.txt) 按文档写，尚无这份题的真机卷。
三列依次是主线程问自己、观察线程问主线程、观察线程问自己。用事件交班，不靠延时碰机会。每列是十六进制标志、菜单主人和移动窗口。窗口 1 代表题中的窗口，0 是空。

64、32 位各从 10/19 到 19/19。原来对上的十行是空闲、单独捕获和八次退出。新对上四次移动或调整大小、单选菜单栏、下拉菜单、普通和静默弹出菜单、标题栏系统菜单。各取两组前后输出。

~~~text
GuiMode/commit_move 0/0/0 0/0/0 0/0/0
GuiMode/commit_move 2/0/1 2/0/1 0/0/0
GuiMode/popup_item 0/0/0 0/0/0 0/0/0
GuiMode/popup_item 14/1/0 14/1/0 0/0/0
~~~

最终版本两种位数各跑两遍，check 和完整卷各自逐字相同。完整卷各 63 行，在前台时第四列用线程号 0 查。
在 WM_MOVING 里再发 SC_SIZE，返回外层时仍读到移动窗口。WM_MENUSELECT 中销毁主人，销毁后两边都读到空。
消息边界沿用底座循环已有的进出点，没针对某条消息另作修正。[真机补问](questions-for-windows.md#self-a-064b139)核对这些时刻、系统菜单与弹出位组合。

~~~text
GuiMode/nested_size 2/0/1 2/0/1 0/0/0 2/0/1
GuiMode/nested_back 2/0/1 2/0/1 0/0/0 2/0/1
GuiMode/gone_destroyed 0/0/0 0/0/0 0/0/0
~~~

另用 night-tools/small.sh 串行验两位数共 18 个跑法，578 行达到下限。每种位数有 guimode 19、guithread 9、guiobjects 3、keyshare 9 行文档预期，
keydrag 5、captionmore 15、chromium/sysmenu 33、focusgone 11、activating 185 行真机答案。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。双表在同一进程，没跑 pair。未验真实鼠标和 Mac 原生标题栏。

## 沙盒外

在带 rt 的一次性 Mac 验收树根跑。pair 另起本题子进程分别查移动、普通弹出菜单，两处都要和本线程一致才通过。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/mode.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/guimode.c -luser32 -o "$d/$a.exe"
    for arg in check pair; do
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "$arg") | tr -d '\r' | diff -u tools/nt-answers/guimode.expected.txt -
    done
done
~~~
