# 按钮回调里禁用、销毁和转交捕获（B139）

微软 [BN_CLICKED](https://learn.microsoft.com/windows/win32/controls/bn-clicked) 说明禁用的按钮不发点击通知。
[BM_CLICK](https://learn.microsoft.com/windows/win32/controls/bm-click) 让按钮收到鼠标按下和松开。
[ReleaseCapture](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-releasecapture) 放开当前线程的捕获，
[WM_CAPTURECHANGED](https://learn.microsoft.com/windows/win32/inputdev/wm-capturechanged) 通知原窗口。
[WM_NCDESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-ncdestroy) 时可以释放窗口数据。

真 Windows 2025 [64 位](../../tools/nt-answers/events/windows-2025.tsv)和[32 位](../../tools/nt-answers/events32/windows-2025.tsv)的 Events/button
都先设勾、重复设勾、模拟单击、单独按下，再销毁。重复设勾没有事件，单击在捕获开始和结束之间报三次状态变化。
销毁时先隐藏，报一次客户区状态变化，焦点交回父窗，最后报销毁。旧树只少这里的一次状态变化。

## 先查命令和捕获

[buttonpress.c](../../tools/nt-answers/buttonpress.c) 用两版普通按钮、自动复选、自动三态和自动单选。
用 BM_CLICK、鼠标消息和空格键分别触发，子类转交 BM_SETSTATE、BM_SETCHECK 或 WM_CAPTURECHANGED 后再改动，
也试在父窗收到 BN_SETFOCUS 时改动。父窗收到点击时立即查来源和启用状态。销毁组用同一个控件号新建按钮，让它抓住鼠标，外层消息返回后查捕获。
每种位数的前后对照都用同一批 260 组。起点 922e2e1f6，基线和改后都用 night-tools/dll.sh 重编两个库。

| 观察 | 64 位改前 → 改后 | 32 位改前 → 改后 |
| --- | ---: | ---: |
| 禁用后仍发 BN_CLICKED | 108 → 0 | 108 → 0 |
| 新按钮失去捕获 | 42 → 0 | 42 → 0 |
| 没有干预，收到一次点击 | 24 → 24 | 24 → 24 |
| events.c local 对上真机 | 20 → 21 / 23 | 20 → 21 / 23 |

两例各列改前、改后。第一例在释放捕获的通知中禁用，勾已换过。第二例在弹起时销毁重建，外层原来又放了一次捕获。

~~~text
Press/v6_3_space_release_disable	act=1 cmd=1 invalid=1 lost=0 state=1 cap=0
Press/v6_3_space_release_disable	act=1 cmd=0 invalid=0 lost=0 state=1 cap=0
Press/v5_0_click_pop_replace	act=1 cmd=0 invalid=0 lost=1 state=-1 cap=0
Press/v5_0_click_pop_replace	act=1 cmd=0 invalid=0 lost=0 state=-1 cap=0
~~~

[0558](../../base/wine-patches/0558-button-press.patch) 在按下、换焦、弹起、换勾和释放捕获等同步回调后确认原按钮还在。
第六版在 WM_NCDESTROY 清掉窗口上的指针并释放数据，空格按下和分拆按钮下拉等路径原来返回后还会写原指针。
现在从原句柄取回指针核对。只在按钮自己还抓着鼠标时释放，释放回来再决定能否发命令。单选按钮获焦的另一处点击通知也检查。
测试没有观察到崩溃，不能据此推断修复前的崩溃率。

另加 42 组只把捕获交给另一个按钮，原按钮仍在。第六版再加 1 组在 BCN_DROPDOWN 中重建。
改后两种位数各 303 组，failed=0，完整输出相同。check 用[约束](../../tools/nt-answers/buttonpress.expected.txt)计分，
不拿当前换勾结果或转交捕获后的命令数当真机答案。新增的 43 组没有改前数据。

## 限定销毁时的通知

[Window/destroy_detail、clip_child_window_alone_messages](../../tools/nt-answers/window/windows-2025.tsv) 里直接销毁先有 0090。
[Focus/destroy](../../tools/nt-answers/focusgone/windows-2025.tsv) 中子窗隐藏后收到 WM_KILLFOCUS。
第一版只看隐藏和高亮，补题 Highlight/v5_3 单独隐藏也报了事件。现在第五版用内部位记下可见时收到的销毁通知，
BM_GETSTATE 不带出它。隐藏后交焦点时，单独高亮的按钮报一次状态变化。真正按住的仍走原来的捕获处理。
单独隐藏和单独换焦都保持原样。只改事件，没有从即将销毁的窗口推断高亮何时清掉。

[events.c](../../tools/nt-answers/events.c) 增加 button 入口，单独比整行。同进程卷只改了这一行，仍差 top_state、loop_move。
第六版和普通隐藏的事件、转交捕获后是否继续发命令、禁用前后换勾的时机都列在[真机补问](questions-for-windows.md#self-a-066b139)。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。仅测同进程、无头单屏。

## 同进程回归

用 SMALL_JOBS=1、SMALL_STRICT=1 串行跑 buttonpress、focusgone、activating、ctlbytes、ownpicture、
ansidlg、ansilayer、captionmore 和 menucancel。18 个跑法合计 1234 行，达到下限之和 1234。
另外两种位数各单跑 events button 和 buttonpress check，逐字比对通过。完整 303 组复跑输出相同。
[handsdlg.c](../../tools/nt-answers/handsdlg.c) 两份相同，焦点在按钮上按回车得到 click=1,15,1，禁用默认按钮后回车为 click=0,0,0。此题待真机。

## 沙盒外复验

有 rt 和 night-tools 的 Mac 验收副本根执行。会重编并换入两个库，另跑 events 的跨进程两行。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/button-press.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
bash night-tools/dll.sh user32 comctl32_v6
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
    for t in buttonpress events; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdi32 -luser32 -o "$d/$a-$t.exe"
    done
    run_case buttonpress check | diff -u tools/nt-answers/buttonpress.expected.txt -
    run_case events button | diff -u <(grep '^Events/button' "$ans") -
    run_case events > "$d/$a-all"
    diff -u <(grep -E '^Events/(button|child|abroad)' "$ans") <(grep -E '^Events/(button|child|abroad)' "$d/$a-all")
    diff -u "$ans" "$d/$a-all" || test "$?" = 1
done
~~~
