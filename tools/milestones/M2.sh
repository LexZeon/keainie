#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M2「7-Zip 图形界面」的验收（手册「总纲 v5」里程碑表）：用合成输入在 7zFM 里走一遍打开、浏览、解到文件夹、
# 新建压缩包，结果对、菜单栏画出来能点，过了答 0。
#
#   tools/milestones/M2.sh <keainie-base> <ntdll.dll> <7-Zip 的文件夹> [截图放哪]
#
# 7-Zip 的文件夹同 M1.sh：app/7zFM.exe、app/7zG.exe（Windows 版 26.06 x64）、mac/7zz（Mac 原生版，比逐字节用）、
# w/out.7z（要解的包：根上只有一个文件夹，里面有中文名）。
# 点的位置是这份 7-Zip 在底座默认字体下的界面（客户区坐标）：工具栏 Add (22,22)、Extract (67,22)，列表头一行 (30,106)；
# 解压对话框的 OK (340,234)，压缩对话框的 OK (348,520)；菜单栏的 Help (238,-10)（在客户区上面），弹出来的 Help 菜单里
# About 7-Zip (30,42)（弹出菜单的客户区）。换了版本要重新量。
# 压缩时 7zFM 另开 7zG.exe：7zFM 照 KEAINIE_BASE_FAKE_INPUT 点，7zG 照 KEAINIE_BASE_FAKE_INPUT_CHILD 点。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。
# 不碰用户的环境：解出来、压出来的东西都放在 7-Zip 文件夹的 w/ 下面，跑完删掉；截图（BMP 换成 PNG）留下给人看。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 z=$3
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(mktemp -d) || exit 1
    export KEAINIE_HOME
    trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
fi
shots=${4:-$z/w/m2-shots}
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
windows_path() { printf 'Z:%s' "$1" | tr / '\\'; }
ink() { # BMP 里不是底色（四角那个颜色）的像素有几个；给了第二个数的只数最上面那么多行
    python3 -I -c 'import struct, sys
b = open(sys.argv[1], "rb").read()
at, w, h = struct.unpack_from("<I", b, 10)[0], *struct.unpack_from("<ii", b, 18)
row = (w * 3 + 3) & ~3
px = lambda x, y: b[at + y * row + x * 3: at + y * row + x * 3 + 3]
rows = range(0, abs(h), 2)
if len(sys.argv) > 2:  # 自下而上存的：最上面的几行在最后
    rows = range(abs(h) - int(sys.argv[2]), abs(h)) if h > 0 else range(0, int(sys.argv[2]))
back = px(w - 1, rows[0])
print(sum(px(x, y) != back for y in rows for x in range(0, w, 2)))' "$@"
}
# 后台跑 7zFM，`until` 成立或过了 `seconds` 秒就结束它（连它开的子进程）；答用了几秒。它打的（合成输入的 dialog 那些）在 m2-in/run.txt
run_until() {
    local seconds=$1 until=$2 script=$3 child=$4
    shift 4
    local start pid
    start=$(python3 -I -c 'import time; print(time.time())')
    KEAINIE_BASE_FAKE_INPUT=$script KEAINIE_BASE_FAKE_INPUT_CHILD=$child "$base" --ntdll-start "$ntdll" "$z/app/7zFM.exe" "$@" \
        >m2-in/run.txt 2>/dev/null &
    pid=$!
    for _ in $(seq $((seconds * 4))); do
        # 成了再等一秒：最后一个文件可能还没写完
        eval "$until" && sleep 1 && break
        sleep 0.25
    done
    pkill -P "$pid" 2>/dev/null
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    python3 -I -c "import time; print(f'{time.time() - $start:.1f}')"
}
mkdir -p "$shots"
cd "$z/w" || exit 2
rm -rf m2-x m2-mac m2-y m2-in
# 合成输入的脚本放在别处：解出来的包里也可能有 .txt
mkdir m2-x m2-in && cp out.7z m2-x/
"$z/mac/7zz" x out.7z -om2-mac -y >/dev/null
name=$(ls m2-mac)
files=$(find m2-mac -type f | wc -l | tr -d ' ')

