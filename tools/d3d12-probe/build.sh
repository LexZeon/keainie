#!/bin/sh
# SPDX-License-Identifier: MIT
# 用 mingw-w64 编 64 位的 D3D12 探针，输出到 <放哪>（不给就是 target/d3d12-probe/，不进 git）。D3D12 只有 64 位的游戏要紧，先不编 32 位。
#   d3d12-probe.exe         probe.cpp：能建到哪一级、各项功能，再清屏、回读一个像素（里程碑 M7b，手册 v5-29）
#   d3d12-probe-x86_64.exe  probe.c：早先的小探针，只问级别、着色器模型、资源绑定层级（ADR 0170）
# 静态链接运行库、不带时间戳，拿到哪台 Windows 上都能直接跑。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-"$here/../../target/d3d12-probe"}
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/d3d12-probe-x86_64.exe" "$here/probe.c" -ld3d12 -ldxguid -luuid
x86_64-w64-mingw32-g++ -std=c++17 -O2 -Wall -Wextra -Werror -Wno-missing-field-initializers -static \
    -Wl,--no-insert-timestamp -o "$out/d3d12-probe.exe" "$here/probe.cpp" -ld3d12 -ldxgi -ldxguid -luuid
ls -l "$out"
