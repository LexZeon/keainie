#!/bin/bash
# SPDX-License-Identifier: MIT
# B192。d2d.sh 的逐行分数和 d2dcheck 的样点容差分开看。要显卡，不开窗口。
# 从仓库根运行 bash tools/nt-answers/d2dfx.sh rt
set -eu
rt=${1:?给拼好的底座运行时}
rt=$(cd "$rt" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p target-cx
work=$(mktemp -d "$PWD/target-cx/fx.XXXXXX")
echo "细账在 $work"
export TMPDIR="$work" KEAINIE_HOME="$work/home"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
trap 'rm -rf "$work/home"' EXIT
dir="$work/home/base/drive_c/t"
mkdir -p "$dir"
for bits in 64 32; do
    cc=x86_64
    if [ "$bits" = 32 ]; then cc=i686; fi
    out="$work/$bits"
    mkdir "$out"
    for name in d2ddraw d2dround2 d2dprops d2dblur d2drange d2dround3 d2dtune d2dtune2 d2dtune3; do
        "$cc-w64-mingw32-gcc" -O2 -static "$here/$name.c" -o "$dir/$name-$bits.exe" -ld2d1 -ld3d11 -ldxguid -lole32
        timeout 280 "$rt/bin/keainie-base" --ntdll-start "$rt/lib/wine/x86_64-windows/ntdll.dll" "C:\\t\\$name-$bits.exe" \
            > "$out/$name.raw" 2> "$out/$name.err"
        tr -d '\r' < "$out/$name.raw" | sed 's/^答 //' > "$out/$name.out"
        if ! grep -qx $'device/context\t00000000' "$out/$name.out" || ! grep -qx END "$out/$name.out"; then
            echo "$name $bits 没有设备或没答完，见 $out/$name.err"
            exit 1
        fi
        ref="$here/$name/windows-2025.tsv"
        if [ -f "$ref.gz" ]; then ref="$ref.gz"; fi
        if [ -f "$ref" ]; then
            echo "$name $bits"
            python3 -IB "$here/d2dscore.py" "$name" "$ref" "$out/$name.out" "$out/$name.diff"
            if [ "$name" = d2ddraw ] || [ "$name" = d2dround2 ]; then
                PYTHONPATH="$here" python3 -B -c 'from d2dcheck import compare, Path
import sys
compare(Path(sys.argv[1]), sys.argv[2])' "$out" "$name" > "$out/$name.samples"
                grep -E '/pixels|容差内' "$out/$name.samples"
            fi
        fi
    done
done
