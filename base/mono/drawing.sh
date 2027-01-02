#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 把打了补丁的 System.Drawing 编出来：base/mono/drawing.sh <底座运行时> <Mono 的夹> <源码夹> <放哪>
#   源码夹：.github/workflows/mono.yml 收的那几百个文件，照 mono 源码树里的位置放着（mcs/…、external/corefx/…），
#     files.txt 是要编的那些的名单，一行一个
# 编译器是官方 wine-mono 里的 csc，由 monorun.c 起来、在底座上跑（运行时里不带 Mono，直接开 csc.exe 找不到它）；同样的东西两回编出来一个字节不差。
set -euo pipefail
runtime=${1:?底座运行时} mono=${2:?Mono 的夹} source=${3:?源码夹} out=${4:?放哪}
runtime=$(cd "$runtime" && pwd) mono=$(cd "$mono" && pwd) source=$(cd "$source" && pwd)
mkdir -p "$(dirname "$out")"
out=$(cd "$(dirname "$out")" && pwd)/$(basename "$out")
base=${KEAINIE_BASE_BIN:-$runtime/bin/keainie-base}
work=$(mktemp -d "${TMPDIR:-/tmp}/mono-drawing.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
here=$source/mcs/class/System.Drawing
windows() { printf 'Z:%s' "${1//\//\\}"; }
{
    # 参数照 mono 自己的 mcs/build 和那里的 Makefile
    echo "/nologo /noconfig /deterministic /codepage:65001 /langversion:latest /optimize /nostdlib /unsafe /target:library"
    echo "/d:NET_4_0,NET_4_5,NET_4_6,MONO,WIN_PLATFORM,FEATURE_TYPECONVERTER,SUPPORTS_WINDOWS_COLORS /nowarn:0436,0612,0618,0809,1699,2002,2023,3021"
    for icon in Mono Information Error Warning Question Shield; do echo "\"/resource:$(windows "$here/Assembly/$icon.ico"),$icon.ico\""; done
    echo "\"/keyfile:$(windows "$source/mcs/class/msfinal.pub")\" /delaysign+"
    echo "\"/out:$(windows "$work/System.Drawing.dll")\" \"/pathmap:$(windows "$source")=/mono\""
    echo "\"/r:$(windows "$mono/lib/mono/4.5/mscorlib.dll")\""
    for name in System System.Core; do
        echo "\"/r:$(windows "$(find "$mono/lib/mono/gac/$name" -name "$name.dll" | sort | tail -1)")\""
    done
    while read -r file; do
        echo "\"$(windows "$source/$file")\""
    done < "$source/files.txt"
} > "$work/list.rsp"
x86_64-w64-mingw32-gcc -O1 -Wall -Werror -municode -o "$work/monorun.exe" "$(dirname "$0")/monorun.c"
said=$(KEAINIE_HOME="$work/home" KEAINIE_BASE_HEADLESS=1 "$base" --ntdll-start "$runtime/lib/wine/x86_64-windows/ntdll.dll" \
    "$work/monorun.exe" "$(windows "$mono")" libmono-2.0-x86_64.dll \
    "$(windows "$mono/lib/mono/4.5/csc.exe")" "@$(windows "$work/list.rsp")" 2> "$work/err" < /dev/null | tr -d '\r') || true
[ -s "$work/System.Drawing.dll" ] || { echo "System.Drawing 没编出来：" >&2; grep error <<< "$said" | head -5 >&2; tail -5 "$work/err" >&2; exit 1; }
cp "$work/System.Drawing.dll" "$out"
echo "System.Drawing $(stat -f %z "$out")"
