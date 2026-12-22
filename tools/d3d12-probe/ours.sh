#!/bin/bash
# SPDX-License-Identifier: MIT
# 我们自己写的 D3D12 → Metal（base/d3d12）在底座上跑 D3D12 探针，和真 Windows 的答案比（里程碑 M7b 第 ① 关）：
#   tools/d3d12-probe/ours.sh <keainie-base> <ntdll.dll> <工作文件夹>
# 现编 base/d3d12 和探针，探针旁边放 dxgi.dll、d3d12.dll 的链接（底座顺着链接找到旁边的 x86_64-unix）。
# 真 Windows 的答案是 CI 上软件适配器（WARP）答的（answers/windows-2025.tsv；2022 除了功能那些行都一样）。显卡各不一样的那些行不比：
# 适配器是谁、12_x 能不能建、各项功能；比的是每台机器都该一样的：工厂、建设备、命令队列、围栏、怎么摆（footprint）、
# 描述符一格多大、清屏后回读的像素、设备没被摘掉、最后引用数归零。都一样答 0，最后一行打「D3D12 对的 / 比的」。
set -u
base=$1 ntdll=$2 work=$3
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
mkdir -p "$work/run"
"$repo/base/d3d12/build.sh" "$work/ours" > "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
"$here/build.sh" "$work/probe" >> "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
cp "$work/probe/d3d12-probe.exe" "$work/run/"
for dll in dxgi d3d12; do ln -sf "$work/ours/x86_64-windows/$dll.dll" "$work/run/$dll.dll"; done
(cd "$work/run" && timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr.txt" | tr -d '\r' > "$work/ours.tsv")
same() { grep -v -E '^D3D12/(info_|adapter	|can_create_12|feature_level_max|shader_model|root_signature|options|architecture|virtual_address|heap_need)'; }
same < "$here/answers/windows-2025.tsv" > "$work/want.tsv"
same < "$work/ours.tsv" > "$work/got.tsv"
total=$(grep -c '' "$work/want.tsv")
right=$(comm -12 <(sort "$work/want.tsv") <(sort "$work/got.tsv") | grep -c '')
# 资源放进堆要占多大（heap_need）各家显卡本来就不一样（文档：GetResourceAllocationInfo 看显卡）；苹果芯片给纹理多留无损压缩的地方。
# 不逐字比，查每一项都不比真 Windows 小、都按 64K 对齐（小了程序会把下一个资源叠上来）
want_need=$(grep '^D3D12/heap_need	' "$here/answers/windows-2025.tsv")
got_need=$(grep '^D3D12/heap_need	' "$work/ours.tsv")
if [ -n "$want_need" ]; then
    total=$((total + 1))
    if python3 -I -c '
import re, sys
def read(line): return {name: (int(size), int(align)) for name, size, align in re.findall(r"(\w+)=(\d+)/(\d+)", line)}
want, got = read(sys.argv[1]), read(sys.argv[2])
fits = lambda name: got[name][0] >= want[name][0] and got[name][0] % 65536 == 0 and got[name][1] % 65536 == 0
sys.exit(0 if want and want.keys() == got.keys() and all(fits(name) for name in want) else 1)' "$want_need" "$got_need"; then
        right=$((right + 1))
    else
        echo "占用大小不对：真 Windows ${want_need}，我们 ${got_need}"
    fi
fi
diff "$work/want.tsv" "$work/got.tsv"
# 计算平时能并排就并排（1，见 gpu.mm 的 compute_order）：一个接一个的（0）、只听程序屏障的（2）也各跑一遍，答案该一模一样
apart=0
for how in 0 2; do
    (cd "$work/run" && KEAINIE_D3D12_CONCURRENT=$how timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr$how.txt" | tr -d '\r' | same > "$work/got$how.tsv")
    if ! cmp -s "$work/got.tsv" "$work/got$how.tsv"; then
        apart=1
        echo "计算的排法 $how 和平时的答得不一样："
        diff "$work/got.tsv" "$work/got$how.tsv"
    fi
done
grep -a '没做' "$work/stderr.txt"
echo "D3D12 $right / $total"
[ "$right" = "$total" ] && [ $apart = 0 ]
