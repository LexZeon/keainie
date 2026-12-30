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
        if [ "$(basename "$source")" = webview2loader.c ]; then parts+=(-lole32 -loleaut32 -luuid -lgdi32); fi
        # 文档「PE Format」的转发导出：同名的 .def 交给链接器。
        if [ -f "${source%.c}.def" ]; then parts+=("${source%.c}.def"); fi
        # 自己写的 icuuc.dll 只有换编码那 20 个；真 Windows 上它还导出 ICU 别的 C 函数，都转给 icu.dll（base/icu/names.txt，2 是它有）。
        # 换编码那一族不转：两边的转换器不是一样东西，混着用会崩
        if [ "$(basename "$source")" = icuuc.c ]; then
            def=$out/$arch-windows/icuuc.def # 链接器照扩展名认
            { echo EXPORTS; awk 'int($2 / 2) % 2 && tolower($1) !~ /^ucnv/ { print $1 " = icu." $1 }' "$here/../icu/names.txt"; } > "$def"
            parts+=("$def")
        fi
        "$tool-w64-mingw32-gcc" "${flags[@]}" ${extra[@]+"${extra[@]}"} -o "$dll" -x c "$source" -x none ${parts[@]+"${parts[@]}"} -lws2_32 -lntdll # 用不着的不会链进去
        if [ -n "${resource:-}" ]; then rm "$resource"; resource=; fi
        if [ -n "${def:-}" ]; then rm "$def"; def=; fi
        python3 -I "$here/../d3d12/mark_builtin.py" "$dll"
        ls -l "$dll"
    done
done
