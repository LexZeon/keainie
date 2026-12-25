#!/bin/bash
# SPDX-License-Identifier: MIT
# 测「GPU 卡住的保险」（base/d3d12/unix/gpu.mm）：交出去的命令太久没做完，就不再往 GPU 交、报设备挂起；程序还不退就停掉进程。
#   tools/d3d12-probe/hang.sh <keainie-base> <ntdll.dll> <工作文件夹>
# 这个没有真 Windows 的答案可比（真 Windows 上是系统重置 GPU，软件适配器不会卡），只在本机测我们自己说好的行为。
# 用探针的 --long：一个 1 x 65535 x z 组的算，这台机器（M2 Max）上 z=30000 约 3 秒，做得完，不会真把 GPU 卡死。
# 四种情形：① 默认的门槛（20 秒）不误报；② 门槛 0.5 秒：半秒多就放行，围栏走到头，设备答挂起，后面再交的也不卡；
# ③ 程序赖着不走：过了宽限被停掉（退出码 137）；④ 门槛设 0 是关掉。都对答 0，最后一行打「卡住的保险 对的 / 4」。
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
z=${KEAINIE_HANG_TEST_Z:-30000}
probe() { (cd "$work/run" && timeout 60 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe --long "$@" 2>> "$work/hang-stderr.txt" | tr -d '\r'); }
: > "$work/hang-stderr.txt"
right=0
field() { echo "$1" | grep "^D3D12/$2	" | tr ' \t' '\n\n' | grep "^$3=" | cut -d= -f2; }

out=$(probe "$z")
ms=$(field "$out" long_dispatch ms)
if [ "$(field "$out" long_dispatch removed)" = 00000000 ] && [ "$(field "$out" long_dispatch fence_max)" = 0 ] && [ "${ms:-0}" -ge 1000 ]; then right=$((right + 1)); else echo "① 默认门槛不该报卡住（这个算要做 1 秒以上才测得出东西，现在 ${ms:-?} 毫秒，太快就调大 KEAINIE_HANG_TEST_Z）："; echo "$out"; fi

# 交完记录里只该有头一个：卡住以后再交的（探针后面那个小的）不许真交给 GPU
: > "$work/hang-submit.log"
out=$(KEAINIE_D3D12_SUBMIT_LOG="$work/hang-submit.log" KEAINIE_D3D12_HANG_SECONDS=0.5 KEAINIE_D3D12_HANG_EXIT_SECONDS=0 probe "$z")
took=$(field "$out" long_dispatch ms)
if [ "$(grep -c '^交' "$work/hang-submit.log")" = 1 ] && grep -q '^卡住 1$' "$work/hang-submit.log" && [ "$(field "$out" long_dispatch removed)" = 887a0006 ] && [ "$(field "$out" long_dispatch fence_max)" = 1 ] && [ "${took:-9999}" -lt "${ms:-0}" ] &&
    [ "$(field "$out" long_dispatch_after removed)" = 887a0006 ] && [ "$(field "$out" long_dispatch_after wait)" = 0 ] && echo "$out" | grep -q '^D3D12/long_dispatch_left'; then
    right=$((right + 1))
else echo "② 门槛 0.5 秒该报设备挂起并放行："; echo "$out"; fi

out=$(KEAINIE_D3D12_HANG_SECONDS=0.5 KEAINIE_D3D12_HANG_EXIT_SECONDS=1 probe "$z" 8000; echo "exit=${PIPESTATUS[0]}")
if echo "$out" | grep -q 'removed=887a0006' && ! echo "$out" | grep -q '^D3D12/long_dispatch_left' && grep -q -a '停掉这个进程' "$work/hang-stderr.txt"; then right=$((right + 1)); else echo "③ 赖着不走的该被停掉："; echo "$out"; fi

out=$(KEAINIE_D3D12_HANG_SECONDS=0 probe "$z")
if [ "$(field "$out" long_dispatch removed)" = 00000000 ] && [ "$(field "$out" long_dispatch fence_max)" = 0 ]; then right=$((right + 1)); else echo "④ 门槛 0 是关掉："; echo "$out"; fi

echo "卡住的保险 $right / 4"
[ "$right" = 4 ]
