#!/bin/bash
# SPDX-License-Identifier: MIT
# 复制以后点「退出」，内容还在不在（clipquit.c）。不开窗口，用一块起了名的剪贴板，不碰用户的。
# 用法：tools/nt-answers/clipquit.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1
ntdll=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3/stage"
work=$(cd "$3" && pwd)
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -o "$work/clipquit.exe" "$here/clipquit.c" -luser32
cd "$work"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PASTEBOARD="org.keainie.clipquit.$$"
run() { timeout 60 "$base" --ntdll-start "$ntdll" clipquit.exe "$@" 2>> err.txt | tr -d '\r'; }
: > stage/in
: > copy.txt
KEAINIE_BASE_STAGE="$work/stage" run copy > copy.txt &
for _ in $(seq 1 200); do
    grep -q ready copy.txt && break
    sleep 0.1
done
echo quit >> stage/in
wait
want=$'ready\nclose\nrender_all\npaste 9000 51fa 4ee5 540e'
got=$(cat copy.txt && run paste)
if [ "$got" = "$want" ]; then
    echo "退出以后还在 1 / 1"
else
    echo "退出以后还在 0 / 1"
    diff <(echo "$want") <(echo "$got")
fi
