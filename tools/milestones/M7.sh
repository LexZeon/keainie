#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M7「有界面的 Windows 系统 v0」的验收（手册「总纲 v5」里程碑表）：在底座上开我们自己写的外壳（base/shell），
# 用合成输入点任务栏的「开始」，从开始菜单把 M2～M5 的图形软件一个个开起来（7-Zip 在子菜单里），每个都开出自己的窗口，过了答 0。
#
#   tools/milestones/M7.sh <keainie-base> <ntdll.dll> <keainie-shell.exe> <7-Zip 的 app 文件夹> <SumatraPDF 的文件夹> \
#       <DOOM Retro 的文件夹> <Notepad++ 的文件夹> <Everything 的文件夹> [截图放哪]
#
# 各文件夹同 M2～M5：7zFM.exe（26.06 x64）、SumatraPDF-3.6.1-64.exe、doomretro.exe 和 wad、DXMT 的 dll（整轮检查的 doom-d3d）、
# notepad++.exe（8.9.9.1 便携版）、everything.exe（1.4.1.1032 便携版）。都复制到临时文件夹里跑，设置、存档不留。
# 底座的 C: 盘也是临时的（KEAINIE_HOME 指到临时文件夹），开始菜单里的快捷方式用 lnk.py 照公开的 [MS-SHLLINK] 现写。
# 开始菜单的次序是外壳定的：先文件夹、后快捷方式，按名字排：7-Zip（子菜单）、DOOM Retro、Everything、Notepad++、SumatraPDF。
# 合成输入：点「开始」按钮（任务栏客户区 40,20），按下箭头选第几项、回车；7-Zip 是下、右（开子菜单并选头一项）、回车。
# 开出来的每个程序照 KEAINIE_BASE_FAKE_INPUT_CHILD 等一会儿打一行 dialog（它最前面那个窗口的标题），按标题认是谁。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。跑完把外壳开出来的进程都停掉。
# 截图：外壳画的那层用合成输入的 shot；各程序的窗口用 `screencapture -l <窗口号>`（DOOM 画在 Metal 上 shot 读不到），只截程序窗口。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 shell=$3 z=$4 sumatra=$5 game=$6 npp=$7 everything=$8
shots=${9:-$(pwd)/m7-shots}
here=$(cd "$(dirname "$0")" && pwd)
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
key() { printf 'key %s down 0\nkey %s up 0\n' "$1" "$1"; }
# 一个进程和它下面所有的进程（先列孩子再列自己，停的时候从下往上）
tree() { local c; for c in $(pgrep -P "$1"); do tree "$c"; done; say "$1"; }

