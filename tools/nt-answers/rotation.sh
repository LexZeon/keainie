#!/bin/bash
# SPDX-License-Identifier: MIT
# 交换链转向题（rotation.c，ADR 0295）在底座上经 DXMT 跑一次，和真 Windows 的答案逐行比：GitHub 的 Windows Server 2022、2025
# 用 WARP 答的，两版、两遍一字不差（rotation/windows-2022.tsv、windows-2025.tsv）。
# 用法：tools/nt-answers/rotation.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
#   DXMT：KEAINIE_BASE_DXMT 给一份 DXMT 的根目录（里面有 x86_64-windows、x86_64-unix），不给用装好的 keainie-dxmt-v0.81-k3。
#   k1 还没有补丁 0003，只对 87 道；带补丁的（scripts/build-dxmt.sh 编的 k3）195 道全对。会在屏幕上开几扇窗口。
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1
ntdll=$2
work=$3
here=$(cd "$(dirname "$0")" && pwd)
dxmt=${KEAINIE_BASE_DXMT:-$HOME/.keainie/components/keainie-dxmt-v0.81-k3}/x86_64-windows
if [ ! -d "$dxmt" ]; then
    echo "没有 ${dxmt}，跑不了转向题" >&2
    exit 1
fi
mkdir -p "$work"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$work/rotation.exe" "$here/rotation.c" -ld3d11 -ldxgi -ldxguid
for dll in d3d11 dxgi winemetal; do
    ln -sf "$dxmt/$dll.dll" "$work/$dll.dll"
done
cd "$work"
MVK_CONFIG_LOG_LEVEL=0 timeout 120 "$base" --ntdll-start "$ntdll" rotation.exe > out.txt 2> err.txt || true
tr -d '\r' < out.txt | grep '^Rotation/' > answers.tsv || true
answers=$here/rotation/windows-2022.tsv
cmp -s "$answers" "$here/rotation/windows-2025.tsv" || echo "真 Windows 两版答的不一样，只和 2022 比" >&2
total=$(wc -l < "$answers" | tr -d ' ')
same=$(grep -cxFf "$answers" answers.tsv || true)
echo "转向 ${same} / ${total}（真 Windows）"
if ! diff "$answers" answers.tsv > diff.txt; then
    head -20 diff.txt
    exit 1
fi
