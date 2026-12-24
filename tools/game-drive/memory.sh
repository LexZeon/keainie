#!/bin/bash
# SPDX-License-Identifier: MIT
# 盯着一个程序占多少内存，太多了、或者系统说内存告急太久，就停掉它保机器。play.sh 开局时自己带上；用户自己在玩时也可以单独跑。
#   memory.sh <进程的样子> <记在哪> [最多几 GB，默认 20] [告急连着几秒就停，默认 30]
# 每 3 秒记一行：时刻、占多少（footprint）、交换区用了多少、系统的内存压力（1 平常、2 紧、4 告急）。程序没了就退出。
# 样子给 pgrep -f，写成 Gam[e].exe 这样。退出码：0 程序自己没的；3 是被停掉的（停以前的明细在 <记在哪>.foot）。
set -u
[ $# -ge 2 ] || { sed -n '4p' "$0" >&2; exit 2; }
pattern=$1 out=$2 most=${3:-20} patience=${4:-30}
# 样子认得到写着它的命令，也就认得到我们自己：停错人比不停还糟
if printf '%s' "$pattern" | grep -qE -- "$pattern"; then echo "样子会认到写着它的命令自己，写成 Gam[e].exe 这样" >&2; exit 2; fi
bad=0
while pid=$(pgrep -f -- "$pattern" | sed -n 1p); [ -n "$pid" ]; do
    size=$(footprint -p "$pid" --noCategories 2> /dev/null | grep -o 'Footprint: [0-9.]* [KMG]B' | sed -n 1p)
    pressure=$(sysctl -n kern.memorystatus_vm_pressure_level)
    echo "$(date +%T) 进程 $pid ${size#Footprint: } 交换 $(sysctl -n vm.swapusage | awk '{print $6}') 压力 $pressure" >> "$out"
    gb=$(echo "$size" | awk '$3 == "GB" { print int($2) }')
    if [ "$pressure" -ge 4 ]; then bad=$((bad + 3)); else bad=0; fi
    if [ "${gb:-0}" -ge "$most" ] || [ "$bad" -ge "$patience" ]; then
        footprint -p "$pid" --swapped > "$out.foot" 2>&1
        echo "$(date +%T) 停掉它：${gb:-0} GB，压力 $pressure" >> "$out"
        kill "$pid"
        sleep 5
        kill -9 "$pid" 2> /dev/null
        exit 3
    fi
    sleep 3
done
echo "$(date +%T) 程序没了" >> "$out"
