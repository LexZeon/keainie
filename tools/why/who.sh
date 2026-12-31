#!/bin/bash
# SPDX-License-Identifier: MIT
# who.sh <自己编的 dll> <十六进制位置…>：没导出的函数也认，这个位置在哪个函数里（编的时候一个函数一段，照段名认）
f=$1; shift
for p in "$@"; do x86_64-w64-mingw32-nm "$f" | grep '\.text\$' | sort | awk -v t="$(printf '8%07x' "0x$p")" '{k=substr($1,length($1)-7); if (k<=t) last=$3} END{print last}'; done
