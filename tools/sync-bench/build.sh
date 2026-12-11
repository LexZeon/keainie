#!/bin/sh
# 编译 64 位和 32 位的同步基准，输出到 target/sync-bench/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/sync-bench"
mkdir -p "$out"
for t in x86_64 i686; do
    "$t-w64-mingw32-gcc" -O2 -Wall -Wextra -o "$out/sync-bench-$t.exe" "$here/bench.c"
done
