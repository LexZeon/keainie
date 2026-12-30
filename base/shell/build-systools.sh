#!/bin/bash
# SPDX-License-Identifier: MIT
# B240。和转交 PowerShell 的程序一样，分别放进两种位数的系统目录。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)/systools
out=${1:?放哪}
for arch in x86_64 i386; do
    tool=$arch
    if [ "$arch" = i386 ]; then tool=i686; fi
    dir=$out/$arch-windows
    mkdir -p "$dir"
    for name in where choice certutil robocopy clip icacls tar curl powercfg netsh; do
        libs=(-lkernel32)
        case $name in
            certutil) libs+=(-lcrypt32 -lbcrypt) ;;
            curl) libs+=(-lshlwapi -lwinhttp) ;;
            robocopy) libs+=(-lshlwapi) ;;
            powercfg) libs+=(-lpowrprof -lole32) ;;
            netsh) libs+=(-liphlpapi -lws2_32) ;;
        esac
        "$tool-w64-mingw32-gcc" -std=c11 -Os -Wall -Wextra -Werror -municode -mconsole -s -Wl,--no-insert-timestamp \
            -o "$dir/$name.exe" "$here/$name.c" "${libs[@]}"
    done
done
