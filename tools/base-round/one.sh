#!/bin/bash
# SPDX-License-Identifier: MIT
# 一份小题（.c）在底座上跑一遍（不开窗口），马上和真 Windows 的答案逐题比。改一处、看一片题的时候用，不用等整卷。
#   tools/base-round/one.sh <x.c 或 x.exe> <真 Windows 的答案> <题名的开头> [输出存到哪]
# 真 Windows 的答案：文件夹（如 tools/nt-answers/window）、take-section.py 取回来的 .tsv，或者 tools/ask-windows/ask.sh 的结果。
# 程序照「题名<tab>答案」一行一题地打。环境变量同 try.sh：KEAINIE_BASE_RT 必须，TRY_BASE 换底座（比新旧时各跑一遍、各存一份，再用 diff.py），
# TRY_LIBS 默认带窗口题常用的几个库。要开真窗口的题给 ONE_SHOW=1。全对答 0，有没对的答 1。
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 3 ] || { sed -n '4p' "$0" >&2; exit 2; }
source=$1 answers=$2 prefix=$3 out=${4:-}
work=$(mktemp -d "${TMPDIR:-/tmp}/base-one.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
[ -n "$out" ] || out=$work/ours.tsv
[ -n "${ONE_SHOW:-}" ] || export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
TRY_LIBS=${TRY_LIBS--ladvapi32 -luser32 -lgdi32 -lole32 -lshell32 -luuid} "$here/try.sh" "$source" > "$out" 2> "$work/said.txt" || echo "程序没好好退出"
cat "$work/said.txt" >&2
python3 -I "$here/wrong.py" "$out" "$answers" "$prefix"
