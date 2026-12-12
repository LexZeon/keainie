#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译纯计算测试，输出到 target/cpu-bench/（不进 git）：x86_64、i686（SSE2 浮点）、i686-x87（x87 浮点，老游戏的编法）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/cpu-bench"
mkdir -p "$out"
flags="-O2 -Wall -Wextra -D__USE_MINGW_ANSI_STDIO=1"
# shellcheck disable=SC2086 # 选项要按空格拆开
x86_64-w64-mingw32-gcc $flags -o "$out/cpu-bench-x86_64.exe" "$here/bench.c"
# shellcheck disable=SC2086
i686-w64-mingw32-gcc $flags -msse2 -mfpmath=sse -mstackrealign -o "$out/cpu-bench-i686.exe" "$here/bench.c"
# shellcheck disable=SC2086
i686-w64-mingw32-gcc $flags -mno-sse -mfpmath=387 -o "$out/cpu-bench-i686-x87.exe" "$here/bench.c"
