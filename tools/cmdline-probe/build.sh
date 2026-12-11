#!/bin/sh
# 编译命令行探针（检查补丁 0003 把 --in-process-gpu 插在哪里），输出到 target/cmdline-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/cmdline-probe"
mkdir -p "$out"
for t in x86_64 i686; do
    "$t-w64-mingw32-gcc" -O2 -Wall -Wextra -municode -o "$out/cmdline-probe-$t.exe" "$here/probe.c" -ladvapi32
done
