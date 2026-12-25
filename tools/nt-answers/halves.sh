#!/bin/bash
# SPDX-License-Identifier: MIT
# 窗口题分三份跑、一份一个进程（window.c 的 first、rest、last），这里把三份的答案接成一份，说出哪一份没跑完。
#   halves.sh <前缀>    读 <前缀>-first.out、-rest.out、-last.out（去过 \r），有 <前缀>-first.code 这样的（退出码）也看
# 接好的打到标准输出，没跑完的打到标准错误，一份一行。跑完了的，first 有 END 那一行，rest 有 END_rest，last 有 END_last。
# 末行没换行的，是程序死在一行中间（很多题先打题名、再算后面的）：那半行不当答案，换成一行不带 tab 的话，读答案的都只认带 tab 的。
# 退出码：0 三份都跑完、好好退出了；1 有一份没有。
set -u
prefix=${1:?用法：halves.sh <前缀>}
export LC_ALL=C # 半行可能断在一个字的中间
status=0
half() { # <哪一份> <跑完了会打的记号>
    local out=$prefix-$1.out code='' last=''
    [ ! -s "$prefix-$1.code" ] || code="（退出码 $(cat "$prefix-$1.code")）"
    if [ -s "$out" ]; then
        last=$(tail -n 1 "$out")
        if [ -z "$(tail -c 1 "$out")" ]; then
            cat "$out"
        else
            sed '$d' "$out"
            echo "$1 这一份死在一行中间，这半行不要：$(printf '%s' "$last" | tr '\t' ' ')"
        fi
        last=${last%%$'\t'*}
    fi
    if ! grep -q "^$2"$'\t' "$out" 2> /dev/null; then
        echo "$1 没跑完${code}，${last:+停在 }${last:-一道都没答}" >&2
        status=1
    elif [ "${code:-（退出码 0）}" != "（退出码 0）" ]; then
        echo "$1 答完了，可没好好退出$code" >&2
        status=1
    fi
}
half first END
half rest END_rest
half last END_last
exit $status
