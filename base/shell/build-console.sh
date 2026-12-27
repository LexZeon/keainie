#!/bin/bash
# SPDX-License-Identifier: MIT
# ADR 0330。两种位数共用一扇 64 位窗口。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?输出文件夹}
mkdir -p "$out"
x86_64-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -municode -mwindows -O2 -Wl,--no-insert-timestamp \
    "$here/console.c" -o "$out/keainie-console.exe" -luser32 -lgdi32
