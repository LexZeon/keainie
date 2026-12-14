#!/bin/bash
# SPDX-License-Identifier: MIT
# 真程序的记分（ADR 0241）：run.sh 打的一份，和真 Windows 两版（windows/windows-2022.tsv、windows-2025.tsv）比，
# 一题和任一版一样算对。打「真程序 对了 / 真 Windows 答了几题」，再列出不对的题。
set -euo pipefail
if [ $# -ne 1 ]; then
    echo "用法：$0 <run.sh 打的那一份>" >&2
    exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
awk -F'\t' '
    FNR == 1 { file++ }
    file == 1 { got[$1] = $0; next }
    { want[$1] = want[$1] SUBSEP $0 }
    END {
        for (k in want) {
            total++
            if ((k in got) && index(want[k] SUBSEP, SUBSEP got[k] SUBSEP)) right++
            else wrong = wrong "\n不对：" k
        }
        printf "真程序 %d / %d%s\n", right, total, wrong
    }
' "$1" "$here/windows/windows-2022.tsv" "$here/windows/windows-2025.tsv"
