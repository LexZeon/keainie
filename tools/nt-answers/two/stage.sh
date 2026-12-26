#!/bin/bash
# SPDX-License-Identifier: MIT
# 几个进程用同一个「舞台」（KEAINIE_BASE_STAGE）：按键只到前台那扇窗口、鼠标只到光标下面最上面那扇，都只有一份；按着键拖的一直给按下去的那个；
# 头一个进程走了，别的接着做，做过的不再做（stage.c）。不开窗口。
# 用法：tools/nt-answers/two/stage.sh <keainie-base> <运行时文件夹> <工作文件夹>
set -euo pipefail
base=${1:?keainie-base} runtime=${2:?运行时文件夹}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "${3:?工作文件夹}" && work=$(cd "$3" && pwd)
x86_64-w64-mingw32-gcc -O2 -Wall -o "$work/stage.exe" "$here/stage.c" -luser32
cd "$work"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime KEAINIE_HOME=$work/home
mkdir -p home
rm -f leave
start() {
    stage=$work/$1
    mkdir -p "$stage"
    : >"$stage/in"
    : >"$stage/out"
    : >"$stage/said"
    KEAINIE_BASE_STAGE=$stage timeout 60 "$base" --ntdll-start "$runtime/lib/wine/x86_64-windows/ntdll.dll" stage.exe "$1" \
        2>"$stage/err" >"$stage/said" &
    pid=$!
}
seen() {
    for _ in $(seq 1 300); do
        grep -q "$1" "$stage/said" && return
        sleep 0.1
    done
}
hwnd() { tr -d '\r' <"$stage/said" | sed -n "s/^$1 hwnd //p"; }
# 一次写进去好几行，等到一共有 $1 个答
lines() {
    local want=$1
    shift
    printf '%s\n' "$@" >>"$stage/in"
    for _ in $(seq 1 200); do
        [ "$(grep -c '^\.$' "$stage/out")" -ge "$want" ] && return
        sleep 0.05
    done
}
said() { tr -d '\r' <"$stage/said" | grep -v hwnd | sort | sed "s/^/$1 /"; }

{
    start launch
    seen "B hwnd"
    lines 10 "click 500 400" "wait 200" "text hello" "key 41" "say q"
    lines 11 "close $(hwnd B)"
    wait "$pid" || true
    said launch

    # 两扇叠着的一角在 (350, 300)：先是 B 在上面，点过 A 以后 A 在上面
    start both
    seen "A hwnd"
    seen "B hwnd"
    lines 22 "click 350 300" "wait 200" "text bb" "click 150 350" "wait 200" "text aa" "click 350 300" \
        "left down 150 350" "move 600 450" "left up 600 450" "text a"
    lines 28 "click 600 450" "wait 200" "text b"
    lines 30 "close $(hwnd B)"
    lines 31 "close $(hwnd A)"
    wait "$pid" || true
    said both

    start heir
    seen "B hwnd"
    lines 2 "text one"
    touch leave
    seen "head leaves"
    lines 4 "text two" "windows"
    echo "heir windows $(grep -c '^window' "$stage/out")"
    lines 5 "close $(hwnd B)"
    # 等它的是走了的那个，看它自己说没说
    seen "B downs"
    wait "$pid" || true
    said heir
} >got.txt
want="launch B downs 1 ups 1 keys 7 chars [helloaq]
both A downs 3 ups 3 keys 3 chars [aaa]
both B downs 2 ups 2 keys 3 chars [bbb]
heir windows 1
heir B downs 0 ups 0 keys 6 chars [onetwo]
heir head leaves"
if [ "$(cat got.txt)" = "$want" ]; then
    echo "一份 6 / 6"
else
    diff <(echo "$want") got.txt
    exit 1
fi
