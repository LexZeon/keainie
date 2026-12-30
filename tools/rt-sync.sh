#!/bin/bash
# SPDX-License-Identifier: MIT
# rt-sync.sh <编译树> <系统库> [--install]
# 补丁碰过的每个库，拿编译树里编好的（去掉调试信息）和系统库里的逐字节比，不一样的列出来；带 --install 就换进去。
# 和补丁碰过的库共用源码的（Makefile.in 的 PARENTSRC，比如 msvcrt 和 ucrtbase）也算；编译树里没编出来的列成 unbuilt，要先编。
# 补丁改了头文件的（补丁 0900 改了 winbase.h 里的内联），用到它的库也比：没重编的照样能开，只是还带着旧的那份内联。这些里没编出来的只报个数。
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
    for file in "$build/$module/$arch-windows"/*.{dll,exe,sys,drv,cpl,ocx,acm,ax,ds,com,tlb,msstyles}; do
        [ -f "$file" ] || continue
        name=${file##*/}
        case $name in *_test.exe) continue ;; esac
        built=1
        grep -qxF "$name" "$work/ours" && continue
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

# 拼包时（base/pack.sh）拿自己写的、DXMT 的、ICU 的盖掉的那几份：编译树里同名的是 Wine 的老样子，换进去就倒退
# （没有 D3D11 设备、http 服务不存在），不比也不换
{
    for file in "$here"/base/dlls/*.c; do echo "$(basename "$file" .c).dll"; done
    for file in "$here"/base/media/pe/*.def; do echo "$(basename "$file" .def).dll"; done
    for file in "$here"/base/shell/{powershell,systools/*}.c; do echo "$(basename "$file" .c).exe"; done
    printf '%s.dll\n' d3d10core d3d11 dxgi winemetal icu icuin
} | sort -u > "$work/ours"

cat "$here"/base/wine-patches/*.patch | LC_ALL=C grep -aoE '^\+\+\+ b/(dlls|programs)/[^/]+' | sed 's/^+++ b.//' | sort -u > "$work/patched"
# 编译树的 Makefile 里，每个 .o 后面列着它用到的头文件
cat "$here"/base/wine-patches/*.patch | LC_ALL=C grep -aoE '^\+\+\+ b/include/[^[:space:]]+\.h' | sed 's/^+++ b.//' | sort -u > "$work/headers"
awk -v source="$source/" 'NR == FNR { headers[source $0]; next }
    /^[^ \t#].*:/ { split($1, part, "/"); module = part[1] "/" part[2]; next }
    $1 in headers && module ~ /^(dlls|programs)\// { print module }' "$work/headers" "$build/Makefile" | sort -u |
    grep -vxFf "$work/patched" | grep -vE '/tests$' > "$work/users"
while read -r module; do
    printf '%s\n' "$module"
    grep -lE "^PARENTSRC *= *\.\./${module##*/} *$" "$source"/dlls/*/Makefile.in | sed -E 's:.*/(dlls/[^/]+)/Makefile.in$:\1:'
done < "$work/patched" | sort -u |
    while read -r module; do printf '%s x86_64\n%s i386\n' "$module" "$module"; done |
    xargs -P 6 -L 1 bash -c 'one "$1" "$2"' _ | sort | tee "$work/list"
while read -r module; do printf '%s x86_64\n%s i386\n' "$module" "$module"; done < "$work/users" |
    xargs -P 6 -L 1 bash -c 'one "$1" "$2"' _ | sort > "$work/more"
# 有的库是特意不放进成品的，缺的不算
grep -vE '^(unbuilt|missing)' "$work/more" | tee -a "$work/list"
late=$(grep -c '^unbuilt' "$work/more")
[ "$late" = 0 ] || echo "补丁改了它们用到的头文件，还有 $late 份没编（要全编才换得上）" >&2
! grep -qE '^(missing|different|unbuilt)' "$work/list"
