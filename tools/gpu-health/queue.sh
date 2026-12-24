#!/bin/bash
# SPDX-License-Identifier: MIT
# 要用显卡的活排队跑：同一时刻只有一个。比对、量快慢、开真游戏挤在一起，数不能信，还容易把整机的 GPU 弄坏。
#   queue.sh [--busy <pgrep -f 的样子>]… [--wait <最多等几秒，默认 1500>] -- <命令…>
# --busy：有这样的进程在跑也等（比如用户自己开着的游戏）。锁是一个文件夹（GPU_LOCK，默认 $TMPDIR 下的 keainie-gpu.lock），里面记着谁拿着；
# 拿着它的进程已经没了的，直接接过来。退出码是命令自己的；等不到是 75，什么都没跑。停掉它（TERM）时，跑着的命令也收到；还在排队的直接不排了，答 143。
set -u
busy=() most=1500
while [ $# -gt 0 ]; do
    case $1 in
    --busy) busy+=("${2:?}"); shift 2 ;;
    --wait) most=${2:?}; shift 2 ;;
    --) shift; break ;;
    *) sed -n '4p' "$0" >&2; exit 2 ;;
    esac
done
[ $# -gt 0 ] || { sed -n '4p' "$0" >&2; exit 2; }
lock=${GPU_LOCK:-${TMPDIR:-/tmp}/keainie-gpu.lock}

taken() {
    local pattern owner
    for pattern in ${busy[@]+"${busy[@]}"}; do pgrep -f -- "$pattern" > /dev/null && return 0; done
    mkdir "$lock" 2> /dev/null && { got=1; echo $$ > "$lock/owner"; return 1; }
    owner=$(cat "$lock/owner" 2> /dev/null)
    # 刚建好、还没写上是谁的，下一趟再看
    if [ -n "$owner" ] && ! kill -0 "$owner" 2> /dev/null; then
        echo "拿着锁的进程 $owner 已经没了，接过来" >&2
        rm -f "$lock/owner"
        rmdir "$lock" 2> /dev/null
    fi
    return 0
}
# 从排队起就接着，免得刚拿到锁、刚把命令开起来的那一下被停掉，锁或者命令留在那没人管
called='' job='' got=''
trap 'called=1; [ -z "$job" ] || kill -TERM "$job" 2> /dev/null' TERM INT HUP
waited=0
while [ -z "$called" ] && taken; do
    [ "$waited" -lt "$most" ] || { echo "等了 $waited 秒显卡还被占着，没跑" >&2; exit 75; }
    sleep 2
    waited=$((waited + 2))
done
[ -n "$got" ] || exit 143 # 没排到就叫停了
trap 'rm -f "$lock/owner"; rmdir "$lock" 2> /dev/null' EXIT
[ -z "$called" ] || exit 143
"$@" <&0 &
job=$!
[ -z "$called" ] || kill -TERM "$job" 2> /dev/null
wait "$job"
code=$?
while kill -0 "$job" 2> /dev/null; do # 收到停的信号，wait 会先回来；等它真的收完
    wait "$job"
    code=$?
done
exit "$code"
