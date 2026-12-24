#!/bin/bash
# SPDX-License-Identifier: MIT
# 照用户的路子开一局真游戏：从环境里启动，套上看门狗，自己过菜单、进关卡，然后听 drive.sh 的；收局时把环境的设置还原，查一遍 GPU。
#   play.sh [选项]… <局的文件夹> <环境> <程序的 Windows 路径> [参数]…       例子见 tools/milestones/M7b.sh
#     --process <样子>     游戏进程的样子（必须，给 pgrep -f；写成 Gam[e].exe 这样，免得认到写着它的命令自己）
#     --title <字>         游戏窗口标题里的字（一个进程有好几扇窗口时认得准；不给就是最大的那扇）
#     --also-stop <样子>   收局时一起停的（游戏经 Steam 起时，Steam 也是这一局开的）。可以给几个；开局前有这样的进程在跑就不开，
#                          开着的时候另外开的、合这个样子的也会被停，所以别在这时候自己再开 Steam
#     --graphics <名字>    这一局环境用哪个图形后端，收局还原
#     --ready <命令>       截着图等：答 0 就是到主菜单、高亮在对的那一项上了（命令里 $SHOT 是截图、$LOG 是交完记录）
#     --press <键码>       到了就按这个键进去，默认 49（空格）。有人在用电脑就不按，等他自己进
#     --inside <命令>      答 0 就是进了关卡（同上，比如 inside.py "$LOG" 5 90）。不给就当一开出来就是
#     --seconds <秒>       最多开多久，默认 900            --settle <秒>  进了关卡先等多久，默认 20
#     --idle <秒>          键鼠多久没动才算没人在用，默认 60  --limit-mb <MB> 编译服务最多占多少，默认 9000
#     --max-gb <GB>        游戏最多占多少内存，默认 20      --swap <文件夹>  换着色器用的（KEAINIE_D3D12_SWAP，见 ab.sh）
#     --free-gb <GB>       磁盘剩得比这少就不开、开着的就收局，默认 2
#     --log-mb <MB>        用户接手以后交完记录最多留多大，默认 500（一小时能写一两 GB）：满了就清空重记，前面的数要先 tell
#     --keainie <命令>     默认用装好的 Keainie.app 里那份
# 局的文件夹要是新的。里面有：submit.log 交完记录、marks.txt 时刻表、play.txt 每一步、guard.txt stall.txt memory.txt 三道保险、截图。
# 进了关卡会放一个 ready；放一个 stop（drive.sh <局> stop）就收局；放一个 keep 是用户接手玩了，不按时间收，
# 游戏没了、键鼠两分钟没动再收尾，几道保险照旧；磁盘不够了只在 play.txt 里说，不关他的游戏。
# 环境原来用哪个图形后端，换以前记在 ~/.keainie/build/game-drive/<环境>.graphics，还原好了才删：机器死了、被 kill -9 的，下一局开以前先还回去。
# 三道保险：guard.sh（内核报映射满了、编译服务太大）、stall.py（有命令 30 秒做不完）、memory.sh（内存）。要显卡的活排队（queue.sh）。
# 退出码：0 进了关卡、收得干净；1 没进去、游戏自己没了、被哪道保险停了、磁盘不够提前收了、或者收完有毛病（都写在 play.txt 里）；2 用法不对；
# 3 现在不能开（已经开着、GPU 坏着、磁盘不够、上一局换的图形还原不了）；75 显卡一直被占着。
set -u
here=$(cd "$(dirname "$0")" && pwd)
health=$here/../gpu-health
usage() { sed -n '4,18p' "$0" >&2; exit 2; }
if [ -z "${GAME_QUEUED:-}" ]; then # 先排上队，再由 queue.sh 开一遍自己
    export GAME_QUEUED=1
    exec "$health/queue.sh" -- "$0" "$@"
fi
unset GAME_QUEUED

process='' title='' graphics='' ready='' press=49 inside='' seconds=900 settle=20 idle=60 limit=9000 most=20 swap='' free=2 keep_mb=500 also=()
keainie=/Applications/Keainie.app/Contents/Helpers/keainie
while [ $# -gt 0 ]; do
    case $1 in
    --process) process=${2:?}; shift 2 ;;
    --title) title=${2:?}; shift 2 ;;
    --also-stop) also+=("${2:?}"); shift 2 ;;
    --graphics) graphics=${2:?}; shift 2 ;;
    --ready) ready=${2:?}; shift 2 ;;
    --press) press=${2:?}; shift 2 ;;
    --inside) inside=${2:?}; shift 2 ;;
    --seconds) seconds=${2:?}; shift 2 ;;
    --settle) settle=${2:?}; shift 2 ;;
    --idle) idle=${2:?}; shift 2 ;;
    --limit-mb) limit=${2:?}; shift 2 ;;
    --max-gb) most=${2:?}; shift 2 ;;
    --swap) swap=${2:?}; shift 2 ;;
    --free-gb) free=${2:?}; shift 2 ;;
    --log-mb) keep_mb=${2:?}; shift 2 ;;
    --keainie) keainie=${2:?}; shift 2 ;;
    --*) usage ;;
    *) break ;;
    esac
