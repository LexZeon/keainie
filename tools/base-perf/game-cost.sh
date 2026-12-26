#!/bin/bash
# SPDX-License-Identifier: MIT
# 真游戏一帧花多少，量几遍取中位数（ADR 0297，记分牌的「性能」一栏）。
#
# 用法：game-cost.sh <keainie-base> <ntdll.dll> <游戏文件夹> <结果文件夹> [遍数，默认 3]
#   游戏文件夹里要有：
#     perf.args   一行：exe 和参数（在游戏文件夹里跑）
#     *.keep      每遍开始前复制成去掉 .keep 的名字（程序会改写的配置，每遍从同一份开始）
#   录 16 秒、算第 8～15 秒（frame-cost.sh）；电脑要空着，不和别的测试同时跑。
# 打一行：性能 每帧指令（主分数，ADR 0298：不管落在哪种核上都一样多，几遍差 0.3%）、每帧能量、每帧 CPU（几遍的，跟着能效核走）、
# 每帧 GPU、帧/秒、帧间隔 p99；每遍的结果在 <结果文件夹>/<第几遍>/cost.txt。
set -euo pipefail
B=${1:?用法见文件开头}; N=${2:?}; game=${3:?}; out=${4:?}; runs=${5:-3}
here=$(cd "$(dirname "$0")" && pwd)
[ -f "$game/perf.args" ] || { echo "$game 里没有 perf.args" >&2; exit 2; }
read -r -a args < "$game/perf.args"
mkdir -p "$out"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$out" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
for i in $(seq 1 "$runs"); do
    for keep in "$game"/*.keep; do
        [ -e "$keep" ] && cp "$keep" "${keep%.keep}"
    done
    "$here/frame-cost.sh" "$out/$i" 16 8 "$game" "$B" --ntdll-start "$N" "${args[@]}" > /dev/null 2>&1 || echo "第 $i 遍没量成" >&2
    pkill -f "$B --ntdll-start" 2>/dev/null || true
    sleep 2
done
python3 -I - "$out" "$runs" <<'EOF'
import statistics, sys, re
from pathlib import Path
out, runs = Path(sys.argv[1]), int(sys.argv[2])
got = []
for i in range(1, runs + 1):
    f = out / str(i) / "cost.txt"
    if not f.exists():
        continue
    lines = f.read_text(encoding="utf-8").splitlines()
    v = dict(kv.split("=") for kv in lines[0].split("\t"))
    e = next((re.search(r"(\d+)%", l).group(1) for l in lines if "能效核" in l), "?")
    got.append((float(v["cpu_ms_per_frame"]), float(v["gpu_ms_per_frame"]), float(v["fps"]), float(v["gap_p99_ms"]), e,
                float(v.get("minstr_per_frame", "nan")), float(v.get("mj_per_frame", "nan"))))
if not got:
    sys.exit("一遍都没量成")
cpu = statistics.median(g[0] for g in got)
instr = statistics.median(g[5] for g in got)
print(f"性能  每帧指令 {instr:.2f} 百万条（{len(got)} 遍：{'、'.join(f'{g[5]:.2f}' for g in got)}）"
      f"  每帧能量 {statistics.median(g[6] for g in got):.2f} 毫焦"
      f"  每帧 CPU {cpu:.2f} ms（{'、'.join(f'{g[0]:.2f}' for g in got)}；能效核 {'、'.join(g[4] + '%' for g in got)}）"
      f"  每帧 GPU {statistics.median(g[1] for g in got):.3f} ms  {statistics.median(g[2] for g in got):.1f} 帧/秒"
      f"（{'、'.join(f'{g[2]:.0f}' for g in got)}）"
      f"  帧间隔 p99 {statistics.median(g[3] for g in got):.1f} ms")
EOF
