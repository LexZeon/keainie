#!/bin/bash
# SPDX-License-Identifier: MIT
# 坏输入：程序交回来的管线库、序列化的根签名，乱改了再喂，开着内存检查（bytes.cpp）：tools/d3d12-probe/bytes.sh [工作文件夹] [别的 base/d3d12 文件夹] [各改几回=200000] [种子=1]
# 借 mac.sh 编好的头文件和 Mac 那一半；不碰显卡。全对答 0
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-$here/../../target/d3d12-bytes} source=${2:-$here/../../base/d3d12}
SANITIZE=address KEAINIE_BUILD_ONLY=1 "$here/mac.sh" "$work" "$source" || exit 2
clang++ -std=c++17 -fshort-wchar -mmacosx-version-min=15.0 -O1 -g -w -fsanitize=address,undefined -fno-sanitize=vptr,function,alignment,enum,bool -I"$here/mac" -I"$work/gen" -I"$source" -Wl,-rpath,@executable_path \
    -o "$work/bytes" "$here/bytes.cpp" "$work/d3d12-start.o" "$work/d3d12-unix.o" "$work/dxil-d3d12.o" "$work/win.dylib" -framework Metal -framework QuartzCore -framework Foundation || exit 2
[ "${KEAINIE_BUILD_ONLY:-}" = 1 ] && exit 0 # 只编：break.py 用
ASAN_OPTIONS=symbolize=0:max_allocation_size_mb=64 UBSAN_OPTIONS=symbolize=0:halt_on_error=1 exec "$work/bytes" "${3:-200000}" "${4:-1}"
