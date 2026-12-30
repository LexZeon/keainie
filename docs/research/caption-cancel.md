# 标题栏按钮取消后重新抓鼠标（B139）

[Windows 2025 的标题栏原卷](../../tools/nt-answers/chromium/caption.windows-2025.txt)里，close_click、min_click、max_click 都是按下后抓着鼠标，
松开先收 WM_CAPTURECHANGED，再收带按下坐标的 WM_SYSCOMMAND。close_away 移出后松开没有命令。close_direct 直接调用默认过程也等松开。
[窗口原卷](../../tools/nt-answers/window/windows-2025.tsv)的 capture_switch、capture_same 表明同一窗口可以再次取得捕获，capture_destroy 销毁后不再拥有捕获。
微软 [WM_CANCELMODE](https://learn.microsoft.com/windows/win32/winmsg/wm-cancelmode) 规定默认过程放开捕获，
[WM_CAPTURECHANGED](https://learn.microsoft.com/windows/win32/inputdev/wm-capturechanged) 通知失去捕获的窗口。
本题没有在这条通知里抢回鼠标。

## 一次按下等到了另一次的松开

[新题](../../tools/nt-answers/captioncancel.c)让隐藏窗口的客户区占满整窗，取 WM_GETTITLEBARINFOEX 报的按钮中心，把窗口挪到按钮对着光标的位置。
向同线程的另一扇窗投 WM_LBUTTONUP 或 WM_NCLBUTTONUP，再把 WM_NCLBUTTONDOWN 交给默认过程，拦住 WM_SYSCOMMAND，只数不执行。
同步事件钩子只听本进程本线程。旧版为 659aa3e20。以下每对先旧后新，两种位数相同。

~~~text
Caption/20_202_message_restart	CM*XhCchS cap=0 left=0 sent=1 wrong=0 late=0 failed=1
Caption/20_202_message_restart	CM*XhC cap=1 left=1 sent=0 wrong=0 late=0 failed=0
Caption/20_202_old_destroy	p*DC cap=0 left=1 sent=0 wrong=0 late=1 failed=1
Caption/20_202_old_destroy	p*D cap=0 left=1 sent=0 wrong=0 late=0 failed=0
~~~

第一组按关闭，等松开时先分派 WM_USER。程序在里面取消，再抓回同一扇窗口。旧循环只看窗口号，就拿走了松开，放掉新捕获，还发了 SC_CLOSE。
第二组由先前抓着鼠标的窗口在捕获结束事件里销毁目标。旧版等它回来仍报目标开始捕获。

[换手](../../base/crates/host/src/calls.rs)用[输入表](../../base/crates/nt/src/attach.rs)已有的序号，在任何同步通知之前记下本次捕获。
上一扇窗的结束事件回调返回后，先确认仍是本次捕获再报开始。[标题栏](../../base/crates/host/src/calls/caption.rs)在点亮前核对，
[取消息](../../base/crates/host/src/calls/drag.rs)在处理同步来信后、每次取下一条前再核对。丢了捕获的按下不能发命令。
释放时的核对和清空在同一把锁下完成，放锁后再报事件、通知窗口。正常松开仍在命令之后才重查光标下面的窗口。
单测另查两轮之间排着 WM_APP 和 WM_QUIT 时，新一轮能拿到松开，其余两条仍在。

## 同进程无头单屏

每种位数三个按钮，各两种松开消息。每一对有一组正常按下、三个时机各八种干预、松开事件中两种干预，共 162 组。
[回归条件](../../tools/nt-answers/captioncancel.expected.txt)只查捕获归属、松键是否还在、命令和过期通知。各行按组数统计。

| 干预时机 | 每种位数的组数 | 改前失败 | 改后失败 |
|---|---:|---:|---:|
| 普通按下 | 6 | 0 | 0 |
| 上一窗口的捕获结束事件 | 48 | 48 | 0 |
| 目标的捕获开始事件 | 48 | 18 | 0 |
| 等松开时分派 WM_USER | 48 | 18 | 0 |
| 目标正常松开时的捕获结束事件 | 12 | 0 | 0 |

原先 54 组误放新捕获并发了命令，含 18 组关闭。另有 6 组销毁返回后还报开始。
再查上一窗口的同步通知中已取消、释放、转交或禁用，另发现 24 组过期的开始通知。三类合计 84 组。
正常放开后的事件里再改捕获是否影响命令、各通知的精确次序、真机是否分派这条 WM_USER，留给[真机补题](questions-for-windows.md#self-a-074b139)。
这份底座自检不作 Windows 答卷。仅测同线程回调，没验跨进程、实屏和 AppKit 自己的标题栏。

## 复验结果

无头单屏，新题两种位数各三轮，各 162 行，六份逐字相同。串行小题 26 个跑法合计 594/594。
另跑 CB 的 close、min、max、more 部分，两种位数各对上原卷 49/49 行。events local 各对上 21/23 行，
和[拖窗那轮](drag-cancel.md)同样差 top_state、loop_move。后者仍少 19:0:10。

~~~text
Events/loop_move	 move: t:a:0:0 t:8:0:0 t:9:0:0 t:800b:0:0 t:b:0:0
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座还没做 NtUserSetWinEventHook 的 往别的进程注入 DLL（本进程的照样当场送到）（子号 4）
~~~

根和底座格式、双架构底座全目标 Clippy 禁警告过。两种架构各过 NT 的 attach、queue、win_event、zoom 共 91 项，
宿主的 caption、drag、events、track、held、family、zoom、enable、scroll 合计 34 项，window_calls 6 项。
后者仍提示 NtUserCallTwoParam（0x60）未做。x86_64 另过 windows 的标题栏、激活、焦点、输入等 13 项。

## 复跑

在有 rt、MinGW-w64 和 timeout 的 Mac 验收副本根目录用 Bash 跑。旧题用的鼠标输入只送进无头底座。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/caption.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
stage() {
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$out"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
}
build_case() {
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static "tools/nt-answers/$1.c" -lgdi32 -luser32 -o "$d/$a-$1.exe"
}
run_case() {
    (cd "$KEAINIE_HOME" && timeout --foreground 50 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-$1.exe" "${@:2}") | tr -d '\r'
}
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
stage
for a in x86_64 i686; do
    build_case captioncancel
    run_case captioncancel check | diff -u tools/nt-answers/captioncancel.expected.txt -
    for n in 1 2 3; do
        run_case captioncancel > "$d/$a.out$n"
        test "$(grep -c 'failed=0$' "$d/$a.out$n")" = 162
        cmp "$d/x86_64.out1" "$d/$a.out$n"
    done
    grep -E '^Caption/20_202_(old_destroy|plain_keep|message_restart)' "$d/$a.out1"
done
SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/answers" \
    captioncancel.c dragcancel.c keydrag.c captionmore.c guimode.c keyshare.c guithread.c focusgone.c activating.c menucancel.c buttonpress.c scrolltrack.c chromium/sysmenu.c |
    tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=26}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/events.c -lgdi32 -luser32 -o "$d/$a-events.exe"
    run_case events local > "$d/$a-local"
    v=events
    if [[ $a == i686 ]]; then v=events32; fi
    awk -F '\t' 'NR==FNR {ref[$1]=$0; next} $0==ref[$1] {n++; next} {print $1} END{print n, FNR}' "tools/nt-answers/$v/windows-2025.tsv" "$d/$a-local"
    grep '^Events/loop_move' "$d/$a-local"
done
export KEAINIE_BASE_SCALE=1
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/chromium/caption.c -lgdi32 -luser32 -o "$d/$a-cb.exe"
    for part in close min max more; do
        echo "$a $part"
        run_case cb "$part" > "$d/$a-$part.txt"
    done
    cat "$d/$a-"{close,min,max,more}.txt > "$d/$a-cb.txt"
    wc -l "$d/$a-cb.txt"
    diff -u <(grep -E '^CB/(close|min|max)_' tools/nt-answers/chromium/caption.windows-2025.txt | LC_ALL=C sort) <(LC_ALL=C sort "$d/$a-cb.txt")
done
~~~
