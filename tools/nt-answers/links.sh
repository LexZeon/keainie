#!/bin/bash
# SPDX-License-Identifier: MIT
# 有些题考的是 Mac 上本来就有的符号链接（不带底座记的重解析数据）：`<题>.links` 一行一个「在哪<制表符>指着什么」，跑以前在 Mac 这边摆进 `<工作文件夹>/<题>_work/`。
#   links.sh <题.c> <程序在哪个文件夹里跑>
set -u
list="${1%.c}.links"
[ -f "$list" ] || exit 0
folder="$2/$(basename "${1%.c}")_work"
while IFS=$'\t' read -r at to; do
    [ -n "$at" ] || continue
    mkdir -p "$folder/$(dirname "$at")" && ln -s "$to" "$folder/$at" || exit 1
done < "$list"
