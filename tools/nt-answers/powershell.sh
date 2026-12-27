#!/bin/bash
# SPDX-License-Identifier: MIT
# B150，离线。给底座程序和 64 位 ntdll.dll 的绝对路径。只对刚编好的转发器跑。
set -euo pipefail
base=${1:?keainie-base 的完整路径}
ntdll=${2:?ntdll.dll 的完整路径}
here=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/../../target-cx}
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/powershell.XXXXXXXX")
work=$(cd "$work" && pwd -P)
trap 'rm -rf "${work:?}"' EXIT
unset KEAINIE_BASE_HOME
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME=$work/home TMPDIR=$work
fake="$work/Test Files/PowerShell/7"
mkdir -p "$fake" "$KEAINIE_HOME"
nice "$here/../../base/shell/build-powershell.sh" "$work"
cd "$work"
check() {
    echo "$1 -> $2"
    cp "$2.exe" "$fake/pwsh.exe"
    timeout 60 "$base" --ntdll-start "$ntdll" "$1.exe" "$3"
}
for arch in i386 x86_64; do
    tool=$arch
    if [ "$arch" = i386 ]; then tool=i686; fi
    nice "$tool-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -municode -o "$arch.exe" "$here/powershell.c"
    check "$arch" "$arch" "$arch-windows/powershell.exe"
done
# 这里选的附件是 64 位。32 位调用者按 PATH 中的长路径找，也得转得过去。
check i386 x86_64 i386-windows/WindowsPowerShell/v1.0/powershell.exe
