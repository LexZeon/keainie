#!/bin/bash
# SPDX-License-Identifier: MIT
# 在底座上临时试一个小程序（ADR 0257 那一轮的流程改进）：每次用一个新的、用完就删的底座文件夹（KEAINIE_HOME），
# 试验建的文件、改的注册表不留在 ~/.keainie/base 里（那一轮试 CSIDL_FLAG_CREATE，在真的 C: 盘上多建了 users\crossover）。
#
# 用法：tools/base-round/try.sh <x.c 或 x.exe> [程序的参数…]
#   KEAINIE_BASE_RT   运行时副本（必须，里面有 lib/wine/x86_64-windows/ntdll.dll）
#   TRY_BASE          用哪个 keainie-base（默认 $CARGO_TARGET_DIR/x86_64-apple-darwin/release/keainie-base）
#   TRY_LIBS          编 .c 时多链的库，比如 "-lshell32 -lole32 -luuid"
#   TRY_KEEP=1        留下底座文件夹，结尾打出它在哪
# 程序的输出原样打出（去掉 \r）；底座说的话放在临时文件夹的 err.txt，结尾列出底座还没做的系统调用、NtUserMessageCall 的种类。
set -euo pipefail
src=${1:?用法：try.sh <x.c 或 x.exe> [参数…]}
shift
RT=${KEAINIE_BASE_RT:?要 KEAINIE_BASE_RT（运行时副本）}
base=${TRY_BASE:-${CARGO_TARGET_DIR:?要 TRY_BASE 或 CARGO_TARGET_DIR}/x86_64-apple-darwin/release/keainie-base}
work=$(mktemp -d "${TMPDIR:-/tmp}/base-try.XXXXXX")
case "$src" in
    *.c)
        exe="$work/$(basename "${src%.c}").exe"
        # shellcheck disable=SC2086 # TRY_LIBS 是几项，要拆开
        x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$exe" "$src" ${TRY_LIBS:-}
        ;;
    *.exe) exe="$work/$(basename "$src")" && cp "$src" "$exe" ;;
    *) echo "要 .c 或 .exe：$src" >&2 && exit 2 ;;
esac
status=0
(cd "$work" && KEAINIE_BASE_NOTES=1 KEAINIE_BASE_LANG="${KEAINIE_BASE_LANG:-en-US}" KEAINIE_HOME="$work/home" timeout 120 "$base" --ntdll-start "$RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" "$@" 2> "$work/err.txt") | tr -d '\r' || status=$?
missing=$(grep -oE '还没做这个系统调用：[A-Za-z0-9]*|还没做这种 NtUserMessageCall：0x[0-9a-f]*' "$work/err.txt" |
    sed -e 's/.*系统调用：//' -e 's/.*NtUserMessageCall：/NtUserMessageCall:/' | sort -u | tr '\n' ' ' || true)
echo "---- 退出 ${status}；底座还没做的：${missing:-（没有）}" >&2
if [ -n "${TRY_KEEP:-}" ]; then
    echo "---- 留着：${work}（底座文件夹在 home/base）" >&2
else
    rm -rf "$work"
fi
