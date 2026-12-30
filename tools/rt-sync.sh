#!/bin/bash
# SPDX-License-Identifier: MIT
# rt-sync.sh <编译树> <系统库> [--install]
# 补丁碰过的每个库，拿编译树里编好的（去掉调试信息）和系统库里的逐字节比，不一样的列出来；带 --install 就换进去。
# 和补丁碰过的库共用源码的（Makefile.in 的 PARENTSRC，比如 msvcrt 和 ucrtbase）也算；编译树里没编出来的列成 unbuilt，要先编。
# 编译树：里面有 dlls/<名字>/x86_64-windows/ 的那个夹。系统库：里面有 lib/wine/ 的那个夹。
# 退出码：0 全一样（或都换好了），1 有不一样的、缺的，2 用法不对。
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
if [ $# -lt 2 ] || [ ! -d "$1/dlls" ] || [ ! -d "$2/lib/wine" ] || { [ $# -gt 2 ] && [ "$3" != --install ]; }; then
    sed -n '3,7s/^# //p' "$0" >&2
    exit 2
fi
build=$(cd "$1" && pwd) libs=$(cd "$2/lib/wine" && pwd) how=${3:-}
work=$(mktemp -d "${TMPDIR:-/tmp}/rt-sync.XXXXXX") || exit 2
trap 'rm -rf "${work:?}"' EXIT
source=$(sed -n 's/^srcdir *= *//p' "$build/Makefile" | head -1)
case $source in /*) ;; *) source=$build/$source ;; esac
[ -d "$source/dlls" ] || { echo "找不到编译树的源码：$source" >&2; exit 2; }
export build source libs how work
export SOURCE_DATE_EPOCH=1 # strip 把现在几点写进文件头，两份跨过一秒就会比出不一样

one() {
    local module=$1 arch=$2 tool=x86_64-w64-mingw32-strip file name there built=
    [ "$arch" = i386 ] && tool=i686-w64-mingw32-strip
    for file in "$build/$module/$arch-windows"/*.{dll,exe,sys,drv,cpl,ocx,acm,tlb}; do
        [ -f "$file" ] || continue
        name=${file##*/}
        case $name in *_test.exe) continue ;; esac
        built=1
        there=$libs/$arch-windows/$name
        "$tool" --strip-unneeded -o "$work/$arch-$name" "$file" 2> /dev/null || cp "$file" "$work/$arch-$name"
        if [ ! -f "$there" ]; then
            printf 'missing\t%s\t%s\n' "$arch" "$name"
            continue
        fi
        "$tool" --strip-unneeded -o "$work/$arch-$name.old" "$there" 2> /dev/null || cp "$there" "$work/$arch-$name.old"
        cmp -s "$work/$arch-$name" "$work/$arch-$name.old" && continue
        if [ "$how" = --install ]; then
            chmod u+w "$there" && cp "$work/$arch-$name" "$there.new" && mv "$there.new" "$there" &&
                printf 'installed\t%s\t%s\n' "$arch" "$name" && continue
        fi
        printf 'different\t%s\t%s\n' "$arch" "$name"
    done
    # 跟着库走的清单（winevulkan.json）不用编，直接和源码比
    for file in "$source/$module"/*.json; do
        [ -f "$file" ] || continue
        there=$libs/$arch-windows/${file##*/}
        cmp -s "$file" "$there" && continue
        if [ "$how" = --install ]; then cp "$file" "$there" && printf 'installed\t%s\t%s\n' "$arch" "${file##*/}" && continue; fi
        printf 'different\t%s\t%s\n' "$arch" "${file##*/}"
    done
    # 没编出来，成品里却有：放着的是没打补丁的
    for file in "$libs/$arch-windows/${module##*/}"{,.dll,.exe}; do
        [ -z "$built" ] && [ -f "$file" ] && printf 'unbuilt\t%s\t%s\n' "$arch" "${file##*/}"
    done
}
export -f one

cat "$here"/base/wine-patches/*.patch | LC_ALL=C grep -aoE '^\+\+\+ b/(dlls|programs)/[^/]+' | sed 's/^+++ b.//' | sort -u > "$work/patched"
while read -r module; do
    printf '%s\n' "$module"
    grep -lE "^PARENTSRC *= *\.\./${module##*/} *$" "$source"/dlls/*/Makefile.in | sed -E 's:.*/(dlls/[^/]+)/Makefile.in$:\1:'
done < "$work/patched" | sort -u |
    while read -r module; do printf '%s x86_64\n%s i386\n' "$module" "$module"; done |
    xargs -P 6 -L 1 bash -c 'one "$1" "$2"' _ | sort | tee "$work/list"
! grep -qE '^(missing|different|unbuilt)' "$work/list"
