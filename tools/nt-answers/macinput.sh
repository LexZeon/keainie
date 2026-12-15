#!/bin/bash
# SPDX-License-Identifier: MIT
# Mac 真输入题（macinput.c，ADR 0272）在底座上跑一次：底座照 macinput/script.txt 往 AppKit 的事件队列放造好的键盘、鼠标、滚轮事件
# （KEAINIE_BASE_FAKE_INPUT），和真的键盘鼠标走同一条路；程序打出的和 macinput/expected.tsv 逐行比。
# 期望的照 ADR 0271 里真 Windows 答过的规矩写；会开一个真的 Mac 窗口 3 秒（跑的时候别碰键盘鼠标）。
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
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$work/macinput.exe" "$here/macinput.c" -luser32 -lgdi32
cd "$work"
KEAINIE_BASE_FAKE_INPUT="$here/macinput/script.txt" timeout 60 "$base" --ntdll-start "$ntdll" macinput.exe \
    > out.txt 2> err.txt || echo "退出 $?" >> err.txt
tr -d '\r' < out.txt > answers.tsv
want=$here/macinput/expected.tsv
total=$(wc -l < "$want" | tr -d ' ')
same=$(grep -cxFf "$want" answers.tsv || true)
echo "Mac 输入 ${same} / ${total}"
diff "$want" answers.tsv
