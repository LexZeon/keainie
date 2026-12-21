#!/bin/sh
# SPDX-License-Identifier: MIT
# 编查 GPU 好坏的两个小程序，输出到 <放哪>（不给就是 target/gpu-health/，不进 git）。
#   check   查 GPU 这会儿好不好（check.mm）
#   stress  大批编着色器、建管线，量对整机的影响（stress.mm），套着 guard.sh 跑
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-"$here/../../target/gpu-health"}
mkdir -p "$out"
for name in check stress; do
    clang++ -std=c++17 -O2 -Wall -Wextra -Werror -fobjc-arc -framework Metal -framework Foundation -o "$out/$name" "$here/$name.mm"
done
ls -l "$out"
