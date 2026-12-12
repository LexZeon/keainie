#!/bin/bash
# SPDX-License-Identifier: MIT
# 人流统计（B108）：数一个 Windows 程序用了哪些系统调用和 wineserver 请求，各多少次。底座先写走得最多的。
#
# 用法：traffic.sh <wine 的路径> <prefix> <输出.tsv> <程序> [参数…]
#       traffic.sh --self-test
# 只把次数写进 <输出.tsv>；跟踪原文可能有路径和窗口标题，放临时文件，数完就删。
# 图形程序要先设好 WINEDLLPATH_PREPEND（DXMT 的文件夹），不然 D3D11 走的是 Wine 自带的实现。
# 程序所在的文件夹要已经映射成盘符（先用 keainie run 跑一次就有了）。跟踪会让程序慢很多，这里的时间不能当性能数字用。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

tab=$(printf '\t')
count() { LC_ALL=C awk -f "$here/count.awk" "$1" | LC_ALL=C sort -t "$tab" -k1,1 -k3,3nr -k2,2; }

if [ "${1:-}" = --self-test ]; then
    got=$(count "$here/sample.txt")
    want="nt${tab}NtClose${tab}2${tab}1
nt${tab}NtWriteFile${tab}1${tab}1
server${tab}new_thread${tab}2${tab}1
server${tab}close_handle${tab}1${tab}1
server${tab}get_startup_info${tab}1${tab}1
server${tab}init_first_thread${tab}1${tab}1
total${tab}server${tab}5${tab}4
total${tab}nt${tab}3${tab}2
total${tab}win32${tab}1${tab}0
win32${tab}NtUserGetMessage${tab}1${tab}0"
    if [ "$got" != "$want" ]; then
        diff <(echo "$want") <(echo "$got") || true
        echo "人流统计的自测没过" >&2
        exit 1
    fi
    # 经 start.exe 中转的，数的是它启动的那个程序
    got=$(count "$here/sample-start.txt" | grep -v "^total")
    if [ "$got" != "nt${tab}NtClose${tab}1${tab}1" ]; then
        echo "人流统计的自测没过（start.exe 中转）：$got" >&2
        exit 1
    fi
    echo "人流统计的自测通过"
    exit 0
fi

[ $# -ge 4 ] || { sed -n '3,10p' "$0" >&2; exit 2; }
wine=$1 prefix=$2 out=$3
shift 3
trace=$(mktemp -t nt-traffic)
own=$(mktemp -t nt-traffic-out)
trap 'rm -f "$trace" "$own"' EXIT
code=0
export WINEPREFIX=$prefix WINEMSYNC=1
# 上一次的 wineserver 还在的话，它的跟踪会写到别处，先等它自己退出
"$(dirname "$wine")/wineserver" -w
{
    # wineserver 的跟踪写在它自己的 stderr 上，所以由这里先把它启动起来，和程序的跟踪进同一个文件
    WINEDEBUG=-all "$wine" cmd /c exit
    WINEDEBUG=-all,trace+syscall,trace+server "$wine" "$@" || code=$?
} >"$own" 2>"$trace" </dev/null
count "$trace" >"$out"
if ! grep -q "^total${tab}server${tab}[1-9]" "$out"; then
    rm -f "$out"
    echo "跟踪里没有 wineserver 的请求，这次的数不能用" >&2
    exit 1
fi
if [ "$code" -ne 0 ]; then
    tail -n 8 "$own" >&2
    rm -f "$out"
    echo "程序没跑成（退出码 ${code}），不留结果" >&2
    exit 1
fi
cat "$own" # 程序自己的输出（帧数之类），用来把次数换算成「每帧几次」
