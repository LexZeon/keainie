#!/bin/bash
# SPDX-License-Identifier: MIT
# 系统自带的 icuuc.dll（base/dlls/icuuc.c）的三份题在底座上跑一遍，逐行和真 Windows 的答案（icu/*.windows-2025.tsv，
# tools/ask-windows/ask.sh 问的，每行去掉开头的「答 」）比；再换三种系统语言，看没给名字时开的那种和系统代码页换出来的一样不一样。
#   tools/nt-answers/icu.sh <底座的程序> <运行时文件夹，里面放了自己编的 icuuc.dll> [只跑哪一份：icuuc、icudef、icutab]
set -euo pipefail
base=${1:?底座的程序} runtime=${2:?运行时文件夹} only=${3:-icuuc icudef icutab}
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
ask() { # <程序> <存哪> [参数]
    KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime KEAINIE_BASE_LANG=${lang:-en-US} timeout 120 "$base" --ntdll-start \
        "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" ${3:+"$3"} 2>> "$work/err" | tr -d '\r' > "$2" || { tail "$work/err" >&2; exit 1; }
}
# 我们只有 52 种编码（dll 的文件头写着没做哪些）：个数不比，没做的那几种不比
known='count open_hz-gb-2312 open_HZ open_Big5-HKSCS open_cp950 open_cp949 open_euc-tw open_iso-2022-jp open_iso-2022-kr open_iso-2022-cn open_utf-32 open_UTF-7 open_UTF-32LE'
known="$known open_iso-8859-11 open_iso-8859-16 open_iso-8859-10 open_ISO-8859-14 open_gb_2312-80 open_GB2312.1980-0 open_cp874 open_cp943 open_ibm-1252 open_ibm-1255 open_ibm-1386 open_cp1363 open_gb2312-1980 alias_ibm-943 to_iso2022jp to_iso2022jp_split from_iso2022jp from_iso2022jp_no_flush"
# 带选项的名字我们不看选项；真 Windows 的 icuuc.dll 导出的回调只是个转手的，和它自己默认用的不是一个地址
known="$known open_Shift_JIS,version=1 open_UTF-16,version=1 default_callbacks"
bad=0
for one in $only; do
    x86_64-w64-mingw32-gcc -O1 -static -o "$work/$one.exe" "$one.c"
    ask "$one" "$work/$one.ours"
    awk -F '\t' -v known="$known" -v one="$one" '
        BEGIN { n = split(known, k, " "); for (i = 1; i <= n; i++) skip["Icu/" k[i]] = 1 }
        !/^Icu\// { next }
        # 有哪些编码：照名字比，不照第几个；我们没有的那些不比
        /^Icu\/name_[0-9]/ { split($2, part, " "); $1 = "Icu/name_" part[1] }
        # 整张表只比校验码：和系统代码页差哪几格那几行，差的也可能是借来的代码页
        one == "icutab" { if (!match($2, /crc=[0-9a-f]+/)) next; $2 = substr($2, RSTART, RLENGTH) }
        { id = $1 "#" ++times[FILENAME, $1] } # 一个名字有好几行的（一段一行），比第几行
        FNR == NR { want[id] = $2; next }
        { seen[id] = 1 }
        want[id] == $2 { same++; if ($1 in skip) print "现在一样了，从名单里拿掉：" $1; next }
        $1 in skip { left++; next }
        { print id "\n  真 " want[id] "\n  我 " $2; bad++ }
        END { for (w in want) if (!(w in seen) && w !~ /^Icu\/name_[^p]/) { print "没跑到 " w; bad++ }
              print one "：" same + 0 " 行一样，" left + 0 " 行知道不一样，" bad + 0 " 行不对"; exit bad > 0 }' "icu/$one.windows-2025.tsv" "$work/$one.ours" || bad=1
done
case $only in *icuuc*)
    for lang in ko-KR ja-JP zh-CN; do
        ask icuuc "$work/default" default
        grep -q $'^Icu/default_like_page\t1 ' "$work/default" || { echo "系统语言是 $lang 时没给名字开的那种不对：$(cat "$work/default")"; bad=1; }
    done ;;
esac
exit $bad
