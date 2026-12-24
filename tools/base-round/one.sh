#!/bin/bash
# SPDX-License-Identifier: MIT
# 一份小题（.c）在底座上跑一遍（不开窗口），马上和真 Windows 的答案逐题比。改一处、看一片题的时候用，不用等整卷。
#   tools/base-round/one.sh <x.c 或 x.exe> <真 Windows 的答案> <题名的开头> [输出存到哪]
# 真 Windows 的答案：文件夹（如 tools/nt-answers/window）、take-section.py 取回来的 .tsv，或者 tools/ask-windows/ask.sh 的结果。
# 程序照「题名<tab>答案」一行一题地打。环境变量同 try.sh：KEAINIE_BASE_RT 必须，TRY_BASE 换底座（比新旧时各跑一遍、各存一份，再用 diff.py），
# TRY_LIBS 默认带窗口题常用的几个库。要开真窗口的题给 ONE_SHOW=1。
# 全对、程序也好好退出（退出码 0）答 0；有没对的、或者程序崩了、超时、退出码不是 0 答 1；没跑起来、一道都没比答 2。
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 3 ] || { sed -n '4p' "$0" >&2; exit 2; }
source=$1 answers=$2 prefix=$3 out=${4:-}
work=$(mktemp -d "${TMPDIR:-/tmp}/base-one.XXXXXX") || exit 1
trap 'rm -rf "${work:?}"' EXIT
[ -n "$out" ] || out=$work/ours.tsv
[ -n "${ONE_SHOW:-}" ] || export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
TRY_LIBS=${TRY_LIBS--ladvapi32 -luser32 -lgdi32 -lole32 -lshell32 -luuid} "$here/try.sh" "$source" > "$out" 2> "$work/said.txt"
ran=$?
cat "$work/said.txt" >&2
[ "$ran" = 0 ] || { echo "没跑起来（编不过，或者参数、环境变量不对），没比" >&2; exit 2; }
python3 -I "$here/wrong.py" "$out" "$answers" "$prefix"
code=$?
# 程序怎么退的 try.sh 只打一行，它自己总答 0
ended=$(sed -n 's/^---- 退出 \([0-9]*\)；.*/\1/p' "$work/said.txt" | tail -1)
if [ "$ended" != 0 ]; then
    echo "程序没好好退出：退出码 ${ended:-不知道}（124 是到 120 秒被停掉，128 以上多半是崩了）"
    [ "$code" != 0 ] || code=1
fi
exit "$code"
