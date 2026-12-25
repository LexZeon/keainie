#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M4「DOOM Retro 完整可玩」的验收（手册「总纲 v5」里程碑表）：用合成输入在底座上玩 DOOM Retro（Freedoom 第二部第 1 关），
# 五步都过答 0：
#   1 声音    游戏进程此刻在往输出设备送声音（CoreAudio 按进程问，audio-running.c）
#   2 键盘    按住 ↑ 走一秒，画面变了
#   3 鼠标    相对移动（原始输入）转身，画面变了；左键按住开一枪，左下角的弹药数变了
#   4 存读档  F6 快存（选第一格，存档文件写出来了）、走开、F9 快读（按 y 确认），画面回到存的时候那样
#   5 全屏    Alt+Enter：Mac 窗口没有标题栏、盖满它所在的屏、藏了菜单栏和程序坞
#
#   tools/milestones/M4.sh <keainie-base> <ntdll.dll> <DOOM Retro 的文件夹> [截图放哪]
#
# DOOM Retro 的文件夹里要有 doomretro.exe、doomretro.wad、freedoom2.wad、SDL2*.dll 那几个 DLL、DXMT 的 d3d11.dll、dxgi.dll、
# winemetal.dll（整轮检查用的 doom-d3d 就是）、perf.cfg.keep（配置，帧率、窗口大小每次一样）。复制到临时文件夹里玩，存档不留。
# DOOM 用 D3D11 经 DXMT 画在 Metal 上，合成输入的 shot 读不到，截图用 `screencapture -l <窗口号>`（要录屏权限：只查不问，
# 没有就答 2）；合成输入的 mark、until 和这里对时。窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。
# 会出声音（几秒）。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 game=$3
shots=${4:-$(pwd)/m4-shots}
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
here=$(cd "$(dirname "$0")" && pwd)
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
key() { printf 'key %s down %s\nkey %s up %s\n' "$1" "${2:-0}" "$1" "${2:-0}"; }
# 两张 PNG 的一块差多少：0～1，按缩成 320×180 的灰度算平均差。块是左、上、右、下占整张的比例，不给是去掉上面 12%
# （游戏的提示字、帧率）的整张
differ() {
    local a=$work/a.bmp b=$work/b.bmp
    if ! sips -s format bmp -z 180 320 "$1" --out "$a" >/dev/null 2>&1 || ! sips -s format bmp -z 180 320 "$2" --out "$b" >/dev/null 2>&1; then
        echo 1
        return
    fi
    python3 -I -c 'import struct, sys
x0, y0, x1, y1 = (float(v) for v in sys.argv[3:7])
def grey(p):
    d = open(p, "rb").read()
    at, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    bits = struct.unpack_from("<H", d, 28)[0] // 8
    row = (w * bits + 3) & ~3
    # BMP 的 h>0 是自下而上存的
    ys = range(int(abs(h) * y0), int(abs(h) * y1))
    ys = [abs(h) - 1 - y for y in ys] if h > 0 else ys
    return [sum(d[at + y * row + x * bits: at + y * row + x * bits + 3]) / 765 for y in ys for x in range(int(w * x0), int(w * x1))]
a, b = grey(sys.argv[1]), grey(sys.argv[2])
print(f"{sum(abs(x - y) for x, y in zip(a, b)) / max(len(a), 1):.3f}")' "$a" "$b" "${3:-0}" "${4:-0.12}" "${5:-1}" "${6:-1}"
}
# 比大于门槛
above() { python3 -I -c "import sys; sys.exit(0 if float('$1') > float('$2') else 1)"; }

