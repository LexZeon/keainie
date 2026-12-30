# 拖窗回调里交出捕获（B139）

微软 [WM_CANCELMODE](https://learn.microsoft.com/windows/win32/winmsg/wm-cancelmode) 说明默认窗口过程放开鼠标捕获。
[WM_CAPTURECHANGED](https://learn.microsoft.com/windows/win32/inputdev/wm-capturechanged) 通知原持有者，新窗口在 lParam。
[ReleaseCapture](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-releasecapture) 放开本线程的捕获。
[WM_NCDESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-ncdestroy) 后窗口数据可以释放。

真 Windows 2025 的[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)中，capture_switch、capture_same 换到别窗、换到自己都通知原窗。
out_link_capture、out_link_swapped 里连着的两条线程共用捕获，拆开以后原窗口那边保留。
zn_own_caption 和 zn_grip 列出了正常拖动的先后，松开时先通知再摆窗。
[KeyDrag](../../tools/nt-answers/keydrag/windows-2025.tsv) 每次向右走 11 像素，改大小第一拍只选边。
[Events/loop_move](../../tools/nt-answers/events/windows-2025.tsv) 先报移动开始，再报取得捕获、放开捕获、位置改变和移动结束，另有 19:0:10，含义待核。

## 三次按键去了哪里

[dragcancel.c](../../tools/nt-answers/dragcancel.c) 给本线程另一扇窗口投两次向右、一次回车，调用 SC_MOVE 或 SC_SIZE。
在问大小、进入循环、分派消息、问矩形和退出等回调里取消、放开鼠标、转交捕获、转出去再转回或销毁。
用同步事件钩子看拖动和捕获，用 GetCapture 查最后谁抓着，用 GetGUIThreadInfo 看退出后还有没有移动状态。
下列每对先是 78088e7b2，再是改后，两个位数相同。星号是干预点。

~~~text
Drag/move_limit_give	hL*chMECSSchLXm cap=0 steps=2 keys=0 dx=22 late=0 busy=0 failed=1
Drag/move_limit_give	hL*ch cap=2 steps=0 keys=3 dx=0 late=0 busy=0 failed=0
Drag/move_posted_again	hLMECA*chCPSSchLXm cap=0 steps=2 keys=0 dx=22 late=0 busy=0 failed=1
Drag/move_posted_again	hLMECA*chCPXm cap=1 steps=0 keys=3 dx=0 late=0 busy=0 failed=0
Drag/move_start_destroy	hLM*DCm cap=0 steps=0 keys=3 dx=-1 late=2 busy=0 failed=1
Drag/move_start_destroy	hLM*D cap=0 steps=0 keys=3 dx=-1 late=0 busy=0 failed=0
~~~

第一组在 WM_GETMINMAXINFO 里把捕获交给另一扇窗。原来问完大小又抓一次，三个键全拿走，挪了 22 像素。
第二组在 WM_APP 里先给另一扇窗，再给原窗。只对窗口号分不清前后，旧循环会放掉新捕获。
第三组在移动开始事件里销毁，原来已经销毁还报取得捕获和移动结束。

[输入表](../../base/crates/nt/src/attach.rs)给每次捕获分配序号。合组时跟着选中的捕获走，拆组时还要同时核对窗口。
[拖动循环](../../base/crates/host/src/calls/drag.rs)通知原持有者，问过窗口或叫过同步钩子后重新检查。取下一条消息和实拖摆窗前都要确认仍是这次捕获。
核对和释放在一个锁内，发消息前放锁。中途失去捕获不再提交待定矩形，已经摆过的位置保留。窗口没了不再代报事件。
[标题栏按钮](../../base/crates/host/src/calls/caption.rs)仍只等松手，消息范围照 captionmore 的 child_*。

## 同进程无头单屏

| 底座回归约束 | 64 位改前 → 改后 | 32 位改前 → 改后 |
| --- | ---: | ---: |
| 移动 53 组失败数 | 24 → 0 | 24 → 0 |
| 改大小 50 组失败数 | 22 → 0 | 22 → 0 |
| 转交或再抓后丢失新捕获 | 16 → 0 | 16 → 0 |
| 销毁返回后还报事件 | 16 → 0 | 16 → 0 |

末两项是前两项里的现象。[计分](../../tools/nt-answers/dragcancel.expected.txt)只用回归约束。改前先查 steps 和 keys 合计，再按干预点分别核两数，旧输出逐组复算失败数不变。
具体落点、再次捕获、通知次序和取消时是否另报结束要等[真机补问](questions-for-windows.md#self-a-067b139)。不把底座输出当作真机卷。

## 复验

在有 rt、MinGW-w64 和 timeout 的 Mac 验收副本根目录运行。跨进程、实际鼠标和原生标题栏另验。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/drag.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/dragcancel.c -luser32 -o "$d/$a.exe"
    for n in 1 2 3; do
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") |
            tr -d '\r' > "$d/$a.$n"
        test "$(wc -l < "$d/$a.$n")" -eq 103
        test "$(grep -c 'failed=0$' "$d/$a.$n")" -eq 103
        cmp "$d/x86_64.1" "$d/$a.$n"
    done
    grep 'move_limit_give' "$d/$a.1"
done
SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/answers" \
    dragcancel.c keydrag.c captionmore.c guimode.c keyshare.c guithread.c focusgone.c activating.c menucancel.c
~~~

## 本轮检查

上面的脚本整段跑过。完整输出两种位数各三遍，六份逐字相同。18 个串行跑法得 512/512 行，含真机 keydrag 各 5、captionmore 各 15、activating 各 185。
另跑 guimode 无参数两份各 63 行相同，含嵌套。events local 各 21/23，仍差 top_state 和 loop_move。后者实得如下。

~~~text
Events/loop_move	 move: t:a:0:0 t:8:0:0 t:9:0:0 t:800b:0:0 t:b:0:0
~~~

另在临时题开头用 SPI_SETDRAGFULLWINDOWS 设 1 并读回确认。只在底座里跑，
[参数入口](../../base/crates/host/src/calls/params.rs)只写本进程的 drag_full，不改 Mac 设置。两种位数各 103 组通过。
第二次 WM_MOVING 中取消时第一次已经摆过，留下 11 像素，回车还在。

~~~text
Drag/move_second_cancel	hLMECSLS*hXm cap=0 steps=2 keys=1 dx=11 late=0 busy=0 failed=0
~~~

根和底座格式、底座双架构全目标 Clippy 禁警告通过。串行测试两种架构各过 base-nt 的 attach、zoom、queue、win_event 共 91 项，
base-host 的 drag、caption、events、track、held、family、zoom 共 29 项，window_calls 6 项。x86_64 另过 windows 12 项。
window_calls 的 adjust_window_rect_adds_the_frame 仍提示 NtUserCallTwoParam（0x60）未做。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
仅验同进程和双表，没验真实跨进程、实屏和实际应用。
