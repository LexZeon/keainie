#!/bin/bash
# SPDX-License-Identifier: MIT
# 所有单独成一份的小题（small.txt 里列着的）在底座上同时跑一遍，数每份有几行和真 Windows 的答案一字不差，少于上回的就是退步，退出 1。
# 一份十来行到几百行，管的是整卷和窗口题管不到的：两个进程之间的事、网络、管道、命名对象、图片编解码。加起来一分来钟。
#   tools/nt-answers/small.sh <底座的程序> <运行时文件夹> <工作文件夹>            比
#   SMALL_COUNT=1 tools/nt-answers/small.sh …                                      只打每份对了几行，拿来填 small.txt
# 底只许往上改：比 origin/main 那份低的先说出来、算退步。v5-97 合并时有一份从 24 退到 16，当时照新数登记成了底，
# VS Code、火狐的画面空了一下午，这里一直报「没有退步」。真要往下改（题改了），SMALL_LOWER=1。同一份答案几种跑法的，照第四栏分开比。
# small.txt 一行一份：题的源文件、答案文件、至少对几行、要的库（没有就写 -），制表符隔开。库前面写 -m32 的编成 32 位程序跑，
# 再前面写 lang=ru-RU 的，系统语言照它（别的都是 en-US）。.gz 答案解到各自工作目录，文件名传给题作输入。
set -u
base=${1:?底座的程序} runtime=${2:?运行时文件夹} work=${3:?工作文件夹}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work" && work=$(cd "$work" && pwd) || exit 2
ntdll="$runtime/lib/wine/x86_64-windows/ntdll.dll"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$runtime" KEAINIE_BASE_LANG=en-US

# 每份题要一个自己的底座文件夹，头一回开门在里面摆登记项的种子和各个 dll 的映像，一份五十来 MB，一百多份就是 6 GB。
# 先拿一个空程序备好一份，每份题用它的 APFS 克隆（盘上不多占），跑完就删，留着的只有答案和报错
warm="$work/warm"
rm -rf "${work:?}/warm" && mkdir -p "$warm" || exit 2
echo 'int main(void) { return 0; }' > "$work/nothing.c"
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -static -o "$work/nothing-$bits.exe" "$work/nothing.c" -lws2_32 -luser32 -lole32 &&
        (cd "$warm" && KEAINIE_HOME="$warm" timeout 75 "$base" --ntdll-start "$ntdll" "$work/nothing-$bits.exe" < /dev/null > "$work/nothing.err" 2>&1) ||
        { echo "空程序都跑不起来：$(tail -1 "$work/nothing.err")"; exit 2; }
done

one() { # 源文件 答案 底 库
    local answer="$here/$2" args=()
    local name libraries home same compiler=x86_64-w64-mingw32-gcc lang=en-US
    name=$(printf '%s' "${1%.c}" | tr / -)
    [ "$4" = - ] && libraries=() || read -ra libraries <<< "$4"
    case ${libraries[0]:-} in lang=*) lang=${libraries[0]#lang=} name+=-$lang libraries=("${libraries[@]:1}") ;; esac
    if [ "${libraries[0]:-}" = -m32 ]; then name+=-32 compiler=i686-w64-mingw32-gcc libraries=("${libraries[@]:1}"); fi
    # 同一份题换几种编法各跑一遍的，后面几份名字后头加上编法：同时跑，用同一个名字会互相删文件夹、盖掉程序
    case " ${libraries[*]-} " in *" -Wl,"* | *" -D"*) name+=$(printf '%s' " ${libraries[*]}" | tr -c 'A-Za-z0-9\n' -) ;; esac
    case $name:$2 in *-32:*) ;; *-32.*) name+=-to-32 ;; esac # 64 位的另拿 32 位的答案比一遍，也是同时跑
    if ! "$compiler" -O1 -static -o "$work/$name.exe" "$here/$1" ${libraries[@]+"${libraries[@]}"} 2> "$work/$name.build"; then
        printf '%s\t编不过\t%s\n' "$1" "$3"
        return
    fi
    home="$work/home-$name"
    rm -rf "${home:?}"
    cp -cR "$warm" "$home" 2> /dev/null || { rm -rf "${home:?}" && cp -R "$warm" "$home"; } || return
    "$here/links.sh" "$here/$1" "$home" || return
    case $answer in
        *.gz)
            # d3drefl 用真答案里的字节码。只传相对文件名，两种位数各读自己的副本。
            if ! gzip -dc "$answer" > "$home/answers.tsv"; then
                printf '%s\t0\t%s\n' "$1" "$3"
                rm -rf "${home:?}"
                return
            fi
            answer="$home/answers.tsv"
            args=(answers.tsv)
            ;;
    esac
    (cd "$home" && KEAINIE_BASE_LANG=$lang KEAINIE_HOME="$home" timeout 75 "$base" --ntdll-start "$ntdll" "$work/$name.exe" ${args[@]+"${args[@]}"} < /dev/null 2> "$work/$name.err") |
        tr -d '\r' > "$work/$name.txt"
    # 答案里每一行最多数一次：少跑了的、多打了的都不算
    if [ "$1" = wic.c ] || [ "$1" = wic2.c ]; then
        # 两卷只忽略新建位图未初始化的 first，规则见 wic.py。
        same=$(python3 "$here/wic.py" --score "$answer" "$work/$name.txt") || same=0
    else
        same=$(LC_ALL=C comm -12 <(LC_ALL=C sort "$answer") <(LC_ALL=C sort "$work/$name.txt") | grep -c .)
    fi
    rm -rf "${home:?}"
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
    NR == FNR { if ($1 !~ /^#/ && NF >= 3) was[$2, $4] = $3; next }
    (($2, $4) in was) && $3 + 0 < was[$2, $4] + 0 { printf "  %s（%s，main 上 %s）", $2, $3, was[$2, $4] }' - "$here/small.txt")
[ -n "${SMALL_LOWER:-}" ] && lowered=
[ -n "$lowered" ] && echo "小题的底改低了：$lowered"
awk -F '\t' -v lowered="${lowered:+1}" '
    { all++; same += $2 }
    $2 == "编不过" || $2 + 0 < $3 + 0 { worse = worse "  " $1 "（" $2 "，上回 " $3 "）" }
    $2 + 0 > $3 + 0 { better = better "  " $1 "（" $2 "，上回 " $3 "）" }
    END { print "小题 " all + 0 " 份，一样 " same + 0 " 行" (worse ? "；退步：" worse : "，没有退步") (better ? "；多对了，把 small.txt 的数改上去：" better : ""); exit worse != "" || lowered != "" || !all }
' "$work/scores.tsv"