work=$(mktemp -d) || exit 1
pid=
trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; rm -rf "$work"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
mkdir -p "$shots" "$work/game/savegames"
for f in doomretro.exe doomretro.wad freedoom2.wad; do cp "$game/$f" "$work/game/" || exit 2; done
cp "$game"/*.dll "$work/game/" || exit 2
cp "$game/perf.cfg.keep" "$work/game/play.cfg" || exit 2
clang -O2 -o "$work/audio-running" "$here/audio-running.c" -framework CoreAudio || exit 2
clang -O2 -o "$work/window-of" "$here/window-of.c" -framework CoreGraphics -framework CoreFoundation || exit 2
m=$work/m
mkdir "$m"

# 合成输入：每一步做完 mark 一下，等这边截完图（until）再做下一步。Mac 键码：↑ 7E、F6 61、F9 65、y 10、回车 24、左 Option 3A（Alt）
{
    say "wait 5000"
    say "mark $m/start"; say "until $m/start.done"
    say "key 7e down 0"; say "wait 1000"; say "key 7e up 0"; say "wait 500"
    say "mark $m/walked"; say "until $m/walked.done"
    for _ in 1 2 3 4 5 6; do say "delta 60 0"; say "wait 30"; done
    say "wait 500"
    say "mark $m/turned"; say "until $m/turned.done"
    # 左键按住 150 毫秒开一枪（游戏每 1/35 秒看一次按键，按下松开挨着的会落在同一拍里漏掉）；光标关着，位置不算
    say "left down 0 0"; say "wait 150"; say "left up 0 0"; say "wait 600"
    say "mark $m/fired"; say "until $m/fired.done"
    # F6 快存：头一回弹出选存档位的菜单，回车选第一格、回车用默认的名字
    key 61; say "wait 700"; key 24; say "wait 500"; key 24; say "wait 900"
    say "mark $m/saved"; say "until $m/saved.done"
    say "key 7e down 0"; say "wait 1200"; say "key 7e up 0"; say "wait 500"
    say "mark $m/away"; say "until $m/away.done"
    key 65; say "wait 600"; key 10; say "wait 1200"
    say "mark $m/loaded"; say "until $m/loaded.done"
    say "frame"
    say "flags 3a 80000"; key 24 80000; say "flags 3a 0"; say "wait 2000"
    say "frame"
    say "mark $m/full"; say "until $m/full.done"
    say "wait 300"
} > "$work/input.txt"

say "M4 DOOM Retro（$(date '+%F %T')）"
cd "$work/game" || exit 2
KEAINIE_BASE_FAKE_INPUT=$work/input.txt "$base" --ntdll-start "$ntdll" doomretro.exe -iwad freedoom2.wad -config play.cfg -warp 1 \
    -skill 1 > "$shots/out.txt" 2> "$shots/stderr.txt" &
pid=$!
# 等合成输入走到某一步，截图，放它往下走
step() {
    for _ in $(seq 1 300); do [ -e "$m/$1" ] && break; sleep 0.1; done
    [ -e "$m/$1" ] || { say "  （合成输入没走到 $1）"; return 1; }
    window=$("$work/window-of" "$pid")
    case $window in noaccess) say "没有录屏权限，截不了 Metal 画的画面"; exit 2 ;; esac
    screencapture -x -o -l "${window%% *}" "$shots/$1.png" 2>/dev/null
    touch "$m/$1.done"
}
step start || { bad "游戏没起来"; exit 1; }
sound=$("$work/audio-running" "$pid")
if [ "$sound" = 1 ]; then ok "声音：游戏进程在往输出设备送声音"; else bad "声音：游戏进程没在出声（${sound}）"; fi
step walked; d=$(differ "$shots/start.png" "$shots/walked.png")
if above "$d" 0.02; then ok "键盘：按 ↑ 走了一秒，画面变了 $d"; else bad "键盘：按 ↑ 画面没变（${d}）"; fi
step turned; d=$(differ "$shots/walked.png" "$shots/turned.png")
if above "$d" 0.02; then ok "鼠标：往右挪转了身，画面变了 $d"; else bad "鼠标：往右挪画面没变（${d}）"; fi
# 左下角 HUD 的弹药数（窗口截图含标题栏，游戏画面 4:3 居中）：开了枪 50 变 49
step fired; d=$(differ "$shots/turned.png" "$shots/fired.png" 0.15 0.86 0.24 0.93)
if above "$d" 0.01; then ok "鼠标：左键开了枪，弹药数变了 $d"; else bad "鼠标：左键没开枪，弹药数没变（${d}）"; fi
step saved
step away
step loaded
saves=$(find "$work/game/savegames" -name '*.save' | wc -l | tr -d ' ')
back=$(differ "$shots/saved.png" "$shots/loaded.png"); off=$(differ "$shots/saved.png" "$shots/away.png")
if python3 -I -c "import sys; sys.exit(0 if $saves >= 1 and float('$back') < float('$off') / 3 else 1)"; then
    ok "存读档：写了 $saves 个存档，读回来和存的时候差 ${back}（走开时差 ${off}）"
else
    bad "存读档：存档 $saves 个，读回来差 ${back}、走开时差 $off"
fi
step full
frames=$(tr -d '\r' < "$shots/out.txt" | grep -a '^MacInput/frame' | tail -1)
case $frames in
    *"mask=0 covers=1"*options=a*) ok "全屏：Alt+Enter 以后 $frames" ;;
    *) bad "全屏：Alt+Enter 以后 ${frames:-没打 frame}" ;;
esac
for _ in $(seq 1 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
kill "$pid" 2>/dev/null
pid=
say "截图在 $shots"
exit $fail
