# 最大化跨屏再最小化（B187）

微软 [MonitorFromWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-monitorfromwindow)
说最小化时按最小化前的矩形选屏。[WINDOWPLACEMENT](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-windowplacement)
中的 rcNormalPosition 存普通位置。[MINMAXINFO](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-minmaxinfo)
按窗口所在屏调整默认最大化尺寸。真机 [Window/zm_max_min、zm_max_min_restore 和 zo_back_*](../../tools/nt-answers/window/windows-2025.tsv)
给了状态、标志和普通矩形，只有一块屏。以下跨屏结果来自底座无头台子，另有[真机问题](questions-for-windows.md#self-a-079b187)。

## 一扇窗口的两个位置

普通窗口左上角在主屏 (64,64)。最大化后程序把它摆到右屏，窗口过程采纳目标工作区。
再最小化，按三种回退标志问屏，随后还原。1,2 布局下，先列 3b41ebb59，再列本轮。

~~~text
iconic 0>1 cmd=6,9 was=1 min=0,0,0 back=0 normal=1 flags=2 rect=0,0,1000,800
iconic 0>1 cmd=6,9 was=1 min=1,1,1 back=1 normal=1 flags=2 rect=1000,0,2600,1200
~~~

屏号从 0 算。was 由最小化前的 GetWindowRect 和 MonitorFromRect 得出，min 用 MonitorFromWindow，依次给空、主屏、最近屏回退。
back 用还原后的实际矩形选屏，另核对窗口仍最大化。normal=1 表示最小化前后读到的普通矩形相等。
原先查屏和最大化都拿普通矩形选屏。程序把窗口挪到另一块屏时，这个矩形可以一直留在原屏。

- [窗口表](../../base/crates/nt/src/window.rs)在顶层窗口从最大化进入最小化时记下当前矩形。Window/zo_state_* 中 WM_WINDOWPOSCHANGING 已见新样式，
  [摆窗入口](../../base/crates/host/src/calls.rs)在同一处记位置和换样式，放锁后再问窗口。再最小化不记停放点，离开最小化即清。改 DPI 时两个矩形一起换单位。
- [还原](../../base/crates/host/src/calls/zoom.rs)到最大化和查屏共用最小化前的矩形，沿用 MINMAXINFO 计算新尺寸。还原到普通大小仍看普通位置。
  直接改最小化样式或用 SetWindowPlacement 改写普通位置时沿用原路径，不带入旧的最大化位置。后者的优先级待答。
- [显示布局改变](../../base/crates/host/src/calls/dpi.rs)时按 [ADR 0339](../adr/0339-per-monitor-dpi.md) 分别检查两个位置。
  最大化那一份全出界时保留最近屏的工作区供选屏，普通位置全出界时照旧平移。没有改跨进程窗口资料。

## 对照和边界

[multi.c](../../tools/nt-answers/multi.c) 的 `--iconic check` 逐对选普通窗口的屏和最大化的屏，包括同屏。
三种最小化命令分别接 SW_RESTORE、SW_SHOWNOACTIVATE、SW_SHOWMAXIMIZED。第二种还原前先拒绝一次 WM_QUERYOPEN，
第三种先藏起再重显。最后还原到普通大小，再最小化一次。分别编 64、32 位，以下每行是每种位数的结果。

| 替身 | 组数 | 查错屏，改前→改后 | 还原错屏，改前→改后 |
|---|---:|---:|---:|
| 1,2 | 36 | 18→0 | 18→0 |
| 2,1 | 36 | 18→0 | 18→0 |
| left-up | 81 | 54→0 | 54→0 |
| 2 | 9 | 0→0 | 0→0 |

去掉 check 后另有 10 组在最小化时平移普通位置，只记录。两种位数各组输出逐字相同。
台子原三组各加一次最小化期间撤掉副屏再恢复。两种位数共六轮均通过。
首轮曾断言布局改变前后屏外 GetWindowRect 的数字不变，两种位数各错两组。
原点或缩放变了，屏幕坐标也会变。改为核对仍最小化、停在屏外、ptMinPosition 不变、还原到剩余屏工作区和恢复原布局后普通矩形相同。
Rust 单测另核窗口表里的停放矩形原样保留。以下是 left-up 组。

~~~text
parked -16000,-15900 -> -32000,-32000 min=-32000,-32000 -> -32000,-32000
result errors=0 changes=4 powers=6 offers=4 menus=3
~~~

另用 w_state.h 全部和 w_zoom.h 拖动之前的题，旧版和本轮各位数 247 行逐字相同。两种位数各 109 行与 Windows 2025 完全相同。
余 138 行中可见工作区高度差 48、激活次序和窗口位置标志差异，例如 state_maxmin_9 客户区高 745，真机 697，另少一段激活消息。
串行小题 24 个跑法合计 `24 1378 1378`。沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、真实热插拔、睡眠唤醒或 GPU。

## 复验

带 rt 的干净 Mac 验收副本根目录，用 bash 跑。各步分开验过，脚本整体另查语法。
比较旧版时把 3b41ebb59 的 base 另编，交给同一份新题，旧版多屏 check 会返回 1。台子脚本走无头替身，没改系统显示配置。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_TEST_DISPLAYS KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/iconic.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror tools/nt-answers/multi.c -luser32 -lgdi32 -o "$d/$a.exe"
  for s in 1,2 2,1 left-up 2; do
    run_iconic() {
      (cd "$KEAINIE_HOME"; KEAINIE_BASE_TEST_DISPLAYS=$s timeout --foreground 55 "$1/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" --iconic "${@:2}") | tr -d '\r'
    }
    log="$d/$a-$s"
    run_iconic "$d" check > "$log"
    grep '^iconic result' "$log"
    cmp "$d/x86_64-$s" "$log"
    run_iconic "$d" > "$log.observe"
    cmp "$d/x86_64-$s.observe" "$log.observe"
  done
done
python3 -I -B tools/dpi-probe/multi.py > "$d/stage.log"
grep -E '^parked|^unplug|^result' "$d/stage.log"
{
  printf '#include <windows.h>\n#include <stdio.h>\n#include <limits.h>\n#include "w_state.h"\n'
  sed '/^    \/\* 按住拖 \*\//,$d' tools/nt-answers/w_zoom.h
  printf 'DestroyWindow(zm_other); }\nint main(void) { probe_state(-1); probe_zoom(); return 0; }\n'
} > "$d/original.c"
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/original.c" -lgdi32 -luser32 -o "$d/$a-original.exe"
  (cd "$KEAINIE_HOME"; timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-original.exe") | tr -d '\r' >"$d/$a-original.txt"
  wc -l "$d/$a-original.txt"
  awk 'NR==FNR {known[$0]++; next} known[$0]>0 {matched++; known[$0]--} END {print matched}' tools/nt-answers/window/windows-2025.tsv "$d/$a-original.txt"
done
export SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" placement.c dailyplace.c hidpi.c activating.c focusgone.c movepaint.c captionmore.c keydrag.c captioncancel.c dragcancel.c guimode.c chromium/sysmenu.c accelmenu.c |
  tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=24}'
~~~
