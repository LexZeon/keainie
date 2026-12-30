# 菜单打开以后换助记键、去掉相邻项（B133⑤）

微软《[About Menus](https://learn.microsoft.com/windows/win32/menurc/about-menus)》说明助记键由项的文字指定，方向键在菜单中逐项移动。
[SetMenuItemInfoW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setmenuiteminfow) 可以只改文字或类型，
[RemoveMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-removemenu) 会拿掉一项。
找不到助记键时询问 [WM_MENUCHAR](https://learn.microsoft.com/windows/win32/menurc/wm-menuchar)。
[真机卷](../../tools/nt-answers/window/windows-2025.tsv) 的 popup_mnemonic、popup_cascade_keys、barchar_f10_gray、
barchar_f10_run_gray 分别覆盖直接执行、跳过分隔线，以及直接按键和窗口指定灰项时不同的选中通知。

## 旧文字还在管下一键

[原来](menu-reply.md)已经能按 WM_MENUCHAR 回答的当前位置选项。可是先拿弹出时的文字找助记键，
一旦旧字命中就不问窗口。命令号和子菜单没改，执行前检查原项仍在也挡不住。方向键同样按旧次序挪一步，
删掉邻项后会停在空位，回车没反应。

[新题](../../tools/nt-answers/menulive.c) 先选 41，再把 A 从 42 移给 43。菜单栏直接发了旧命令。
同号时只看 42 分不出来，另给第三项打勾，按位置通知。位置从零数，选中标志 88 比 80 多了勾。
另问删掉 42，再往下走一步、回车。以下每对先是 2ec138c5d，再是修后。

~~~text
Live/bar_idle_move	changed=1 char=0 sel=42,80 init=0,0 ret=0 cmd=1 pos=0,0 id=42 failed=1
Live/bar_idle_move	changed=1 char=0 sel=43,80 init=0,0 ret=0 cmd=1 pos=0,0 id=43 failed=0
Live/pos_select_same	changed=1 char=0 sel=42,80 init=0,0 ret=1 cmd=0 pos=1,1 id=42 failed=1
Live/pos_select_same	changed=1 char=0 sel=42,88 init=0,0 ret=1 cmd=0 pos=1,2 id=42 failed=0
Live/pop_idle_next_del	changed=1 char=0 sel=41,80 init=0,0 ret=1 cmd=0 pos=0,0 id=0 failed=1
Live/pop_idle_next_del	changed=1 char=0 sel=43,80 init=0,0 ret=1 cmd=1 pos=0,0 id=43 failed=0
~~~

[菜单表](../../base/crates/nt/src/menu.rs)在同一次查表里按当前文字找助记键，再按插入序号还原排版位置。
画字和匹配共用 & 的读法，&& 是字面量，制表符后的说明不参与。变成分隔线的项即使留有旧文字也跳过。
方向键先把原高亮项换到当前位置，走一步，再找回对应的排版位置。灰项仍可用方向键选中。

[菜单循环](../../base/crates/host/src/calls/track.rs)先放开弹窗表才查菜单表，放开菜单表才进窗口过程。
没匹配才问 WM_MENUCHAR，回来重新查位置。执行时仍检查原项和禁用状态。
这次只改按键选项，没有重排已弹出的菜单，屏幕上的字可能还是旧的。对应不上原矩形时不把回车交给旧命令。
新插项、同号重建、删掉当前项后应该从哪里走、两个相同助记键怎样轮换，留给[真机补问](questions-for-windows.md#self-a-078b133)。

## 无头单屏验收

菜单栏、弹出、嵌套、按位置通知、只返回命令号各在选中通知和空闲通知两处修改。每个位数各有以下组合。
[check 的五行](../../tools/nt-answers/menulive.expected.txt)是文档预期。另四十组仅记观察，未拿底座输出作 Windows 答案。

| 操作 | 组数 | 改前失败 | 改后失败 |
|---|---:|---:|---:|
| 保持原样 | 10 | 0 | 0 |
| 换字母、数字或转义，前插或移除原项，同号、灰项、子菜单 | 80 | 80 | 0 |
| 去掉助记键，窗口答关闭或执行 | 20 | 20 | 0 |
| 删除邻项或改成分隔线，正向或反向走 | 40 | 40 | 0 |

两种位数分别核对。改前 140 组失败中，90 组有命令、位置通知或返回号，其中同号只返回 42 的两组靠选中通知里的勾分辨。
其余 50 组没有交出应选的命令。改后 menulive 默认 190 行两个位数逐字一致，原来通过的 10 组仍通过。
同跑 menureply 的 check 五行并比对默认 120 行，menupick 95 组、menuchange 64 组均未报失败或失效数据。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。
未在真 Windows 跑新题，未验实屏画面和实际键盘。原卷的按键和点选只在无头底座内跑。

## 在带 rt 的干净 Mac 验收副本根目录复跑

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_TEST_DISPLAYS KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menulive.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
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
    for t in menulive menureply menupick menuchange; do build_case "$t"; done
    run_case menulive check | diff -u tools/nt-answers/menulive.expected.txt -
    run_case menulive > "$d/$a-live"
    test "$(wc -l < "$d/$a-live")" -eq 190
    test "$(grep -c ' failed=0' "$d/$a-live")" -eq 150
    test "$(grep -c ' setup_failed=0' "$d/$a-live")" -eq 40
    cmp "$d/x86_64-live" "$d/$a-live"
    grep -E 'bar_idle_move|pos_select_same|pop_idle_next_del' "$d/$a-live"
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
export SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" menulive.c menuexclude.c accelmenu.c menudepth.c menureply.c menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c |
  tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=30}'
~~~

本轮用同一份本任务新建的临时目录分步跑，以上整段另用 bash -n 检查。真机 Window 的 menubar、popup 和 barchar
三组各位数 53 行全部相符。串行小题输出末尾为 `30 638 638`，各项均达到原下限。
