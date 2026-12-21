#!/bin/sh
# SPDX-License-Identifier: MIT
# 离线验着色器翻译：把一个文件夹里存下来的着色器全翻一遍，按「还不会什么」统计，再把翻得出的都交给系统编一遍。
# 翻译器（base/d3d12/dxil）每改一次跑一遍：缺的只许少，编不过的只许少；和上一遍的输出目录 diff -r 就知道碰到了哪些着色器。
# 着色器从哪来：跑程序时给 KEAINIE_D3D12_DUMP=<Windows 文件夹>，管线没建成的着色器会存进去。存下来的只放本机，不进仓库。
# 用法：run.sh <着色器文件夹> <输出目录> [--no-compile 只翻不编] [--jobs 同时编几个，默认 8]
# 输出目录里：每个着色器一份 <名字>.out（格式见 translate.cpp）、missing.txt（还不会的东西，按着色器个数从多到少）、
#             compile.txt（编不过的和原因，最后一行是合计）。
# 都翻得出、都编得过退出 0；有缺的或编不过的退出 1（数在最后几行）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 2 ] || { echo "用法：run.sh <着色器文件夹> <输出目录> [--no-compile] [--jobs N]" >&2; exit 2; }
from=$1
out=$2
shift 2
compile=1
jobs=8
while [ $# -gt 0 ]; do
    case $1 in
        --no-compile) compile=0 ;;
        --jobs) jobs=$2; shift ;;
        *) echo "不认识的参数：$1" >&2; exit 2 ;;
    esac
    shift
done
bin="$here/../../target/shader-corpus"
"$here/build.sh" "$bin" > /dev/null
mkdir -p "$out"
count=$(find "$from" -type f | wc -l | tr -d ' ')
[ "$count" -gt 0 ] || { echo "${from} 里没有文件" >&2; exit 2; }
echo "翻 ${count} 个着色器"
# 分给 4 个进程翻；每个进程打自己花的秒数，加起来是翻译的 CPU 时间
find "$from" -type f -print0 | xargs -0 -n 2000 -P 4 "$bin/translate" "$out" | awk '{ sum += $1 } END { printf "翻译合计 %.1f 秒（CPU 时间）\n", sum }'
find "$out" -name '*.out' -print0 | xargs -0 awk 'FNR == 1 && $1 != "ok=1" { bad++ } FNR == 2 { if (length($0) > 8) { missing++; print substr($0, 9) > "/dev/stderr" } else fine++ } END { printf "%d %d %d\n", fine, missing, bad }' \
    2> "$out/missing.raw" | awk '{ fine += $1; missing += $2; bad += $3 } END { printf "翻得出 %d 个，缺东西 %d 个，读不了 %d 个\n", fine, missing, bad }' | tee "$out/translate.txt"
tr '|' '\n' < "$out/missing.raw" | grep . | sort | uniq -c | sort -rn > "$out/missing.txt" || true
rm -f "$out/missing.raw"
head -20 "$out/missing.txt"
status=0
grep -q "缺东西 0 个，读不了 0 个" "$out/translate.txt" || status=1
if [ "$compile" = 1 ]; then
    # 一次给几百个文件，免得命令行太长；每批的最后一行是那一批的合计
    find "$out" -name '*.out' -print0 | xargs -0 -n 500 "$bin/compile" --jobs "$jobs" > "$out/compile.txt" || status=1
    grep -c "^编不过" "$out/compile.txt" | awk '{ printf "编不过 %d 个", $1 }'
    grep "线程时间合计" "$out/compile.txt" | awk '{ n += $1 } END { printf "（一共编了 %d 个），原因在 compile.txt\n", n }'
fi
exit $status
