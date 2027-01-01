#!/bin/bash
# SPDX-License-Identifier: MIT
# 所有单独成一份的小题（small.txt 里列着的）在底座上同时跑一遍，数每份有几行和真 Windows 的答案一字不差，少于上回的就是退步，退出 1。
# 一份十来行到几百行，管的是整卷和窗口题管不到的：两个进程之间的事、网络、管道、命名对象、图片编解码。加起来一分来钟。
#   tools/nt-answers/small.sh <底座的程序> <运行时文件夹> <工作文件夹>            比
#   末尾可加一个或几个源文件名，只测这些题（如 winproc.c print.c），两种位数和各组参数一起测。
#   SMALL_SECONDS=225 tools/nt-answers/small.sh …                                   机器忙时放宽每题的上限，平常 75 秒
#   SMALL_COUNT=1 tools/nt-answers/small.sh …                                      只打每份对了几行，拿来填 small.txt
# 底只许往上改：比 origin/main 那份低的先说出来、算退步。v5-97 合并时有一份从 24 退到 16，当时照新数登记成了底，
# VS Code、火狐的画面空了一下午，这里一直报「没有退步」。真要往下改（题改了），SMALL_LOWER=1。同一份答案几种跑法的，照第四、五栏分开比。
# small.txt 一行一份：题的源文件、答案文件、至少对几行、要的库（没有就写 -），制表符隔开。第五栏可选，传给程序一个参数。库前面写 -m32 的编成 32 位程序跑，
# -m32 后可写 batch，在作业里启动。再前面写 lang=ru-RU 的，系统语言照它（别的都是 en-US）；写 screen=1024x768 的，给一块这么大的屏。.gz 答案解到各自工作目录，文件名传给题作输入。
set -u
base=${1:?底座的程序} runtime=${2:?运行时文件夹} work=${3:?工作文件夹}
shift 3
case ${SMALL_JOBS:-8} in [1-8]) ;; *) echo "SMALL_JOBS 应为 1 到 8" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work" && work=$(cd "$work" && pwd) || exit 2
# 同一行登两遍的，两份同名同时跑，会互相删家、盖掉程序，时好时坏。先查，不跑
twice=$(grep -v '^#' "$here/small.txt" | awk -F'\t' 'NF { k = $1 "\t" $2 "\t" $4 "\t" $5; if (n[k]++ == 1) print k }')
[ -z "$twice" ] || { printf '题单里登了两遍：\n%s\n' "$twice" >&2; exit 2; }
# 点名的题题单里没有的（写错后缀、漏了文件夹），也先查、不跑，不然少跑了几题看不出来
missing=$(for asked in "$@"; do awk -F'\t' -v asked="$asked" '$1 == asked { found = 1; exit } END { exit !found }' "$here/small.txt" || printf ' %s' "$asked"; done)
[ -z "$missing" ] || { echo "题单里没有：$missing" >&2; exit 2; }
ntdll="$runtime/lib/wine/x86_64-windows/ntdll.dll"
# ADR 0320：这个变量优先于 KEAINIE_HOME，不能让题或收尾碰到外面的环境。
unset KEAINIE_BASE_HOME
unset KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$runtime" KEAINIE_BASE_LANG=en-US
export KEAINIE_D3D12_SHADER_STORE= # 不写进用户的着色器文件夹

# 每份题要一个自己的底座文件夹，头一回开门在里面摆登记项的种子和各个 dll 的映像，一份五十来 MB，一百多份就是 6 GB。
# 先拿一个空程序备好一份，每份题用它的 APFS 克隆（盘上不多占），跑完就删，留着的只有答案和报错
# 上一回收尾失败的家可能还在使用，另开目录，不复用、不删除。
homes=$(mktemp -d "$work/h.XXXXXXXX") || exit 2
# 两轮共用输出目录时，先跑完的一轮会删掉另一轮还在写的 print.raw。
# 程序、原始输出、对答和分数都在本轮目录里，计分只读自己的文件。
dest=$work
work=$(mktemp -d "$dest/run.XXXXXXXX") || exit 2
warm="$homes/warm"
mkdir "$warm" || exit 2
echo 'int main(void) { return 0; }' > "$work/nothing.c"
for bits in x86_64 i686; do
    if ! "$bits-w64-mingw32-gcc" -static -o "$work/nothing-$bits.exe" "$work/nothing.c" -lws2_32 -luser32 -lole32 ||
        ! (cd "$warm" && KEAINIE_HOME="$warm" timeout --foreground -k 5 "${SMALL_SECONDS:-75}" "$base" --ntdll-start "$ntdll" "$work/nothing-$bits.exe" < /dev/null > "$work/nothing.err" 2>&1); then
        echo "空程序都跑不起来：$(tail -1 "$work/nothing.err")"; exit 2
    fi
done

