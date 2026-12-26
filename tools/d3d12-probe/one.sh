#!/bin/bash
# SPDX-License-Identifier: MIT
# 拿一份编好的 dll 只看探针的某几行，不用每次跑完整的 ours.sh（比改前改后、看故意弄坏的抓不抓得到）：
#   tools/d3d12-probe/one.sh <keainie-base> <ntdll.dll> <base/d3d12/build.sh 编出来的文件夹> <工作文件夹> '<grep 的样式>'
# 探针整个照跑（前后的题会互相影响，只挑一题跑不算数），打样式对上的行，和真 Windows 的答案不一样的在后面标出来。
# 探针编在工作文件夹里，probe.cpp 比它新才重编。环境变量（KEAINIE_D3D12_TIDY 这些）照样传进去。
set -eu
export KEAINIE_D3D12_SHADER_STORE=${KEAINIE_D3D12_SHADER_STORE-} # 不写进用户的着色器文件夹
[ $# = 5 ] || { echo "用法：one.sh <keainie-base> <ntdll.dll> <dll 文件夹> <工作文件夹> '<样式>'" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
base=$1 ntdll=$2 dlls=$(cd "$3" && pwd) work=$4 want=$5
mkdir -p "$work"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
exe="$work/d3d12-probe.exe"
[ "$exe" -nt "$here/probe.cpp" ] || x86_64-w64-mingw32-g++ -std=c++17 -O2 -static -w -o "$exe" "$here/probe.cpp" -ld3d12 -ldxgi -ldxguid -luuid
for one in dxgi d3d12; do ln -sf "$dlls/x86_64-windows/$one.dll" "$work/$one.dll"; done
cd "$work"
status=0
KEAINIE_D3D12_HANG_SECONDS=${KEAINIE_D3D12_HANG_SECONDS-4} timeout 90 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> stderr.txt | tr -d '\r' > said.tsv || status=$?
grep -q '^END	ok$' said.tsv || { echo "没跑完（退出 ${status}），最后几行："; tail -3 said.tsv; tail -3 stderr.txt; status=1; }
grep -e "$want" said.tsv | while IFS= read -r line; do
    name=${line%%	*}
    right=$(grep "^$name	" "$here/answers/windows-2025.tsv" | head -1 || true)
    [ -z "$right" ] || [ "$right" = "$line" ] || line="$line    <- 真 Windows：${right#*	}"
    echo "$line"
done
exit $status
