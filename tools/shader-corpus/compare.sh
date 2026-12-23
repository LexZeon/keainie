#!/bin/bash
# SPDX-License-Identifier: MIT
# 改了翻译器（base/d3d12/dxil），看碰到了哪些着色器：改前改后各翻一遍比文字，文字变了的才交给系统编。
#   tools/shader-corpus/compare.sh <改前的 git 版本> <着色器文件夹> <工作文件夹>
# 一批 3000 个，比完就删（5 万多个全留着要 16 GB）。工作文件夹里留 compile.txt、头 60 个变了的（before/、after/ 对着看）和编不过的。
# 只有头一行（给建管线用的说明，不进着色器）变了的，按「哪一样从几变成几」数出来，不重编；换了一版着色语言（v）的也重编。编不过的退出 1。
set -eu
[ $# = 3 ] || { echo "用法：compare.sh <改前的 git 版本> <着色器文件夹> <工作文件夹>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
from=$2 work=$3
mkdir -p "$work" && work=$(cd "$work" && pwd)
rm -rf "$work/old-source" "$work/before" "$work/after" "$work/batch"
mkdir "$work/old-source" "$work/before" "$work/after"
git -C "$here/../.." archive "$1" base/d3d12/dxil tools/shader-corpus | tar -x -C "$work/old-source"
"$work/old-source/tools/shader-corpus/build.sh" "$work/old-tools" > /dev/null &
old=$!
"$here/build.sh" "$work/new-tools" > /dev/null
wait $old
find "$from" -type f | sort | split -l 3000 -a 4 - "$work/list."
for list in "$work"/list.*; do
    mkdir "$work/batch" "$work/batch/a" "$work/batch/b"
    tr '\n' '\0' < "$list" | xargs -0 -n 750 -P 4 "$work/old-tools/translate" "$work/batch/a" > /dev/null &
    old=$!
    tr '\n' '\0' < "$list" | xargs -0 -n 750 -P 4 "$work/new-tools/translate" "$work/batch/b" > /dev/null
    wait $old
    python3 -I - "$work" <<'PY'
import os, re, shutil, sys
work = sys.argv[1]
a, b = work + '/batch/a/', work + '/batch/b/'
with open(work + '/tally.txt', 'a', encoding='utf-8') as tally:
    for name in sorted(set(os.listdir(a)) | set(os.listdir(b))):
        old, new = (open(p + name, 'rb').read() if os.path.exists(p + name) else b'' for p in (a, b))
        if old == new:
            print('一样', file=tally)
            continue
        first = [dict(re.findall(r'(\S+?)=(\S*)', t.split(b'\n', 1)[0].decode('utf-8', 'replace'))) for t in (old, new)]
        moved = ['%s 从 %s 到 %s' % (k, first[0].get(k), first[1].get(k)) for k in sorted(set(first[0]) | set(first[1])) if first[0].get(k) != first[1].get(k)]
        text = old.split(b'\n', 1)[1:] != new.split(b'\n', 1)[1:]
        print('、'.join(moved + ['文字变了'] * text), file=tally)
        text = text or first[0].get('v') != first[1].get('v')  # 换了一版着色语言的也要重编
        if text:
            shutil.move(b + name, work + '/after/' + name)
        if text and old and len(os.listdir(work + '/before')) < 60:
            shutil.move(a + name, work + '/before/' + name)
PY
    rm -rf "$work/batch" "$list"
done
sort "$work/tally.txt" | uniq -c | sort -rn
rm -rf "$work/tally.txt" "$work/old-source"
status=0
if [ -n "$(ls "$work/after")" ]; then
    find "$work/after" -name '*.out' -print0 | xargs -0 -n 500 "$work/new-tools/compile" --jobs 9 > "$work/compile.txt" || status=1
    echo "文字变了的 $(find "$work/after" -name '*.out' | wc -l | tr -d ' ') 个都编了一遍，编不过 $(grep -c '^编不过' "$work/compile.txt" || true) 个"
    find "$work/after" -name '*.out' | while read -r one; do
        [ -e "$work/before/${one##*/}" ] || grep -qF "$one" "$work/compile.txt" || rm -f "$one"
    done
fi
exit $status
