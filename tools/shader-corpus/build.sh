#!/bin/sh
# SPDX-License-Identifier: MIT
# 编离线验着色器翻译的三个小程序，输出到 <放哪>（不给就是 target/shader-corpus/，不进 git）。
#   translate  把一批存下来的着色器翻成 Metal 着色语言，每个写一份 .out（translate.cpp）
#   compile    把 .out 里的 Metal 着色语言交给系统编，看哪些编不过、花多久（compile.mm）
#   versions   每份译文最低用哪一版着色语言编得过，比翻译器报的低多少（versions.mm）
# 前两个一起用见 run.sh。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-"$here/../../target/shader-corpus"}
dxil="$here/../../base/d3d12/dxil"
mkdir -p "$out"
clang++ -std=c++17 -O2 -Wall -Wextra -Werror -I "$dxil" -o "$out/translate" "$here/translate.cpp" "$dxil/dxil.cpp"
for name in compile versions; do
    clang++ -std=c++17 -O2 -Wall -Wextra -Werror -fobjc-arc -framework Metal -framework Foundation -o "$out/$name" "$here/$name.mm"
done
ls -l "$out"
