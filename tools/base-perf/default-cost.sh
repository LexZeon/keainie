#!/bin/bash
# SPDX-License-Identifier: MIT
# 同一份游戏在默认运行时（`keainie run`）里花多少，和 game-cost.sh 量的底座并排比（M4，记分牌「默认运行时」一栏）。
#
# 用法：default-cost.sh <keainie 命令行> <环境> <游戏文件夹> <结果文件夹> [遍数，默认 3]
#   游戏文件夹和 game-cost.sh 的一样（perf.args、*.keep），要用默认运行时自己的图形后端就别放 d3d11.dll 那些。
#   exe 由 `keainie run` 启动，第 8～15 秒用 rusage.py 数游戏进程和这个环境的 wineserver 的指令、周期、CPU、能量
#   （底座没有 wineserver，它干的活底座在游戏进程里干），第 11 秒截一张窗口的图（`screencapture -l`，要录屏权限，只查不问）。
#   xctrace 录不到 Wine 起的进程的交帧（按进程号挂上去说程序退出了，录全部进程又没有它的交帧），所以帧率从截图上读
#   （游戏自己画的帧率，DOOM Retro 是 vid_showfps），每帧的数 = 每秒的 ÷ 帧率。
#   打每遍每秒的数和中位数；每遍在 <结果文件夹>/<第几遍>/ 下：game.txt、server.txt、window.png。
set -euo pipefail
K=${1:?用法见文件开头}; env_name=${2:?}; game=${3:?}; out=${4:?}; runs=${5:-3}
here=$(cd "$(dirname "$0")" && pwd)
game=$(cd "$game" && pwd)
read -r -a args < "$game/perf.args"
exe="$game/${args[0]}"
mkdir -p "$out"
out=$(cd "$out" && pwd)
window_of=$(mktemp -d)/window-of
clang -O2 -o "$window_of" "$here/../milestones/window-of.c" -framework CoreGraphics -framework CoreFoundation
for i in $(seq 1 "$runs"); do
    d="$out/$i"
    rm -rf "$d" && mkdir -p "$d"
    for keep in "$game"/*.keep; do
        [ -e "$keep" ] && cp "$keep" "${keep%.keep}"
    done
    # `keainie run` 等程序退出才回来，放后台
    (cd "$game" && "$K" run "$env_name" "$exe" -- "${args[@]:1}") > "$d/run.txt" 2>&1 &
    pid=
    for _ in $(seq 1 100); do pid=$(pgrep -n -f "^$exe" || true); [ -n "$pid" ] && break; sleep 0.1; done
    if [ -z "$pid" ]; then echo "第 $i 遍游戏没起来" >&2; continue; fi
    # 这个环境的 wineserver：游戏起来时最新的那个（环境各有各的）
    server=$(pgrep -n -f "/bin/wineserver" || true)
    python3 -I "$here/rusage.py" "$pid" 8 15 > "$d/game.txt" 2>&1 &
    counting=$!
    server_count=
    if [ -n "$server" ]; then python3 -I "$here/rusage.py" "$server" 8 15 > "$d/server.txt" 2>&1 & server_count=$!; fi
    sleep 11
    window=$("$window_of" "$pid" || true)
    case $window in none|noaccess|"") ;; *) screencapture -x -o -l "${window%% *}" "$d/window.png" ;; esac
    # 只等数数的两个（光写 wait 会连 `keainie run` 一起等，它等游戏退出）
    wait "$counting" || true
    [ -n "$server_count" ] && { wait "$server_count" || true; }
    kill "$pid" 2>/dev/null || true
    sleep 3
done
python3 -I - "$out" "$runs" <<'EOF'
import statistics, sys
from pathlib import Path
out, runs = Path(sys.argv[1]), int(sys.argv[2])
def read(f):
    text = f.read_text(encoding="utf-8") if f.exists() else ""
    return dict(kv.split("=", 1) for kv in text.split() if "=" in kv)
got = []
for i in range(1, runs + 1):
    g, s = read(out / str(i) / "game.txt"), read(out / str(i) / "server.txt")
    if "instructions" not in g:
        continue
    sec = float(g["seconds"])
    both = lambda k: float(g[k]) + float(s.get(k, 0))
    got.append((both("instructions") / sec / 1e9, both("cpu_ms") / sec / 10, both("energy_mj") / sec / 1000,
                float(s.get("cpu_ms", 0)) / sec / 10))
if not got:
    sys.exit("一遍都没量成")
m = lambda j: statistics.median(g[j] for g in got)
print(f"默认运行时每秒  指令 {m(0):.2f} 十亿条（{'、'.join(f'{g[0]:.2f}' for g in got)}）  CPU {m(1):.0f}%（一个核算 100%，"
      f"其中 wineserver {m(3):.1f}%）  功率 {m(2):.2f} 瓦；帧率看各遍的 window.png，每帧 = 每秒 ÷ 帧率")
EOF
