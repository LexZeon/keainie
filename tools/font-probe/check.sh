#!/bin/bash
# SPDX-License-Identifier: MIT
# 连着开几次新会话，每次数一遍 Mac 的字体在不在：注册表里登记了几条、DirectWrite 认得几种、有没有 Arial（probe.cpp）。
# 为什么要连开几次：Wine 开会话时会把自己以前登记的外来字体从注册表里删掉，头一次是好的、第二次才没了（v5-74，Steam 的窗口因此出不来）。
# 用法：check.sh <keainie> <环境> [几次，默认 3]；每次都不少于 50 种、每次一样多才退出 0。环境里的程序会被停掉，别拿正在用的环境跑。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 2 ] || { echo "用法：check.sh <keainie> <环境> [几次]" >&2; exit 2; }
keainie=$1 env=$2 times=${3:-3}
home=${KEAINIE_HOME:-$HOME/.keainie}
work="$here/../../target/font-probe"
mkdir -p "$work"
x86_64-w64-mingw32-g++ -std=c++17 -O1 -Wall -Wextra -Werror -static -o "$work/probe.exe" "$here/probe.cpp" -ldwrite -lgdi32 -ladvapi32 -luuid
runtime=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["runtime"])' "$home/envs/$env/keainie.json")
server=$(find "$home/runtimes/$runtime" -name wineserver -path '*/bin/*' | head -1)
first=
for ((i = 1; i <= times; i++)); do
    WINEPREFIX="$home/envs/$env/prefix" "$server" -k || true # 上一个会话还开着就先停，这样每次都是新的
    log=$("$keainie" run "$env" "$work/probe.exe" 2>&1 | grep -o '/[^ ]*\.log' | head -1) # 程序打的字在这一次的日志里
    said=$(tr -d '\r' < "$log" | grep -aE '^(arial|registered|dwrite|dwrite-arial|gdi|width) ' | tr '\n' ' ') || true
    echo "第 ${i} 次：${said}"
    known=$(sed -n 's/.*dwrite \([0-9]*\) .*/\1/p' <<< "$said")
    [ "${known:-0}" -ge 50 ] || { echo "DirectWrite 只认得 ${known:-0} 种字体" >&2; exit 1; }
    [ -z "$first" ] || [ "$first" = "$said" ] || { echo "和第一次不一样" >&2; exit 1; }
    first=$said
done
WINEPREFIX="$home/envs/$env/prefix" "$server" -k || true
