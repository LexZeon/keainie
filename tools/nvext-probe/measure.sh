#!/bin/zsh
# B98（ADR 0190）：同一份带 nvapi、nvngx 的 DXMT 测试版，DXMT_ENABLE_NVEXT 关和开各跑一遍。
#   tools/nvext-probe/measure.sh <环境> <DXMT 目录> [轮数=5] [关开|开关]
# 先跑 nvext.exe（显卡厂商号、两个 dll、注册表），再交替跑 bgfx 离屏帧率测试（D3D11、D3D12，5 秒，40×40 个立方体），
# 每行打：接口、开关、帧率、每帧 CPU 毫秒、1% 低帧、RESULT、画面数字。顺序可以反过来跑，排除先后的影响。
# 要先编好 target/release/keainie、target/bgfx-bench（tools/bgfx-bench/build.sh），探针由这里现编。
set -eu
root=${0:A:h:h:h}
env_name=$1; export KEAINIE_DXMT=${2:A}; rounds=${3:-5}; order=${4:-关开}
work=$(mktemp -d); trap 'rm -rf -- "$work"' EXIT
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -o "$work/nvext.exe" "$root/tools/nvext-probe/nvext.c" -ldxgi -ladvapi32 -luuid

# 启动一个程序，等日志里出现 $2 开头的行，打出日志路径
started() {
    local out log i
    out=$("$root/target/release/keainie" run "$env_name" "${@:3}" 2>&1)
    log=$(print -r -- "$out" | grep -o '/[^ ]*\.log' | head -1)
    for i in {1..90}; do grep -aq "^$2" "$log" 2>/dev/null && break; sleep 1; done
    print -r -- "$log"
}
probe() {
    local log=$(started "$1" registry "$work/nvext.exe")
    print -r -- "== 探针，开关$1"
    grep -a -E "^(dxgi|nvapi|nvngx|registry)	" "$log"
}
bench() {
    local log=$(started "$2" RESULT "$root/target/bgfx-bench/bgfx-bench-x86_64.exe" -- "$1" offscreen 5 40)
    local fps=$(grep -a -o "fps=[0-9.]*" "$log" | head -1) cpu=$(grep -a -o "process_cpu_ms_per_frame=[0-9.]*" "$log")
    local low=$(grep -a -o "low1_fps=[0-9.]*" "$log")
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "${fps#*=}" "${cpu#*=}" "${low#*=}" "$(grep -a '^RESULT' "$log")" "$(grep -a '^image_covered' "$log")"
}
off() { unset DXMT_ENABLE_NVEXT; "$@" 关; }
on() { DXMT_ENABLE_NVEXT=1 "$@" 开; }
off probe; on probe
for api in d3d11 d3d12; do
    for _ in {1..$rounds}; do
        if [[ $order == 开关 ]]; then on bench $api; off bench $api; else off bench $api; on bench $api; fi
    done
done
