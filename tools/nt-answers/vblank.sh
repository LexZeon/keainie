#!/bin/bash
# SPDX-License-Identifier: MIT
# 等垂直同步的题（vblank.c）在底座上经 DXMT 跑一次，和真 Windows Server 2025 的答案比。不开窗口。
# 用法：tools/nt-answers/vblank.sh <keainie-base> <运行时> <工作文件夹>
#   运行时里的 dxgi.dll 要带 patches/dxmt/0004（scripts/build-dxmt.sh 的 k4 起）；以前的一等就回来，60 次全提前。
set -euo pipefail
[ $# -eq 3 ] || { echo "用法：$0 <keainie-base> <运行时> <工作文件夹>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3/home" "$3/mac"
for cc in x86_64 i686; do
    "$cc-w64-mingw32-gcc" -O1 -static -o "$3/vblank-$cc.exe" "$here/vblank.c" -ldxgi -luser32
    HOME=$3/mac KEAINIE_HOME=$3/home KEAINIE_BASE_RT=$2 KEAINIE_BASE_HEADLESS=1 timeout 120 \
        "$1" --ntdll-start "$2/lib/wine/x86_64-windows/ntdll.dll" "$3/vblank-$cc.exe" 2> /dev/null | tr -d '\r' > "$3/vblank-$cc.txt" || true
    diff "$here/vblank/windows-2025.txt" "$3/vblank-$cc.txt" && echo "${cc}：全对"
done