one() { # 源文件 答案 底 库 可选的单个参数
    local answer="$here/$2" args=()
    local name libraries home same compiler=x86_64-w64-mingw32-gcc lang=en-US screen=
    name=${1%.cpp} name=$(printf '%s' "${name%.c}" | tr / -)
    if [ "$4" = - ]; then libraries=(); else read -ra libraries <<< "$4"; fi
    case ${libraries[0]:-} in lang=*) lang=${libraries[0]#lang=} name+=-$lang libraries=("${libraries[@]:1}") ;; esac
    # 答案里写着桌面多大的题：screen=1024x768 给一块一样大的屏
    case ${libraries[0]:-} in screen=*) screen=${libraries[0]#screen=} libraries=("${libraries[@]:1}") ;; esac
    if [ "${libraries[0]:-}" = -m32 ]; then name+=-32 compiler=i686-w64-mingw32-gcc libraries=("${libraries[@]:1}"); fi
    # 真 Windows joblimits、jobcpu 的宿主已经给程序分配了外层作业。
    unset KEAINIE_BASE_BATCH
    if [ "${libraries[0]:-}" = batch ]; then export KEAINIE_BASE_BATCH=1; libraries=("${libraries[@]:1}"); fi
    # 同一份题换几种编法各跑一遍的，后面几份名字后头加上编法：同时跑，用同一个名字会互相删文件夹、盖掉程序
    case " ${libraries[*]-} " in *" -Wl,"* | *" -D"*) name+=$(printf '%s' " ${libraries[*]}" | tr -c 'A-Za-z0-9\n' -) ;; esac
    case $name:$2 in *-32:*) ;; *-32.*) name+=-to-32 ;; esac # 64 位的另拿 32 位的答案比一遍，也是同时跑
    # 另带参数的题与原题并行，程序、环境和输出都要分开。参数来自清单，不从答案中取。
    if [ -n "$5" ]; then args=("$5"); name+="-$5"; fi
    case $1 in *.cpp) compiler=${compiler%gcc}g++ ;; esac
    if ! "$compiler" -O1 -static -o "$work/$name.exe" "$here/$1" ${libraries[@]+"${libraries[@]}"} 2> "$work/$name.build"; then
        printf '%s\t编不过\t%s\n' "$1" "$3"
        return
    fi
    home="$homes/home-$name"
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
            # layouts 的大表只拿来计分。无参数只预览当前布局，绝不能在这里激活别的布局。
            if [ "$1" != layouts.c ]; then args=(answers.tsv); fi
            ;;
    esac
    # 打印题只列虚拟设备，底座提交入口也拒绝真队列。
    local printing=0 result
    case $1 in print.c | print2d.c) export KEAINIE_BASE_PRINT_TEST=1; printing=1 ;; esac
    # timeout(1) 的 --foreground 只管启动的那个进程。后代继承输出时，管道要等最后一个写端关上，文件不用等。
    # ADR 0320：正常退出也可能留下控制台。只收这道题的环境，停不下来就保留现场、报失败。
    (
        cd "$home" || exit 1
        export KEAINIE_BASE_LANG="$lang" KEAINIE_HOME="$home"
        # 删进回收站、交给 Mac 打开的题只动自己的替身夹，绝不碰真废纸篓、不弹访达（不开窗口时底座自己也拒绝，这里是第二层）
        export KEAINIE_BASE_TRASH_TEST="$home.trash" KEAINIE_BASE_OPEN_TEST=1
        mkdir -p "$home.trash"
        if [ -n "$screen" ]; then export KEAINIE_BASE_TEST_DISPLAYS="$screen"; else unset KEAINIE_BASE_TEST_DISPLAYS; fi
        timeout --foreground -k 5 "${SMALL_SECONDS:-75}" "$base" --ntdll-start "$ntdll" "$work/$name.exe" ${args[@]+"${args[@]}"} < /dev/null > "$work/$name.raw" 2> "$work/$name.err"
        result=$?
        if [ "$printing" = 1 ] && [ "$result" != 0 ]; then
            # 不能让 --stop 的成功掩盖超时或提前退出。保留中断位置，便于复查。
            printf '打印题退出 %s，最后一行 %s\n' "$result" "$(tail -1 "$work/$name.raw")" >> "$work/$name.err"
        fi
        timeout --foreground -k 5 15 "$base" --stop 1 < /dev/null >> "$work/$name.err" 2>&1 || exit 1
        if [ "$result" != 0 ] && { [ "$printing" = 1 ] || [ "${SMALL_STRICT:-0}" = 1 ]; }; then exit 2; fi
        exit 0
    )
    result=$?
    if [ "$result" != 0 ] && [ "$result" != 2 ]; then
        printf '%s\t收尾失败\t%s\n' "$1" "$3"
        return
    fi
    if ! tr -d '\r' < "$work/$name.raw" > "$work/$name.txt" || [ "$result" = 2 ]; then
        printf '%s\t运行失败\t%s\n' "$1" "$3"
        rm -rf "${home:?}"
        return
    fi
    rm -f "$work/$name.raw"
    # 答案里每一行最多数一次：少跑了的、多打了的都不算
    if [ "$1" = wic.c ] || [ "$1" = wic2.c ]; then
        # 两卷只忽略新建位图未初始化的 first，规则见 wic.py。
        same=$(python3 "$here/wic.py" --score "$answer" "$work/$name.txt") || same=0
    elif [ "$1" = print2d.c ]; then
        # 真 Windows 的原卷保留交错次序。和探针一样把每份作业的通知移到末尾，不能排序或跨作业挪。
        awk '
            /^Print2D\/(case|list)\t/ { printf "%s", events; events="" }
            /^Print2D\/status\t/ { events=events $0 ORS; next }
            { print }
            END { printf "%s", events; print "END" }
        ' "$answer" > "$work/$name.expected"
        if cmp -s "$work/$name.expected" "$work/$name.txt"; then same=$(grep -c . "$answer"); else same=0; fi
    elif [ "$1" = winproc.c ] || [ "$1" = captionmore.c ]; then
        # 嵌套回调、恢复上下文和销毁的顺序也在答案里，不能先排序。
        if cmp -s "$answer" "$work/$name.txt"; then same=$(grep -c . "$answer"); else same=0; fi
    else
        same=$(LC_ALL=C comm -12 <(LC_ALL=C sort "$answer") <(LC_ALL=C sort "$work/$name.txt") | grep -c .)
    fi
    # ime.c 的 ready 行含动态窗口号，不折成分数。仍照真机检查代码页、焦点和目标的关系。
    if [ "$1" = ime.c ] && [ -n "$5" ]; then
        awk -v mode="$5" '
            /^ready=[1-9a-f][0-9a-f]* acp=1252 focus=1 target=[1-9a-f][0-9a-f]*$/ {
                if ((substr($1,7) == substr($4,8)) == (mode == "tsf")) ok++
            }
            END {exit ok != 1}
        ' "$work/$name.txt" || same=0
    fi
    rm -rf "${home:?}" "${home:?}.trash"
    printf '%s\t%s\t%s\n' "$1" "$same" "$3"
}

