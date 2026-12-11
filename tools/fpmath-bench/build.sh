#!/bin/sh
# 编译 64 位和 32 位的浮点函数基准，输出到 target/fpmath-bench/（不进 git）。
# 本程序自己用 SSE 编译，测的是被调用的 Wine DLL（x87 还是 SSE）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/fpmath-bench"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/fpmath-bench-x86_64.exe" "$here/bench.c"
i686-w64-mingw32-gcc -O2 -Wall -Wextra -msse2 -mfpmath=sse -o "$out/fpmath-bench-i686.exe" "$here/bench.c"
