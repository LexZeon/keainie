#!/bin/bash
# SPDX-License-Identifier: MIT
# 边打边来回换两种（或几种）跑法，比哪种快：同一局、同一处，换着量几轮，比分两局量准得多（两局的路、画的东西都不一样）。
#   ab.sh [选项]… <局的文件夹> <几轮> <名>=<怎么换>…
# 怎么换：交完记录的控制文件里的一行（base/d3d12/unix/gpu.mm 的 control_frame 上面写着有哪些，比如 'encoders 4'、'tidy 0'、'fresh 1'）；
#         「名=」后面空着就是平常的跑法。
#         或者 @<文件夹>，把里面的 <着色器名字>.metal 换上去（开局时要给 play.sh --swap）。换上去的回不到原来那份（库里只有文件变了才换），
#         所以要换就每一种都是 @<文件夹>、里面的名字都一样：要和原来的比，把原来那份译文也放一个文件夹（shader-corpus 的 translate 写的 .out 去掉头两行）。
#   --seconds <秒>   每回混着打多久，默认 12。时刻表里记 <名>，打完用 frames.py 把同名的合起来比帧率、停顿、显卡每帧忙多久。
#                    只算这一次跑的：同一局里改了着色器再量，名字不用换
#   --passes <几帧>  不打，站着量每一趟的显卡时间（控制文件的 passes），用 gpu-health/passes.py 比哪一趟省了
#   --warm <秒>      先每种各打这么久、不算数：换上去的着色器头一回用要编
#   例：ab.sh <局> 4 'one=encoders 1' 'many=encoders 4'          ab.sh --passes 30 --warm 15 <局> 5 old=@old new=@new
# 混着打用的是 drive.sh 的 mix，它认的环境变量（GAME_EXTRA 换着出招……）这里都管用。完了、或者半路停下，控制文件都清空，回到平常的跑法；
# 换过着色器的，这一局往后都带着最后换上的那份，要平常的得重开一局。
# 退出码：0 量完了；1 半路停了（有人在用电脑、游戏没了），或者哪一种有几轮没画面（说得出是哪种）；2 用法不对。
set -u
usage() { sed -n '4,13p' "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
seconds=12 passes=0 warm=0
while [ $# -gt 0 ]; do
    case $1 in
    --seconds) seconds=${2:?}; shift 2 ;;
    --passes) passes=${2:?}; shift 2 ;;
    --warm) warm=${2:?}; shift 2 ;;
    --*) usage ;;
    *) break ;;
    esac
