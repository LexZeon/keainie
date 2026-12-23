#!/bin/bash
# SPDX-License-Identifier: MIT
# 窗口在第一张画面到之前露出什么颜色：在一个环境里跑 popup.exe，录下它的窗口，和真 Windows 的答案（windows-2025.txt）比。约 1 分半。
#   tools/first-frame/run.sh <环境> [keainie 命令] [只跑带这几个字的开法]
# 会在主屏开几扇小窗口；要「屏幕录制」的权限，要 mingw-w64、ffmpeg、swiftc。成品放在 target/first-frame。
# 重新问真 Windows：run.sh ask（照下面这张单子问，全答了才写回 windows-2025.txt；约 1 分半）。
set -euo pipefail
cd "$(dirname "$0")/../.."
here=tools/first-frame out=target/first-frame
cases=("show 100 3 fast" "show 100 3 null,fast" "show 100 3 late,fast" "show 100 3 late,null,fast" "show 100 3 child,fast" "show 100 3 child,null,fast"
    "show 100 3 child,black,fast" "show 100 3 child,erase,fast" "show 100 3 blt,null,fast" "draw 0 3 null,fast" "show 100 3 grow,child,null,fast"
    "show 100 3 zero,null,fast"
    "show 100 2 park,child,null" "show 100 2 swap,null" "show 100 2 mini,null")
only_asked=("show 100 3 child,black,noredir,fast") # 知道还不一样的（B130），只问不比
libs="-ld3d11 -ldxgi -ldxguid -lgdi32 -luuid"
environment=${1:?哪个环境，或者 ask}
mkdir -p $out
if [ "$environment" = ask ]; then
    tools/ask-windows/ask.sh $here/popup.c "$libs" "${cases[@]}" "${only_asked[@]}" > $out/windows.txt
    mv $out/windows.txt $here/windows-2025.txt
    exit
fi
keainie=${2:-target/release/keainie} wanted=${3:-}
if pgrep -f 'popup\.exe' > /dev/null; then echo "已经有一个 popup.exe 在跑" >&2; exit 2; fi
# shellcheck disable=SC2086 # 几个库名要拆开
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static -o $out/popup.exe $here/popup.c $libs
for tool in record mouse; do
    [ $out/$tool -nt $here/$tool.swift ] || swiftc -O -o $out/$tool $here/$tool.swift
done
fail() { # 不是答错，是没跑成：把两边说的话都打出来，停下
    echo "${1}：" >&2
    cat $out/run.txt $out/record.txt >&2
    exit 2
}
start() { # 参数是 popup 的：放后台跑，进程号放进 process。先等着，删掉 popup.exe.wait 才开始
    : > $out/record.txt
    : > $out/popup.exe.wait
    # shellcheck disable=SC2086 # 参数串要拆开
    timeout 40 "$keainie" run "$environment" "$PWD/$out/popup.exe" -- $1 > $out/run.txt 2>&1 &
    job=$! process=
    while [ -z "$process" ]; do
        kill -0 $job 2> /dev/null || fail "程序没跑起来"
        sleep 0.1
        process=$(pgrep -f 'popup\.exe' | tr '\n' ' ') || true
    done
}
bad=0 ran=0
for args in "${cases[@]}"; do
    case $args in *"$wanted"*) ;; *) continue ;; esac
    rm -rf "${out:?}/frames"
    mkdir -p $out/frames
    start "$args"
    # shellcheck disable=SC2086
    $out/record $out/frames 5 $process > $out/record.txt 2>&1 &
    recorder=$!
    until grep -q 起点 $out/record.txt; do
        kill -0 $recorder 2> /dev/null || fail "没录上"
        sleep 0.05
    done
    rm $out/popup.exe.wait
    wait $recorder || fail "录到一半停了"
    wait $job || fail "程序没好好退出"
    said=$(python3 -I $here/colors.py $out/frames $here/windows-2025.txt "$args") || bad=$((bad + 1))
    ran=$((ran + 1))
    echo "${args}：${said}"
done
if [[ 鼠标 == *"$wanted"* ]]; then
    start "show 1500 1 null"
    # shellcheck disable=SC2086
    $out/mouse 5 $process > $out/record.txt 2>&1 &
    recorder=$!
    sleep 0.5
    rm $out/popup.exe.wait
    wait $recorder || fail "没问成鼠标归谁"
    wait $job || fail "程序没好好退出"
    # 头一样就得是接住，而且从弹出来到第一张画面（1.5 秒）一直是
    said=$(awk 'NR == 1 { from = $1; what = $2 } NR == 2 { to = $1 } END { print (what == "接住" && to - from > 1400) ? "对" : "点击穿过去了" }' $out/record.txt)
    [ "$said" = 对 ] || bad=$((bad + 1))
    ran=$((ran + 1))
    echo "还没画过的窗口接不接鼠标：${said}"
fi
echo "$((ran - bad)) / ${ran}"
[ $bad = 0 ]
