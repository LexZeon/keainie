#!/bin/bash
# SPDX-License-Identifier: MIT
# 所有单独成一份的小题（small.txt 里列着的）在底座上同时跑一遍，数每份有几行和真 Windows 的答案一字不差，少于上回的就是退步，退出 1。
# 一份十来行到几百行，管的是整卷和窗口题管不到的：两个进程之间的事、网络、管道、命名对象、图片编解码。加起来一分来钟。
#   tools/nt-answers/small.sh <底座的程序> <运行时文件夹> <工作文件夹>            比
#   SMALL_COUNT=1 tools/nt-answers/small.sh …                                      只打每份对了几行，拿来填 small.txt
# 底只许往上改：比 origin/main 那份低的先说出来、算退步。v5-97 合并时有一份从 24 退到 16，当时照新数登记成了底，
# VS Code、火狐的画面空了一下午，这里一直报「没有退步」。真要往下改（题改了），SMALL_LOWER=1。
# small.txt 一行一份：题的源文件、答案文件、至少对几行、要的库（没有就写 -），制表符隔开。库前面写 -m32 的编成 32 位程序跑。
set -u
base=${1:?底座的程序} runtime=${2:?运行时文件夹} work=${3:?工作文件夹}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work" && work=$(cd "$work" && pwd) || exit 2
ntdll="$runtime/lib/wine/x86_64-windows/ntdll.dll"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$runtime" KEAINIE_BASE_LANG=en-US

one() { # 源文件 答案 底 库
    local name libraries home same compiler=x86_64-w64-mingw32-gcc
    name=$(printf '%s' "${1%.c}" | tr / -)
    [ "$4" = - ] && libraries=() || read -ra libraries <<< "$4"
    if [ "${libraries[0]:-}" = -m32 ]; then name+=-32 compiler=i686-w64-mingw32-gcc libraries=("${libraries[@]:1}"); fi
    if ! "$compiler" -O1 -static -o "$work/$name.exe" "$here/$1" ${libraries[@]+"${libraries[@]}"} 2> "$work/$name.build"; then
        printf '%s\t编不过\t%s\n' "$1" "$3"
        return
    fi
    home="$work/home-$name"
    mkdir -p "$home"
    (cd "$home" && KEAINIE_HOME="$home" timeout 75 "$base" --ntdll-start "$ntdll" "$work/$name.exe" < /dev/null 2> "$work/$name.err") |
        tr -d '\r' > "$work/$name.txt"
    # 答案里每一行最多数一次：少跑了的、多打了的都不算
    same=$(LC_ALL=C comm -12 <(LC_ALL=C sort "$here/$2") <(LC_ALL=C sort "$work/$name.txt") | grep -c .)
    printf '%s\t%s\t%s\n' "$1" "$same" "$3"
}

while IFS=$'\t' read -r source answers floor libraries; do
    case $source in '' | '#'*) continue ;; esac
    while [ "$(jobs -rp | wc -l)" -ge 8 ]; do sleep 0.1; done # 几十份一起开太挤，等着看时间的题会答错
    one "$source" "$answers" "$floor" "$libraries" &
done < "$here/small.txt" > "$work/scores.tsv"
wait
if [ -n "${SMALL_COUNT:-}" ]; then sort "$work/scores.tsv"; exit 0; fi
lowered=$(git -C "$here" show origin/main:./small.txt 2> /dev/null | awk -F '\t' '
    NR == FNR { if ($1 !~ /^#/ && NF >= 3) was[$2] = $3; next }
    ($2 in was) && $3 + 0 < was[$2] + 0 { printf "  %s（%s，main 上 %s）", $2, $3, was[$2] }' - "$here/small.txt")
[ -n "${SMALL_LOWER:-}" ] && lowered=
[ -n "$lowered" ] && echo "小题的底改低了：$lowered"
awk -F '\t' -v lowered="${lowered:+1}" '
    { all++; same += $2 }
    $2 == "编不过" || $2 + 0 < $3 + 0 { worse = worse "  " $1 "（" $2 "，上回 " $3 "）" }
    $2 + 0 > $3 + 0 { better = better "  " $1 "（" $2 "，上回 " $3 "）" }
    END { print "小题 " all + 0 " 份，一样 " same + 0 " 行" (worse ? "；退步：" worse : "，没有退步") (better ? "；多对了，把 small.txt 的数改上去：" better : ""); exit worse != "" || lowered != "" || !all }
' "$work/scores.tsv"
