#!/bin/bash
# SPDX-License-Identifier: MIT
# 译文里还剩几个局部数组：把存下来的着色器用给的几份翻译器各翻一遍，每份着色器数一数，再说几份之间哪里不一样。
#   tools/shader-corpus/arrays.sh <着色器文件夹> <工作文件夹> <translate 程序>…
# 为什么数它：着色器爱把常量缓冲整块抄进局部数组再读，Metal 真的给每个线程在栈里留一份，显卡每帧多花几毫秒；翻译器认出来就直接读常量缓冲（手册 v5-90）。
# 改了那一段，数只该变少；收紧条件的，用它看有没有丢掉本来认得出的。
# 改前改后的两个翻译器，compare.sh 的工作文件夹里都有：old-tools/translate、new-tools/translate。
# 结果是 <工作文件夹>/<第几个>.arrays，一行一个「着色器 几个」。一批 4000 个，数完就删。
set -eu
[ $# -ge 3 ] || { sed -n '4p' "$0" >&2; exit 2; }
from=$1 work=$2
shift 2
mkdir -p "$work" && work=$(cd "$work" && pwd)
[ -z "$(ls "$work")" ] || { echo "工作文件夹要是空的：$work" >&2; exit 2; }
find "$from" -type f | sort > "$work/all.txt"
number=0
for translate in "$@"; do
    number=$((number + 1))
    split -l 4000 -a 3 "$work/all.txt" "$work/list."
    for list in "$work"/list.*; do
        mkdir "$work/batch"
        # 翻不了的那几个不算错：这里只数数
        tr '\n' '\0' < "$list" | xargs -0 -n 500 -P 8 "$translate" "$work/batch" > /dev/null || true
        find "$work/batch" -name '*.out' -print0 | xargs -0 -n 400 awk '
            FNR == 1 { if (file != "") print file, n; file = FILENAME; sub(/.*\//, "", file); n = 0 }
            /^    [a-z0-9]+ a[0-9]+(\[[0-9]+\])+ = \{\};/ { n++ }
            END { if (file != "") print file, n }' >> "$work/$number.arrays"
        rm -rf "$work/batch" "$list"
    done
    sort -o "$work/$number.arrays" "$work/$number.arrays"
    awk -v who="$translate" '{ n += $2; some += $2 > 0 } END { printf "%s：%d 份着色器，%d 份里还有局部数组，一共 %d 个\n", who, NR, some, n }' "$work/$number.arrays"
    [ "$number" = 1 ] || join "$work/1.arrays" "$work/$number.arrays" | awk '
        $3 < $2 { fewer++; gone += $2 - $3 } $3 > $2 { more++; print "  多了 " $1 " " $2 " → " $3 }
        END { printf "  和头一个比：%d 份少了，共少 %d 个；%d 份多了\n", fewer, gone, more }'
done
rm -f "$work/all.txt"
