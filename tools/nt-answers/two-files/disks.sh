#!/bin/bash
# SPDX-License-Identifier: MIT
# 存盘、改名丢不丢文件，在四种盘上各试一遍：APFS、HFS+、exFAT、FAT32。每种自己建一个小映像，用完卸掉、删掉，别的盘一个字节都不碰。
#   tools/nt-answers/two-files/disks.sh <底座的程序> <运行时文件夹> <工作文件夹> [每种盘 kill -9 几回，默认 20] [对换几秒，默认 10]
# 每种盘六样，前三样拿 race.c：
#   1. 两个程序同时存同一份、互相改名、写到一半给 TerminateProcess 结束：RC/ 那几行和真 Windows 2025 一字不差
#   2. 一直存盘、改名，从外面 kill -9（断电以外最狠的一种死法），再开一次看：文档在、是整的，改着名的那个文件还是一个
#   3. 盘塞满了接着存盘、改名：存不下的照实报错，原来的文档和改名的那个都还在；腾出地方以后又存得了
#   4. 拿着两个文件夹的句柄做事，别的线程、别的程序不停地把它们对换（swap.c）：一回都不许弄到另一个里去
#   5. 里面有开着的文件，上层文件夹改不了名，关了就改得了（inside.c）
#   6. 几层文件夹、链接、句柄随机地动，每一步和记的树对（tree.c，三个种子各四千步）
# 一种盘一分来钟。丢过一回就退出 1。
set -u
base=${1:?底座的程序} runtime=${2:?运行时文件夹} work=${3:?工作文件夹} kills=${4:-20} swaps=${5:-10}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work" && work=$(cd "$work" && pwd) || exit 2
ntdll="$runtime/lib/wine/x86_64-windows/ntdll.dll"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT="$runtime" KEAINIE_BASE_LANG=en-US KEAINIE_HOME="$work/home"
for name in race inside; do x86_64-w64-mingw32-gcc -O1 -static -o "$work/$name.exe" "$here/$name.c" || exit 2; done
for name in swap tree; do x86_64-w64-mingw32-gcc -O1 -static -o "$work/$name.exe" "$here/../$name.c" -lntdll || exit 2; done
bad=0 mounted=

# 正挂着的那个，半路给停掉也要卸
off() { [ -z "$mounted" ] || hdiutil detach -quiet "$mounted" || hdiutil detach -quiet -force "$mounted"; mounted=; }
trap off EXIT
trap 'exit 130' INT TERM
run() { (cd "$work" && exec "$base" --ntdll-start "$ntdll" "$@") 2>> "$work/race.err" < /dev/null; }
race() { run ./race.exe "$@"; }
windows() { printf 'Z:%s' "${1//\//\\}"; }
fail() { echo "  ✘ $1"; bad=1; }
# 停下来以后：文档在、整的，改名的那个还是一个
check() { # <文件夹> <说的是哪一回>
    local got
    got=$(race check "$(windows "$1")" | tr -d '\r' | cut -f2)
    [ "$got" = "gone=0 torn=0 names=1" ] || fail "$2：$got  夹里：$(ls -A "$1" | tr '\n' ' ' | cut -c1-300)"
}

