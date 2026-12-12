#!/bin/bash
# SPDX-License-Identifier: MIT
# 标准答案机（B109）：同一个探针在真 Windows、Keainie Wine 和自己的底座上各跑一遍，逐题比对。
#
# 用法：answers.sh build <输出.exe>              编译探针（要 mingw-w64）
#       answers.sh compare <被测的答案.tsv>      和 windows/ 里的标准答案比，列出没对上的题和分数
#       answers.sh --self-test
# 标准答案由 .github/workflows/answers.yml 在 GitHub 的真 Windows 上跑出来，人看过再放进 windows/，不手写、不照着 Wine 改。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

compare() { LC_ALL=C awk -f "$here/compare.awk" "$@"; }

case "${1:-}" in
build)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -Wno-cast-function-type -o "$2" "$here/probe.c"
    ;;
compare)
    compare "$2" "$here"/windows/*.tsv
    ;;
--self-test)
    d=$(mktemp -d)
    trap 'rm -f "$d"/got "$d"/a "$d"/b; rmdir "$d"' EXIT
    printf 'NtClose/ok\t0\nNtClose/null\tC8\nNtOpenKey/x\t1\nNtOpenKey/y\t9\nNtWriteFile/z\t5\r\nEND\tok\n' >"$d/a"
    printf 'NtClose/ok\t0\nNtClose/null\tC8\nNtOpenKey/x\t2\nNtOpenKey/y\t9\nNtWriteFile/z\t5\nEND\tok\n' >"$d/b"
    printf 'NtClose/ok\t0\nNtClose/null\tC8\nNtOpenKey/x\t2\nNtOpenKey/y\t7\nEND\tok\n' >"$d/got"
    got=$(compare "$d/got" "$d/a" "$d/b" | tr '\t' ' ')
    want='没对上 NtOpenKey/y 标准：9 实际：7
没对上 NtWriteFile/z 标准：5 实际：没有回答
题 3 / 5
分数 1 / 3
没全对的调用 NtOpenKey(1/2) NtWriteFile(0/1)'
    if [ "$got" != "$want" ]; then
        diff <(echo "$want") <(echo "$got") || true
        echo "对答案的自测没过" >&2
        exit 1
    fi
    echo "对答案的自测通过"
    ;;
*)
    sed -n '3,9p' "$0" >&2
    exit 2
    ;;
esac
