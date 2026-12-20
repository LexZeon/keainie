#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 编 Keainie 的 Windows 外壳（ADR 0313）。要 mingw-w64（brew install mingw-w64）。
# 用法：base/shell/build.sh <输出文件夹>，编出 <输出文件夹>/keainie-shell.exe
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?输出文件夹}
mkdir -p "$out"
x86_64-w64-mingw32-windres -c 65001 -I "$here" "$here/shell.rc" -O coff -o "$out/shell.res"
x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Wno-missing-field-initializers -Werror -municode -mwindows -Wl,--no-insert-timestamp \
    -o "$out/keainie-shell.exe" "$here/keainie-shell.c" "$out/shell.res" -lshell32 -luser32 -lgdi32
rm -f "$out/shell.res"
