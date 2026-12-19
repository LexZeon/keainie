#!/bin/bash
# SPDX-License-Identifier: MIT
# 量一个开窗口画画的程序一帧花多少（ADR 0297）：由 xctrace 启动它、录 Metal System Trace，导出几张表，frame-cost.py 算。
#
# 用法：frame-cost.sh <结果文件夹> <录几秒> <从第几秒算> <工作文件夹> <命令> [参数...]
#   在 <工作文件夹> 里跑 <命令>，录 <录几秒> 秒（到点 xctrace 停掉它），只算 [<从第几秒算>, 录几秒 - 1) 这一段。
#   环境变量照常传给程序（xctrace 的 --env 逐个带上 KEAINIE_ 开头的）。
#   结果：<结果文件夹>/cost.txt（frame-cost.py 的输出，有 rusage.txt 的话加上每帧指令、周期、能量），trace 本身和导出的表也留着。
# 要 Xcode（xctrace 在 Xcode 里，命令行工具没有）；不弹框，不要权限（自己启动的进程）。
set -euo pipefail
out=${1:?用法见文件开头}; secs=${2:?}; from=${3:?}; work=${4:?}; shift 4
[ $# -ge 1 ] || { echo "要给命令" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
mkdir -p "$out"
out=$(cd "$out" && pwd)
rm -rf "$out/run.trace"
envs=()
# 空的不带：xctrace 不收 `--env K=`（整轮检查设了 ROUND_MAIN_SCREEN 时 KEAINIE_BASE_SHOW_ON 是空的），底座也把空的当没设
while IFS='=' read -r k v; do [ -n "$v" ] && envs+=(--env "$k=$v"); done < <(env | grep '^KEAINIE_' || true)
# xctrace 录的时候在系统的临时文件夹里写几百 MB 到几 GB 的 instruments*.ktrace，录完不删（2026-12-19 攒了 188 个、171 GB；
# 它不认 TMPDIR）。录之前记下已有的，导出完删这次新多出来、又没有进程开着的（别的 xctrace 正在录的不碰）
tmp=$(getconf DARWIN_USER_TEMP_DIR); tmp=${tmp%/}
before=$(find "$tmp" -maxdepth 1 -name 'instruments*.ktrace' 2>/dev/null || true)
(cd "$work" && xcrun xctrace record --template 'Metal System Trace' --time-limit "${secs}s" --output "$out/run.trace" \
    ${envs[@]+"${envs[@]}"} --launch -- "$@") > "$out/record.txt" 2>&1 &
recording=$!
# 同时用 proc_pid_rusage 数这一段的指令、周期、能量（rusage.py，ADR 0298）：等程序起来（按程序的名字找最新的那个），从它起来算秒数
name=$(basename "$1")
pid=
for _ in $(seq 1 100); do pid=$(pgrep -n -x "$name" || true); [ -n "$pid" ] && break; sleep 0.1; done
if [ -n "$pid" ]; then
    python3 -I "$here/rusage.py" "$pid" "$from" "$((secs - 1))" > "$out/rusage.txt" 2>&1 || true
fi
wait "$recording" || true
# 到点停掉程序时 xctrace 的退出码不是 0，看 trace 存下来没有
[ -d "$out/run.trace" ] || { tail -5 "$out/record.txt" >&2; exit 1; }
for t in ca-client-present-request ProcessCPUUsage metal-gpu-intervals time-profile; do
    xcrun xctrace export --input "$out/run.trace" \
        --xpath "/trace-toc/run[@number=\"1\"]/data/table[@schema=\"$t\"]" > "$out/$t.xml"
done
for f in "$tmp"/instruments*.ktrace; do
    [ -e "$f" ] || continue
    case $'\n'"$before"$'\n' in *$'\n'"$f"$'\n'*) continue ;; esac
    lsof "$f" > /dev/null 2>&1 || rm -f "$f"
done
python3 -I "$here/frame-cost.py" "$out" "$from" "$((secs - 1))" | tee "$out/cost.txt"
