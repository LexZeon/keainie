#!/bin/sh
# SPDX-License-Identifier: MIT
# 编这个文件夹里的两个小程序：desk（看桌面、叫到最前面）、act（发键鼠）。成品放在 <放哪>，不给就是 target/game-drive/（不进 git）。源码没变就不重编。
#   tools/game-drive/build.sh [放哪]
# 要 Xcode 命令行工具的 swiftc。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-"$here/../../target/game-drive"}
mkdir -p "$out"
for name in desk act; do
    [ "$out/$name" -nt "$here/$name.swift" ] || swiftc -O -o "$out/$name" "$here/$name.swift"
done
