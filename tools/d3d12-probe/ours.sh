#!/bin/bash
# SPDX-License-Identifier: MIT
# 我们自己写的 D3D12 → Metal（base/d3d12）在底座上跑 D3D12 探针，和真 Windows 的答案比（里程碑 M7b 第 ① 关）：
#   tools/d3d12-probe/ours.sh <keainie-base> <ntdll.dll> <工作文件夹>
# 现编 base/d3d12 和探针，探针旁边放 dxgi.dll、d3d12.dll 的链接（底座顺着链接找到旁边的 x86_64-unix）。
# 真 Windows 的答案是 CI 上软件适配器（WARP）答的（answers/windows-2025.tsv；2022 除了功能那些行都一样）。显卡各不一样的那些行不比：
# 适配器是谁、12_x 能不能建、各项功能；比的是每台机器都该一样的：工厂、建设备、命令队列、围栏、怎么摆（footprint）、
# 描述符一格多大、清屏后回读的像素、设备没被摘掉、最后引用数归零。都一样答 0，最后一行打「D3D12 对的 / 比的」。
set -u
export KEAINIE_D3D12_SHADER_STORE=${KEAINIE_D3D12_SHADER_STORE-} # 不写进用户的着色器文件夹（存盘的比对是 store.sh）
base=$1 ntdll=$2 work=$3
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
mkdir -p "$work/run"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
"$repo/base/d3d12/build.sh" "$work/ours" > "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
"$here/build.sh" "$work/probe" >> "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
cp "$work/probe/d3d12-probe.exe" "$work/run/"
for dll in dxgi d3d12; do ln -sf "$work/ours/x86_64-windows/$dll.dll" "$work/run/$dll.dll"; done
(cd "$work/run" && timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr.txt" | tr -d '\r' > "$work/ours.tsv")
# 换几种跑法各跑一遍，答案该一模一样。计算平时能并排就并排（gpu.mm 的 compute_order）：一个接一个的（0）、只听程序屏障的（2）；
# 命令列表平时在交的那条线程上编，跟不上了才分给几条线程（gpu.mm 的 EncodeLoad）：长的总分出去的（ENCODERS=4）、多短都分出去的（ENCODE_BYTES=0）；
# 省小过程、挪次序的几样全关的（gpu.mm 的 tidy，TIDY=0）；一块只给 64 个计时的格子、走得到「抄出来还格子」那条路的（TICK_BLOCK=64）
rm -f "$work"/ours-*.tsv
for how in CONCURRENT=0 CONCURRENT=2 ENCODERS=4 ENCODE_BYTES=0 TIDY=0 TICK_BLOCK=64; do
    (cd "$work/run" && env "KEAINIE_D3D12_$how" timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr-$how.txt" | tr -d '\r' > "$work/ours-$how.tsv")
done
grep -a '没做' "$work/stderr.txt"
exec "$here/judge.sh" "$work"
