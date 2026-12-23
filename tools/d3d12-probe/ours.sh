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
"$repo/base/d3d12/build.sh" "$work/ours" > "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
"$here/build.sh" "$work/probe" >> "$work/build.txt" 2>&1 || { cat "$work/build.txt"; exit 2; }
cp "$work/probe/d3d12-probe.exe" "$work/run/"
for dll in dxgi d3d12; do ln -sf "$work/ours/x86_64-windows/$dll.dll" "$work/run/$dll.dll"; done
(cd "$work/run" && timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr.txt" | tr -d '\r' > "$work/ours.tsv")
same() { grep -v -E '^D3D12/(info_|adapter	|can_create_12|feature_level_max|shader_model|root_signature|options|architecture|virtual_address|heap_need)'; }
# 每种格式真的用一遍的那些行（use_<用法>_<格式的号>…）：我们照实答不行的（answers/format-gaps.tsv），该打的是「no」，别的都和真 Windows 一样
same < "$here/answers/windows-2025.tsv" | python3 -I -c '
import re, sys
flags = {"vertex": ["vertex"], "buffer": ["buffer", "load"], "store": ["buffer", "uav", "typedstore"], "load": ["tex2d", "load", "mip"],
         "sample": ["tex2d", "sample", "mip"], "target": ["tex2d", "target"], "blend": ["tex2d", "blend"]} # 和 probe.cpp 的 format_uses 一样
gaps = set()
for line in open(sys.argv[1], encoding="utf-8"):
    if not line.startswith("#"): gaps.update((line.split("\t")[0], number) for number in line.split("\t")[1].split())
for line in sys.stdin:
    use = re.match(r"D3D12/use_([a-z]+)_(\d+)", line)
    if use and any((flag, use[2]) in gaps for flag in flags.get(use[1], [])): line = line.split("\t")[0] + "\tno\n"
    sys.stdout.write(line)' "$here/answers/format-gaps.tsv" > "$work/want.tsv" || exit 2
[ -s "$work/want.tsv" ] || { echo "真 Windows 的答案读不出来"; exit 2; }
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
# 每种格式能怎么用（info_format_*，v5-70）：多答一个不行（程序会照着用），少答的要和 answers/format-gaps.tsv 那张单子一样
total=$((total + 1))
if python3 -I - "$here/answers/windows-2025.tsv" "$work/ours.tsv" "$here/answers/format-gaps.tsv" <<'PY'
import sys
hr = {} # 问了多少种答失败、答的是什么；哪些号在 format_failed 那一行
def answers(path):
    found = {}
    for line in open(path, encoding="utf-8", errors="replace"):
        if line.startswith("D3D12/info_format_hr"): hr[path] = line.rstrip("\r\n")
        elif line.startswith("D3D12/info_format_"):
            name, said = line.rstrip("\r\n").split("\t")[:2]
            found[name[len("D3D12/info_format_"):]] = set() if said == "none" else {int(one) for one in said.split()}
    return found
def more_formats(path): # OPTIONS 里那句「附加的格式也能带类型读」
    return [line.split("typeduav=")[1][0] for line in open(path, encoding="utf-8", errors="replace") if line.startswith("D3D12/options\t")]
want, got, gaps = answers(sys.argv[1]), answers(sys.argv[2]), {}
for line in open(sys.argv[3], encoding="utf-8"):
    if not line.startswith("#"):
        flag, formats, _ = line.rstrip("\n").split("\t")
        gaps.setdefault(flag, set()).update(int(one) for one in formats.split())
bad = not want or want.keys() != got.keys()
if hr.get(sys.argv[1]) != hr.get(sys.argv[2]): bad = print("问格式支持答的错不一样：真 Windows", hr.get(sys.argv[1]), "我们", hr.get(sys.argv[2])) or True
if more_formats(sys.argv[1]) != more_formats(sys.argv[2]): bad = print("附加的格式能不能带类型读，和真 Windows 不一样") or True
for flag in want:
    more, less = got.get(flag, set()) - want[flag], want[flag] - got.get(flag, set())
    if more: bad = print("格式支持多答了：", flag, sorted(more)) or True
    if less != gaps.get(flag, set()): bad = print("格式支持少答的和单子不一样：", flag, "少答", sorted(less - gaps.get(flag, set())), "单子上有、其实答了", sorted(gaps.get(flag, set()) - less)) or True
sys.exit(1 if bad else 0)
PY
then right=$((right + 1)); fi
# 我们报的能力和 answers/claims.tsv 那张单子（每条写着凭什么）一样；几条道是显卡自己的，不比
total=$((total + 1))
claims() { grep -E '^D3D12/(can_create_12|feature_level_max|shader_model|root_signature|options|architecture|virtual_address)' "$1" | cut -f1,2 | sed 's/lanes=[0-9]*-[0-9]*/lanes=/' | sort; }
if diff <(claims "$here/answers/claims.tsv") <(claims "$work/ours.tsv"); then right=$((right + 1)); else echo "报的能力和 answers/claims.tsv 不一样（左边单子，右边现在）"; fi
# 覆盖层常挂的那些函数，开头都是它认识的那条空指令（探针 info_hook_start，v5-74）：工厂 18 个、交换链 34 个、命令队列 11 个、导出的 3 个
total=$((total + 1))
if grep -q '^D3D12/info_hook_start	known=66 all=66$' "$work/ours.tsv"; then right=$((right + 1)); else echo "有函数的开头覆盖层认不出来：$(grep info_hook_start "$work/ours.tsv")"; fi
# 切进独占全屏（v5-70）：CI 的真 Windows 没接显示器，答「不支持」，比不了。照公开文档（IDXGISwapChain::SetFullscreenState）核对我们的：
# 答成功、状态是全屏并给出显示器、窗口盖满屏幕、后备缓冲改成屏幕大小、照常上屏、再切一次也行
full='set=00000000 after=00000000/1/1 windowed=0 covers=1 stale=00000000 resize=00000000 screen_size=1 present=00000000'
total=$((total + 1))
if grep -q "^D3D12/info_swap_full_enter	.* $full\$" "$work/ours.tsv" && grep -q '^D3D12/info_swap_full_twice	output=00000000 set=00000000 after=00000000/1/1$' "$work/ours.tsv"; then
    right=$((right + 1))
else
    echo "切进全屏答得不对："
    grep '^D3D12/info_swap_full_' "$work/ours.tsv"
fi
diff <(sort "$work/want.tsv") <(sort "$work/got.tsv") # 答案文件里收新行的次序和探针打的不一定一样
# 换几种跑法各跑一遍，答案该一模一样。计算平时能并排就并排（gpu.mm 的 compute_order）：一个接一个的（0）、只听程序屏障的（2）；
# 长的命令列表平时换线程、几条同时编（gpu.mm 的 execute）：全在一条线程上编的（ENCODERS=1）、多短都换线程编的（ENCODE_BYTES=0）；
# 省小过程、挪次序的几样全关的（gpu.mm 的 tidy，TIDY=0）；一块只给 64 个计时的格子、走得到「抄出来还格子」那条路的（TICK_BLOCK=64）
apart=0
for how in CONCURRENT=0 CONCURRENT=2 ENCODERS=1 ENCODE_BYTES=0 TIDY=0 TICK_BLOCK=64; do
    (cd "$work/run" && env "KEAINIE_D3D12_$how" timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/stderr-$how.txt" | tr -d '\r' | same > "$work/got-$how.tsv")
    if ! cmp -s "$work/got.tsv" "$work/got-$how.tsv"; then
        apart=1
        echo "$how 的跑法和平时的答得不一样："
        diff "$work/got.tsv" "$work/got-$how.tsv"
    fi
done
# 两次计算之间程序漏放了屏障，规范没说谁先谁后，所以不和真 Windows 比；可是我们自己挪次序不许把后一次挪到前面去（dxil.cpp 的 settle_commutes）
if [ "$(grep -c '^D3D12/info_line_up_peek[a-z_]*	right=\([1-9][0-9]*\) seen=\1$' "$work/ours.tsv")" != 16 ]; then
    apart=1
    echo "漏放屏障的两次计算，后一次没看见前一次写的："
    grep '^D3D12/info_line_up_peek' "$work/ours.tsv"
fi
grep -a '没做' "$work/stderr.txt"
echo "D3D12 $right / $total"
[ "$right" = "$total" ] && [ $apart = 0 ]