work=$(mktemp -d) || exit 1
pid=
cleanup() {
    if [ -n "$pid" ]; then
        for p in $(tree "$pid"); do kill "$p" 2>/dev/null; done
    fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$shots" "$work/apps/7-Zip" "$work/apps/SumatraPDF" "$work/apps/DOOM" "$work/apps/Notepad++" "$work/apps/Everything" \
    "$work/apps/DOOM/savegames" "$work/home"
cp -R "$z/." "$work/apps/7-Zip/" || exit 2
cp "$sumatra/SumatraPDF-3.6.1-64.exe" "$work/apps/SumatraPDF/" || exit 2
for f in doomretro.exe doomretro.wad freedoom2.wad; do cp "$game/$f" "$work/apps/DOOM/" || exit 2; done
cp "$game"/*.dll "$work/apps/DOOM/" || exit 2
[ -f "$game/perf.cfg.keep" ] && cp "$game/perf.cfg.keep" "$work/apps/DOOM/doomretro.cfg"
cp -R "$npp/." "$work/apps/Notepad++/" || exit 2
cp "$everything/everything.exe" "$work/apps/Everything/" || exit 2
real=$(cd "$work" && pwd -P)
win() { printf 'Z:%s' "$(printf '%s' "$real/$1" | tr / '\\')"; }
# Everything 只索引一个空文件夹，不去扫整个 Z: 盘（Mac 的根）
mkdir -p "$work/apps/Everything/data"
printf '[Everything]\r\napp_data=0\r\nauto_include_fixed_volumes=0\r\nauto_include_removable_volumes=0\r\nallow_everything_service=0\r\nfolders=%s\r\n' \
    "$(win apps/Everything/data)" >"$work/apps/Everything/Everything.ini"

programs="$work/home/base/drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs"
mkdir -p "$programs/7-Zip"
lnk() { python3 -I "$here/lnk.py" "$programs/$1.lnk" "$(win "apps/$2")" "$(win "apps/${2%/*}")" ${3:+"$3"} || exit 2; }
lnk "7-Zip/7-Zip File Manager" 7-Zip/7zFM.exe
lnk "DOOM Retro" DOOM/doomretro.exe "-iwad freedoom2.wad -warp 1 -skill 1"
lnk "Everything" Everything/everything.exe
lnk "Notepad++" Notepad++/notepad++.exe
lnk "SumatraPDF" SumatraPDF/SumatraPDF-3.6.1-64.exe

# 外壳的合成输入：每开一个，先点「开始」，等菜单出来，选，回车，等它开出来
{
    say "wait 3000"
    say "shot $shots/desktop.bmp"
    n=0
    for downs in 1:R 2 3 4 5; do
        n=$((n + 1))
        say "click 40 20"
        say "wait 1000"
        [ "$n" = 1 ] && say "shot $shots/menu.bmp last"
        for _ in $(seq "${downs%%:*}"); do key 7D; say "wait 150"; done
        case "$downs" in *:R) key 7C; say "wait 400"; [ "$n" = 1 ] && say "shot $shots/submenu.bmp last" ;; esac
        key 24
        say "wait 5000"
    done
} >"$work/shell-input.txt"
printf 'wait 7000\ndialog\n' >"$work/child-input.txt"

say "M7 外壳和开始菜单（$(date '+%F %T')）"
cd "$work" || exit 2
KEAINIE_HOME=$work/home KEAINIE_BASE_FAKE_INPUT=$work/shell-input.txt KEAINIE_BASE_FAKE_INPUT_CHILD=$work/child-input.txt \
    "$base" --ntdll-start "$ntdll" "$shell" --exit-after 45 >"$work/run.txt" 2>"$shots/stderr.txt" &
pid=$!
for _ in $(seq 1 600); do
    [ "$(grep -ac 'MacInput/dialog' "$work/run.txt")" -ge 5 ] && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
done
sleep 0.5
# 给人看的截图：外壳和它开出来的每个进程，各截它最大的那个窗口（只截程序窗口，不截整块屏；没有录屏权限就跳过，只查不问）
clang -O2 -o "$work/window-of" "$here/window-of.c" -framework CoreGraphics -framework CoreFoundation 2>/dev/null &&
    for p in $(tree "$pid"); do
        w=$("$work/window-of" "$p") || continue
        screencapture -x -o -l "${w%% *}" "$shots/window-$p.png" 2>/dev/null
    done
cp "$work/run.txt" "$shots/run.txt"
for b in "$shots"/*.bmp; do [ -f "$b" ] && sips -s format png "$b" --out "${b%.bmp}.png" >/dev/null 2>&1 && rm -f "$b"; done

grep -aq '^shell/ready' "$work/run.txt" && ok "外壳开出来了：$(grep -a '^shell/ready' "$work/run.txt" | head -1)" || bad "外壳没开出来"
items=$(grep -a '^shell/menu' "$work/run.txt" | head -1)
case "$items" in "$(printf 'shell/menu\t5\t')"*) ok "开始菜单：$items" ;; *) bad "开始菜单项数不对：$items" ;; esac
for pair in '7-Zip:7-Zip' 'DOOM Retro:DOOM' 'Everything:Everything' 'Notepad++:Notepad++' 'SumatraPDF:SumatraPDF'; do
    want=${pair%%:*} folder=${pair#*:}
    launched=$(grep -a '^shell/launch' "$work/run.txt" | grep -aF "\\apps\\$folder\\" | head -1)
    title=$(grep -a 'MacInput/dialog.title=' "$work/run.txt" | grep -aiF "$want" | head -1)
    if [ -n "$title" ]; then
        ok "${want}：${launched:-（没打 launch 行）}；窗口 ${title#*title=}"
    else
        bad "$want 没开出窗口：${launched:-没起}"
    fi
done
say "所有窗口：$(grep -a 'MacInput/dialog' "$work/run.txt" | tr '\n' ' ')"
exit $fail