say "① 打开压缩包、浏览：窗口画出来，双击文件夹进得去"
printf 'wait 4000\nshot %s/open.bmp\nclick 30 106\nclick 30 106\nwait 3000\nshot %s/inside.bmp\n' "$shots" "$shots" >m2-in/open.txt
# 单引号是故意的：到 run_until 里每回再展开
# shellcheck disable=SC2016
run_until 15 '[ -s "$shots/inside.bmp" ]' m2-in/open.txt "" m2-x/out.7z >/dev/null
if [ -s "$shots/open.bmp" ] && [ "$(ink "$shots/open.bmp")" -gt 2000 ]; then ok "打开：窗口画出来了"; else bad "打开：窗口没画出来"; fi
if [ -s "$shots/inside.bmp" ] && ! cmp -s "$shots/open.bmp" "$shots/inside.bmp"; then ok "双击进了文件夹（画面变了）"; else bad "双击以后画面没变"; fi

say "② 解到文件夹：工具栏 Extract、对话框 OK，解出来的和原生一样"
printf 'wait 4000\nclick 67 22\nwait 2500\nshot %s/extract.bmp last\nclick 340 234\n' "$shots" >m2-in/extract.txt
done_extracting() { [ "$(find "m2-x/$name" -type f 2>/dev/null | wc -l | tr -d ' ')" = "$files" ]; }
t=$(run_until 60 done_extracting m2-in/extract.txt "" "$(windows_path "$z/w/m2-x/out.7z")")
if diff -r "m2-x/$name" "m2-mac/$name" >/dev/null 2>&1; then ok "解出来的 $files 个文件和原生一样（$t 秒，含起动和等对话框）"; else bad "解出来的和原生不一样"; fi
if find m2-x | grep -q '[^ -~]'; then ok "有中文名的文件"; else bad "没有中文名的文件，换个包"; fi

say "③ 新建压缩包：选中文件夹、工具栏 Add、对话框 OK，原生 7zz 校验过、解出来一样"
rm -f m2-x/out.7z
printf 'wait 4000\nclick 30 106\nwait 500\nclick 22 22\n' >m2-in/add.txt
printf 'wait 3000\nshot %s/add.bmp last\nclick 348 520\n' "$shots" >m2-in/add-child.txt
done_adding() { [ -s "m2-x/$name.7z" ] && "$z/mac/7zz" t "m2-x/$name.7z" >/dev/null 2>&1; }
t=$(run_until 90 done_adding m2-in/add.txt m2-in/add-child.txt "$(windows_path "$z/w/m2-x")")
if done_adding; then ok "压出 $name.7z，原生 7zz 校验过（$t 秒，含起动和等对话框）"; else bad "没压出 $name.7z 或校验不过"; fi
"$z/mac/7zz" x "m2-x/$name.7z" -om2-y -y >/dev/null 2>&1
if diff -r m2-y m2-mac >/dev/null 2>&1; then ok "压进去的再解出来和原生一样"; else bad "压进去的再解出来不一样"; fi

say "④ 菜单栏画出来能点"
# 截图最上面一行是菜单栏（高 SM_CYMENU 少一行）：有字就是画出来了
if [ "$(ink "$shots/open.bmp" 19)" -gt 100 ]; then ok "菜单栏画出来了"; else bad "菜单栏没画出来"; fi
# 点 Help 弹出菜单，点里面的 About 7-Zip：弹出关于对话框
printf 'wait 4000\nclick 238 -10\nwait 600\nshot %s/menu.bmp last\nclick 30 42\nwait 1500\ndialog\nshot %s/about.bmp last\n' \
    "$shots" "$shots" >m2-in/menu.txt
# shellcheck disable=SC2016
run_until 20 '[ -s "$shots/about.bmp" ]' m2-in/menu.txt "" out.7z >/dev/null
if [ -s "$shots/menu.bmp" ] && [ "$(ink "$shots/menu.bmp")" -gt 100 ]; then ok "点 Help 弹出了菜单"; else bad "点 Help 没弹出菜单"; fi
if grep -q 'MacInput/dialog.title=About 7-Zip' m2-in/run.txt; then ok "点 About 7-Zip 弹出了关于对话框"; else bad "点 About 7-Zip 没弹出关于对话框"; fi

for f in "$shots"/*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"; done
rm -rf m2-x m2-mac m2-y m2-in
say "截图在 $shots"
say "$([ $fail = 0 ] && echo 'M2 验收过了' || echo 'M2 验收没过')"
exit $fail
