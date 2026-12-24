#!/bin/bash
# SPDX-License-Identifier: MIT
# 让火狐开出窗口时出的题：编好、在底座上跑，和真 Windows Server 2025 的答案（*.windows.txt，拿 tools/ask-windows/ask.sh 问的）一行行比。
#   check.sh <keainie-base> <运行时的 ntdll.dll> [题名…]
# 题：thr 新线程的 TLS 指针和小栈；leaf 自己生成的代码里出错；nccalc 自己画标题栏的窗口；tzq 只有答案（它要改时区，底座上由
# base_nt::zone 的单元测试照着对）。
set -u
base=${1:?底座在哪} ntdll=${2:?ntdll.dll 在哪}; shift 2
here=$(cd "$(dirname "$0")" && pwd); work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
libs() { case $1 in nccalc) echo -lgdi32 -luser32 ;; esac; }
bad=0
for name in ${*:-thr leaf nccalc}; do
    # shellcheck disable=SC2046
    x86_64-w64-mingw32-gcc -O2 -o "$work/$name.exe" "$here/$name.c" $(libs "$name") || exit 2
    KEAINIE_BASE_HEADLESS=1 "$base" --ntdll-start "$ntdll" "$work/$name.exe" 2>"$work/$name.err" | tr -d '\r' | grep '^答 ' >"$work/$name.txt"
    if diff "$here/$name.windows.txt" "$work/$name.txt"; then
        echo "$name：$(wc -l <"$work/$name.txt" | tr -d ' ') 行都一样"
    else
        bad=1; tail -5 "$work/$name.err"
    fi
done
exit $bad