done
[ $# -ge 3 ] || usage
round=$1 turns=$2
shift 2
for number in "$seconds" "$passes" "$warm" "$turns"; do case $number in '' | *[!0-9]*) usage ;; esac; done
log=$(cat "$round/log") || exit 2
[ -s "$log" ] || { echo "这一局没有交完记录，换不了" >&2; exit 2; }
names=() swapping=0 first=''
for one in "$@"; do
    case $one in
    [!=]*=@*)
        [ -s "$round/swap" ] || { echo "这一局没开换着色器（play.sh --swap）" >&2; exit 2; }
        ls "${one#*=@}"/*.metal > /dev/null 2>&1 || { echo "${one#*=@} 里没有 .metal" >&2; exit 2; }
        swapping=$((swapping + 1))
        [ -n "$first" ] || first=${one#*=@}
        odd=$(comm -3 <(cd "$first" && ls -- *.metal) <(cd "${one#*=@}" && ls -- *.metal) | tr -d '\t' | tr '\n' ' ')
        [ -z "$odd" ] || { echo "$first 和 ${one#*=@} 里的着色器不一样多，多出来的会留到另一边去：$odd" >&2; exit 2; }
        ;;
    [!=]*=*) ;;
    *) usage ;;
    esac
    case ${one%%=*} in *[!A-Za-z0-9_-]*) echo "名字只能用字母、数字、_、-：${one%%=*}" >&2; exit 2 ;; esac
    names+=("${one%%=*}")
done
if [ "$swapping" != 0 ] && [ "$swapping" != $# ]; then
    echo "换上去的着色器回不到原来那份，不能和别的跑法混着比：每一种都给 @<文件夹>，原来那份译文也放一个" >&2
    exit 2
fi
[ "$swapping" != 0 ] || [ ! -s "$round/swapped" ] || echo "注意：这一局换过着色器，现在带着的是 $(cat "$round/swapped") 那份，不是平常的"
control() { # 一次写好再换上去：库里每帧看一眼，别让它读到半份
    printf '%s\n' "$@" > "$log.ctl.new" && mv "$log.ctl.new" "$log.ctl"
}
finish() {
    control ""
    [ "$swapping" = 0 ] || [ ! -s "$round/swapped" ] || echo "这一局往后留着 $(cat "$round/swapped") 那份着色器，要平常的得重开一局"
}
trap finish EXIT
# 放后台跑再等：前台跑着时 bash 要等它完才理信号，光标还会一直动
drive() { "$here/drive.sh" "$round" "$@" & wait $!; }
trap 'for one in $(jobs -pr); do kill "$one" 2> /dev/null; done; wait; exit 1' INT TERM HUP
line='' # 现在这种跑法在控制文件里的那一行
switch() { # <名=怎么换>
    local how=${1#*=} folder file
    line=''
    case $how in
    @*)
        folder=$(cat "$round/swap")
        printf '%s\n' "${1%%=*}" > "$round/swapped"
        for file in "${how#@}"/*.metal; do
            cp "$file" "$folder/.new" && mv "$folder/.new" "$folder/${file##*/}" || exit 1
        done
        ;;
    *) line=$how ;;
    esac
    control "$line"
    sleep 1.2
}
before=$(cat "$round/marks.txt" 2> /dev/null | wc -l) # 时刻表一直往后接，这以后的才是这一次的
if [ "$warm" -gt 0 ]; then
    for one in "$@"; do
        switch "$one"
        drive mix "warm-${one%%=*}" "$warm" 热 || exit 1
    done
fi
if [ "$passes" = 0 ]; then
    for turn in $(seq 1 "$turns"); do
        for one in "$@"; do
            switch "$one"
            drive mix "${one%%=*}-$turn" "$seconds" "${one%%=*}" || exit 1
        done
    done
    tail -n "+$((before + 1))" "$round/marks.txt" > "$round/marks-ab.txt"
    python3 -I "$here/../gpu-health/frames.py" "$log" "$round/marks-ab.txt" > "$round/frames.txt" 2>&1 || { tail -1 "$round/frames.txt" >&2; exit 1; }
    status=0
    for name in "${names[@]}"; do
        # 只有一轮的没有「合起来」那一行，打它自己的
        if [ "$turns" -gt 1 ]; then grep "^合起来 ${name}：" "$round/frames.txt"; else grep -A 3 "^${name}：" "$round/frames.txt"; fi
        awk -v part="${name}：" '/^[^ ]/ { on = index($0, part) == 1 } on && /停顿/ { sub(/（.*/, ""); print "   " $0 }' "$round/frames.txt"
        # 不到 5 帧的一段 frames.py 不算：换上去以后画面停了、卡在加载画面
        got=$(grep -c "^${name}：" "$round/frames.txt")
        [ "$got" -ge "$turns" ] || { echo "${name}：$turns 轮里只有 $got 轮有画面，比不了" >&2; status=1; }
    done
    exit $status
fi
out=$round/ab-$(date +%H%M%S)
mkdir "$out" || exit 1
for turn in $(seq 1 "$turns"); do
    for one in "$@"; do
        switch "$one"
        from=$(stat -f %z "$log.times" 2> /dev/null || echo 0)
        control "$line" "passes $passes"
        for _ in $(seq 1 100); do # 等它记够
            sleep 0.2
            tail -c "+$((from + 1))" "$log.times" 2> /dev/null > "$out/${one%%=*}.$turn.times"
            [ "$(grep -c '^帧' "$out/${one%%=*}.$turn.times")" -lt "$passes" ] || break
        done
        [ "$(grep -c '^帧' "$out/${one%%=*}.$turn.times")" -ge "$passes" ] || { echo "20 秒没记够 $passes 帧，游戏还在画吗" >&2; exit 1; }
    done
done
python3 -I "$here/../gpu-health/passes.py" compare "$out" "${names[@]}"
