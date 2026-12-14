#!/bin/bash
# SPDX-License-Identifier: MIT
# 三角形题在底座上跑一次，和 Wine k7 + DXMT 的答案逐行比（ADR 0239）。
# 用法：tools/nt-answers/triangle.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
#   工作文件夹放编好的 triangle.exe、编好的着色器、DXMT 三个 dll 的链接，跑完留着看。
#   DXMT 用 ~/.keainie/components/keainie-dxmt-v0.81-k1（底座认得它的 winemetal.so，ADR 0238），没有就说一声退出。
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1
ntdll=$2
work=$3
here=$(cd "$(dirname "$0")" && pwd)
dxmt=$HOME/.keainie/components/keainie-dxmt-v0.81-k1/x86_64-windows
if [ ! -d "$dxmt" ]; then
    echo "没装 keainie-dxmt-v0.81-k1，跑不了三角形题" >&2
    exit 1
fi
mkdir -p "$work"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$work/triangle.exe" "$here/triangle.c" -ld3d11 -ldxguid
cp "$here/triangle/triangle.vs.dxbc" "$here/triangle/triangle.ps.dxbc" "$work/"
for dll in d3d11 dxgi winemetal; do
    ln -sf "$dxmt/$dll.dll" "$work/$dll.dll"
done
cd "$work"
MVK_CONFIG_LOG_LEVEL=0 timeout 120 "$base" --ntdll-start "$ntdll" triangle.exe > out.txt 2> err.txt || true
tr -d '\r' < out.txt | grep '^Triangle/' > answers.tsv || true
total=$(wc -l < "$here/triangle/wine-k7.tsv" | tr -d ' ')
same=$(grep -cxFf "$here/triangle/wine-k7.tsv" answers.tsv || true)
echo "三角形 $same / $total"
if ! diff "$here/triangle/wine-k7.tsv" answers.tsv; then
    exit 1
fi
