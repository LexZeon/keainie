#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 把 Mono 的系统库事先编成机器码：base/mono/precompile.sh <底座运行时> <Mono 的夹> <编译器夹> <放哪> [x86_64|x86 …]
#   底座运行时：base/pack.sh 拼好的那一份（编译器是 Windows 程序，在底座上跑）
#   Mono 的夹：wine-mono-<版本>/，官方原件，一个字节不改
#   编译器夹：.github/workflows/mono-compiler.yml 编的 libmono-2.0-{x86_64,x86}.dll。和官方原件同一笔源码，
#     只多 patches/mono 的补丁；只在这里用，不随包走
#   放哪：出 <放哪>/{amd64,x86}/<程序集>.dll.dll，放进 Mono 的 lib/mono/aot-cache/ 就生效。
# Mono 按程序集的唯一编号（MVID）核对，程序自带别的版本时不会错用。同样的东西两回编出来一个字节不差。
set -euo pipefail
runtime=${1:?底座运行时} mono=${2:?Mono 的夹} compiler=${3:?编译器夹} out=${4:?放哪}
shift 4
[ $# -gt 0 ] || set -- x86_64 x86
here=$(cd "$(dirname "$0")" && pwd)
runtime=$(cd "$runtime" && pwd) mono=$(cd "$mono" && pwd) compiler=$(cd "$compiler" && pwd)
base=${KEAINIE_BASE_BIN:-$runtime/bin/keainie-base}
work=$(mktemp -d "${TMPDIR:-/tmp}/mono-aot.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
cp -Rc "$mono" "$work/mono" 2> /dev/null || cp -R "$mono" "$work/mono"
chmod -R u+w "$work/mono"
cp "$compiler"/*.dll "$work/mono/bin/"
rm -rf "${work:?}/mono/lib/mono/aot-cache"
windows() { printf 'Z:%s' "${1//\//\\}"; }

# 一个程序集：吐汇编、汇编、连成 dll
one() {
    local name=$1 file said
    # mscorlib 不在 gac 里
    file=$work/mono/lib/mono/4.5/$name.dll
    [ ! -d "$work/mono/lib/mono/gac/$name" ] || file=$(find "$work/mono/lib/mono/gac/$name" -name "$name.dll" | sort | tail -1)
    [ -f "$file" ] || { echo "没有 $name" >&2; return 1; }
    said=$(cd "$work" && KEAINIE_HOME="$work/home-$arch" KEAINIE_BASE_HEADLESS=1 "$base" --ntdll-start "$runtime/lib/wine/x86_64-windows/ntdll.dll" \
        "$work/monorun-$arch.exe" "$(windows "$work/mono")" "libmono-2.0-$arch.dll" \
        "--aot=asmonly,nodebug,deterministic,outfile=$arch-$name.s" "$(windows "$file")" 2>&1 < /dev/null | tr -d '\r') || true
    # 没编全的（有方法编不出来）不算错，运行时那几个照旧现编；一个字没吐出来才算
    [ -s "$work/$arch-$name.s" ] || { echo "$name 没编出来：" >&2; tail -5 <<< "$said" >&2; return 1; }
    "$tool-as" -o "$work/$arch-$name.o" "$work/$arch-$name.s"
    "$tool-ld" -shared -s --no-insert-timestamp --dynamicbase --nxcompat --image-base="$place" -e 0 -o "$to/$name.dll.dll" "$work/$arch-$name.o"
    rm -f "$work/$arch-$name".[so]
    echo "$arch $name $(sed -nE 's/^Compiled: ([0-9/]+).*/\1/p' <<< "$said") $(stat -f %z "$to/$name.dll.dll")"
}

for arch; do
    case $arch in
        x86_64) tool=x86_64-w64-mingw32 folder=amd64 place=0x180000000 ;;
        x86) tool=i686-w64-mingw32 folder=x86 place=0x10000000 ;;
        *) echo "不认得 $arch" >&2; exit 2 ;;
    esac
    "$tool-gcc" -O1 -Wall -Werror -municode -o "$work/monorun-$arch.exe" "$here/monorun.c"
    to=$out/$folder
    mkdir -p "$to"
    # 头一个单独编：环境在这一回里建好，别的才能一起跑
    names=$(grep -v '^#' "$here/assemblies.txt")
    one "$(head -1 <<< "$names")"
    running=()
    for name in $(tail -n +2 <<< "$names"); do
        one "$name" &
        running+=("$!")
        [ ${#running[@]} -lt 4 ] || { wait "${running[0]}"; running=("${running[@]:1}"); }
    done
    for pid in ${running[@]+"${running[@]}"}; do wait "$pid"; done
done
