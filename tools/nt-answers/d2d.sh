#!/bin/bash
# SPDX-License-Identifier: MIT
# Direct2D 的题一条命令全跑（要真显卡，不开窗口）：两种位数各编各跑，和真 Windows 的答案比，一份一行。
# 用法：d2d.sh <拼好的底座运行时> <没有的工作夹>
# 分数记在下面的「底」里，低于底就退出 1；高了就把底改上去。
set -u
rt=$1 work=$2 here=$(cd "$(dirname "$0")" && pwd)
[ -e "$work" ] && { echo "$work 已经有了，换一个"; exit 2; }
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
libs="-ld2d1 -ld3d11 -ldxguid -luuid -lole32 -ldwrite -ld3dcompiler -lwindowscodecs -lgdi32 -luser32"
bad=0
# 一份 C 盘两百多兆，全部题共用一个
home=$work/home; mkdir -p "$home/base/drive_c/t"
# 名 底
while read -r name floor; do
    for bits in 64 32; do
        cc=x86_64; [ $bits = 32 ] && cc=i686
        out=$work/$name-$bits; mkdir -p "$out"
        # shellcheck disable=SC2086 # 库名要拆开
        $cc-w64-mingw32-gcc -O2 -static "$here/$name.c" -o "$home/base/drive_c/t/$name-$bits.exe" $libs 2> "$out/cc.txt" || { echo "$name $bits 没编过"; bad=1; continue; }
        KEAINIE_HOME=$home timeout 280 "$rt/bin/keainie-base" --ntdll-start "$rt/lib/wine/x86_64-windows/ntdll.dll" "C:\\t\\$name-$bits.exe" 2> "$out/err.txt" |
            tr -d '\r' | sed 's/^答 //' > "$out/out.txt"
        real=$here/$name/windows-2025.tsv; [ -f "$real" ] || real=$real.gz
        IFS=' ' read -r got all < <(python3 -I "$here/d2dscore.py" "$name" "$real" "$out/out.txt" "$out/diff.txt")
        mark=; [ "${got:-0}" -lt "$floor" ] && { mark=" 低于底 $floor"; bad=1; }
        echo "$name $bits $got/$all$mark"
    done
done << 'LIST'
d2dflush 49
d2dgrad 286
d2dcustom 338
d2drest 243
d2dnest 328
d2dnest2 243
d2dshare 390
d2ddraw 1800
d2dprops 520
d2dget 85
d2dlist 85
d2dcolor1 31
d2dround2 713
d2dcolor2 632
d2daa 1522
d2ddash 186
d2dgeom 13396
d2dgeom2 409
LIST
exit $bad
