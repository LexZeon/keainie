#!/bin/bash
# SPDX-License-Identifier: MIT
# 时间戳的多线程压测（ticks.mm）：碰了时间戳、合用计时的格子、交命令缓冲的次序以后跑。
#   tools/d3d12-probe/ticks.sh <工作文件夹> [几条线程，默认 3] [多少秒，默认 30] [编译的额外参数…]
# 换一份源码（改前的、故意弄坏的）：D3D12_SOURCE=<别处的 base/d3d12>。查数据竞争：额外参数给 -g -fsanitize=thread；检查器看不见 Metal 里面的先后，
# 会把「交出去以前写、做完的回调里读」都报成竞争，那几处要在拷贝里给它标上（交之前 __tsan_release、回调开头 __tsan_acquire）再看。
set -eu
export KEAINIE_D3D12_SHADER_STORE=${KEAINIE_D3D12_SHADER_STORE-}
[ $# -ge 1 ] || { echo "用法：ticks.sh <工作文件夹> [线程] [秒] [编译参数…]" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
from=${D3D12_SOURCE:-$here/../../base/d3d12}
work=$1 threads=${2:-3} seconds=${3:-30}
shift $(($# < 3 ? $# : 3))
mkdir -p "$work"
clang++ -std=c++17 -O1 -fobjc-arc -fno-c++-static-destructors -mmacosx-version-min=15.0 '-DKEAINIE_TRANSLATOR="ticks"' -I"$from/unix" -I"$from/pe" -I"$from" -w \
    -o "$work/ticks" "$here/ticks.mm" "$from/dxil/dxil.cpp" "$@" -framework Metal -framework QuartzCore -framework Foundation
exec "$work/ticks" "$threads" "$seconds"
