#!/bin/bash
# SPDX-License-Identifier: MIT
# 小游戏题（game.c，ADR 0257）在底座上跑一次，和真 Windows 的答案逐行比。GitHub 的 Windows Server 2022、2025 用 WARP 答的，两版一样。
# Game/info_* 和机器有关（有没有声卡、插没插手柄），两边都不比。
# 用法：tools/nt-answers/game.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
#   工作文件夹放编好的 game.exe、DXMT 三个 dll 的链接，跑完留着 out.txt、err.txt、answers.tsv。
#   底座上不带 --warp（DXMT 没有软件光栅化，三角形题一样）；--fullscreen 也不开（会切屏）。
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
    echo "没装 keainie-dxmt-v0.81-k3，跑不了小游戏题" >&2
    exit 1
fi
mkdir -p "$work"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$work/game.exe" "$here/game.c" -ld3d11 -ldxguid -lwinmm -lole32 -lshell32 -luuid
for dll in d3d11 dxgi winemetal; do
    ln -sf "$dxmt/$dll.dll" "$work/$dll.dll"
done
cd "$work"
MVK_CONFIG_LOG_LEVEL=0 timeout 120 "$base" --ntdll-start "$ntdll" game.exe > out.txt 2> err.txt || echo "退出 $?" >> err.txt
tr -d '\r' < out.txt | grep '^Game/' | grep -v '^Game/info_' > answers.tsv || true
answers=$here/game/windows-2022.tsv
cmp -s "$answers" "$here/game/windows-2025.tsv" || echo "真 Windows 两版答的不一样，只和 2022 比" >&2
want=$(mktemp)
grep -v '^Game/info_' "$answers" > "$want"
total=$(wc -l < "$want" | tr -d ' ')
same=$(grep -cxFf "$want" answers.tsv || true)
echo "小游戏 ${same} / ${total}（真 Windows）"
if ! diff "$want" answers.tsv; then
    rm -f "$want"
    exit 1
fi
rm -f "$want"
