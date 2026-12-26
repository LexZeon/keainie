#!/bin/bash
# 几路人同时用一台机器时排队。两种活：
#   turns.sh build <命令…>   编译、跑整份测试：同时最多 KEAINIE_TURNS_BUILDS 个（缺省 6），有人独占时先等
#   turns.sh alone <命令…>   量快慢、跑大软件验收：一次只许一个，先等正在编的编完（最多 KEAINIE_TURNS_WAIT 秒，缺省 240）
# 排队记在 KEAINIE_TURNS（缺省 $TMPDIR/keainie-turns-<uid>）里：alone 里写着独占的进程号，builds/<几> 里写着在编的进程号。
# 主人没了的号自动收回；独占的放开以后隔 4 秒才许下一个占，不然排着的编译永远轮不上。套在另一个 alone 里的直接跑。
# 磁盘剩不到 KEAINIE_TURNS_DISK GB（缺省 5）时不编，退出 9。
set -u
kind=${1:-}; [ $# -ge 2 ] || { sed -n '2,4p' "$0"; exit 2; }
shift
A=${KEAINIE_TURNS:-${TMPDIR:-/tmp}/keainie-turns-$(id -u)}
mkdir -p "$A/builds" || exit 1
holder() { cat "$A/alone" 2>/dev/null; }
alive() { [ -n "$1" ] && kill -0 "$1" 2>/dev/null; }
# 跑命令；收到停止信号就转给它，等它停了才放号（bash 自己要等前头的命令完了才理信号）
run() {
    "$@" <&0 &
    child=$!
    trap 'kill "$child" 2>/dev/null; wait "$child" 2>/dev/null; exit 143' INT TERM
    wait "$child"
}

case $kind in
build)
    [ -n "${KEAINIE_TURNS_BY:-}" ] && [ "$(holder)" = "$KEAINIE_TURNS_BY" ] && { "$@"; exit; }
    left=$(df -g "$A" | awk 'END { print $4 }')
    [ "$left" -ge "${KEAINIE_TURNS_DISK:-5}" ] || { echo "磁盘只剩 ${left} GB，先不编" >&2; exit 9; }
    while :; do
        if alive "$(holder)"; then sleep 1; continue; fi
        for i in $(seq 1 "${KEAINIE_TURNS_BUILDS:-6}"); do
            if (set -C; echo $$ >"$A/builds/$i") 2>/dev/null; then
                mine=$A/builds/$i
                trap 'rm -f "$mine"' EXIT
                trap 'exit 143' INT TERM
                run "$@"
                exit
            fi
            by=$(cat "$A/builds/$i" 2>/dev/null)
            [ -n "$by" ] && ! alive "$by" && rm -f "$A/builds/$i"
        done
        sleep 1
    done
    ;;
alone)
    [ -n "${KEAINIE_TURNS_BY:-}" ] && [ "$(holder)" = "$KEAINIE_TURNS_BY" ] && { "$@"; exit; }
    trap '[ "$(holder)" = $$ ] && { touch "$A/last"; rm -f "$A/alone"; }' EXIT
    trap 'exit 143' INT TERM
    said=
    while :; do
        if [ $(($(date +%s) - $(stat -f %m "$A/last" 2>/dev/null || echo 0))) -lt 5 ]; then sleep 0.5; continue; fi
        (set -C; echo $$ >"$A/alone") 2>/dev/null && break
        by=$(holder)
        if [ -n "$by" ] && ! alive "$by"; then touch "$A/last"; rm -f "$A/alone"; continue; fi
        [ -n "$said" ] || { said=1; echo "排在 $by 后面，$(date +%T)"; }
        sleep 1
    done
    export KEAINIE_TURNS_BY=$$
    for _ in $(seq 1 $((${KEAINIE_TURNS_WAIT:-240} * 2))); do
        busy=0
        for f in "$A"/builds/*; do [ -f "$f" ] && alive "$(cat "$f" 2>/dev/null)" && busy=$((busy + 1)); done
        [ "$busy" = 0 ] && break
        sleep 0.5
    done
    echo "还有 $busy 个在编，$(date +%T)，负载 $(sysctl -n vm.loadavg)"
    run "$@"
    ;;
*) sed -n '2,4p' "$0"; exit 2 ;;
esac
