#!/bin/bash
# SPDX-License-Identifier: MIT
# 编 Keainie 自己写的几个小 dll（Windows 自带、借来的那套里没有，程序直接链着，缺了起不来）：build.sh <放哪>
#   <放哪>/x86_64-windows/<名字>.dll   每个 <名字>.c 一个，mingw-w64，静态带运行库，不带时间戳，写上「内置」记号
set -euo pipefail
out=${1:?放哪}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out/x86_64-windows"
# 各个开关为什么要，见 base/d3d12/build.sh
# shellcheck disable=SC2054 # -Wl, 后面的逗号是给链接器的参数，不是数组分隔
flags=(-std=c11 -O2 -Wall -Wextra -Werror -shared -static -Wl,--strip-debug -Wl,--no-insert-timestamp -Wl,--disable-auto-image-base)
for source in "$here"/*.c; do
    dll=$out/x86_64-windows/$(basename "$source" .c).dll
    # 带资源的（登记脚本）：<名字>.rc 先编成目标文件，一起链
    parts=("$source")
    if [ -f "${source%.c}.rc" ]; then
        resource=$(mktemp -t keainie-dll)
        x86_64-w64-mingw32-windres -I "$here" -O coff -o "$resource" "${source%.c}.rc"
        parts+=("$resource")
    fi
    x86_64-w64-mingw32-gcc "${flags[@]}" -o "$dll" -x c "$source" -x none "${parts[@]:1}"
    if [ -n "${resource:-}" ]; then rm "$resource"; resource=; fi
    python3 -I "$here/../d3d12/mark_builtin.py" "$dll"
    ls -l "$dll"
done
