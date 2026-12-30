#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0334。只用底座的虚拟 PDF，逐个起进程量峰值。先用 small.sh 备好底座。
set -eu
base=${1:?keainie-base 的完整路径}
export KEAINIE_BASE_RT=${2:?底座运行时的完整路径}
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
work=$(mktemp -d "${CARGO_TARGET_DIR:?}/preview.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
answers=tools/nt-answers
run() (
    export KEAINIE_HOME="$work/$1"
    mkdir "$KEAINIE_HOME"
    cd "$KEAINIE_HOME"
    shift
    python3 -B - "$base" --ntdll-start "$ntdll" "$@" <<'PY'
# Apple getrusage。每次只有底座这一个子进程，峰值不含编译或验图。
import resource, subprocess, sys
subprocess.run(sys.argv[1:], stdin=subprocess.DEVNULL, timeout=55, check=True)
print("peak_bytes=%d" % resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss, file=sys.stderr)
PY
)
for arch in x86_64 i686; do
    suffix=
    if [ "$arch" = i686 ]; then suffix=-32; fi
    gcc=$arch-w64-mingw32-gcc
    answer=print2d/windows-2025$suffix.txt
    flags=$(awk -F '\t' -v a="$answer" '$2==a {print $4}' "$answers/small.txt")
    read -ra libs <<< "$flags"
    "$gcc" -Wall -Werror -static -O1 -iquote wine/src/include base/tests/print-status.c -o "$work/ticket.exe" "${libs[@]}"
    run "$arch-ticket" "$work/ticket.exe" > "$work/raw"
    tr -d '\r' < "$work/raw" > "$work/got"
    # 与 small.sh 一样只在每份作业内收拢通知。控制器特有的二次关闭和关闭后加页留给整卷。
    awk '
        /^Print2D\/gdi\t/,/^Print2D\/factory\t/ { print; next }
        /^Print2D\/case\t/ { printf "%s", events; events="" }
        /^Print2D\/status\t/ { events=events $0 ORS; next }
        /^Print2D\/(case|target|container|point|advise|Close|Cancel|unadvise)\t/ { print }
        /^Print2D\/AddPage\t/ && $2!="8899002b" { print }
        END { printf "%s", events }
    ' "$answers/$answer" > "$work/want"
    diff -u "$work/want" "$work/got"
    echo "$arch matched=$(grep -c . "$work/got") status=$(grep -c '^Print2D/status' "$work/got")"
    rm -rf "${work:?}/$arch-ticket"
done
clang -Wall -Werror -O2 -fobjc-arc base/tests/print-preview.m -framework Foundation -framework PDFKit -framework CoreGraphics -o "$work/check"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Werror -static base/tests/print-preview.c -o "$work/page.exe" -lgdi32 -lwinspool
    for kind in vector image; do
        echo "$arch $kind"
        run "$arch-$kind" "$work/page.exe" "$kind"
        pdf=$(find "$work/$arch-$kind" -path '*/keainie-preview/page.pdf' -type f)
        "$work/check" "$kind" "$pdf"
        rm -rf "${work:?}/$arch-$kind"
    done
done