done
[ $# -ge 3 ] && [ -n "$process" ] || usage
for number in "$press" "$seconds" "$settle" "$idle" "$limit" "$most" "$free" "$keep_mb"; do
    case $number in *[!0-9]*) echo "「${number}」要是个整数" >&2; exit 2 ;; esac
done
round=$1 environment=$2
shift 2
tools=${GAME_TOOLS:-$here/../../target/game-drive}
[ -n "${GAME_TOOLS:-}" ] || "$here/build.sh" "$tools" || exit 2
check=$here/../../target/gpu-health/check
[ -x "$check" ] || "$health/build.sh" > /dev/null || exit 2

for pattern in "$process" ${also[@]+"${also[@]}"}; do
    if printf '%s' "$pattern" | grep -qE -- "$pattern"; then echo "样子「${pattern}」会认到写着它的命令自己，写成 Gam[e].exe 这样" >&2; exit 2; fi
    if pgrep -f -- "$pattern" > /dev/null; then echo "已经有「${pattern}」在跑，不开：分不清哪个是这一局的" >&2; exit 3; fi
done
if ps -axo stat=,command= | awk '$1 ~ /^(Z|U.*E)/ && /\.exe/ { found = 1 } END { exit !found }'; then
    echo "有收不掉的旧 Windows 程序，占着内存和 GPU；先重启机器" >&2
    exit 3
fi
"$check" > /dev/null || { echo "GPU 这会儿是坏的（${check}），不开；多半要重启" >&2; exit 3; }
[ ! -e "$round/log" ] || { echo "$round 里已经有一局了，换个新的文件夹" >&2; exit 2; }
mkdir -p "$round" || exit 2
room() { df -Pm "$round" | awk 'END { print $4 }'; } # 磁盘还剩多少 MB
[ "$(room)" -ge $((free * 1024)) ] || { echo "磁盘只剩 $(room) MB，不开：记录、存档会写不进去" >&2; exit 3; }
"$here/drive.sh" "$round" attach "$process" "$title" "$(cd "$round" && pwd)/submit.log" || exit 2
round=$(cd "$round" && pwd)
log=$round/submit.log marks=$round/marks.txt
[ -z "$swap" ] || printf '%s\n' "$swap" > "$round/swap"
say() { echo "$(date +%T) $*" | tee -a "$round/play.txt"; }
game() { pgrep -f -- "$process" | sed -n 1p; }
mark() { echo "$("$tools/desk" now) $1" >> "$marks"; }

setting() { # 环境现在用哪个图形后端
    "$keainie" env list --json | python3 -I -c 'import json, sys
print(next((e["graphics"] for e in json.load(sys.stdin)["envs"] if e["name"] == sys.argv[1]), ""))' "$environment"
}
before=$(setting)
[ -n "$before" ] || { echo "没有环境 ${environment}" >&2; exit 2; }
owed=${KEAINIE_HOME:-$HOME/.keainie}/build/game-drive/$environment.graphics # 换了还没还原的：「原来的 换成的」
restore() { # <原来的>：环境里的程序要都退了才改得了设置，等一会儿。还原好了才把欠账划掉
    for _ in 1 2 3 4 5 6; do
        [ "$(setting)" != "$1" ] || break
        "$keainie" env set "$environment" --graphics "$1" > "$round/restore.txt" 2>&1 || sleep 5
    done
    [ "$(setting)" = "$1" ] && rm -f "$owed"
}
if [ -s "$owed" ]; then # 上一局没走到收局。停在那一局换上的后端才还原；已经不是了，就是有人后来自己改过，听他的
    read -r was put < "$owed"
    if [ "$before" = "$put" ]; then
        restore "$was" || { echo "上一局把环境的图形从 $was 换成了 ${put}，没来得及还原，现在也还原不了：$(tail -1 "$round/restore.txt")" >&2; exit 3; }
        say "上一局没来得及还原环境的图形，先从 $put 还原成 $was"
        before=$was
    else
        rm -f "$owed"
    fi
