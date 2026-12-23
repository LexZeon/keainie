#!/bin/bash
# SPDX-License-Identifier: MIT
# 拿 Godot（MIT，https://godotengine.org）当考题：scene/ 里一个场景，一步开一样效果，画 40 帧、存一张图。
#   tools/godot-bench/run.sh <环境> <出图文件夹> <d3d12|vulkan|opengl3> [哪几步，逗号隔开] [最多几秒=240]
# 它的 D3D12 着色器是 Mesa 从 SPIR-V 编成 DXIL 的，能考出微软编译器从不生成的写法。换后端跑两遍，用 compare.py 逐张比；真 Windows 那份用 windows.sh。
# 从官方下 Godot 4.8（核对摘要），放在 target/godot，用完删掉就行。会开窗口。拿别的 d3d12.dll 跑：设 KEAINIE_D3D12。
set -eu
[ $# -ge 3 ] || { echo "用法：run.sh <环境> <出图文件夹> <d3d12|vulkan|opengl3> [哪几步] [最多几秒]" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd) root=$(cd "$(dirname "$0")/../.." && pwd)
env=$1 driver=$3 steps=${4:-} most=${5:-240} app=$root/target/godot/app
mkdir -p "$2" "$app" && out=$(cd "$2" && pwd)
url="" sum="" exe=""
# shellcheck source-path=SCRIPTDIR
. "$here/version.sh"
if [ ! -f "$app/$exe" ]; then
    curl -fsSL -o "$app/godot.zip" "$url"
    echo "$sum  $app/godot.zip" | shasum -a 256 -c - > /dev/null
    unzip -q -o "$app/godot.zip" -d "$app" && rm "$app/godot.zip"
fi
# 环境里只看得到程序自己的文件夹（P:），场景和图都放在旁边
rm -rf "$app/scene" "$app/pictures" && cp -R "$here/scene" "$app/scene" && mkdir "$app/pictures"
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
"${KEAINIE:-$root/target/release/keainie}" run "$env" "$app/$exe" -- --path 'P:\scene' --rendering-driver "$driver" --verbose -- 'P:\pictures' "$steps" > "$out/run.txt" 2>&1 &
job=$!
for ((i = 0; i < most; i++)); do
    sleep 1
    pgrep -f "$exe" > /dev/null || [ $i -lt 15 ] || break
done
pkill -f "$exe" || true
wait $job || true
cp "$app"/pictures/*.png "$out/" 2> /dev/null || { echo "一张图也没有，看 $out/run.txt" >&2; exit 1; }
# 它说的话 Wine 写进了环境的日志
log=$(find ~/.keainie/logs -name "$env-*.log" -newer "$app/scene" -print | sort | tail -1)
[ -z "$log" ] || cp "$log" "$out/wine.log"
cat "$out"/run.txt "$out"/wine.log 2> /dev/null | grep -a '^步\|^烤\|^驱动\|做完\|ERROR\|WARNING' | sort -u | cut -c1-200 | head -50
