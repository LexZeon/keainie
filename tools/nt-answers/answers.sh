#!/bin/bash
# SPDX-License-Identifier: MIT
# 标准答案机（B109）：同一个探针在真 Windows、Keainie Wine 和自己的底座上各跑一遍，逐题比对。
#
# 用法：answers.sh build <输出.exe>              编译探针（要 mingw-w64）
#       answers.sh compare <被测的答案.tsv>      和 windows/ 里的标准答案比，列出没对上的题和分数
#       answers.sh ratchet <新的答案.tsv> <以前的答案.tsv>   门禁：以前对的题不许变错；新加的题可以先错着，会列出来
#       answers.sh --self-test
# 标准答案由 .github/workflows/answers.yml 在 GitHub 的真 Windows 上跑出来，人看过再放进 windows/，不手写、不照着 Wine 改。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

compare() { LC_ALL=C awk -f "$here/compare.awk" "$@"; }

wrong() { compare "$@" | awk -F '\t' '$1 == "没对上" { print $2 }' | LC_ALL=C sort; }
ratchet() { # ratchet <新> <旧> <标准答案>…
    local new=$1 old=$2 id asked was_wrong back=0
    shift 2
    asked=$(cut -f1 "$old")
    was_wrong=$(wrong "$old" "$@")
    while read -r id; do
        if ! grep -qxF "$id" <<<"$asked"; then
            echo "新题，还没对：$id"
        elif ! grep -qxF "$id" <<<"$was_wrong"; then
            echo "退步了：$id"
            back=1
        fi
    done < <(wrong "$new" "$@")
    return "$back"
}

case "${1:-}" in
build)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -Wno-cast-function-type -o "$2" "$here/probe.c"
    ;;
compare)
    compare "$2" "$here"/windows/*.tsv
    ;;
ratchet)
    for f in "$2" "$3"; do compare "$f" "$here"/windows/*.tsv >/dev/null || { echo "没跑完，不能比：$f" >&2; exit 1; }; done
    ratchet "$2" "$3" "$here"/windows/*.tsv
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
    # 门禁：以前对的变错要拦；新加的题没对只列出来；没跑完要报错
    printf 'NtClose/ok\t0\nNtClose/null\tC8\nNtOpenKey/x\t1\nEND\tok\n' >"$d/b"
    got=$(ratchet "$d/got" "$d/b" "$d/a") && { echo "对答案的自测没过：退步没拦住" >&2; exit 1; }
    want='退步了：NtOpenKey/x
新题，还没对：NtOpenKey/y
新题，还没对：NtWriteFile/z'
    [ "$got" = "$want" ] || { echo "对答案的自测没过（门禁）：$got" >&2; exit 1; }
    ratchet "$d/a" "$d/b" "$d/a" >/dev/null || { echo "对答案的自测没过：没退步却拦了" >&2; exit 1; }
    printf 'NtClose/ok\t0\n' >"$d/b"
    compare "$d/b" "$d/a" >/dev/null && { echo "对答案的自测没过：没跑完却算成功" >&2; exit 1; }
    echo "对答案的自测通过"
    ;;
*)
    sed -n '3,10p' "$0" >&2
    exit 2
    ;;
esac
