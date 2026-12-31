#!/bin/bash
# SPDX-License-Identifier: MIT
# 没人在用电脑时才跑一条命令：键盘鼠标停够 IDLE_NEED 秒（缺省 300）才开始；跑着的时候有人来动，马上停掉它和它的孩子。
# 键鼠正连着另一台电脑（UltraLinking 这类互联软件会在系统里登记一句 another computer）也算有人在用：人就坐在这儿，只是手在那台上。
# 会开真窗口的测试都套它（M2～M7 的脚本自己带上了）：窗口会抢前台，2026-12-25 有人正打着字，字就进了测试窗口。
#
#   tools/milestones/idle.sh <命令…>
#   IDLE_NEED=0 tools/milestones/idle.sh <命令…>     现在就跑，有人动也不停（自己坐在前面看的时候）
#
# 退出码照命令的；IDLE_WAIT 秒（缺省 3600）里一直有人在用，没跑，75；跑到一半有人来，停掉了，76。
# 往系统入口发真键鼠的（M7b、tools/game-drive）别套：它自己发的也算有人在动。
set -u
[ $# -gt 0 ] || { echo "用法：idle.sh <命令…>" >&2; exit 2; }
need=${IDLE_NEED:-300}; longest=${IDLE_WAIT:-3600}
# 外面已经套过一道的不用再等、再看
[ -z "${IDLE_HELD:-}" ] && [ "$need" -gt 0 ] || exec "$@"
export IDLE_HELD=1
here=$(cd "$(dirname "$0")" && pwd)
# IDLE_SAYS：换一个问法（idle-test.sh 用假的）
says=${IDLE_SAYS:-}
if [ -z "$says" ]; then
    says=${TMPDIR:-/tmp}/keainie-idle-$(id -u)
    if [ ! -x "$says" ] || [ "$here/idle.c" -nt "$says" ]; then
        clang -O2 -o "$says.$$" "$here/idle.c" -framework ApplicationServices && mv "$says.$$" "$says" || exit 2
    fi
fi
links=${IDLE_LINKS:-pmset -g assertions}
quiet() {
    local seconds
    # shellcheck disable=SC2086 # 命令带着参数
    if $links 2>/dev/null | grep -qi 'another computer'; then echo 0; return; fi
    seconds=$("$says")
    # 问不出来就当有人在用：宁可不跑
    case $seconds in '' | *[!0-9]*) echo 0 ;; *) echo "$seconds" ;; esac
}
tree() {
    local child
    for child in $(pgrep -P "$1"); do tree "$child"; done
    echo "$1"
}
stop() { # 先客气，两秒后不客气。名单先记下来：父进程没了，孩子就找不到了
    local all one
    all=$(tree "$job")
    for one in $all; do kill "$one" 2>/dev/null; done
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        sleep 0.2
        kill -0 "$job" 2>/dev/null || break
    done
    for one in $all; do kill -9 "$one" 2>/dev/null; done
}
began=$SECONDS told=
while now=$(quiet); [ "$now" -lt "$need" ]; do
    [ $((SECONDS - began)) -lt "$longest" ] || { echo "一直有人在用电脑，等了 ${longest} 秒，没跑：$*" >&2; exit 75; }
    [ -n "$told" ] || { echo "有人在用电脑：键盘鼠标停够 ${need} 秒再开窗口（IDLE_NEED=0 现在就跑）" >&2; told=1; }
    sleep "${IDLE_STEP:-5}"
done
"$@" &
job=$!
trap 'stop; exit 143' INT TERM
last=$now
while kill -0 "$job" 2>/dev/null; do
    sleep "${IDLE_STEP:-1}"
    now=$(quiet)
    # 没人动，这个数只会越来越大；变小了就是有人动过
    if [ "$now" -lt "$last" ]; then
        echo "有人来用电脑了，停掉：$*" >&2
        stop
        wait "$job" 2>/dev/null
        exit 76
    fi
    last=$now
done
wait "$job"
