#!/bin/bash
# SPDX-License-Identifier: MIT
# 操控一局已经开着的游戏、截它的图、说这一段流不流畅。一局一个文件夹，play.sh 开的局自己备好；别的办法开的，先 attach 认一下。
#   drive.sh <局> attach <进程的样子> [窗口标题里的字] [交完记录]   样子给 pgrep -f，写成 Gam[e].exe 这样，免得认到写着它的命令自己
#   drive.sh <局> do <名> <段名> <动作>…            发一串动作（写法见 act.swift），记进时刻表，做完截一张
#   drive.sh <局> mix <名> [几秒，默认 30] [段名]    混着打：一直往前跑、镜头快速来回转、连着攻击、隔一会儿跳，中间截五张
#   drive.sh <局> turn <名> <度> <毫秒> [动作]…      先转这么多度（负数往左）、再往前走这么久，走到一半和走完各一张
#   drive.sh <局> around <名>                       原地转一圈，每 60 度一张，拼成一张
#   drive.sh <局> shoot <名> <隔几秒> <几张>         只截图，不发任何东西
#   drive.sh <局> raise                             它不在最前面时点一下露出来的地方，让它到最前面；点过要等 9 秒，免得把自己这一下当成有人在用
#   drive.sh <局> tell [段名]                       帧率、停顿、每帧花在哪（gpu-health/frames.py）；GAME_RIGHT=<画对的那局的文件夹> 时顺便比画的是不是一样多
#   drive.sh <局> keep｜stop                        用户接手玩了，别按时间收；收局（都是给 play.sh 看的）
# 环境变量：GAME_PER_DEGREE  镜头转一度鼠标要挪几个单位（默认 2.84，在一款虚幻 5 的游戏里量的；换游戏先 around 看是不是正好一圈）
#   GAME_SPIN  混着打时每 16 毫秒挪几个单位（默认 20，约每秒 440 度）  GAME_FORWARD、GAME_JUMP 键码（默认 13 是 W、49 是空格）
#   GAME_EXTRA  混着打时另外加的动作，空格分开（比如换着出招：'k3@700+90*12/1500 k56@2500+300*4/4700'）
#   GAME_TOOLS  desk、act 在哪（默认 target/game-drive，没有就现编）
# 截图是 <局>/<名>.png，旁边的 <名>-s.png 是缩小的；拼图要 ffmpeg，没有就只留单张。截图要「屏幕录制」的权限。
# 有人在用电脑就不发（答 1）。半路停掉它（TERM、关终端），按着的键会松开。退出码：0 做了；1 没做成或半路停了，这一段不能拿来量；2 用法不对。
set -u
usage() { sed -n '4,12p' "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 2 ] || usage
round=$1 what=$2
shift 2
tools=${GAME_TOOLS:-$here/../../target/game-drive}
[ -n "${GAME_TOOLS:-}" ] || "$here/build.sh" "$tools" || exit 2

if [ "$what" = attach ]; then
    pattern=${1:?进程的样子}
    if printf '%s' "$pattern" | grep -qE -- "$pattern"; then echo "样子会认到写着它的命令自己，写成 Gam[e].exe 这样" >&2; exit 2; fi
    mkdir -p "$round" || exit 2
    printf '%s\n' "$pattern" > "$round/process"
    printf '%s\n' "${2:-}" > "$round/title"
    printf '%s\n' "${3:-}" > "$round/log"
    exit 0
fi
[ -s "$round/process" ] || { echo "${round} 里没有 process：不是 play.sh 开的局，先 attach" >&2; exit 2; }
round=$(cd "$round" && pwd)
marks=$round/marks.txt

game() { pgrep -f -- "$(cat "$round/process")" | sed -n 1p; }
pid=$(game)
need_game() { [ -n "$pid" ] || { echo "游戏没在跑" >&2; exit 1; }; }
picture() { # <名>：截游戏的窗口，再缩一张小的
    local window
    window=$("$tools/desk" window "$pid" "$(cat "$round/title")" | cut -d' ' -f1)
    [ -n "$window" ] || { echo "没找到它的窗口，没截" >&2; return 1; }
    screencapture -x -o -l "$window" "$round/$1.png" && sips -Z 800 "$round/$1.png" --out "$round/$1-s.png" > /dev/null
}
sheet() { # <名> <图名>…：几张小的拼成一张 <名>-all.png，两列
    local out=$round/$1-all.png frames one i=0
    shift
    command -v ffmpeg > /dev/null || { echo "没有 ffmpeg，不拼图"; return 0; }
    frames=$(mktemp -d) || exit 1
    for one in "$@"; do
        ffmpeg -v error -y -i "$round/$one.png" -vf "scale=640:360:force_original_aspect_ratio=decrease,pad=644:364:(ow-iw)/2:(oh-ih)/2:gray,setsar=1,format=rgb24" \
            "$frames/$(printf %03d $i).png" < /dev/null && i=$((i + 1))
    done
    ffmpeg -v error -y -framerate 1 -i "$frames/%03d.png" -vf "tile=2x$(((i + 1) / 2))" -frames:v 1 -update 1 "$out" < /dev/null && echo "$out"
    rm -rf "${frames:?}"
}
called_off() { # act 和截图的都停掉，等 act 把按着的松开。前台跑着它时 bash 要等它完才理信号，被 kill 的又只有这一层，光标、按键就没人管了
    local one
    trap '' TERM INT HUP
    for one in $(jobs -pr); do kill "$one" 2> /dev/null; done
    wait
    exit 1
}
perform() { # <段名> [--for <毫秒>] <进程号> <动作>…：段的头尾记进时刻表
    local part=$1 status
    shift
    trap called_off TERM INT HUP
    "$tools/act" --marks "$marks" "$part" "$@" &
    wait $!
    status=$?
    trap - TERM INT HUP
    return $status
}

case $what in
do)
    [ $# -ge 3 ] || usage
    need_game
    name=$1 part=$2
    shift 2
    perform "$part" "$pid" "$@"
    status=$?
    picture "$name" || status=1
    exit $status
    ;;
mix)
    [ $# -ge 1 ] || usage
    need_game
    name=$1 seconds=${2:-30} part=${3:-$1} spin=${GAME_SPIN:-20}
    case $seconds in '' | *[!0-9]* | 0) usage ;; esac
    ms=$((seconds * 1000)) turns=$((seconds / 6 + 1))
    read -r -a extra <<< "${GAME_EXTRA:-}"
    ( # 截图要把截的时候放在动作中间，间隔照长短分
        for i in 1 2 3 4 5; do
            sleep "$(python3 -c "print($seconds / 6.4)")"
            picture "$name-$i"
        done
    ) &
    camera=$!
    perform "$part" --for "$ms" "$pid" "k${GAME_FORWARD:-13}@0+$ms" "M$spin,0@0+3000*$turns/6000" "M-$spin,0@3000+3000*$turns/6000" \
        "L@300+80*$((ms / 700 + 1))/700" "k${GAME_JUMP:-49}@1500+100*$((ms / 2500 + 1))/2500" ${extra[@]+"${extra[@]}"}
    status=$?
    [ $status = 0 ] || kill "$camera" 2> /dev/null
    wait "$camera" 2> /dev/null
    picture "$name"
    exit $status
    ;;
