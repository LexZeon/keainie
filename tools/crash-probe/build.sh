#!/bin/sh
# 编译 64 位和 32 位的崩溃探针，输出到 target/crash-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/crash-probe"
mkdir -p "$out"
for t in x86_64 i686; do
    "$t-w64-mingw32-gcc" -O0 -Wall -Wextra -o "$out/crash-probe-$t.exe" "$here/crash.c"
done
