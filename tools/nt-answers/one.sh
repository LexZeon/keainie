#!/bin/bash
# SPDX-License-Identifier: MIT
# 一份题（<题>.c 或者 q_<题>.c）在底座上跑一遍，逐行和真 Windows 的答案（<题>/windows-2025.tsv，tools/ask-windows/ask.sh 问的）对。
# 要的库写在 <题>.c 开头的注释里「库：-l…」；知道不一样的一行一个写在 <题>/known（题目名、空格、缘由；题目名里有空格的用制表符隔），别的不一样就算错，退出 1。
#   tools/nt-answers/one.sh <底座的程序> <运行时文件夹> <题>…
set -euo pipefail
base=${1:?底座的程序} runtime=${2:?运行时文件夹}
shift 2
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
bad=0
for one in "$@"; do
    from=$one.c
    [ -e "$from" ] || from=q_$one.c
    read -ra libraries <<< "$(sed -n 's/.*库：\(-l[-a-z0-9_ ]*\).*/\1/p' "$from" | head -1)"
    x86_64-w64-mingw32-gcc -O1 -static -o "$work/$one.exe" "$from" ${libraries[@]+"${libraries[@]}"}
    KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime timeout 120 "$base" --ntdll-start \
        "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/$one.exe" 2> "$work/err" < /dev/null > "$work/raw" || tail "$work/err"
    tr -d '\r' < "$work/raw" > "$work/ours"
    [ -e "$one/known" ] && cp "$one/known" "$work/known" || : > "$work/known"
    echo "${one}："
    awk -F '\t' '
        FILENAME ~ /known$/ { split($0, k, index($0, "\t") ? "\t" : " "); if (k[1] !~ /^#/) skip[k[1]] = 1; next }
        !($1 ~ "/") { next }
        FILENAME ~ /tsv$/ { want[$1] = $2; next }
        { seen[$1] = 1 }
        ($1 in want) && want[$1] == $2 { same++; if ($1 in skip) print "现在一样了，从名单里拿掉：" $1; next }
        $1 in skip { left++; next }
        { print $1 "\n  真 " want[$1] "\n  我 " $2; bad++ }
        END { for (w in want) if (!(w in seen) && !(w in skip)) { print "没跑到 " w; bad++ }
              print same + 0 " 行一样，" left + 0 " 行知道不一样，" bad + 0 " 行不对"; exit bad > 0 }' \
        "$work/known" "$one/windows-2025.tsv" "$work/ours" || bad=1
done
exit $bad
