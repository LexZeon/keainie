#!/bin/sh
# SPDX-License-Identifier: MIT
# 两份构建都从已核对的原包展开。重跑也从原文打，避免补丁只打在不编驱动的那份源码里。
set -eu
[ "$#" -eq 3 ] || exit 2
archive=$1
src=$2
mode=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$src"
tar -xJf "$archive" -C "$src" --strip-components=1
for change in "$here"/../patches/mesa/*.patch; do
    case "$mode/$(basename "$change")" in
        kk/*-kk-*.patch | gl/*.patch) patch -f -d "$src" -p1 < "$change" ;;
    esac
done
