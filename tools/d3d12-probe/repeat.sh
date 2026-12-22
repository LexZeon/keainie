#!/bin/bash
# SPDX-License-Identifier: MIT
# 碰了 GPU 同步、先后、画的路径以后，把比对连跑很多遍，看有没有偶尔错的（v5-70）：
#   tools/d3d12-probe/repeat.sh <keainie-base> <ntdll.dll> <ours.sh 用过的工作文件夹> [每种跑法几遍，默认 8]
# 先跑过 ours.sh：这里只用它编好的那份反复跑，不重编。七种跑法（和 ours.sh 一样：平时的、计算的两种排法、一条线程编、全换线程编、省小过程的全关、计时的格子只给一点）各在自己的文件夹里同时跑，顺带多一点争抢。
set -u
export KEAINIE_D3D12_SHADER_STORE=${KEAINIE_D3D12_SHADER_STORE-} # 不写进用户的着色器文件夹（存盘的比对是 store.sh）
base=$1 ntdll=$2 work=$3 times=${4:-8}
sort "$work/want.tsv" > "$work/repeat-want.tsv"
[ -s "$work/repeat-want.tsv" ] || { echo "先跑 ours.sh"; exit 2; }
same() { grep -v -E '^D3D12/(info_|adapter	|can_create_12|feature_level_max|shader_model|root_signature|options|architecture|virtual_address|heap_need)'; }
running=()
for how in CONCURRENT=1 CONCURRENT=0 CONCURRENT=2 ENCODERS=1 ENCODE_BYTES=0 TIDY=0 TICK_BLOCK=64; do
    (
        room="$work/repeat-$how" bad=0
        mkdir -p "$room"
        cp "$work/run/d3d12-probe.exe" "$room/"
        for dll in dxgi d3d12; do ln -sf "$work/ours/x86_64-windows/$dll.dll" "$room/$dll.dll"; done
        cd "$room" || exit 1
        for ((i = 1; i <= times; i++)); do
            env "KEAINIE_D3D12_$how" timeout 90 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> /dev/null | tr -d '\r' | same | sort > again.tsv
            cmp -s again.tsv "$work/repeat-want.tsv" && continue
            bad=$((bad + 1))
            echo "$how 第 $i 遍不一样："
            diff "$work/repeat-want.tsv" again.tsv | head -4 | cut -c1-200
        done
        echo "${how}：${times} 遍里不一样的 ${bad} 遍"
        [ "$bad" = 0 ]
    ) &
    running+=($!)
done
wrong=0
for one in "${running[@]}"; do wait "$one" || wrong=1; done
exit $wrong
