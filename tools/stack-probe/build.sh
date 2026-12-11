#!/bin/sh
# 编译 32 位栈对齐探针（B51）。只有 32 位：64 位的调用约定规定栈 16 字节对齐，不存在这个问题。
# -mpreferred-stack-boundary=2：和 MSVC 一样不保证栈 16 字节对齐，探针自己的代码不会替被调用的函数对齐。
# 输出到 target/stack-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/stack-probe"
mkdir -p "$out"
i686-w64-mingw32-gcc -O2 -Wall -Wextra -msse2 -mfpmath=sse -mpreferred-stack-boundary=2 \
    -o "$out/stack-probe-i686.exe" "$here/probe.c" -ld3d9