for kind in "APFS:apfs" "HFS+:hfs" "ExFAT:exfat" "MS-DOS FAT32:fat32"; do
    format=${kind%%:*} name=${kind##*:}
    image="$work/$name.dmg" disk="$work/disk-$name"
    mkdir -p "$disk" && rm -f "$image"
    hdiutil create -quiet -size 40m -fs "$format" -volname "KEA$name" "$image" &&
        hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$disk" "$image" || { fail "$format 的映像挂不上"; continue; }
    mounted=$disk
    echo "$format"

    race "$(windows "$disk")\\" | tr -d '\r' > "$work/$name.txt"
    wrong=$(diff <(grep '^RC/' "$here/race.windows-2025.txt") <(grep '^RC/' "$work/$name.txt"))
    [ -z "$wrong" ] && echo "  一起存、互相改名、给结束：和真 Windows 一样" || fail "一起存、互相改名、给结束：$wrong"

    left=0
    for turn in $(seq "$kills"); do
        folder="$disk/kill$turn" && mkdir "$folder"
        (cd "$work" && exec "$base" --ntdll-start "$ntdll" ./race.exe work "$(windows "$folder")") > "$work/kill.txt" 2>> "$work/race.err" < /dev/null &
        victim=$!
        for _ in $(seq 400); do grep -q ready "$work/kill.txt" && break; sleep 0.05; done
        sleep "0.$((RANDOM % 900 + 100))"
        kill -9 "$victim"
        wait "$victim" 2> /dev/null
        check "$folder" "kill -9 第 $turn 回"
        left=$((left + $(find "$folder" -maxdepth 1 -name '.keainie-*' | wc -l)))
    done
    echo "  kill -9 $kills 回，夹里留下的临时名 $left 个"

    "$here/../links.sh" "$here/../swap.c" "$disk" || fail "摆不了链接"
    # Mac 自己在这种盘上也建不了硬链接的（exFAT、FAT32），不考硬链接
    touch "$disk/one" && { ln "$disk/one" "$disk/two" 2> /dev/null && hard=hard || hard=nohard; }; rm -f "$disk/one" "$disk/two"
    asked() { if [ $hard = hard ]; then cat; else grep -v /hard_link; fi; }
    wrong=$(diff <(asked < "$here/../swap/windows-2025.tsv") <(run ./swap.exe "$(windows "$disk")\\" "$swaps" | tr -d '\r' | asked))
    [ -z "$wrong" ] && echo "  对换着两个文件夹、照句柄做事：各 $swaps 秒，一回没错" || fail "照句柄做事：$wrong"
    got=$(run ./inside.exe "$(windows "$disk")\\" | tr -d '\r' | tr '\n' ' ')
    [ "$got" = "open 5 closed 0 " ] && echo "  里面有开着的文件，文件夹改不了名" || fail "里面有开着的文件，文件夹改名：$got"
    rm -rf "${disk:?}/moved" "${disk:?}/inside"
    for seed in 1 2 3; do
        mkdir "$disk/tree$seed" && "$here/../links.sh" "$here/../tree.c" "$disk/tree$seed" || fail "摆不了链接"
        [ "$seed" = 1 ] || mv "$disk/tree$seed/tree_work" "$disk/tree$seed/tree_work$seed"
        got=$(run ./tree.exe "$(windows "$disk/tree$seed")\\" "$seed" 8 $hard | tr -d '\r')
        [ "$(grep -c $'\t500 ' <<< "$got")" = 8 ] && echo "  随机的树，种子 ${seed}：四千步都对" || fail "随机的树，种子 ${seed}：$(tail -1 <<< "$got" | cut -c1-600)"
        rm -rf "${disk:?}/tree$seed"
    done
    rm -rf "${disk:?}/swap_work"

    folder="$disk/full" && mkdir "$folder"
    race ready "$(windows "$folder")" > /dev/null || fail "备不好"
    # 先大块再小块，塞到一个字节都写不下
    for block in 1048576 4096 512; do dd if=/dev/zero bs=$block of="$disk/filler$block" 2> /dev/null; done
    echo "  盘满（剩 $(df -k "$disk" | awk 'NR == 2 { print $4 }') KB）：$(race full "$(windows "$folder")" 30 | tr -d '\r')"
    check "$folder" "盘满"
    rm -f "$disk"/filler*
    echo "  腾出地方：$(race full "$(windows "$folder")" 30 | tr -d '\r')"
    check "$folder" "腾出地方以后"
    off
    rm -f "$image"
    rmdir "$disk"
done
[ "$bad" = 0 ] && echo "四种盘都没丢"
exit "$bad"
