#!/bin/bash
# SPDX-License-Identifier: MIT
# 停一个环境时，程序可能是什么样子、怎么停，一格格都试（ADR 0320 第 4 条的表，哪一格为什么这么答写在那边）。leave.sh 最后跑它，
# 也可以单跑。不开窗口，五分钟：一格一个环境，十二格一起跑，多半在睡。
# 用法：tools/nt-answers/leave-states.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹> [只跑名字里有这几个字的]
set -uo pipefail
[ $# -ge 3 ] || { echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹> [几个字]" >&2; exit 2; }
base=$1 ntdll=$2 only=${4:-}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3" && work=$(cd "$3" && pwd -P)/states || exit 2
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
rm -rf "${work:?}"; mkdir -p "$work/warm/drive_c" "$work/warm/dosdevices" "$work/said"
ln -s ../drive_c "$work/warm/dosdevices/c:"
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static -o "$work/warm/drive_c/state.exe" "$here/leave-state.c" -lole32 || exit 2
# 一分钟还不回来的算它卡住了（退出码 124）。等久了隔 10 秒说一句在等谁，不看
of() { KEAINIE_BASE_HOME=$1 timeout 60 "$base" "${@:2}" | sed '/^asking/d'; }
run() {
    local low=()
    [ "$2" != background ] || { low=(taskpolicy -b); set -- "$1" "${@:3}"; }
    (cd "$1/drive_c" && KEAINIE_BASE_HOME=$1 exec ${low[@]+"${low[@]}"} "$base" --ntdll-start "$ntdll" state.exe 'C:\saved.txt' "${@:2}" < /dev/null)
}
# 头一回开要从头登记：开好一个，别的都从它拷
run "$work/warm" nap > /dev/null 2>"$work/probe.err"
# 跨进程通道开不了，后面的 --stop 收不了常驻的进程。到这里就报错。
if grep -m1 '别的进程往这个进程放不了句柄' "$work/probe.err" >&2; then exit 2; fi

heard() { if [ -e "$1/drive_c/saved.txt.told" ]; then echo 说过; elif [ -e "$1/drive_c/saved.txt.kept" ]; then echo 作罢; else echo 没说; fi; }

# leave-state.c 的 save 每秒十行。父程序先走的几格还要看子进程确实写过，逐行核对到最后一个 DONE。
saved_by_kid() {
    awk -v lines="$(($2 * 10))" '
        { sub(/\r$/, "") }
        NR <= lines && $0 != ("line " (NR - 1)) { bad = 1 }
        END { exit (bad || NR != lines + 1 || $0 != "DONE") }
    ' "$1"
}

cell() { # 第几格 名字 先关掉哪扇窗口 词 怎么停 该答什么
    local first home="$work/$1" stage="$work/$1/stage" how=- left='' said code began took asked file now before=''
    cp -cR "$work/warm" "$home" && mkdir "$stage"
    # ADR 0324：在 WM_ENDSESSION 里动手的这些题，单在 Cmd-Q 那一格用工具窗口，仍考原来那条路。
    local style=
    if [ "$5" = quit ]; then
        case " $4 " in *" bye "*|*" later "*|*" late:"*|*" swap "*|*" tuck "*|*" stuck "*) style=tools ;; esac
    fi
    # ADR 0356：ready 在父程序退出前发。晚开窗的两格等它走了再叫停，免得这次还能按父子关系认出帮手。
    # 沿用原来的超时，父程序没退出也能接着清场。
    local ready="$home/out" parent_error=''
    if [[ $4 == "kid show drop + save:"* ]]; then
        ready="$home/parent"
        (
            # shellcheck disable=SC2086
            if KEAINIE_BASE_STAGE=$stage run "$home" $style $4 > "$home/out" 2> "$home/err" && grep -q ready "$home/out"; then
                echo ready
            else
                echo failed
            fi
        ) > "$ready" &
    else
        # shellcheck disable=SC2086
        KEAINIE_BASE_STAGE=$stage run "$home" $style $4 > "$home/out" 2> "$home/err" &
    fi
    for _ in $(seq 600); do
        if [ "$ready" = "$home/parent" ] && [ -s "$ready" ]; then break; fi
        grep -q ready "$ready" 2>/dev/null && break
        sleep 0.1
    done
    if [ "$ready" = "$home/parent" ] && ! grep -q ready "$ready" 2>/dev/null; then parent_error="父程序没正常退出 "; fi
    if [ -n "$3" ]; then
        echo windows > "$stage/in"; for _ in $(seq 100); do grep -q " $3\$" "$stage/out" 2> /dev/null && break; sleep 0.1; done
        echo "close $(awk -v want="$3" '$NF == want { print $2; exit }' "$stage/out")" >> "$stage/in"; sleep 1.5
    fi
    if [ "$5" = both ]; then
        (KEAINIE_BASE_HOME=$home exec "$base" --stop > /dev/null) & first=$!; disown; sleep 1
        # 它早就答完走了的，进程号可能给了别人：还是它才停
        (sleep 0.3; [ "$(ps -o comm= -p $first)" != "$base" ] || kill -9 $first) &
    fi
    # 停一回，它不走就不停了，过 10 秒看它还好好的，再从头停一回
    if [ "$5" = twice ]; then
        left=$(of "$home" --stop); before="$? $(cut -f1 <<< "${left:--}")"; sleep 10
        [ -n "$(of "$home" --list)" ] && before+=" 还在" || before+=" 没了"
        before+=" $(heard "$home") / "
    fi
    # 头一回答完了，马上再来一回带秒数的（App 就是这样），或者接着注销
    case $5 in again | relog) left=$(of "$home" --stop); before="$? $(cut -f1 <<< "${left:--}") / "; left='' ;; esac
    # 头一回停着的时候用户打字（窗口正埋头存盘），马上再来一回带秒数的，或者存完了再停一回
    if [ "$5" = dirty ] || [ "$5" = typed ]; then
        (sleep 1.5; echo 'text a' >> "$stage/in") &
        left=$(of "$home" --stop); before="$? $(cut -f1 <<< "${left:--}") / "; left=''
        [ "$5" = dirty ] || for _ in $(seq 200); do [ "$(tail -1 "$home/drive_c/saved.txt" 2> /dev/null | tr -d '\r')" = DONE ] && { sleep 1; break; }; sleep 0.1; done
    fi
    # 头一回停的时候卡死在 WM_ENDSESSION 里，过 30 秒注销
    if [ "$5" = stale ]; then left=$(of "$home" --stop); before="$? $(cut -f1 <<< "${left:--}") / "; left=''; sleep 27; fi
    # 不带秒数的在等着，又来一个带秒数的，6 秒以后它没了：靠它跳过去的「不走」要算回来
    if [ "$5" = killed ]; then
        sleep 2.5; (KEAINIE_BASE_HOME=$home exec "$base" --stop > "$home/left"; ) & first=$!
        sleep 1; (KEAINIE_BASE_HOME=$home exec "$base" --stop 30 > /dev/null) & next=$!; disown
        (sleep 5.5; [ "$(ps -o comm= -p $next)" != "$base" ] || kill -9 $next) &
    fi
    began=$(date +%s%N)
    case $5 in
    stop | twice | typed) left=$(of "$home" --stop); code=$? ;;
    hard | both | again | dirty) left=$(of "$home" --stop 30); code=$? ;;
    killed) wait $first; code=$?; left=$(sed '/^asking/d' "$home/left") ;;
    quit) echo quit >> "$stage/in"; of "$home" --wait 45; code=$? ;;
    *) echo logout >> "$stage/in"; of "$home" --wait 45; code=$? ;;
    esac
    took=$((($(date +%s%N) - began) / 1000000))
    [ -z "$left" ] || how=$(cut -f1 <<< "$left" | sort -u | xargs)
    of "$home" --wait 20 && now=走了 || now=还在
    asked=$(heard "$home")
    of "$home" --stop 0 > /dev/null
    file=$(tail -1 "$home/drive_c/saved.txt" 2> /dev/null | tr -d '\r'); case $file in DONE) file=存完 ;; '') file=没存 ;; *) file=断了 ;; esac
    if [[ $4 =~ ^(show\ drop\ kid|kid\ show\ drop)\ \+\ save:([0-9]+)(\ sleep)?$ ]]; then
        if saved_by_kid "$home/drive_c/saved.txt.kid" "${BASH_REMATCH[2]}"; then file+=、子进程存完; else file+=、子进程的断了; fi
    else
        [ ! -e "$home/drive_c/saved.txt.kid" ] || [ "$(tail -1 "$home/drive_c/saved.txt.kid" | tr -d '\r')" = DONE ] || file+=、子进程的断了
    fi
    # 等子进程的：批处理的下一行跑没跑，界面程序当没当它做成了，没了就再开的一共开了几个
    [ ! -e "$home/drive_c/saved.txt.next" ] || file+=、批处理接着跑了
    [ ! -e "$home/drive_c/saved.txt.trusted" ] || file+=、当它做成了
    [ ! -e "$home/drive_c/saved.txt.opened" ] || file+="、开了 $(wc -l < "$home/drive_c/saved.txt.opened" | tr -d ' ') 个"
    # --stop 30 最多 30 秒加收尾的 5 秒；Cmd-Q、注销不走的等满 45 秒，不算拖
    long=等了; case $5 in quit | logout | relog | stale) ;; *) [ $took -lt 38000 ] || long=拖久了 ;; esac
    said="$parent_error$before$code $how $([ $took -lt 4000 ] && echo 马上 || echo $long) $asked $file $now"
    # shellcheck disable=SC2053  # 该答的里面可以有 *
    if [[ $said == $6 ]]; then echo "对：$2，$5：${said}（${took} 毫秒）"; else echo "不对：$2，$5：该是 $6，是 ${said}（$took 毫秒）"; fi > "$work/said/$1"
    rm -rf "${home:?}"
}

