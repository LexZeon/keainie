# 菜单开着时，窗口改完菜单才答选哪项（B133⑤）

微软《[WM_MENUCHAR](https://learn.microsoft.com/windows/win32/menurc/wm-menuchar)》的 MNC_EXECUTE 和 MNC_SELECT
用返回值低字指定当前菜单中从零数的位置。前者执行，后者选中。[InsertMenuW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-insertmenuw)
和 [RemoveMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-removemenu) 会改变后面各项的位置。
[WM_MENUSELECT](https://learn.microsoft.com/windows/win32/menurc/wm-menuselect) 报命令号或子菜单所在的位置，另带勾选、变灰等标志。
[DRAWITEMSTRUCT](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-drawitemstruct) 的 itemState 是绘制时的状态。

[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)中 barchar_alt_run_gray 先报选中灰项，没执行。
barchar_f10_run_missing、alt_run_missing 区分原来有没有选中项。回调里改菜单的[新题](../../tools/nt-answers/menureply.c)
还没有真机答卷。下面按文档判分，另列[待问的边界](questions-for-windows.md#self-a-072b133)。

## 误选了谁

起点 a0db9933d。第二项的命令号是 42。在 WM_MENUCHAR 中先往开头插一项，再答执行位置 2。
这个位置原来是 43。[旧的执行检查](menu-pick.md)能确认 43 还在、仍能执行，却没发现窗口指定的是 42。
另一个例子把邻项也设为 42，[按位置通知](menu-position.md)才能看出错发给位置 3。每对先旧后新。

~~~text
MenuReply/bar_run_insert	at=2 sel=43,80 init=0 draw=0 ret=0 cmd=1 pos=0,0 id=43 failed=1
MenuReply/bar_run_insert	at=2 sel=42,80 init=0 draw=0 ret=0 cmd=1 pos=0,0 id=42 failed=0
MenuReply/pos_select_same	at=2 sel=42,80 init=0 draw=0 ret=1 cmd=0 pos=1,3 id=42 failed=1
MenuReply/pos_select_same	at=2 sel=42,80 init=0 draw=0 ret=1 cmd=0 pos=1,2 id=42 failed=0
MenuReply/nest_select_child	at=2 sel=43,80 init=0 draw=0 ret=1 cmd=1 pos=0,0 id=43 failed=1
MenuReply/nest_select_child	at=2 sel=2,90 init=2 draw=0 ret=1 cmd=1 pos=0,0 id=42 failed=0
MenuReply/pop_run_draw	at=2 sel=43,80 init=0 draw=0 ret=1 cmd=1 pos=0,0 id=43 failed=1
MenuReply/pop_run_draw	at=2 sel=42,188 init=0 draw=109 ret=1 cmd=1 pos=0,0 id=42 failed=0
~~~

[菜单表](../../base/crates/nt/src/menu.rs)按插入序号双向找项。窗口答位置时，从当前菜单找到排版时的那一项。
[菜单循环](../../base/crates/host/src/calls/track.rs)仍用它在原布局里的矩形滚动、点亮和展开。
发选中通知、执行前再从原项找回当前位置，核对命令号和子菜单。菜单栏画高亮时会重排，通知返回后也要重新找一次。
每次都在放锁后才进窗口过程。窗口删掉又重插的项、换了命令或子菜单的项，都不能拿原项的矩形执行。

第一版已经找对了项，但弹出菜单的[自绘通知](../../base/crates/host/src/calls/ownmenu.rs)仍报 101，缺 ODS_CHECKED。
现在核对自绘数据时一起取当前状态，10 组均报 109。普通项点亮和撤亮时也更新状态。未比对实屏像素。

## 两种位数各自的结果

[新题](../../tools/nt-answers/menureply.c) 在菜单栏、弹出菜单、嵌套菜单、按位置通知和只返回命令号五种入口，
各问直接执行和先选中再回车。灰项只看选中和是否误执行。题只记命令，不操作文件。

| 每种位数 | 组数 | 改前失败 | 改后失败 |
|---|---:|---:|---:|
| 不改 | 10 | 0 | 0 |
| 前插一项、去掉首项、前插两项 | 30 | 30 | 0 |
| 勾选、变灰 | 20 | 20 | 0 |
| 展开子菜单 | 10 | 10 | 0 |
| 同号邻项 | 10 | 8 | 0 |
| 勾选自绘项再前插 | 10 | 10 | 0 |
| 合计 | 90 | 78 | 0 |

其中 30 组改前交出 43，改后均交出 42。同号邻项里只取返回号的两组分不出选中谁。
不带 check 另跑 30 组，问新项、原位重建和越界。有效位置没有对应旧项时，底座撤掉先前的选择，避免回车执行另一条命令。
本次这 30 组均未交命令。尚未支持在已弹出的菜单里重排并选中新插的项，确切显示和退出时机待真机。

## 复验

根和底座的 cargo fmt --all --check 均通过。底座依次对 x86_64-apple-darwin、aarch64-apple-darwin
运行 cargo clippy -j 3 --locked --all-targets --target 对应架构 -- -D warnings，均通过。
每种架构串行跑 base-nt 库里名字含 menu 的 42 项、base-host 库里 calls::menu 和 calls::track 的 9 项、window_calls 6 项，全过。
window_calls 仍提示「底座还没做这个系统调用的这种用法：NtUserCallTwoParam（0x60）」。

- 无头单屏，两个位数的新题各跑两次，120 行四份输出逐字一致。menupick 各 95 组未报错，menuchange 各 64 组未报错或失效数据。
- 从 window.c 拆出 menubar、popup（外壳窗口以前）和 barchar。排序后两种位数各 53 行逐字对上同一份 Windows 2025 卷。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、实屏及新题的真实 Windows 行为。

在带 rt、MinGW-w64 和 timeout 的 Mac 验收副本根跑，target-cx 预留足够空间。以下把实测分步命令合到一个临时目录。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menureply.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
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
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-$1.exe" "${@:2}") | tr -d '\r'
}
stage
for a in x86_64 i686; do
    for t in menureply menupick menuchange; do build_case "$t"; done
    run_case menureply check | diff -u tools/nt-answers/menureply.expected.txt -
    run_case menureply >"$d/$a-reply"
    test "$(wc -l < "$d/$a-reply")" -eq 120
    cmp "$d/x86_64-reply" "$d/$a-reply"
    grep 'bar_run_insert\|pos_select_same\|pop_run_draw' "$d/$a-reply"
    for t in menupick menuchange; do
        run_case "$t" >"$d/$a-$t"
        expected=95
        if [ "$t" = menuchange ]; then expected=64; fi
        test "$(grep -c 'failed=0' "$d/$a-$t")" = "$expected"
        if grep -E 'stale=[1-9]|failed=[1-9]' "$d/$a-$t"; then exit 1; fi
        echo "$a $t $expected"
    done
done
{
    printf '#include <windows.h>\n#include <stdio.h>\n#include <string.h>\n#include "w_menubar.h"\n#include "w_menutall.h"\n#include "w_barchar.h"\n'
    sed '/^    \/\* 外壳窗口/,$d' tools/nt-answers/w_popup.h
    printf 'DestroyWindow(pop_top); pop_pump(50); }\nint main(void) { probe_menubar(); probe_popup(); probe_barchar(); return 0; }\n'
} > "$d/original.c"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/original.c" -lgdi32 -luser32 -o "$d/$a-original.exe"
    run_case original >"$d/$a-original.txt"
    diff -u <(grep -E '^Window/(menubar_|popup_|barchar_)' tools/nt-answers/window/windows-2025.tsv | LC_ALL=C sort) <(LC_ALL=C sort "$d/$a-original.txt")
    wc -l "$d/$a-original.txt"
done
export SMALL_JOBS=1 SMALL_COUNT=1
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" menureply.c menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c |
  tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=22}'
~~~

本轮串行小题实得 22 个跑法 566 行，下限合计 566 行。分步运行后，自动审批拒绝删除本轮临时目录 target-cx/a072，
只返回 approval request failed，未重试。为归还暂移的旧目录，把本轮含测试家的 216 MiB 完整保留在工作区 target/a072-run。
清理底座两包的编译缓存、旧目录归位后，target-cx 为 1868 MiB。
