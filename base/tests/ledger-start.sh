#!/bin/bash
# SPDX-License-Identifier: MIT
# ADR 0391。仓库根运行，传底座和运行时的绝对路径。只在本次新建的家改账本名字。
set -euo pipefail
base=${1:?底座程序}
export KEAINIE_BASE_RT=${2:?运行时}
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_LANGUAGE=en
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_LOCALES
work=$(mktemp -d "$PWD/target-cx/ledger-start.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"

# regshare.c 的 child_writes：已写入的值，另一次打开要能读到。
cd "$KEAINIE_HOME"
export HOME="$KEAINIE_HOME"
key='HKCU\Software\LedgerStart'
file=base/registry.ledger
reg() {
    timeout --foreground 40 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" \
        "$KEAINIE_BASE_RT/lib/wine/$arch-windows/reg.exe" "$@"
}
reject() {
    local rc=0
    reg add "$key" /v Write /d changed /f >out 2>err || rc=$?
    cat err >&2
    echo "$arch $1 $rc"
    test "$rc" -eq 126
    test ! -s out
    grep -Fq 'Could not open the registry store' err
}
read_back() {
    reg query "$key" /v Write >out
    tr -d '\r' <out | grep -E "REG_SZ +$1$"
}
for arch in x86_64 i386; do
    reg add "$key" /v Write /d original /f
    cp "$file" saved
    ln "$file" alias
    reject 多名
    cmp saved "$file"
    unlink alias
    mv "$file" held
    ln -s ../held "$file"
    reject 链接
    test -L "$file"
    unlink "$file"
    mkdir "$file"
    reject 目录
    rmdir "$file"
    cmp saved held
    mv held "$file"
    read_back original
    reg add "$key" /v Write /d retry /f
    read_back retry
done
