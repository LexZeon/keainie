#!/bin/bash
# SPDX-License-Identifier: MIT
# 用户在 Mac 上切回一个程序，到前面来的是最近用过的那扇（主人禁用着的是它的对话框），不是浮在上面的工具窗口；后台的程序要前台不许的，
# 每回都请人注意；按着 Ctrl 切走、在别处松开的，回来就不按着了，在别处按下的回来就按着，按着的那个程序没了也放开（back.c）。不开窗口，切换由「舞台」（KEAINIE_BASE_STAGE）的 switch 来。
# 用法：tools/nt-answers/two/back.sh <keainie-base> <运行时文件夹> <工作文件夹>
set -euo pipefail
base=${1:?keainie-base} runtime=${2:?运行时文件夹}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "${3:?工作文件夹}/stage" && work=$(cd "$3" && pwd)
x86_64-w64-mingw32-gcc -O2 -Wall -o "$work/back.exe" "$here/back.c" -luser32
cd "$work"
: > stage/in
: > stage/out
: > said.txt
KEAINIE_HOME="$work/home" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT="$runtime" KEAINIE_BASE_STAGE="$work/stage" timeout 60 \
    "$base" --ntdll-start "$runtime/lib/wine/x86_64-windows/ntdll.dll" back.exe 2> err.txt > said.txt &
seen() { for _ in $(seq 1 300); do grep -q "$1" "$work/said.txt" && return; sleep 0.1; done; }
seen BACK/hwnd
hwnd=$(sed -n 's/^BACK\/hwnd //p' said.txt)
for round in used dialog minimized; do
    seen "BACK/$round away"
    echo "switch $hwnd" >> stage/in
done
seen BACK/refused
echo "attention $hwnd" >> stage/in
seen "BACK/held away"
echo "switch $hwnd A2" >> stage/in
seen "BACK/let go away"
echo "switch $hwnd 0" >> stage/in
seen "BACK/pressed away"
echo "switch $hwnd A0" >> stage/in
seen "BACK/pressed ctrl"
echo "switch $hwnd 0" >> stage/in
seen BACK/theirs
echo "switch $(sed -n 's/^BACK\/theirs //p' said.txt) A2" >> stage/in
wait
want="BACK/used away c
BACK/used back m1 active m1
BACK/dialog away c
BACK/dialog back d active d
BACK/minimized away c
BACK/minimized back m2 active m2
BACK/refused 3 front c
BACK/held away c
BACK/held back m2 active m2
BACK/held ctrl 1 1 shift 0 0 types 1 front m2
BACK/let go away c
BACK/let go back m2 active m2
BACK/let go ctrl 0 0 shift 0 0 types 61 front m2
BACK/pressed away c
BACK/pressed back m2 active m2
BACK/pressed ctrl 0 0 shift 1 1 types 41 front m2
BACK/here ctrl 0 0 shift 0 0 types 61 front m2
BACK/gone ctrl 1 then 0
attention 3"
got=$(grep -v "hwnd\|theirs" said.txt; grep '^attention' stage/out || true)
if [ "$got" = "$want" ]; then echo "切回来 19 / 19"; else diff <(echo "$want") <(echo "$got"); exit 1; fi