fi

guard='' stall='' memory='' entered=0 spoiled=0
ours() { # 这一局的进程：游戏，和说好一起停的
    local pattern
    for pattern in "$process" ${also[@]+"${also[@]}"}; do pgrep -f -- "$pattern"; done | sort -un
}
# shellcheck disable=SC2329 # finish 会叫它
sweep() { # 看门狗自己先没了、或者没停干净的，照样子补停。它们多半在另外的会话里（Wine 起的），发给整组进程的信号到不了
    local how pid
    for how in TERM KILL; do
        [ -n "$(ours)" ] || return 0
        say "还有没停掉的，补停（${how}）：$(ours | tr '\n' ' ')"
        for pid in $(ours); do kill "-$how" "$pid" 2> /dev/null; done
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            [ -n "$(ours)" ] || return 0
            sleep 1
        done
    done
    say "停不掉：$(ours | tr '\n' ' ')"
    return 1
}
# shellcheck disable=SC2329 # 下面的 trap 会叫它
finish() {
    # 先不理信号，再拆 EXIT：整组收到信号时 queue.sh 还会再转来一个，落在中间就直接退了，局没人收
    trap '' TERM INT HUP PIPE
    trap - EXIT
    local code=0 pid
    [ ! -s "$marks" ] || mark 完
    if [ -n "$guard" ]; then
        # 停的是看门狗里头那条命令：看门狗自己接着停别的、等系统收回、再查 GPU。停看门狗的话游戏就没人管了
        # 刚起的时候它还没写里头那条的进程号，等它写；一直不写就是它自己卡住了，不等它，后面自己停
        for _ in $(seq 1 60); do
            [ ! -s "$round/job" ] && kill -0 "$guard" 2> /dev/null || break
            sleep 0.5
        done
        pid=$(cat "$round/job" 2> /dev/null)
        kill "${pid:-$guard}" 2> /dev/null
        wait "$guard"
        code=$?
        grep "停的原因\|停完\|没收回\|没查" "$round/guard.txt" | while read -r line; do say "看门狗：$line"; done
        [ "$code" = 0 ] || { say "看门狗答 $code"; code=1; }
    fi
    for pid in "$stall" "$memory"; do [ -z "$pid" ] || kill "$pid" 2> /dev/null; done
    if [ -n "$guard" ]; then
        sweep || code=1
        if ! grep -q "停完查 GPU\|没查 GPU" "$round/guard.txt"; then # 看门狗没走到这一步
            if "$check" > "$round/check.txt" 2>&1; then say "停完查 GPU：好"; else code=1; say "停完查 GPU：坏，见 $round/check.txt"; fi
        fi
    fi
    [ ! -s "$round/stall.txt" ] || { code=1; say "有命令做不完：$(sed -n 1p "$round/stall.txt")"; }
    ! grep -q "停掉它" "$round/memory.txt" 2> /dev/null || { code=1; say "是内存保险停的游戏：$(grep "停掉它" "$round/memory.txt" | tail -1)"; }
    [ ! -s "$round/memory.txt" ] || say "内存最多 $(awk '$2 == "进程" { gb = $4 / ($5 == "GB" ? 1 : $5 == "MB" ? 1024 : 1048576); if (gb > most) most = gb } END { printf "%.1f", most }' "$round/memory.txt") GB"
    if [ -n "$graphics" ] && [ "$graphics" != "$before" ]; then
        if restore "$before"; then say "环境的图形还原成 $before"; else code=1; say "环境的图形没还原，原来是 ${before}：$(tail -1 "$round/restore.txt")"; fi
    fi
    [ ! -e "$round/keep" ] || say "交完记录留了 $(($(stat -f %z "$log" 2> /dev/null || echo 0) / 1048576)) MB：$log"
    [ "$entered" = 1 ] && [ "$spoiled" = 0 ] || code=1
    exit "$code"
}
trap finish EXIT
trap 'trap "" TERM INT HUP; say "被叫停"; exit 1' TERM INT HUP

if [ -n "$graphics" ] && [ "$graphics" != "$before" ]; then
    # 先记下原来的再换：这中间机器死了，下一局也还得回去
    { mkdir -p "${owed%/*}" && printf '%s %s\n' "$before" "$graphics" > "$owed"; } || { say "记不下环境原来的图形，不换"; exit 1; }
    say "环境的图形从 $before 换成 ${graphics}，收局还原"
    "$keainie" env set "$environment" --graphics "$graphics" > "$round/set.txt" 2>&1 || { say "换不了图形后端：$(tail -1 "$round/set.txt")"; exit 1; }
