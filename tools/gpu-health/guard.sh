#!/bin/bash
# SPDX-License-Identifier: MIT
# 看门狗：跑一个会大批编着色器的命令（游戏、stress），盯着它别把整机的 GPU 弄坏。
#   guard.sh [--seconds 最多跑多久，默认 60] [--limit-mb 新起的编译服务一共占到多少 MB 就停，默认不限]
#            [--also-stop <pkill -f 的样子>]… [--check <check 程序>] -- <命令…>
# 每 2 秒打一行：过了几秒、这个命令开始以后新起的系统着色器编译服务（MTLCompilerService）一共占多少 MB、内核报了几条。
# 内核一报「全机那块 GPU 映射空间满了」（over RLIMIT_AS、retainCPUWireMapping、map block failed）、或者超过 --limit-mb、或者到时间，
# 就停掉这个命令（和 --also-stop 指的、由它带起来的进程）。停完等 5 秒，说还留着哪些新起的编译服务，再跑一遍 check。
# 退出码：0 命令自己退的或者到时间，停完 GPU 是好的；1 内核报了或者停完 GPU 坏了；3 超过 --limit-mb。
# 编译服务是系统的进程，不是我们起的，这里只看不停；留下占几百 MB 的要用户自己在活动监视器里退，或者重启（手册 v5-56）。
set -u
usage() { sed -n '3,5p' "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
seconds=60
limit=0
check="$here/../../target/gpu-health/check"
also=()
while [ $# -gt 0 ]; do
    case $1 in
    --seconds) seconds=${2:?}; shift 2 ;;
    --limit-mb) limit=${2:?}; shift 2 ;;
    --also-stop) also+=("${2:?}"); shift 2 ;;
    --check) check=${2:?}; shift 2 ;;
    --) shift; break ;;
    *) usage ;;
    esac
done
[ $# -gt 0 ] || usage

tmp=$(mktemp -d "${TMPDIR:-/tmp}/gpu-guard.XXXXXX")
before=" $(pgrep -f MTLCompilerService | tr '\n' ' ') "
new_services() {
    local p
    for p in $(pgrep -f MTLCompilerService); do
        case "$before" in *" $p "*) ;; *) echo "$p" ;; esac
    done
}
new_mb() {
    local p r mb=0
    for p in $(new_services); do
        r=$(ps -o rss= -p "$p" 2>/dev/null)
        mb=$((mb + ${r:-0} / 1024))
    done
    echo "$mb"
}
kernel_hits() { grep -v "^Filtering" "$tmp/kernel.txt" | grep -c "RLIMIT_AS\|WireMapping\|map block"; }

/usr/bin/log stream --style compact \
    --predicate 'eventMessage CONTAINS "over RLIMIT_AS" OR eventMessage CONTAINS "retainCPUWireMapping" OR eventMessage CONTAINS "map block failed"' \
    > "$tmp/kernel.txt" 2>&1 &
watch=$!
"$@" &
job=$!
start=$(date +%s)
why=命令自己退了
code=0
while kill -0 "$job" 2>/dev/null; do
    sleep 2
    mb=$(new_mb)
    hits=$(kernel_hits)
    t=$(($(date +%s) - start))
    echo "$t 秒 新编译服务 $mb MB 内核报 $hits 条"
    if [ "$hits" -gt 0 ]; then why="内核报了 $hits 条"; code=1; break; fi
    if [ "$limit" -gt 0 ] && [ "$mb" -gt "$limit" ]; then why="新编译服务超过 $limit MB"; code=3; break; fi
    if [ "$t" -ge "$seconds" ]; then why=到时间; break; fi
done
for pattern in ${also[@]+"${also[@]}"}; do pkill -f "$pattern"; done
kill "$job" 2>/dev/null
wait "$job" 2>/dev/null
echo "停的原因：$why"
sleep 5
kill "$watch" 2>/dev/null
wait "$watch" 2>/dev/null
hits=$(kernel_hits)
[ "$hits" -gt 0 ] && { code=1; grep -v "^Filtering" "$tmp/kernel.txt" | head -3; }
left=0
for p in $(new_services); do
    r=$(ps -o rss= -p "$p" 2>/dev/null)
    echo "停完 5 秒还留着的新编译服务：进程 ${p}，$((${r:-0} / 1024)) MB"
    left=$((left + 1))
done
[ "$left" = 0 ] && echo "停完 5 秒没有留下新的编译服务"
if [ -x "$check" ]; then
    if "$check" > "$tmp/check.txt" 2>&1; then echo "停完查 GPU：好"; else echo "停完查 GPU：坏"; cat "$tmp/check.txt"; code=1; fi
else
    echo "没找到 check 程序（先跑 tools/gpu-health/build.sh），没查 GPU"
fi
rm -rf "${tmp:?}"
exit "$code"
