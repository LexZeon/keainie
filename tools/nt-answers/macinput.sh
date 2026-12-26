#!/bin/bash
# SPDX-License-Identifier: MIT
# Mac 真输入题（macinput.c，ADR 0272）在底座上跑一次：底座照 macinput/script.txt 往 AppKit 的事件队列放造好的键盘、鼠标、滚轮事件
# （KEAINIE_BASE_FAKE_INPUT），和真的键盘鼠标走同一条路；程序打出的和 macinput/expected.tsv 逐行比。
# 期望的照 ADR 0271 里真 Windows 答过的规矩写（切全屏、切回来以后各多一条鼠标移动：窗口在鼠标下面动了，`Window/un_move_within`）；会开一个真的 Mac 窗口几秒（跑的时候别碰键盘鼠标）；两次 F11 切无边框全屏再切回来，
# 菜单栏和 Dock 会藏起来一下（ADR 0280）；最后两次 Cmd-Q，第二次程序答应，底座结束进程，也比退出码（ADR 0279）。
# 用法：tools/nt-answers/macinput.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1
ntdll=$2
work=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work"
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -o "$work/macinput.exe" "$here/macinput.c" -luser32 -lgdi32
cd "$work"
code=0
KEAINIE_BASE_FAKE_INPUT="$here/macinput/script.txt" timeout 60 "$base" --ntdll-start "$ntdll" macinput.exe \
    > out.txt 2> err.txt || code=$?
tr -d '\r' < out.txt > answers.tsv
# 退出码也比（ADR 0279：第二次 Cmd-Q 程序答应了，底座结束进程）
printf 'EXIT\t%s\n' "$code" >> answers.tsv
want=$here/macinput/expected.tsv
total=$(wc -l < "$want" | tr -d ' ')
same=$(grep -cxFf "$want" answers.tsv || true)
echo "Mac 输入 ${same} / ${total}"
diff "$want" answers.tsv