fi
if [ -e "$round/stop" ]; then say "还没开就叫收局了"; exit 1; fi
: > "$log"
[ -z "$swap" ] || export KEAINIE_D3D12_SWAP=$swap
python3 -I "$health/stall.py" "$log" 30 "$process" > "$round/stall.txt" 2>&1 &
stall=$!
stops=(--also-stop "$process")
for pattern in ${also[@]+"${also[@]}"}; do stops+=(--also-stop "$pattern"); done
start=$(date +%s)
# shellcheck disable=SC2016 # 里头那层 bash 自己展开
KEAINIE_D3D12_SUBMIT_LOG=$log KEAINIE_D3D12_HANG_SECONDS=${KEAINIE_D3D12_HANG_SECONDS:-8} "$health/guard.sh" --seconds 86400 --limit-mb "$limit" \
    --check "$check" "${stops[@]}" -- bash -c 'echo $$ > "$0/job"; exec "$@"' "$round" "$keainie" run "$environment" "$@" > "$round/guard.txt" 2>&1 &
guard=$!
say "开了，等游戏的进程和第一帧"

late() { [ ! -e "$round/keep" ] && [ $(($(date +%s) - start)) -ge "$seconds" ]; }
still() { # 这一局还开着；没了就说为什么
    local left
    # 先看游戏在不在：崩了以后才叫的收局，不能算收得干净
    if [ "${1:-}" = game ] && [ -z "$(game)" ]; then
        say "游戏没了"
        [ -e "$round/keep" ] || spoiled=1 # 用户接手的，是他自己退的；是哪道保险停的，收局时会看
        return 1
    fi
    if [ -e "$round/stop" ]; then say "叫收局"; return 1; fi
    if late; then say "到 $seconds 秒了"; return 1; fi
    if ! kill -0 "$guard" 2> /dev/null; then
        say "看门狗停了这一局"
        [ -e "$round/keep" ] || spoiled=1
        return 1
    fi
    left=$(room)
    if [ -e "$round/keep" ]; then # 用户在玩：不替他关游戏，只管住我们自己写的
        if [ "$(stat -f %z "$log" 2> /dev/null || echo 0)" -ge $((keep_mb * 1048576)) ]; then
            : > "$log" # 库是接着尾巴写的（fopen "a"），清空以后从头长；stall.py 认得出来
            say "交完记录满 $keep_mb MB，清空重记"
        fi
        if [ "$left" -lt $((free * 1024)) ] && [ -z "$warned" ]; then
            warned=1
            say "磁盘只剩 $left MB，游戏存档可能写不进去，请腾一点地方"
        fi
    elif [ "$left" -lt $((free * 1024)) ]; then
        say "磁盘只剩 $left MB，收局"
        spoiled=1
        return 1
    fi
}
warned=''
picture() { # <名>
    local window
    window=$("$tools/desk" window "$(game)" "$title" | cut -d' ' -f1)
    [ -n "$window" ] && screencapture -x -o -l "$window" "$round/$1.png"
}
ask() { # <命令> <截图名>：截一张，拿命令问
    picture "$2" && SHOT=$round/$2.png LOG=$log bash -c "$1" >> "$round/asked.txt" 2>&1
}
until [ -n "$(game)" ] && [ -s "$log" ]; do still || exit 1; sleep 2; done
"$here/memory.sh" "$process" "$round/memory.txt" "$most" &
memory=$!
if [ -n "$ready" ]; then
    until ask "$ready" menu; do still game || exit 1; sleep 5; done
    say "到主菜单了"
    if [ "$("$tools/desk" idle | cut -d' ' -f1)" -lt "$idle" ]; then
        say "有人在用电脑，不按，等他自己进"
    else
        "$tools/act" "$(game)" "k$press@0+80" || say "有人在用电脑，没按成，等他自己进"
    fi
fi
if [ -n "$inside" ]; then
    until ask "$inside" inside; do still game || exit 1; sleep 5; done
fi
sleep "$settle"
still game || exit 1
entered=1
mark 加载
: > "$round/ready"
say "进关卡了，听 drive.sh 的"
while still game; do sleep 2; done
if [ -e "$round/keep" ]; then # 用户刚自己玩完：别在他还在用电脑的时候停 Steam、改设置
    until [ "$("$tools/desk" idle | cut -d' ' -f1)" -ge 120 ]; do sleep 5; done
fi
exit 0
