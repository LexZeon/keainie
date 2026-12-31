#!/bin/bash
# SPDX-License-Identifier: MIT
# at.sh <编译夹里的 dll> <名[后缀]…>：把自己编的 dll 里没导出的函数名换成 -b "dll!@位置后缀"
f=$1; shift; d=$(basename "$f")
for n in "$@"; do k=${n%%[+=:]*}; s=${n#"$k"}
  x86_64-w64-mingw32-nm "$f" | awk -v k=".text\$$k" -v d="$d" -v s="$s" '$3==k { v=$1; sub(/^0*18/,"",v); sub(/^0+/,"",v); printf "-b\n%s!@%s%s\n", d, v, s }' | awk '!x[$0]++ || /^-b$/'
done
