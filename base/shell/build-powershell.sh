#!/bin/bash
# SPDX-License-Identifier: MIT
# 和 dlls/build.sh 一样，两种位数各放到运行时自己的系统目录。这里编的是控制台程序。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?放哪}
for arch in x86_64 i386; do
    tool=$arch
    if [ "$arch" = i386 ]; then tool=i686; fi
    dir=$out/$arch-windows
    mkdir -p "$dir"
    "$tool-w64-mingw32-windres" -c 65001 -I "$here" "$here/powershell.rc" -O coff -o "$dir/powershell.res"
    "$tool-w64-mingw32-gcc" -std=c11 -Os -Wall -Wextra -Werror -municode -mconsole -s -Wl,--no-insert-timestamp \
        -o "$dir/powershell.exe" "$here/powershell.c" "$dir/powershell.res"
    rm -f "$dir/powershell.res"
    # tools/nt-answers/q_env.h 的 PATH 里还有这一处。保留同一份程序，绝对路径也开得起来。
    mkdir -p "$dir/WindowsPowerShell/v1.0"
    cp "$dir/powershell.exe" "$dir/WindowsPowerShell/v1.0/"
done
