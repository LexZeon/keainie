#!/bin/zsh
# SPDX-License-Identifier: MIT
# 程序第一次开窗多等多久（BACKLOG B119，ADR 0274）：编 firstwin.exe，在环境里跑几次，每次等程序退出再打出探针那一行。
#
#   tools/firstwin-probe/run.sh <环境> [次数] [参数]      参数：空（照常）、noime、refresh（见 firstwin.c 开头）
#
# 靠 `keainie run --events` 那一行 JSON 拿日志和进程号，不认界面上的字（换成英文也能用）。
# 屏幕锁着时程序不会被 macOS 激活，激活时的那次显示设备重查量不到（pump_longest 接近 0）；要量它就在屏幕解锁时跑。
set -e
here=${0:A:h}
env=${1:?用法：run.sh <环境> [次数] [参数]}
count=${2:-5}
arg=$3
K=${KEAINIE:-/Applications/Keainie.app/Contents/Helpers/keainie}
# 固定一个文件夹：环境里只映射一次盘符，不会每跑一次多一个
dir=${TMPDIR:-/tmp}/keainie-firstwin-probe
mkdir -p $dir
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -o $dir/firstwin.exe $here/firstwin.c -luser32 -lgdi32 -limm32
for i in $(seq 1 $count); do
  launched=$($K run --events $env $dir/firstwin.exe ${arg:+--} ${arg} | grep '^{"event":"launched"')
  log=$(print -r -- $launched | sed -n 's/.*"log":"\([^"]*\)".*/\1/p')
  pid=$(print -r -- $launched | sed -n 's/.*"pid":\([0-9]*\).*/\1/p')
  for t in $(seq 1 300); do kill -0 $pid 2>/dev/null || break; sleep 0.1; done
  grep -a -m1 "create=" $log || echo "第 $i 次没有结果，看 $log"
done
