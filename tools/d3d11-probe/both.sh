#!/bin/bash
# SPDX-License-Identifier: MIT
# D3D10、D3D11、Direct2D 和我们自己写的 D3D12 在同一个环境里能不能都用（ADR 0315）：
#   tools/d3d11-probe/both.sh <测试用的环境> [full]
# 环境的图形后端先设成 keainie-d3d12（keainie env set <环境> --graphics keainie-d3d12）；full 会占一下整个屏幕。
# 跑五种：开着 DXMT 的 NVIDIA 扩展只用 D3D11 的（显卡会报成别家的，两头要一致；另一种导入表里还写着 d3d12.dll）、只用 D3D11 的、
# 和 D3D12 混着用的、混着用而且 d3d12.dll 延迟装的。每种最后一行是 RESULT ok 才算过，错的那几步照打出来。
# KEAINIE 指要用哪个命令行，KEAINIE_D3D12 指用哪份编好的 D3D12（不给就用应用里带的）
set -u
[ $# -ge 1 ] || { echo "用法：both.sh <测试用的环境> [full]" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
keainie=${KEAINIE:-$here/../../target/Keainie.app/Contents/Helpers/keainie} name=$1
shift
"$here/build.sh" >/dev/null || exit 1
drive="${KEAINIE_HOME:-$HOME/.keainie}/envs/$name/prefix/drive_c"
[ -d "$drive" ] || { echo "没有这个环境：$name" >&2; exit 2; }
place="$drive/keainie-both" # 放 C 盘里跑：不用占盘符
mkdir -p "$place" || exit 1
trap 'rm -rf "${place:?}"' EXIT
cp "$here/../../target/d3d11-probe/both.exe" "$here/../../target/d3d11-probe/both-late.exe" "$place/"
status=0
for how in nvext nvext-late 11 mixed late; do # nvext 放前头：DXMT 下次不带它开时会把写进注册表的几个键删掉
    words=("$@")
    [ "$how" != 11 ] || words=(11 "$@")
    [[ "$how" != nvext* ]] || words=(11)
    unset DXMT_ENABLE_NVEXT
    [[ "$how" != nvext* ]] || export DXMT_ENABLE_NVEXT=1
    exe=both.exe
    [[ "$how" != *late ]] || exe=both-late.exe
    said=$(KEAINIE_D3D12_SHADER_STORE='' timeout 60 "$keainie" run "$name" "$place/$exe" ${words[@]+"${words[@]}"} 2>&1)
    log=$(printf '%s\n' "$said" | grep -o '/[^ ]*\.log' | head -1)
    lines=$(printf '%s\n' "$said"; [ -z "$log" ] || cat "$log")
    if printf '%s\n' "$lines" | tr -d '\r' | grep -q '^RESULT ok$'; then
        echo "$how ok"
    else
        echo "$how 错："
        printf '%s\n' "$lines" | grep -a -E '^[a-z0-9_]+ [0-9a-f]{8} |^RESULT|keainie-d3d12|c00000' | head -20
        status=1
    fi
done
exit $status