# 一行：样子|先点掉哪扇窗口|词（头一个是 background 的：放在后台优先级跑，Mac 的 App Nap 也这样）|--stop|--stop 30|先 --stop，一秒后 --stop 30（头一个随后就没了）|Cmd-Q|Mac 注销|停两回|
# 先 --stop、答完马上 --stop 30|先 --stop、答完就注销|--stop 等着时来的 --stop 30 半路没了|--stop 等着时用户打字，存完了再 --stop|
# 先 --stop、过 30 秒注销|--stop 等着时用户打字，答完马上 --stop 30；- 和没写的是没有这一格。
# 一格：退出码、说它怎么了（没说是 -）、4 秒以内还是等了、跟它说过要结束（WM_ENDSESSION(TRUE)）、说了不结束（作罢）还是都没说、盘存完没有、后来走了没有。
# 不管多久的写 *。停两回的先写头一回的退出码、说它怎么了、过 10 秒还在不在、跟它说过什么，斜杠后面是第二回；别的停两回的只写头一回的退出码、说它怎么了
number=100
# shellcheck disable=SC2034  # 后面的照列名取
while IFS='|' read -r name click words stop hard both quit logout twice again relog killed typed stale dirty; do
    case $name in '' | '#'*) continue ;; *"$only"*) ;; *) continue ;; esac
    for how in stop hard both quit logout twice again relog killed typed stale dirty; do
        case ${!how} in - | '') continue ;; esac
        number=$((number + 1))
        while [ "$(jobs -rp | wc -l)" -ge 12 ]; do sleep 0.1; done
        cell $number "$name" "$click" "$words" $how "${!how}" &
    done
done < "$here/leave-states.txt"
wait
cat "$work"/said/*
ran=$(grep -c '^对\|^不对' <(cat "$work"/said/*)); echo "一共 $ran 格"
# 一格也没有、有的没跑完，也是不对
[ "$ran" -gt 0 ] && [ "$ran" = $((number - 100)) ] && ! grep -q '^不对' "$work"/said/*; bad=$?
rm -rf "${work:?}"
exit $bad
