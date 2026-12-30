# 重叠的子窗口只换前后次序（B139⑫，2026-12-28）

> 这是旧提交 `70fc2c63` 的记录。本次合入、复测和保留项见第三批。

微软《SetWindowPos》《Window Styles》《GetUpdateRgn》说明换序、裁剪和更新区。
[真 Windows 2025 的 Order 组](../../tools/nt-answers/repaint/windows-2025.tsv)量了四扇窗口各自的更新区和画完以后的颜色。
[Window/zo_repaint_*](../../tools/nt-answers/window/windows-2025.tsv) 另用 GetUpdateRect 问矩形。
本轮沿用 [ADR 0277](../adr/0277-paint-into-the-mac-window.md) 和 [ADR 0289](../adr/0289-regions-and-clipping.md)。

## 为什么颜色全对，更新区却少了两块

[题里](../../tools/nt-answers/repaint.c)的三个子窗口各宽 120、高 100，左上角依次在父窗口的 (40,40)、(80,60)、(120,80)。
每个子窗口都带 WS_CLIPSIBLINGS，父窗口没带 WS_CLIPCHILDREN。把最上面那扇放到底，不挪也不改大小。
原来只通知了新露出来的兄弟。最上面的窗口能把留在那里的旧颜色盖住，所以取完消息仍是 wrong 0。
但父窗口和被放到底的窗口各少了一块更新区。只看最后的像素就查不出来。

以下依次是父窗口、三个子窗口，按创建次序，各用自己的客户区坐标。第一行是改前，第二行是改后，和真机相同。

~~~text
Order/bottom_only	 0 0 [0,0,80,80] [0,0,40,60] ; wrong 0
Order/bottom_only	 [80,60,160,140] [40,20,120,100] [0,0,80,80] [0,0,40,60] ; wrong 0
~~~

父窗口带 WS_CLIPCHILDREN 时，最上面那扇拿走整块，压在它下面的不用再画。旧实现给第三个创建、换序后夹在中间的子窗口多记了 40×60。

~~~text
Order/bottom_only_clip	 0 0 [0,0,80,80] 0 ; wrong 0
~~~

## 算法和边界

[NT 一侧](../../base/crates/nt/src/paint.rs)用换序前后的两份名单，从这扇窗口的形状中扣掉上面的兄弟。
两次都看得见的地方没变，两次都被挡住的也不用管。只取一次看得见、另一次看不见的部分。
[宿主](../../base/crates/host/src/calls.rs)从父窗口起按现有 expose 和 share 分给各窗口，计入局部边框，沿用原有绘制队列。
只换次序时不在这里发消息。挪动、改大小、改边框仍走搬画面的处理。

兄弟都不裁剪的两行原卷本来就有错色，仍按原卷不重画。相交的兄弟混用裁剪或带 WS_EX_TRANSPARENT，保留原先的逐窗处理。
[混用题](questions-for-windows.md#b139-兄弟窗口混用裁剪)另问真机。没有用底座自己的输出定规则。

## 实测

无窗口、单显示器、同进程，配套 rt。原树和改后各跑整份 repaint。逐行比较只变了 bottom_only、top_only、bottom_only_clip。
给题加 `--mixed` 以后再跑无参数版，和改后第一次的 450 行逐字相同。以下为当时脚本的「题、得、底」，随后已抬底。

~~~text
repaint.c	429	429
repaint.c	432	429
mixpaint.c	150	150
Batch/random	400 runs, 0 wrong, 0 points
~~~

repaint 的 Order 组从 42/45 到 45/45。还差 Restyle 的 nocaption_pump、nocaption_shift 和 Mix 的 16 行。
另跑下方复测段。第一次两种位数复测中途 target-cx 消失，报 `No such file or directory`，原因未知。重新构建以后输出如下。

~~~text
x86_64 换序       45 行，混用       32 行
i686 换序       45 行，混用       32 行
换序组都和原卷一致，混用题两种位数相同
~~~

[宿主集成题](../../base/crates/host/tests/windows.rs)另验置顶和放底、三种裁剪组合。NT 单测验先提再放、上面还有带形状的窗口、窗口消失。
底座两架构各过 124 项 NT、30 项宿主测试，另各补跑两项手动计时，均通过。x86_64 窗口入口过 11 项。
滚动题仍提示「底座还没做 NtUserScrollDC 的 和 Mac 画的标题栏、边框之间的拷贝（子号 0）」。

## 复测

有配套 rt、Rust、两套 MinGW 和 Python 3 的 Mac 仓库根执行。参数 0 0 省去 Mix 的三百组，只取 Order 和现有的 64 位原卷逐字比。
`--mixed` 只比较两种位数的底座输出。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有测试跨进程、真实桌面和实际软件。另在隔离的真 Windows 运行上面的混用题。

~~~bash
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/restack.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_HOME="$work/home" TMPDIR="$work"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$KEAINIE_HOME" "$work/bin"
(cd base && cargo build -j 3 --locked --offline --target x86_64-apple-darwin -p base-host \
    --message-format=json-render-diagnostics) > "$work/build"
out=$(python3 -I -c '
import json, sys
out, = (m["out_dir"] for m in map(json.loads, sys.stdin)
        if m["reason"] == "build-script-executed" and "#base-host@" in m["package_id"])
print(out)' < "$work/build")
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "$out"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static tools/nt-answers/repaint.c -lgdi32 -luser32 -o "$work/$arch.exe"
    for mode in original mixed; do
        args=(0 0)
        if [ "$mode" = mixed ]; then args=(--mixed); fi
        (cd "$KEAINIE_HOME" && HOME="$work" "$work/bin/keainie-base" --ntdll-start \
            "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" "${args[@]}") | tr -d '\r' > "$work/$arch.$mode"
    done
    grep '^Order/' "$work/$arch.original" > "$work/$arch.order"
    grep '^Order/' tools/nt-answers/repaint/windows-2025.tsv | cmp - "$work/$arch.order"
    echo "$arch 换序 $(wc -l < "$work/$arch.order") 行，混用 $(wc -l < "$work/$arch.mixed") 行"
    test "$(wc -l < "$work/$arch.mixed")" -eq 32
done
cmp "$work/x86_64.mixed" "$work/i686.mixed"
echo '换序组都和原卷一致，混用题两种位数相同'
~~~
