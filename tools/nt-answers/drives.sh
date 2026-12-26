#!/bin/bash
# SPDX-License-Identifier: MIT
# 环境给的盘符（ADR 0320）：底座文件夹里有 dosdevices 的，里面有哪个盘程序就有哪个盘，别的 Mac 文件夹够不着。四样：
# - 没有的、开着时别的进程加上又撤掉的盘符，答得和真 Windows 一不一样（drives.c；真 Windows 的在 drives/windows-2025.tsv，
#   那边拿 subst 换的盘，和一个真的卷有四行不同，底座该答的在 drives/mac.tsv）；
# - 从程序里试着去拿没给盘符的文件夹里的东西，二十几种写法、符号链接、往上爬，一样也不许拿到（drives/fence.c）；
# - 程序和子进程的命令行、路径、当前文件夹（drives/where.c），程序写成 Windows 路径、光写名字也开得了；
# - 没有 dosdevices 的照旧：Z: 是 Mac 的根；删开着的文件（deleting.c）两种环境答得一样。
# 用法：tools/nt-answers/drives.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
# shellcheck disable=SC1003 # 单引号里的反斜杠是 Windows 路径
set -uo pipefail
[ $# -eq 3 ] || { echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2; exit 2; }
base=$1 ntdll=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3" && work=$(cd "$3" && pwd -P) || exit 2
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
bad=0
check() { if [ "$2" = "$3" ]; then echo "对：$1"; else bad=1; echo "不对：$1"; diff <(echo "$2") <(echo "$3") | sed 's/^/    /'; fi; }

rm -rf "${work:?}/environment" "${work:?}/given" "${work:?}/secret" "${work:?}/late" "${work:?}/old"
environment="$work/environment" given="$work/given" secret="$work/secret"
mkdir -p "$environment/drive_c/drives" "$environment/dosdevices" "$given/里" "$secret/sub" "$work/late/a"
for one in drives drives/fence drives/where deleting; do
    x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static -o "$given/$(basename "$one").exe" "$here/$one.c" || exit 2
done
cp "$given/where.exe" "$given/里/"
echo secret > "$secret/mark.txt" && echo inside > "$given/里/inside.txt"
ln -s ../drive_c "$environment/dosdevices/c:"
ln -s "$given" "$environment/dosdevices/d:"
ln -s "$secret" "$given/out" && ln -s "$secret/mark.txt" "$given/mark" && ln -s out "$given/twice" && ln -s ../secret "$given/near"
ln -s 里 "$given/in" && ln -s "$secret/nothing" "$given/broken" && ln -s "$secret" "$environment/drive_c/drives/out"

run() { (cd "$1" && shift && KEAINIE_BASE_HOME=$environment timeout 120 "$base" --ntdll-start "$ntdll" "$@" < /dev/null 2>> "$work/err.txt") | tr -d '\r'; }
: > "$work/err.txt"

# Mac 这边：看到 add 就加上盘符，看到 remove 就撤掉
letter="$environment/dosdevices/q:"
(
    for _ in $(seq 4000); do
        [ -e "$environment/drive_c/drives/link" ] && at=$(find "$environment/drive_c/users" -type d -name keainie-drives) &&
            ln -s "$secret/mark.txt" "$at/lf" && ln -s "$secret" "$at/ld" && rm "$environment/drive_c/drives/link"
        [ -e "$environment/drive_c/drives/add" ] && ln -s "$work/late" "$letter" && rm "$environment/drive_c/drives/add"
        [ -e "$environment/drive_c/drives/remove" ] && rm "$letter" "$environment/drive_c/drives/remove" && break
        sleep 0.01
    done
) &
run "$given" "$given/drives.exe" mac > "$work/drives.tsv"
wait
check "盘符 $(grep -cxFf "$here/drives/windows-2025.tsv" "$work/drives.tsv") / $(grep -c . "$here/drives/windows-2025.tsv") 行和真 Windows 一字不差，别的照该答的" "$(cat "$here/drives/mac.tsv")" "$(cat "$work/drives.tsv")"

fence=$(run "$given" "$given/fence.exe" "$secret" "$given")
check "没给盘符的够不着" $'里面的\tinside\n能写\t1\n漏了\t0' "$fence"
check "没给盘符的里面没多出东西" $'mark.txt\nsub' "$(ls "$secret")"

want() { printf '头一个\t命令行\t%s\n头一个\t程序\t%s\n头一个\t句柄\t\\\\?\\%s\n头一个\t文件夹\t%s\n头一个\t错误输出\t0 3\n' "$1" "$2" "$2" "$3"
    printf '孩子\t命令行\t.\\where.exe child\n孩子\t程序\t%s\n孩子\t句柄\t\\\\?\\%s\n孩子\t文件夹\tD:\\in\n孩子\t错误输出\t0 3\n' "$4" "$4"; }
check "从给了的文件夹里开" "$(want 'D:\里\where.exe' 'D:\里\where.exe' 'D:\里' 'D:\里\where.exe')" "$(run "$given/in" ./where.exe)"
check "Mac 的当前文件夹没有盘符，从 C: 的根开始" 'C:\' "$(run "$secret" "$given/where.exe" child | sed -n $'s/^孩子\t文件夹\t//p')"
check "程序写成 Windows 路径" 'D:\里\where.exe' "$(run "$work" 'd:/里/where.exe' child | sed -n $'s/^孩子\t程序\t//p')"
check "系统自带的光写名字" "cmd ok" "$(run "$work" cmd /c echo cmd ok)"
cp "$given/where.exe" "$secret/sub/"
check "没有盘符够得着的程序不开" "没能运行：这个环境没有哪个盘够得着 $secret/sub/where.exe" "$(run "$work" "$secret/sub/where.exe" child; tail -1 "$work/err.txt")"

gone=$(run "$given" "$given/deleting.exe")
environment="$work/old"
check "删开着的文件，名字当场放，有没有给盘符都一样（$(grep -cxFf "$here/deleting.windows-2025.txt" <<< "$gone") 行和真 Windows 一样）" "$(run "$given" "$given/deleting.exe")" "$gone"
check "没有 dosdevices 的照旧" "Z:$(tr / '\\' <<< "$given/where.exe")" "$(run "$secret" "$given/where.exe" child | sed -n $'s/^孩子\t程序\t//p')"
rm -rf "${work:?}/environment" "${work:?}/old"
exit $bad
