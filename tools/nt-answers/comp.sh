#!/bin/bash
# SPDX-License-Identifier: MIT
# 照三份 windows-2025.tsv 和 wincomp/controller.txt，每段另起进程。用法：comp.sh <底座运行时> <新的工作夹>
# 在仓库根运行，先照 docs/research/composition.md 生成 Wine 头。真显卡也用无窗口模式。
set -eu
if [ "$#" != 2 ] || [ -e "$2" ]; then
    echo "用法：$0 <底座运行时> <没有的工作夹>" >&2
    exit 2
fi
rt=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$2"
work=$(cd "$2" && pwd)
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_HOME="$work/home"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$KEAINIE_HOME" "$work/tmp"
export TMPDIR="$work/tmp"
bad=0
# 两种位数各用实测的底。没有 Metal 时 dcomp 只剩初始化，退出码和离线组另外检查。
while read -r name floor64 floor32; do
    if ! nice make -j 4 -f "$here/composition.mk" probe="$name" out="$work/bin" > "$work/$name-cc.txt" 2>&1; then
        echo "$name 没编过，见 $work/$name-cc.txt" >&2
        bad=1
        continue
    fi
    for arch in x86_64 i386; do
        floor=$floor64
        if [ "$arch" = i386 ]; then floor=$floor32; fi
        python3 -I "$here/compscore.py" "$rt" "$work" "$name" "$arch" "$floor" || bad=1
    done
done << 'LIST'
dispatchq 819 819
dcomp 14 14
wincomp 1680 1676
LIST
exit "$bad"
