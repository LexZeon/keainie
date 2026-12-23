#!/bin/bash
# SPDX-License-Identifier: MIT
# 坏的着色器喂给翻译器，带地址、未定义行为检查器跑（bad.cpp）。改了读着色器那几段（dxil.cpp 的读位码、shex.h）就跑一遍。
# 用法：bad.sh [每份改几回，默认 200] [着色器文件…，不给就拿 tools/d3d12-probe/shaders 里现成的]；一样都没出事退出 0。不碰显卡。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work="$here/../../target/shader-corpus/bad"
turns=${1:-200}
[ $# -gt 0 ] && shift
mkdir -p "$work"
if [ $# = 0 ]; then
    rm -rf "$work/from"
    mkdir "$work/from"
    python3 -I - "$here/../d3d12-probe/shaders" "$work/from" <<'PY'
import glob, re, sys
for path in glob.glob(sys.argv[1] + "/*.h"):
    for name, numbers in re.findall(r"unsigned char (\w+)\[\d*\] = \{([^}]*)\}", open(path, encoding="utf-8").read()):
        open(sys.argv[2] + "/" + name, "wb").write(bytes(int(n, 0) for n in numbers.replace("\n", " ").split(",") if n.strip()))
PY
    set -- "$work"/from/*
fi
for arch in arm64 x86_64; do # 两样都编：整数除以 0，arm64 不崩、x86_64 崩，而发出去的那一份是 x86_64 的
    clang++ -arch "$arch" -std=c++17 -O1 -g -Wall -Wextra -Werror -Wno-missing-field-initializers -fsanitize=address,undefined -fno-sanitize-recover=undefined -I "$here/../../base/d3d12/dxil" \
        -o "$work/bad-$arch" "$here/bad.cpp" "$here/../../base/d3d12/dxil/dxil.cpp" &
done
wait
# symbolize=0：检查器自己起 atos 查符号时会卡住；要看是哪一行，拿报告里的地址 atos -o target/shader-corpus/bad/bad-arm64
status=0
files=("$@") pids=()
for ((i = 0; i < 6; i++)); do
    mine=()
    for ((k = i; k < ${#files[@]}; k += 6)); do mine+=("${files[$k]}"); done
    [ "$i" -gt 0 ] && [ ${#mine[@]} -eq 0 ] && continue
    ASAN_OPTIONS=symbolize=0:detect_stack_use_after_return=0 UBSAN_OPTIONS=symbolize=0 KEAINIE_LAST="$work/last$i" "$work/bad-arm64" "$turns" "${mine[@]}" > "$work/said$i" 2>&1 &
    pids+=("$!")
done
ASAN_OPTIONS=symbolize=0:detect_stack_use_after_return=0 UBSAN_OPTIONS=symbolize=0 KEAINIE_LAST="$work/last6" "$work/bad-x86_64" "$((turns / 10))" "${files[@]}" > "$work/said6" 2>&1 & # 转译着跑，慢，少改几回
pids+=("$!")
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
cat "$work"/said? | cut -c1-300 | sort | uniq -c
[ "$status" = 0 ] || echo "出事的那一份在 ${work}/last?"
exit "$status"