while IFS=$'\t' read -r source answers floor libraries argument; do
    case $source in '' | '#'*) continue ;; esac
    if [ "$#" -gt 0 ]; then
        case " $* " in *" $source "*) ;; *) continue ;; esac
    fi
    while [ "$(jobs -rp | wc -l)" -ge "${SMALL_JOBS:-8}" ]; do sleep 0.1; done # 夜验还要同时跑别的题
    one "$source" "$answers" "$floor" "$libraries" "$argument" &
done < "$here/small.txt" > "$work/scores.tsv"
wait
rm -rf "${warm:?}"
rmdir "$homes" 2>/dev/null || :
# 先打开再改名。即使下一轮立刻换掉整张表，本轮仍读刚才打开的这一份。
exec 3< "$work/scores.tsv" || exit 2
mv -f "$work"/* "$dest/" && rmdir "$work" || exit 2
if [ -n "${SMALL_COUNT:-}" ]; then sort <&3; exit 0; fi
lowered=$(git -C "$here" show origin/main:./small.txt 2> /dev/null | awk -F '\t' '
    NF >= 4 { sub(/^screen=[^ ]* /, "", $4); sub(/^batch( |$)/, "", $4); sub(/^-m32 batch( |$)/, "-m32 ", $4); sub(/ $/, "", $4); if ($4 == "") $4 = "-" }
    NR == FNR { if ($1 !~ /^#/ && NF >= 3) was[$2, $4, $5] = $3; next }
    (($2, $4, $5) in was) && $3 + 0 < was[$2, $4, $5] + 0 { printf "  %s（%s，main 上 %s）", $2, $3, was[$2, $4, $5] }' - "$here/small.txt")
[ -n "${SMALL_LOWER:-}" ] && lowered=
[ -n "$lowered" ] && echo "小题的底改低了：$lowered"
awk -F '\t' -v lowered="${lowered:+1}" '
    { all++; same += $2 }
    $2 == "编不过" || $2 == "运行失败" || $2 == "收尾失败" || $2 + 0 < $3 + 0 { worse = worse "  " $1 "（" $2 "，上回 " $3 "）" }
    $2 + 0 > $3 + 0 { better = better "  " $1 "（" $2 "，上回 " $3 "）" }
    END { print "小题 " all + 0 " 份，一样 " same + 0 " 行" (worse ? "；退步：" worse : "，没有退步") (better ? "；多对了，把 small.txt 的数改上去：" better : ""); exit worse != "" || lowered != "" || !all }
' <&3
