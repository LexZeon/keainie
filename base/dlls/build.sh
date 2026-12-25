#!/bin/bash
# SPDX-License-Identifier: MIT
# 编 Keainie 自己写的几个小 dll（Windows 自带、借来的那套里没有，程序直接链着，缺了起不来）：build.sh <放哪>
#   <放哪>/x86_64-windows/<名字>.dll、<放哪>/i386-windows/<名字>.dll（32 位程序用的）
#   每个 <名字>.c 一个，mingw-w64，静态带运行库，不带时间戳，写上「内置」记号
set -euo pipefail
out=${1:?放哪}
here=$(cd "$(dirname "$0")" && pwd)
# 各个开关为什么要，见 base/d3d12/build.sh
# shellcheck disable=SC2054 # -Wl, 后面的逗号是给链接器的参数，不是数组分隔
flags=(-std=c11 -O2 -Wall -Wextra -Werror -shared -static -Wl,--strip-debug -Wl,--no-insert-timestamp -Wl,--disable-auto-image-base)
for arch in x86_64 i386; do
    tool=$arch extra=()
    # 32 位的函数名带「@参数多少字节」，Windows 自己的 dll 导出的不带
    # shellcheck disable=SC2054
    if [ "$arch" = i386 ]; then tool=i686 extra=(-Wl,--kill-at); fi
    mkdir -p "$out/$arch-windows"
    for source in "$here"/*.c; do
        dll=$out/$arch-windows/$(basename "$source" .c).dll
        # 带资源的（登记脚本）：<名字>.rc 先编成目标文件，一起链
        parts=()
        if [ -f "${source%.c}.rc" ]; then
            resource=$(mktemp -t keainie-dll)
            "$tool-w64-mingw32-windres" -I "$here" -O coff -o "$resource" "${source%.c}.rc"
            parts=("$resource")
        fi
        "$tool-w64-mingw32-gcc" "${flags[@]}" ${extra[@]+"${extra[@]}"} -o "$dll" -x c "$source" -x none ${parts[@]+"${parts[@]}"}
        if [ -n "${resource:-}" ]; then rm "$resource"; resource=; fi
        python3 -I "$here/../d3d12/mark_builtin.py" "$dll"
        ls -l "$dll"
    done
done
