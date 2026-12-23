#!/bin/bash
# SPDX-License-Identifier: MIT
# 我们写的 H.264 解码器（base/media）整个过一遍，和真 Windows 的答案比：在 Wine 的一个环境里跑 h264.cpp，约 40 秒。
# ours.sh <环境> [编好的 dll 夹]：环境的图形后端要是 keainie-d3d12（解码器和它放在一起）；没给夹子就现编一份
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
name=${1:?哪个环境}
work=$root/target/media-probe/ours # 固定一个地方：每换一个文件夹，环境里就多占一个盘符
rm -rf "${work:?}"
mkdir -p "$work"
libs=${2:-}
[ -z "$libs" ] || libs=$(cd "$libs" && pwd) # 下面要换文件夹，先认清是哪里
keainie=${KEAINIE:-$root/target/release/keainie}
keainie=$(cd "$(dirname "$keainie")" && pwd)/$(basename "$keainie")
if [ -z "$libs" ]; then
    libs=$work/libs
    "$root/base/d3d12/build.sh" "$libs" >"$work/build.txt" 2>&1 && "$root/base/media/build.sh" "$libs" >>"$work/build.txt" 2>&1 || { tail -20 "$work/build.txt"; exit 1; }
fi
cd "$here" # 小视频是照这里的相对路径夹进去的
x86_64-w64-mingw32-g++ -std=c++17 -O2 -Wall -Wextra -Wno-missing-field-initializers -Wa,-W -static -o "$work/h264.exe" h264.cpp \
    -lmfplat -lmfuuid -lole32 -loleaut32 -ld3d11 -ldxgi -luuid -lstrmiids -lwmcodecdspuuid
said=$(KEAINIE_D3D12=$libs KEAINIE_MEDIA_TRACE=1 "$keainie" run "$name" "$work/h264.exe")
log=$(grep -o '/[^ ]*\.log' <<<"$said" | tail -1)
# 走的得是我们这份，不是 Wine 自带的
grep -a -q '^keainie-media: ' "$log" || { echo "没走我们的解码器，看 $log" >&2; exit 1; }
grep -a '^MF/' "$log" >"$work/ours.tsv"
python3 -I "$here/compare.py" "$here/answers/windows-11.tsv" "$work/ours.tsv" "$here/answers/gaps.tsv"
