#!/bin/bash
# SPDX-License-Identifier: MIT
# 编、跑 Mac 那一半的小测试（native.mm）：tools/d3d12-probe/native.sh [别的 base/d3d12 文件夹] [成品放哪]
# 不用起英特尔程序，几秒跑完；开着苹果的命令检查。全对答 0。break.py 拿改坏了的文件夹来调它
set -u
here=$(cd "$(dirname "$0")" && pwd)
source=${1:-$here/../../base/d3d12} out=${2:-$here/../../target/d3d12-native}
mkdir -p "$out" || exit 1
flags=(-std=c++17 -O1 -fobjc-arc -fno-c++-static-destructors -mmacosx-version-min=15.0 '-DKEAINIE_TRANSLATOR="native"' -w)
clang++ "${flags[@]}" -I"$source/unix" -I"$source/pe" -I"$source" -I"$here/shaders" -o "$out/native" "$here/native.mm" "$source/dxil/dxil.cpp" \
    -framework Metal -framework QuartzCore -framework Foundation || exit 1
[ "${KEAINIE_BUILD_ONLY:-}" = 1 ] || KEAINIE_D3D12_SHADER_STORE='' MTL_DEBUG_LAYER=1 exec "$out/native"
