#!/bin/bash
# SPDX-License-Identifier: MIT
# bash tools/nt-answers/wicleft.sh rt [底座程序]。两种位数依次测，每次另开家。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rt=$(cd "${1:?运行时目录}" && pwd)
base=${2:-$rt/bin/keainie-base}
case $base in /*) ;; *) base=$PWD/$base ;; esac
mkdir -p target-cx
work=$(mktemp -d "$PWD/target-cx/wicleft.XXXXXXXX")
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$rt"
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
echo "输出在 $work"
cleanup() {
    rm -rf "${work:?}/home"
}
trap cleanup EXIT

probe() {
    local label=$1 exe=$2
    shift 2
    (cd "$KEAINIE_HOME" && "$base" --ntdll-start "$rt/lib/wine/x86_64-windows/ntdll.dll" "$exe" "$@") \
        2>"$work/$label.err" | tr -d '\r' | tee "$work/$label.txt"
}

python3 "$here/wicadam.py" "$work"
for arch in x86_64 i686; do
    (cd "$work" && "$arch-w64-mingw32-windres" wicadam.rc wicadam.o)
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static "$here/wicadam.c" "$work/wicadam.o" \
        -lole32 -lwindowscodecs -lshlwapi -luuid -o "$work/$arch-wicadam.exe"
    probe "$arch-adam" "$work/$arch-wicadam.exe"
    probe "$arch-pan" "$work/$arch-wicadam.exe" --check-pan
    for name in wicleft wicfuzz wmpfail wicbmp; do
        "$arch-w64-mingw32-gcc" -O1 -Wall -static "$here/$name.c" -lole32 -loleaut32 -lwindowscodecs \
            -lshlwapi -luuid -o "$work/$arch-$name.exe"
    done
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "$here/wicsource.c" \
        -lole32 -loleaut32 -lwindowscodecs -luuid -o "$work/$arch-wicsource.exe"
    probe "$arch-source" "$work/$arch-wicsource.exe" --check
    probe "$arch-screen" "$work/$arch-wicleft.exe" screen
    probe "$arch-main" "$work/$arch-wicleft.exe" fuzz
    probe "$arch-stream" "$work/$arch-wmpfail.exe"
    for mode in bgr indexed; do
        flags=(--png --retry --reenter)
        if [ "$mode" = indexed ]; then flags+=(--indexed); fi
        probe "$arch-png-$mode" "$work/$arch-wmpfail.exe" "${flags[@]}"
        probe "$arch-adam7-$mode" "$work/$arch-wmpfail.exe" "${flags[@]}" --adam7
    done
    probe "$arch-bmp" "$work/$arch-wicbmp.exe" --check
    probe "$arch-bmp-stream" "$work/$arch-wmpfail.exe" --bmp
    probe "$arch-bmp-nested" "$work/$arch-wmpfail.exe" --bmp --reenter
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "$here/wicjpeg.c" \
        -lgdiplus -lwindowscodecs -lole32 -loleaut32 -luuid -o "$work/$arch-wicjpeg.exe"
    probe "$arch-jpeg" "$work/$arch-wicjpeg.exe" --check
    probe "$arch-gif-stream" "$work/$arch-wmpfail.exe" --gif --retry --reenter
    probe "$arch-jpeg-stream" "$work/$arch-wmpfail.exe" --jpeg --retry
    probe "$arch-tiff-single" "$work/$arch-wmpfail.exe" --single --retry --reenter
    probe "$arch-tiff-pages" "$work/$arch-wmpfail.exe" --tiff --retry --reenter
    probe "$arch-tiff-plus" "$work/$arch-wmpfail.exe" --plus
    probe "$arch-large" "$work/$arch-wicleft.exe" large fuzz
    probe "$arch-fuzz" "$work/$arch-wicfuzz.exe" 1000
done
