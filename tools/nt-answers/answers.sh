#!/bin/bash
# SPDX-License-Identifier: MIT
# 标准答案机（B109）：同一个探针在真 Windows、Keainie Wine 和自己的底座上各跑一遍，逐题比对。
#
# 用法：answers.sh build <输出.exe>              编译探针（要 mingw-w64）
#       answers.sh build-single <输出.dll>       编译「单题」的小 dll，只有 64 位（ADR 0130）
#       answers.sh build-start <输出.exe>        编译问「启动时拿到什么」的小程序，只有 64 位；答案在 start/，不算分
#       answers.sh build-hello <输出.exe>        编译底座第 ① 关要跑的最小 exe，只有 64 位
#       answers.sh build-window <输出.exe>       编译开窗口的探路小程序（ADR 0214），只有 64 位；答案在 window/，不算分
#       answers.sh build-console <输出.exe>      编译控制台题（里程碑 M1），只有 64 位；答案在 console/，底座在伪终端里答
#       answers.sh compare <被测的答案.tsv>      和 windows/ 里的标准答案比，列出没对上的题和分数
#       answers.sh ratchet <新的答案.tsv> <以前的答案.tsv>   门禁：以前对的题不许变错；新加的题可以先错着，会列出来
#       （32 位的答案前面加 ANSWERS=windows32，和 windows32/ 里的比；编译时 CC=i686-w64-mingw32-gcc）
#       answers.sh --self-test
# 标准答案由 .github/workflows/answers.yml 在 GitHub 的真 Windows 上跑出来，人看过再放进 windows/，不手写、不照着 Wine 改。
# windows-11-desktop.tsv 是一台 Windows 11 桌面机的，只记和服务器版不一样的题：两种答案都算对。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
standard=$here/${ANSWERS:-windows}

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
build-single)
    # 不许把循环换成 memset：它什么都不导入
    x86_64-w64-mingw32-gcc -O2 -fno-tree-loop-distribute-patterns -Wall -Wextra -Wno-cast-function-type -shared -nostdlib -Wl,--entry=0 -o "$2" "$here/single.c"
    ;;
build-start)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -municode -o "$2" "$here/start.c"
    ;;
build-window)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -o "$2" "$here/window.c" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    ;;
build-console)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -o "$2" "$here/console.c"
    ;;
build-hello)
    "${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -nostdlib -Wl,-e,start -Wl,--subsystem,console -o "$2" "$here/hello.c" -lntdll
    ;;
compare)
    compare "$2" "$standard"/*.tsv
    ;;
ratchet)
    for f in "$2" "$3"; do compare "$f" "$standard"/*.tsv >/dev/null || { echo "没跑完，不能比：$f" >&2; exit 1; }; done
    ratchet "$2" "$3" "$standard"/*.tsv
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
    sed -n '4,/--self-test/p' "$0" >&2
    exit 2
    ;;
esac
