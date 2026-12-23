#!/bin/bash
# SPDX-License-Identifier: MIT
# 随机流程比对：改了 base/d3d12/dxil 里的控制流就跑一遍。造几千段乱七八糟的流程，译文在 CPU 上跑，和解释执行的结果逐格比（flow/flow.py）。
# 同一批造四遍：平常的翻译器；一条语句都不许多抄的；从头就走「每块只写一遍」那条路的；最多套 3 层、深了就挪到外面写的。后三种平常很少走到，不单独跑就没人看着。
# 用法：flow.sh [每种配置几段，默认 250] [从第几号种子开始，默认 1] [别的 base/d3d12 文件夹] [工作文件夹]；全对退出 0。不碰显卡。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
count=${1:-250} seed=${2:-1} dxil="${3:-$here/../../base/d3d12}/dxil" work=${4:-$here/../../target/shader-corpus/flow}
rm -rf "$work"
mkdir -p "$work"
change() { # change <名字> <原来的> <换成的>：在拷贝里改一处，没找到就停（翻译器改了写法，这里要跟着改）
    mkdir -p "$work/$1.dxil"
    cp "$dxil"/* "$work/$1.dxil/"
    python3 -I - "$work/$1.dxil/dxil.cpp" "$2" "$3" <<'PY'
import sys
path, old, new = sys.argv[1:]
text = open(path, encoding="utf-8").read()
assert text.count(old) == 1, "dxil.cpp 里找不到：" + old
open(path, "w", encoding="utf-8").write(text.replace(old, new))
PY
}
change usual "MOST_AGAIN = 100" "MOST_AGAIN = 100"
change never "MOST_AGAIN = 100" "MOST_AGAIN = 0"
change once "std::string code = region(0, NONE);" "std::string code; messy = true;"
change shallow "MOST_NESTING = 64" "MOST_NESTING = 3"
for way in usual never once shallow; do clang++ -std=c++17 -O1 -w -I "$work/$way.dxil" -o "$work/$way" "$here/translate.cpp" "$work/$way.dxil/dxil.cpp" & done
wait
configs=('{}' '{"size":25,"jump":0.6,"ret":0.5}' '{"size":120,"depth":6,"arrays":1}' '{"free":0.7,"jump":0.5,"ret":0.4}' '{"fall":0.4,"free":0.4,"arrays":1}' '{"size":300,"depth":7,"jump":0.4,"free":0.3}')
pids=()
for way in usual never once shallow; do
    ( bad=0
      for i in "${!configs[@]}"; do
          python3 "$here/flow/flow.py" "$work/$way" "$work/$way-$i" "$((seed + i))" "$count" "${configs[$i]}" | sed "s/^/$way ${configs[$i]//[\"\/]/}：/" || bad=1
      done
      exit "$bad" ) &
    pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
