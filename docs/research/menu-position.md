# 同号菜单命令按位置通知（B133⑤）

微软《[MENUINFO](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-menuinfo)》的 MNS_NOTIFYBYPOS 让菜单用
[WM_MENUCOMMAND](https://learn.microsoft.com/windows/win32/menurc/wm-menucommand) 代替 [WM_COMMAND](https://learn.microsoft.com/windows/win32/menurc/wm-command)。
wParam 从零数位置，lParam 是选中那项所在的菜单。按命令号找，两个同号项就分不开。
MIM_APPLYTOSUBMENUS 把给定设置应用到所有子菜单。[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)
的 Window/mo_menu 读回样式 8000000。menubar_click_command、popup_click_notify 和 popup_click_returncmd 只走了普通命令。

## 先在 8b5898184 上复现

[menupos.c](../../tools/nt-answers/menupos.c) 建两个命令号同为 41 的菜单项，数据分别为 81 和 82。
弹出菜单中间有分隔线，第二项的位置是 2。收到 WM_MENUCOMMAND 时用消息里给的句柄和位置调用 GetMenuItemInfoW 读数据。
下例从弹出菜单再往里展开两层，按下键再回车，先旧后新。cmd、pos 各记次数和参数，same 表示句柄匹配。

~~~text
MenuPos/deep_enter_1	ret=1 cmd=1,41 pos=0,0 same=0 data=0 phase=3 shift=0 failed=1
MenuPos/deep_enter_1	ret=1 cmd=0,0 pos=1,2 same=1 data=82 phase=3 shift=0 failed=0
MenuPos/tree	missing=55 stuck=0
MenuPos/tree	missing=0 stuck=0
~~~

[菜单表](../../base/crates/nt/src/menu.rs)在同一次加锁中按插入序号核对原项、位置和本层样式，放锁后才通知。
[菜单循环](../../base/crates/host/src/calls/track.rs)选定时记下命令号，需要位置时还记下菜单和位置。
关闭弹窗后，菜单栏和弹出菜单共用一处投递。普通菜单仍给命令号。
[TrackPopupMenuEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenuex) 指定 TPM_RETURNCMD 时仍返回号，
TPM_NONOTIFY 不投命令。没有改快捷键表或系统菜单的处理。

[设置菜单](../../base/crates/host/src/calls/menu.rs)原来不论层数一共走 1000 张子菜单。
根下 32 张，每张下再挂 32 张，先前遍历完 30 组和第 31 组的 9 张末级菜单就停了，剩下 23 加 32 张没改。
现在每个句柄只入栈一次，遇到共享的项或回指也能走完。只改一张时不收集子菜单。
回指只在 Rust 测试里构造，没有假定 Windows 接受这种菜单。

## 两种位数各自的结果

| 同进程单屏，按文档预期判 | 组数 | 改前通过 | 改后通过 |
|---|---:|---:|---:|
| 双项分别用助记键、回车、WM_MENUCHAR 执行，检查收到一次位置通知且数据对 | 30 | 0 | 30 |
| 普通样式、清掉样式后只收一次命令号 | 20 | 20 | 20 |
| 变灰或取消后不执行 | 20 | 20 | 20 |
| 只返回号、禁止通知 | 12 | 12 | 12 |
| 连同子菜单设置再清除，按末级菜单数 | 1024 | 969 | 1024 |

前四行合计 82 组。[计分文件](../../tools/nt-answers/menupos.expected.txt)按五个入口和一棵菜单树列六行文档预期。
无参数再问 40 组，不计入这 82 组。底座用末层的样式、选定时的位置，退出后投递。
回调里改样式、插同号项和上下层样式不同的确切规则等[真机答复](questions-for-windows.md#self-a-071b133)。
没有根据回调中的改动重新排版，也没有添加关闭期间再选一次的规则。

## 相邻用例和复验

- 无头单屏、同一份 rt，x86_64 和 i686 各编一次，-Wall -Wextra -Werror。新题改前两份输出相同，改后各跑两遍，四份输出相同。
  menupick 各 95 组 failed=0，其中 gray、disable、state 都没交出命令。menuchange 各 64 组 stale=0、failed=0。
  events menu 对上各自的 Events/loop_menu。抽出 w_menubar.h 和 w_popup.h 的菜单段，未跑后面的外壳和工作区设置，两个位数各 28 行对上同一份真机卷。
- 串行小题的 20 个跑法合计 556 行，均达到下限。根目录和 base 的 cargo fmt --all --check 通过。
  底座 x86_64-apple-darwin、aarch64-apple-darwin 各跑 cargo clippy -j 3 --all-targets --target 对应架构 -- -D warnings 通过。
  每种架构串行过 base-nt --lib menu 41 项、base-host --lib calls::menu:: 3 项和 calls::track:: 6 项、base-host --test window_calls 6 项。
  window_calls 仍提示「底座还没做这个系统调用的这种用法：NtUserCallTwoParam（0x60）」。
- 沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有验证跨进程、真实桌面或真 Windows 上的新题。

在有 rt、target-cx 留足空间的 Mac 验收副本根运行。摘要应分别有六行对上、95 和 64 组无误、旧卷 28 行对上。
串行小题只对照本树下限。真 Windows 的命令在补问里。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menupos.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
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
    for t in menupos menupick menuchange events; do
        build_case "$t"
    done
    run_case menupos check | diff -u tools/nt-answers/menupos.expected.txt -
    run_case menupos >"$d/$a-repeat"
    run_case menupos | diff -u "$d/$a-repeat" -
    for t in menupick menuchange; do
        run_case "$t" >"$d/$a-$t"
        expected=95
        if [ "$t" = menuchange ]; then expected=64; fi
        test "$(grep -c 'failed=0' "$d/$a-$t")" = "$expected"
        if grep -E 'stale=[1-9]|failed=[1-9]' "$d/$a-$t"; then exit 1; fi
        echo "$a $t $expected"
    done
    ans=tools/nt-answers/events/windows-2025.tsv
    if [ "$a" = i686 ]; then ans=tools/nt-answers/events32/windows-2025.tsv; fi
    run_case events menu | diff -u <(grep '^Events/loop_menu' "$ans") -
done
{
    printf '#include <windows.h>\n#include <stdio.h>\n#include <string.h>\n#include "w_menubar.h"\n'
    sed '/^    \/\* 外壳窗口/,$d' tools/nt-answers/w_popup.h
    printf 'DestroyWindow(pop_top); pop_pump(50); }\nint main(void) { probe_menubar(); probe_popup(); return 0; }\n'
} > "$d/original.c"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/original.c" -lgdi32 -luser32 -o "$d/$a-original.exe"
    run_case original >"$d/$a-original.txt"
    diff -u <(grep -E '^Window/(menubar_|popup_)' tools/nt-answers/window/windows-2025.tsv | LC_ALL=C sort) <(LC_ALL=C sort "$d/$a-original.txt")
    wc -l "$d/$a-original.txt"
done
export SMALL_JOBS=1 SMALL_COUNT=1
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c |
  tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=20}'
~~~

本轮开始时 target-cx 已占 1876 MiB。初编后量到 2321 MiB，超过 2 GiB。将旧测试目录暂存在工作区内，清掉本轮底座两个包的编译缓存后归位，收尾量得 1876 MiB。
自动审批拒绝删除本轮的 target-cx/a071，只返回 `approval request failed`，没有重试。为留出归位空间，保留在 target/a071-run，含本轮测试家。