turn)
    [ $# -ge 3 ] || usage
    need_game
    name=$1 degrees=$2 walk=$3
    shift 3
    case ${degrees#-} in '' | *[!0-9]*) usage ;; esac
    case $walk in '' | *[!0-9]*) usage ;; esac
    step=10
    case $degrees in -*) step=-10 ;; esac
    spin=$(python3 -c "print(max(1, int(abs($degrees) * ${GAME_PER_DEGREE:-2.84} / 10 * 16)))")
    ( # 走到一半截一张
        sleep "$(python3 -c "print(($spin + $walk * 0.5) / 1000 + 0.2)")"
        picture "$name-m"
    ) &
    camera=$!
    perform 走 "$pid" "M$step,0@0+$spin" "k${GAME_FORWARD:-13}@$((spin + 150))+$walk" "$@"
    status=$?
    [ $status = 0 ] || kill "$camera" 2> /dev/null
    wait "$camera" 2> /dev/null
    picture "$name"
    exit $status
    ;;
around)
    [ $# = 1 ] || usage
    need_game
    spin=$(python3 -c "print(int(60 * ${GAME_PER_DEGREE:-2.84} / 10 * 16))")
    names=()
    for i in 1 2 3 4 5 6; do
        perform 转 "$pid" "M10,0@0+$spin" || exit 1
        picture "$1$i" || exit 1
        names+=("$1$i")
    done
    sheet "$1" "${names[@]}"
    ;;
shoot)
    [ $# = 3 ] || usage
    need_game
    names=()
    for i in $(seq 1 "$3"); do
        sleep "$2"
        picture "$1$i" || break
        names+=("$1$i")
    done
    [ ${#names[@]} -gt 0 ] || exit 1
    sheet "$1" "${names[@]}"
    ;;
raise)
    need_game
    [ "$("$tools/desk" front | awk '$1 == "最前面" { print $NF }')" != "$pid" ] || { echo "已经在最前面"; exit 0; }
    [ "$("$tools/desk" idle | cut -d' ' -f1)" -ge 8 ] || { echo "键鼠 8 秒内动过，有人在用电脑（或者是刚才自己挪的鼠标），不点" >&2; exit 1; }
    "$tools/desk" raise "$pid" || exit 1
    sleep 9 # act 看左键 8 秒内动过就不发，分不清是不是我们点的
    ;;
tell)
    log=$(cat "$round/log")
    [ -s "$log" ] || { echo "这一局没有交完记录（KEAINIE_D3D12_SUBMIT_LOG），算不了" >&2; exit 1; }
    right=()
    [ -z "${GAME_RIGHT:-}" ] || right=("$(cat "$GAME_RIGHT/log")" "$GAME_RIGHT/marks.txt")
    python3 -I "$here/../gpu-health/frames.py" "$log" "$marks" ${right[@]+"${right[@]}"} > "$round/frames.txt" 2>&1
    status=$?
    if [ $# -gt 0 ]; then # 只要这一段：它那一行、后面缩进的几行，和合起来的
        awk -v part="$1" 'index($0, part "：") == 1 || index($0, "合起来 " part "：") == 1 { on = 1; print; next } /^    / { if (on) print; next } { on = 0 }' "$round/frames.txt"
    else
        cat "$round/frames.txt"
    fi
    exit $status
    ;;
keep | stop) : > "$round/$what" ;;
*) usage ;;
esac
