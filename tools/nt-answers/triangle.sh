#!/bin/bash
# SPDX-License-Identifier: MIT
# 三角形题在底座上跑一次，和真 Windows 的答案逐行比（ADR 0239、ADR 0240）：GitHub 的 Windows Server 2022、2025 用 WARP 画的，
# 两版一样，也和 Wine k7 + DXMT 的（triangle/wine-k7.tsv，留着对照）一字不差。
# 用法：tools/nt-answers/triangle.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
#   工作文件夹放编好的 triangle.exe、编好的着色器、DXMT 三个 dll 的链接，跑完留着看。
#   DXMT 用 ~/.keainie/components/keainie-dxmt-v0.81-k3（底座认得它的 winemetal.so，ADR 0238），没有就说一声退出。
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1
ntdll=$2
work=$3
here=$(cd "$(dirname "$0")" && pwd)
dxmt=${KEAINIE_BASE_DXMT:-$HOME/.keainie/components/keainie-dxmt-v0.81-k3}/x86_64-windows  # KEAINIE_BASE_DXMT 换一份（ADR 0295）
if [ ! -d "$dxmt" ]; then
    echo "没装 keainie-dxmt-v0.81-k3，跑不了三角形题" >&2
    exit 1
fi
mkdir -p "$work"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$work/triangle.exe" "$here/triangle.c" -ld3d11 -ldxguid
cp "$here/triangle/triangle.vs.dxbc" "$here/triangle/triangle.ps.dxbc" "$work/"
for dll in d3d11 dxgi winemetal; do
    ln -sf "$dxmt/$dll.dll" "$work/$dll.dll"
done
cd "$work"
MVK_CONFIG_LOG_LEVEL=0 timeout 120 "$base" --ntdll-start "$ntdll" triangle.exe > out.txt 2> err.txt || true
tr -d '\r' < out.txt | grep '^Triangle/' > answers.tsv || true
answers=$here/triangle/windows-2022.tsv
cmp -s "$answers" "$here/triangle/windows-2025.tsv" || echo "真 Windows 两版答的不一样，只和 2022 比" >&2
total=$(wc -l < "$answers" | tr -d ' ')
same=$(grep -cxFf "$answers" answers.tsv || true)
echo "三角形 ${same} / ${total}（真 Windows）"
if ! diff "$answers" answers.tsv; then
    exit 1
fi
