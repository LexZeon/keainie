#!/bin/bash
# SPDX-License-Identifier: MIT
# 用法：bash tools/nt-answers/uianim.sh rt target-cx/新目录 [底座程序]
# 第一卷比较固定部分和计时器事件顺序，另列原始分数。第二卷连回调次序、空行一起比。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rt=$(cd "${1:?运行时}" && pwd)
mkdir "${2:?新目录}"
work=$(cd "$2" && pwd)
base=${3:-$rt/bin/keainie-base}
case $base in /*) ;; *) base=$PWD/$base ;; esac
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$rt"
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
cleanup() {
    (cd "$KEAINIE_HOME" && "$base" --stop 1) && rm -rf "$KEAINIE_HOME"
}
trap cleanup EXIT
# 第一卷 2521 起：帧数不固定，检查 pre/post 交替、计数和终值后再比较其余行。
stable() {
    awk '
        /^!pre$/ { if (pending) exit 1; pending=1; next }
        /^!post$/ { if (!pending) exit 1; pending=0; frames++; next }
        /^timer x=/ {
            if (!frames || pending || $0 != ("timer x=1 pre=" frames " post=" frames)) exit 1
            seen++; next
        }
        { print }
        END { if (pending || seen != 1) exit 1 }
    ' "$1"
}
for arch in x86_64 i686; do
    for name in uianim uianim2; do
        out=$work/$arch-$name
        ref=$here/$name/windows-2025.tsv
        # 第二卷只有 64 位真机答案。第一卷分别判卷。
        if [ "$arch-$name" = i686-uianim ]; then ref=$here/$name/windows-2025-32.tsv; fi
        "$arch-w64-mingw32-gcc" -O2 -static "$here/$name.c" -lole32 -luuid -o "$out.exe"
        (cd "$KEAINIE_HOME" && timeout --foreground -k 3 45 "$base" --ntdll-start \
            "$rt/lib/wine/x86_64-windows/ntdll.dll" "$out.exe") 2>"$out.err" | tr -d '\r' >"$out.txt"
        diff "$ref" "$out.txt" >"$out.diff" || test $? = 1
        awk -v label="$arch $name" 'NR==FNR { n++; next } /^< / { lost++ } /^> / { extra++ }
             END { printf "%s %d/%d extra=%d\n",label,n-lost,n,extra }' "$ref" "$out.diff"
        if [ "$name" = uianim ]; then
            stable "$ref" >"$out.expected"
            stable "$out.txt" >"$out.stable"
            diff "$out.expected" "$out.stable"
        else
            test ! -s "$out.diff"
        fi
    done
done
