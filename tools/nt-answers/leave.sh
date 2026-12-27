#!/bin/bash
# SPDX-License-Identifier: MIT
# 停、等、列一个环境的程序（keainie-base --stop、--wait、--list，ADR 0320）：只碰这一个环境的；有窗口的先问、能存盘，它的帮手到那时还在；
# 不说几秒的：在问用户的一直等，说了不走的、不理人的一个也不动；说了几秒的到点强行结束；正在开门的也停得住；最后跑
# leave-states.sh，程序的样子一格格都试。不开窗口，十五分钟。
# 用法：tools/nt-answers/leave.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
set -uo pipefail
[ $# -eq 3 ] || { echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2; exit 2; }
base=$1 ntdll=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3" && work=$(cd "$3" && pwd -P) || exit 2
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
bad=0
check() { if [ "$2" = "$3" ]; then echo "对：$1"; else bad=1; echo "不对：$1"; diff <(echo "$2") <(echo "$3") | sed 's/^/    /'; fi; }

# 第二个环境的路径很长：套接字放不进它的文件夹，在系统的临时文件夹里
one="$work/one" two="$work/$(printf '很长的名字%.0s' 1 2 3 4 5 6 7 8 9)"
rm -rf "${work:?}/one" "${two:?}"
for home in "$one" "$two"; do
    mkdir -p "$home/drive_c/leave" "$home/dosdevices" && ln -s ../drive_c "$home/dosdevices/c:"
    x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static -o "$home/drive_c/leave/leave.exe" "$here/leave.c" -ladvapi32 -lshell32 || exit 2
done
# 等久了隔 10 秒说一句在等谁，不看
of() { KEAINIE_BASE_HOME=$1 "$base" "${@:2}" | sed '/^asking/d'; }
# 在环境 $1 里开一个，等它说 ready；Mac 进程号在 pid 里
open() {
    local out="$1/$2.out"; rm -f "$out"
    (cd "$1/drive_c/leave" && KEAINIE_BASE_HOME=$1 exec "$base" --ntdll-start "$ntdll" leave.exe "${@:2}" < /dev/null > "$out" 2>> "$work/err.txt") &
    pid=$!
    for _ in $(seq 300); do grep -q ready "$out" 2>/dev/null && return; sleep 0.1; done
    echo "$2 没开起来" >&2
}
here_now() { of "$1" --list | cut -f2 | sort | uniq -c | tr -s ' '; }
# 进程 $1 没了没有。停的先看见它的锁放了，进程随后才收完：正在退的（E）、等着收尸的（Z）算没了，别的等它半秒
gone() { for _ in $(seq 25); do case $(ps -o state= -p "$1") in '' | *E* | Z*) return 0 ;; esac; sleep 0.02; done; return 1; }
halted=()
# 停住的那些是这个脚本自己开的，没停掉的按进程号收
trap 'of "$one" --stop 0; of "$two" --stop 0; of "$work/new" --stop 0; [ ${#halted[@]} -eq 0 ] || kill -9 "${halted[@]}" 2>/dev/null' EXIT
: > "$work/err.txt"

check "没人用过的环境，一个也没有" "0:" "$(of "$work/none" --list; printf '%s:' $?)"
check "只是问问，不建文件夹" "" "$(ls "$work/none" 2>/dev/null)"
# 跨进程通道开不了就没有人收后面的常驻帮手。先用不带参数、自己会退的那一份试。
(cd "$one/drive_c/leave" && KEAINIE_BASE_HOME=$one "$base" --ntdll-start "$ntdll" leave.exe </dev/null 2>"$work/probe.err")
if grep -m1 '别的进程往这个进程放不了句柄' "$work/probe.err" >&2; then exit 2; fi
open "$one" save 'C:\leave\saved.txt'; open "$one" quiet; quiet=$pid
# 套接字放在 p-<第几版> 里，版数会变。找不到的（工作文件夹太深，放到了系统的临时文件夹里）下面两样考不了，不当成考过
places=("$one"/p-*) sockets=${places[0]}
[ -S "$sockets/$quiet" ] || { echo "环境里没有套接字，工作文件夹换一个浅一点的：$one" >&2; exit 2; }
open "$two" save 'C:\leave\saved.txt'
exe='C:\leave\leave.exe'
check "列得出来，各列各的" " 3 $exe| 2 $exe" "$(here_now "$one")|$(here_now "$two")"
check "列的是 Mac 的进程号" 1 "$(of "$one" --list | cut -f1 | grep -cx "$quiet")"

# 被强行结束的留下的套接字文件，进程号后来给了别的程序：不算，更不能去停它
sleep 60 & stranger=$!
nc -lU "$sockets/$stranger" & sleep 0.3; kill $! ; wait $! 2>/dev/null
check "留下了一个没人听的套接字文件" 有 "$([ -S "$sockets/$stranger" ] && echo 有)"
check "进程号给了别人的不算" " 3 $exe" "$(here_now "$one")"

of "$one" --wait 0.3; check "还有的时候等不到" 1 $?
(of "$one" --wait; echo $? > "$work/waited") & waiter=$!
began=$(date +%s)
of "$one" --stop 20; check "停好了" 0 $?
took=$(($(date +%s) - began))
check "都答应了就不等到点（停了 $took 秒）" 1 $((took < 10))
wait $waiter; check "一直等着的，停好了就醒" 0 "$(cat "$work/waited")"
check "停的时候给了机会存盘，帮手还在" "query(0,80000000) end(1,80000000) helper=1" "$(tr -d '\r' < "$one/drive_c/leave/saved.txt")"
check "一个也不剩，别的环境的一个没动" "| 2 $exe" "$(here_now "$one")|$(here_now "$two")"
kill -0 $stranger; check "进程号给了别人的没碰" 0 $?
kill $stranger; wait $stranger 2>/dev/null

# 用管理员开的（两种记号：ShellExecuteEx 的 runas、CreateProcessWithTokenW）：开它们的已经走了，照样列得出来、先问、再收
for how in runas token; do
    (cd "$one/drive_c/leave" && KEAINIE_BASE_HOME=$one "$base" --ntdll-start "$ntdll" leave.exe $how "C:\\leave\\$how.txt" < /dev/null >> "$work/err.txt" 2>&1)
    check "$how 开得起来" 0 $?
    for _ in $(seq 300); do [ -e "$one/drive_c/leave/$how.txt.ready" ] && break; sleep 0.1; done
done
check "管理员的也列得出来" " 4 $exe" "$(here_now "$one")"
of "$one" --stop 20; check "管理员的也停好了" 0 $?
check "管理员的也给了机会存盘" "$(for _ in 1 2; do echo 'query(0,80000000) end(1,80000000) helper=1'; done)" "$(cat "$one"/drive_c/leave/{runas,token}.txt | tr -d '\r')"
check "管理员的一个也不剩" "" "$(here_now "$one")"

# 停住了的，连它的排满了队（一直有人来问，它一个也接不了）：Mac 答连不上，和没有人一样，可是它还在。十个一起停住，问的时候也不一个个等
for _ in $(seq 10); do rm -f "$one/quiet.out"; open "$one" quiet; halted+=("$pid"); done
kill -STOP "${halted[@]}"
full=$(cd "$sockets" && perl -MIO::Socket::UNIX -e 'my $full = 0; for my $at (@ARGV) { my @all; while (my $one = IO::Socket::UNIX->new(Peer => $at)) { push @all, $one; last if @all > 999 } $full++ if @all && @all < 1000 } print $full' "${halted[@]:0:5}")
check "五个的队都排满了" 5 "$full"
began=$(date +%s)
check "停住的也列得出来，连不上的也在" "$(printf '%s\n' "${halted[@]}" | sort -n)" "$(of "$one" --list | cut -f1 | sort -n)"
of "$one" --wait 0.3; check "停住的等不到" 1 $?
took=$(($(date +%s) - began)); check "十个停住的一起问（列加等 $took 秒）" 1 $((took <= 4))
began=$(date +%s)
of "$one" --stop 20; check "停住的停得掉" 0 $?
took=$(($(date +%s) - began)); check "停十个和停一个一样久（$took 秒）" 1 $((took <= 7))
left=0; for one_of in "${halted[@]}"; do gone "$one_of" || left=$((left + 1)); done
check "说停了的真的一个也没了" 0 $left
[ $left -ne 0 ] || halted=()

# 不说几秒：弹着「存不存」的一直等（十二秒：比没响应的 5 秒、从前的 10 秒都长）；点了「取消」就停在这儿，谁也不动
rm -f "$one"/{quiet,ask,hang}.out
open "$one" ask 'C:\leave\words.txt'; asker=$pid; open "$one" quiet; quiet=$pid
patient() { rm -f "$work/stopped"; of "$one" --stop > "$work/left"; echo $? > "$work/stopped"; }
patient & waiter=$!
sleep 12
check "在问用户的一直等" "还在等 2 $exe" "$([ -e "$work/stopped" ] || printf 还在等)$(here_now "$one")"
echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "点了取消：说得出是谁，一个也没动" "2|refused $asker leave.exe| 2 $exe" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")"
patient & waiter=$!
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "再停一回，点了存：存下了，都收掉了" "0||words|" "$(cat "$work/stopped")|$(cat "$work/left")|$(tr -d '\r' < "$one/drive_c/leave/words.txt")|$(here_now "$one")"

# 弹着框的时候整个停住了：已经问过它，再也不答。不能当它还在问用户，一直等下去
rm -f "$one/ask.out" "$one/drive_c/leave/words.txt"
open "$one" ask 'C:\leave\words.txt'; asker=$pid; halted=("$pid")
patient & waiter=$!
sleep 2; kill -STOP "$asker"
for _ in $(seq 150); do [ -e "$work/stopped" ] && break; sleep 0.1; done
check "弹着框停住了：过几秒说它不理人，没动它" "2|silent $asker|$asker" "$(cat "$work/stopped")|$(cut -f1,2 "$work/left" | tr '\t' ' ')|$(of "$one" --list | cut -f1)"
# 没有人等它了：醒过来用户答了「存」，存下，可是不走
kill -CONT "$asker"; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
for _ in $(seq 50); do [ -s "$one/drive_c/leave/words.txt" ] && break; sleep 0.1; done; sleep 0.5
check "醒了、答了存：存下了，没人等就不走" "words| 1 $exe" "$(tr -d '\r' < "$one/drive_c/leave/words.txt")|$(here_now "$one")"
patient & waiter=$!
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "再停：收掉了" "0||" "$(cat "$work/stopped")|$(cat "$work/left")|$(here_now "$one")"
halted=()

# 一个答应了、一个点了取消：答应了的也不走，收到「不结束了」，接着用。再停一回，都答应了，一起走
rm -f "$one"/{ask,save}.out "$one"/drive_c/leave/{words,saved}.txt
open "$one" save 'C:\leave\saved.txt'; open "$one" ask 'C:\leave\words.txt'; asker=$pid
patient & waiter=$!
sleep 1; before=$(here_now "$one")
echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter; sleep 0.5
check "一个取消，答应了的也没走" " 3 $exe|2|refused $asker leave.exe| 3 $exe|" "$before|$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")|$(cat "$one/drive_c/leave/saved.txt" 2>/dev/null)"
# 叫停的自己没了（App 被关掉）：一样作罢
(KEAINIE_BASE_HOME=$one exec "$base" --stop > /dev/null) & stopper=$!
sleep 1; kill -9 $stopper; wait $stopper 2>/dev/null
echo 6 > "$one/drive_c/leave/words.txt.answer"; sleep 1
check "叫停的没了：都没走" " 3 $exe|" "$(here_now "$one")|$(cat "$one/drive_c/leave/saved.txt" 2>/dev/null)"
# 等着的时候新开的也要问。它说不走，先答应了的也一个不走
patient & waiter=$!
sleep 1; open "$one" refuse; refuser=$pid; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter; sleep 0.5
check "新开的说不走：先答应了的也没走" "2|refused $refuser leave.exe| 4 $exe|" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")|$(cat "$one/drive_c/leave/saved.txt" 2>/dev/null)"
kill -9 "$refuser"; wait "$refuser" 2>/dev/null; rm -f "$one/refuse.out"
patient & waiter=$!
sleep 1; open "$one" slow 'C:\leave\late.txt'; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "等的时候新开的也问了，都收到两条消息" "query(0,80000000) end(0,80000000) query(0,80000000) end(0,80000000) query(0,80000000) end(0,80000000) query(0,80000000) end(1,80000000) helper=1" "$(tr -d '\r' < "$one/drive_c/leave/saved.txt")"

# 答应了走、正在存盘的（8 秒，不取消息）：不拦腰结束。不说几秒的过 5 秒说它不理人；叫停的走了就当没停过，它存完了接着开着
check "存着盘的说得出是谁" "2|silent $pid leave.exe" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")"
for _ in $(seq 200); do grep -q DONE "$one/drive_c/leave/late.txt" && break; sleep 0.1; done; sleep 1
check "它存完了还在，没有替它结束" " 2 $exe|DONE|81" "$(here_now "$one")|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')|$(wc -l < "$one/drive_c/leave/late.txt" | tr -d ' ')"
rm -f "$one/drive_c/leave/late.txt"
of "$one" --stop 30; check "没人再动过它：说过的不再说，不从头又存一遍" "0||" "$?|$(tail -1 "$one/drive_c/leave/late.txt" 2>/dev/null)|$(here_now "$one")"

# 键盘、Cmd-Q 走不开窗口时的台（底座的 stage.rs）
stage="$work/stage"; rm -rf "${stage:?}"; mkdir -p "$stage"
# 答应以后、等别的程序的时候，用户又在这里按了键：可能又有没存的，走以前重新问它
rm -f "$one"/{ask,save}.out "$one"/drive_c/leave/{words,saved}.txt
KEAINIE_BASE_STAGE=$stage open "$one" save 'C:\leave\saved.txt'; open "$one" ask 'C:\leave\words.txt'
patient & waiter=$!
sleep 1.5; echo 'key 41' >> "$stage/in"; sleep 1
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "答应以后又按过键：重新问了才走" "0||query(0,80000000) end(0,80000000) query(0,80000000) end(1,80000000) helper=1" "$(cat "$work/stopped")|$(here_now "$one")|$(tr -d '\r' < "$one/drive_c/leave/saved.txt")"
# 前台刚给了别的程序、Mac 还没跟着换的时候按的键，转给了那个程序：动过的是它，走以前也重新问它
rm -f "$one"/drive_c/leave/{words,saved,more}.txt "$stage/in"
KEAINIE_BASE_STAGE=$stage open "$one" save 'C:\leave\saved.txt' gives
open "$one" save 'C:\leave\more.txt' taken; open "$one" ask 'C:\leave\words.txt'
patient & waiter=$!
sleep 1.5; for _ in 1 2 3 4 5; do printf 'key 41\nwait 150\n'; done >> "$stage/in"; sleep 2
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "键转给了答应过的程序：也重新问了才走" "0||query(0,80000000) end(0,80000000) query(0,80000000) end(1,80000000) helper=1" "$(cat "$work/stopped")|$(here_now "$one")|$(tr -d '\r' < "$one/drive_c/leave/more.txt")"
# 有两条窗口线程的：一条答应以后自己收工没了，另一条还在问用户。没了的不用等
rm -f "$one/drive_c/leave/words.txt"
open "$one" ask 'C:\leave\words.txt' two
patient & waiter=$!
sleep 2.5; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "答应以后有一条窗口线程没了：照样走得掉" "0||words|" "$(cat "$work/stopped")|$(cat "$work/left")|$(tr -d '\r' < "$one/drive_c/leave/words.txt")|$(here_now "$one")"

# 用键盘答的：按住 90 毫秒才松开，按住时又重复了一回，接着碰了 Shift。都不是答应以后又动过，两个都只问一遍
rm -f "$stage/in"
KEAINIE_BASE_STAGE=$stage open "$one" ask 'C:\leave\words.txt'; mv "$one/ask.out" "$one/first.out"; open "$one" ask 'C:\leave\more.txt'
patient & waiter=$!
sleep 1.5; printf 'key 4E down\nwait 60\nkey 4E down\nwait 30\nkey 4E up\nkey 10 down\nkey 10 up\n' >> "$stage/in"
sleep 1; echo 6 > "$one/drive_c/leave/more.txt.answer"
for _ in $(seq 30); do [ -e "$work/stopped" ] && break; sleep 0.1; done
check "用键盘答的，两个都只问一遍" "0||1 1" "$(cat "$work/stopped" 2>/dev/null)|$(cat "$work/left")|$(grep -c asked "$one/first.out") $(grep -c asked "$one/ask.out")"
# 又弹出来的替它答了，后面的题才接得上
[ -e "$work/stopped" ] || echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter

# 点了「不存」，等别的程序的时候又写了字的：再问一遍，这回点取消，就都不走
rm -f "$one"/{ask,think}.out "$one"/drive_c/leave/{words,thought}.txt* "$stage/in"
KEAINIE_BASE_STAGE=$stage open "$one" ask 'C:\leave\words.txt'; asker=$pid; open "$one" think 'C:\leave\thought.txt'
echo 7 > "$one/drive_c/leave/words.txt.answer"
patient & waiter=$!
for _ in $(seq 100); do grep -q asked "$one/ask.out" && [ ! -e "$one/drive_c/leave/words.txt.answer" ] && break; sleep 0.05; done
sleep 0.5; echo 'key 41' >> "$stage/in"; sleep 0.3; echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter; sleep 0.5
check "点了「不存」又写了字、再问时点了取消：谁都没走" "2|refused $asker leave.exe|2| 2 $exe|" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(grep -c asked "$one/ask.out")|$(here_now "$one")|$(cat "$one/drive_c/leave/thought.txt" 2>/dev/null)"
of "$one" --stop 0

# ADR 0324：专考 Cmd-Q 里结束会话的几处用工具窗口（tool），这样一定会问。普通窗口见 macinput.sh。
# 用户自己按 Cmd-Q 的、Mac 注销的，存盘存得久也等
for how in quit logout; do
    rm -f "$one/slow.out" "$one/drive_c/leave/late.txt" "$stage/in"
    KEAINIE_BASE_STAGE=$stage open "$one" slow 'C:\leave\late.txt' tool
    sleep 0.5; echo $how >> "$stage/in"
    of "$one" --wait 20; check "$how 的，存 8 秒也等它存完" "0|DONE" "$?|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"
done

# 注销时窗口藏着的也一样
rm -f "$one/drive_c/leave/late.txt" "$stage/in"
KEAINIE_BASE_STAGE=$stage open "$one" slow 'C:\leave\late.txt' hidden
sleep 0.5; echo logout >> "$stage/in"
of "$one" --wait 20; check "注销，藏着窗口存 8 秒也等它存完" "0|DONE" "$?|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"

# 用户刚按了 Cmd-Q，它先藏了窗口、或者窗口都关了，再存盘 4 秒：这时停环境，等它自己存完走，不再问一遍，也不拦腰结束
for how in end close main; do
    for given in '' 30; do
        rm -f "$one/drive_c/leave/late.txt" "$stage/in"
        extra=()
        if [ "$how" = end ]; then extra=(tool); fi
        KEAINIE_BASE_STAGE=$stage open "$one" hide 'C:\leave\late.txt' "$how" 4 ${extra[@]+"${extra[@]}"}
        sleep 0.5; echo quit >> "$stage/in"; sleep 1
        # shellcheck disable=SC2086
        left=$(of "$one" --stop $given); check "按了 Cmd-Q，藏了窗口在存盘（${how}）：--stop ${given} 等它存完" "0||DONE" "$?|$left|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"
    done
done

# 正按着 Cmd-Q、正结束、正等别的程序的时候，再来停一回、按 Cmd-Q、注销
last() { tail -1 "$one/drive_c/leave/$1" 2>/dev/null | tr -d '\r'; }
# 放在后台停。开下一格以前要等它退完：程序走了它晚几十毫秒才走，新开的会被它一起停掉
stops=()
later() { of "$one" --stop "$@" > /dev/null & stops+=($!); }
fresh() {
    of "$one" --stop 0
    [ ${#stops[@]} -eq 0 ] || wait "${stops[@]}"
    stops=(); rm -f "$one"/*.out "$one"/drive_c/leave/*.{txt,answer} "$stage/in"
}
# Cmd-Q 弹着框在问的：跟着等，不弹第二个框；再按一回 Cmd-Q、注销，也不再弹
for how in stop hard both quit logout; do
    fresh; KEAINIE_BASE_STAGE=$stage open "$one" ask 'C:\leave\words.txt' tool
    echo quit >> "$stage/in"; sleep 1
    case $how in
    stop) later ;;
    hard) later 30 ;;
    both) later; sleep 1; later 30 ;;
    *) echo "$how" >> "$stage/in" ;;
    esac
    sleep 2.5; before=$(here_now "$one"); echo 6 > "$one/drive_c/leave/words.txt.answer"
    of "$one" --wait 10; check "Cmd-Q 问着的时候，${how}：等用户答完，只问一遍" " 1 $exe|0|words|1" "$before|$?|$(last words.txt)|$(grep -c asked "$one/ask.out")"
done
# 用户在 Cmd-Q 的框里点了取消：Cmd-Q 作罢；停环境的接着问自己的那一遍，再点取消就不走
fresh; KEAINIE_BASE_STAGE=$stage open "$one" ask 'C:\leave\words.txt' tool; asker=$pid
echo quit >> "$stage/in"; sleep 1; patient & waiter=$!
sleep 1; echo 2 > "$one/drive_c/leave/words.txt.answer"; sleep 1; echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "Cmd-Q 点了取消：停环境的再问一遍，也点了取消就不走" "2|refused $asker leave.exe| 1 $exe|2" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")|$(grep -c asked "$one/ask.out")"
# 按了 Cmd-Q、窗口都关了在存盘 8 秒：先停一回、再来一回带秒数的；再按一回 Cmd-Q；注销
for how in both quit logout; do
    fresh; KEAINIE_BASE_STAGE=$stage open "$one" hide 'C:\leave\late.txt' main 8
    echo quit >> "$stage/in"; sleep 1
    if [ $how = both ]; then later; sleep 1; of "$one" --stop 30; else echo $how >> "$stage/in"; fi
    of "$one" --wait 20; check "按了 Cmd-Q 在存盘的时候，${how}：等它存完" "0|DONE" "$?|$(last late.txt)"
done
# 停环境说了结束，它在 WM_ENDSESSION 里存盘 8 秒：再停一回、再来一回带秒数的、按 Cmd-Q、注销，都等它存完。都是不带秒数的
# 5 秒说它不理人就走了，注销时答 Mac 现在不行，它存完了接着开着
for how in stop hard quit logout; do
    fresh; KEAINIE_BASE_STAGE=$stage open "$one" slow 'C:\leave\late.txt'
    later; sleep 1
    case $how in stop) of "$one" --stop > /dev/null ;; hard) of "$one" --stop 30 ;; *) echo $how >> "$stage/in" ;; esac
    of "$one" --wait 20; code=$?
    case $how in stop | logout) stays=1 ;; *) stays=0 ;; esac
    check "说了结束在存盘的时候，${how}：等它存完" "$stays|DONE" "$code|$(last late.txt)"
done
# 停了一回没停成，它存完了，用户又打了字：可能又有没存的，再停要从头问、等它又存完
fresh; KEAINIE_BASE_STAGE=$stage open "$one" slow 'C:\leave\late.txt'
of "$one" --stop > /dev/null; code=$?
for _ in $(seq 100); do [ "$(last late.txt)" = DONE ] && break; sleep 0.1; done; sleep 0.5
echo 'key 41' >> "$stage/in"; sleep 0.5; rm -f "$one/drive_c/leave/late.txt"
of "$one" --stop 30; check "存完以后又打了字：再停重新问，等它又存完" "2|0|DONE" "$code|$?|$(last late.txt)"
# 一个答应了、在等另一个答「存不存」。又来一个带秒数的：不等了，答应了的马上收到「结束」、存完；一直没人答的到点收
fresh; open "$one" slow 'C:\leave\late.txt'; open "$one" ask 'C:\leave\words.txt'
later; sleep 1.5
of "$one" --stop 12; check "答应了在等别的，又来一个带秒数的：马上收到结束，存得完" "0|DONE|" "$?|$(last late.txt)|$(here_now "$one")"
fresh; open "$one" slow 'C:\leave\late.txt'; open "$one" ask 'C:\leave\words.txt'
later; sleep 1.5
(sleep 1; echo 2 > "$one/drive_c/leave/words.txt.answer") &
of "$one" --stop 20; check "那一个点了取消也一样" "0|DONE|" "$?|$(last late.txt)|$(here_now "$one")"
# 又来一个不带秒数的：一起等，一起走
fresh; open "$one" save 'C:\leave\saved.txt'; open "$one" ask 'C:\leave\words.txt'
later; sleep 1; patient & waiter=$!; sleep 1
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "答应了在等别的，又来一个不带秒数的：一起走，只问一遍" "0||query(0,80000000) end(1,80000000) helper=1|1" "$(cat "$work/stopped")|$(here_now "$one")|$(last saved.txt)|$(grep -c asked "$one/ask.out")"
# 用户自己在答应了的那个里按 Cmd-Q：它不等了，马上走，别的接着问。Mac 注销这时候答「现在不行」，问完了再说
fresh; KEAINIE_BASE_STAGE=$stage open "$one" save 'C:\leave\saved.txt'; open "$one" ask 'C:\leave\words.txt'
patient & waiter=$!; sleep 1.5; echo logout >> "$stage/in"; sleep 1; before=$(here_now "$one"); echo quit >> "$stage/in"; sleep 1
check "答应了在等别的：注销不动它，按 Cmd-Q 马上走" " 3 $exe| 2 $exe|query(0,80000000) end(1,80000000) helper=1" "$before|$(here_now "$one")|$(last saved.txt)"
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
# 两回停一起等到了收藏着窗口的那一步，后来的带着秒数：它在存盘，照样等它存完
fresh; open "$one" ask 'C:\leave\words.txt'; open "$one" slow 'C:\leave\late.txt' hidden
later; sleep 1; of "$one" --stop 30 & waiter=$!; sleep 1
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "两回停一起收藏着窗口在存盘的：等它存完" "0|DONE" "$?|$(last late.txt)"
fresh

# 没有看得见的窗口的不许挡，等有窗口的走了才收，两条消息照发
open "$one" hidden; open "$one" ask 'C:\leave\words.txt'
patient & waiter=$!
sleep 1; echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "有窗口的不走，藏着的也没动" "2| 2 $exe|" "$(cat "$work/stopped")|$(here_now "$one")|$(cat "$one/drive_c/leave/hidden.txt" 2>/dev/null)"
patient & waiter=$!
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "藏着窗口、答不走的挡不住，也收到了两条消息" "0|||query(0,80000000) end(1,80000000) " "$(cat "$work/stopped")|$(cat "$work/left")|$(here_now "$one")|$(tr -d '\r' < "$one/drive_c/leave/hidden.txt")"

# 只有藏着的窗口，问它时弹框：框看得见，和有窗口的一样等，十秒也等；点了取消的不走，说得出是谁
rm -f "$one"/drive_c/leave/{words,late}.txt
open "$one" ask 'C:\leave\words.txt' hidden; asker=$pid
patient & waiter=$!
sleep 10; before=$(cat "$work/stopped" 2>/dev/null)
echo 2 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "藏着窗口的弹了框：一直等，点了取消就不走" "|2|refused $asker leave.exe| 1 $exe" "$before|$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")"
patient & waiter=$!
sleep 7; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "过了七秒才点存：存下了才走" "0||words" "$(cat "$work/stopped")|$(cat "$work/left")|$(tr -d '\r' < "$one/drive_c/leave/words.txt" 2>/dev/null)"
# 带秒数的，弹了框没人答：到点收。注销时弹的框：等用户答了才走
open "$one" ask 'C:\leave\words.txt' hidden
of "$one" --stop 3 & waiter=$!; sleep 2; before=$(here_now "$one"); wait $waiter
check "藏着窗口的弹了框，带秒数的：到点收" " 1 $exe|0|" "$before|$?|$(here_now "$one")"
rm -f "$one/drive_c/leave/words.txt" "$stage/in"
KEAINIE_BASE_STAGE=$stage open "$one" ask 'C:\leave\words.txt' hidden
echo logout >> "$stage/in"; sleep 7; before=$(here_now "$one"); echo 6 > "$one/drive_c/leave/words.txt.answer"
of "$one" --wait 10; check "藏着窗口的弹了框，注销：等用户答了才走" " 1 $exe|0|words" "$before|$?|$(tr -d '\r' < "$one/drive_c/leave/words.txt" 2>/dev/null)"
# 弹着框整个停住了：再也不答，说它不理人，不动它。没有人等它了：醒过来答了存，存下，可是不走
rm -f "$one/drive_c/leave/words.txt"
open "$one" ask 'C:\leave\words.txt' hidden; asker=$pid; halted=("$pid")
patient & waiter=$!
sleep 2; kill -STOP "$asker"
for _ in $(seq 150); do [ -e "$work/stopped" ] && break; sleep 0.1; done
check "藏着窗口的弹着框停住了：说它不理人，没动它" "2|silent $asker|$asker" "$(cat "$work/stopped" 2>/dev/null)|$(cut -f1,2 "$work/left" | tr '\t' ' ')|$(of "$one" --list | cut -f1)"
kill -CONT "$asker"; echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
of "$one" --wait 5; check "藏着窗口的醒了、答了存：存下了，没人等就不走" "1|words" "$?|$(tr -d '\r' < "$one/drive_c/leave/words.txt" 2>/dev/null)"
halted=(); of "$one" --stop 0
# 点了红点，藏了窗口在 WM_CLOSE 里存盘 8 秒：5 秒还不理人的说得出是谁，不动它，它存完自己走
rm -f "$stage"/{in,out}
KEAINIE_BASE_STAGE=$stage open "$one" hide 'C:\leave\late.txt' close 8; saver=$pid
echo windows >> "$stage/in"; for _ in $(seq 50); do grep -q '^window' "$stage/out" 2>/dev/null && break; sleep 0.1; done
echo "close $(awk '/^window/ { print $2; exit }' "$stage/out")" >> "$stage/in"; sleep 1
patient
check "点了红点在存盘的：说得出是谁" "2|silent $saver leave.exe" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")"
of "$one" --wait 20; check "它存完了自己走" "0|DONE" "$?|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"
# 答应了走、藏着窗口存盘 8 秒的也一样；这时用户选了强行结束，给的 30 秒还是等它存完
rm -f "$one/drive_c/leave/late.txt"
open "$one" slow 'C:\leave\late.txt' hidden; saver=$pid
patient
check "藏着窗口在存盘的：说得出是谁" "2|silent $saver leave.exe" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")"
of "$one" --stop 30; check "接着强行结束：也等它存完" "0|DONE" "$?|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"
rm -f "$one/drive_c/leave/late.txt"
open "$one" slow 'C:\leave\late.txt' hidden
of "$one" --stop 30; check "一上来就说 30 秒的：也等它存完" "0|DONE" "$?|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"

# 一边存一边还取消息的，没有框可答，5 秒没做完也说得出是谁
rm -f "$one/drive_c/leave/late.txt"
open "$one" busy 'C:\leave\late.txt' hidden; saver=$pid
patient; now=$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')
for _ in $(seq 100); do grep -q DONE "$one/drive_c/leave/late.txt" && break; sleep 0.1; done
check "藏着窗口、取着消息在存盘的：说得出是谁，它存得完" "2|silent $saver leave.exe|line|DONE" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|${now% *}|$(tail -1 "$one/drive_c/leave/late.txt" | tr -d '\r')"
of "$one" --stop 0
# 藏着窗口的两个：一个 5 秒没做完，一个弹着框。等用户答完了再说，只说还在的那个
rm -f "$one"/drive_c/leave/{words,late}.txt
open "$one" ask 'C:\leave\words.txt' hidden; open "$one" busy 'C:\leave\late.txt' hidden; saver=$pid
patient & waiter=$!
sleep 6.5; before=$(cat "$work/stopped" 2>/dev/null); echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter
check "一个没做完、一个在问用户：答完了才说没做完的那个" "|2|silent $saver leave.exe|words" "$before|$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(tr -d '\r' < "$one/drive_c/leave/words.txt")"
of "$one" --stop 0
# 藏着窗口的两个都弹了框：一个点了取消，另一个过了十秒才答。说不走的那个一直没动它
rm -f "$one"/drive_c/leave/{words,more}.txt
open "$one" ask 'C:\leave\words.txt' hidden; asker=$pid; open "$one" ask 'C:\leave\more.txt' hidden
patient & waiter=$!
sleep 1; echo 2 > "$one/drive_c/leave/words.txt.answer"; sleep 9.5; echo 6 > "$one/drive_c/leave/more.txt.answer"; wait $waiter
check "等别的答的时候，说不走的也不动它" "2|refused $asker leave.exe| 1 $exe|words" "$(cat "$work/stopped")|$(tr '\t' ' ' < "$work/left")|$(here_now "$one")|$(tr -d '\r' < "$one/drive_c/leave/more.txt")"
patient & waiter=$!
echo 6 > "$one/drive_c/leave/words.txt.answer"; wait $waiter

# 不理人的：窗口的线程不取消息的、整个停住了的。都不动它；停住的后来醒了，也不自己走
rm -f "$one"/{quiet,hang,save}.out "$one/drive_c/leave/saved.txt"
open "$one" hang; hung=$pid; open "$one" save 'C:\leave\saved.txt'; stopped=$pid; halted=("$pid")
kill -STOP "$stopped"
patient
check "不理人的也说得出是谁" "2|$(printf '%s\n' "$hung" "$stopped" | sort -n | sed 's/.*/silent &/')" "$(cat "$work/stopped")|$(cut -f1,2 "$work/left" | tr '\t' ' ')"
kill -CONT "$stopped"; sleep 1.5
check "都还在，醒过来的没自己走" " 3 $exe|" "$(here_now "$one")|$(cat "$one/drive_c/leave/saved.txt" 2>/dev/null)"
of "$one" --stop 20; check "说了几秒的收得掉" 0 $?
check "醒过来的照样有机会存盘" "query(0,80000000) end(1,80000000) helper=1" "$(tr -d '\r' < "$one/drive_c/leave/saved.txt")"
halted=()

open "$two" refuse; open "$two" quiet; stuck=$pid
kill -STOP "$stuck"
began=$(date +%s)
of "$two" --stop 2; check "不答应的、停住了的，到点也停了" 0 $?
took=$(($(date +%s) - began))
check "停了 $took 秒" 1 $((took <= 12))
check "不答应的也说了结束，给了机会存盘" "query(0,80000000) end(1,80000000) " "$(tr -d '\r' < "$two/drive_c/leave/refused.txt")"
check "长路径的环境也停干净了" "" "$(here_now "$two")"
check "它的也存了盘" "query(0,80000000) end(1,80000000) helper=1" "$(tr -d '\r' < "$two/drive_c/leave/saved.txt")"
of "$two" --wait; check "没有的时候马上等到" 0 $?
of "$one" --stop 一会儿 2>/dev/null; check "说不清几秒的不做" 126 $?

# 从 Mac 上开的，人要它停，不当它失败：keainie run 看的就是它的 Mac 退出码。快捷方式、批处理经 start /wait 开，它把孩子的退出码带出来，也一样；
# 它没有窗口，也可能先给收掉了（137），那边认得（crates/keainie/src/main.rs 的 was_stopped）
for how in 'leave.exe' 'start /wait C:\leave\leave.exe'; do
    rm -f "$one/drive_c/leave/mine.txt" "$one/drive_c/leave/mine.txt.ready"
    # shellcheck disable=SC2086
    (cd "$one/drive_c/leave" && KEAINIE_BASE_HOME=$one exec "$base" --ntdll-start "$ntdll" $how save 'C:\leave\mine.txt' < /dev/null >> "$work/err.txt" 2>&1) & mine=$!
    for _ in $(seq 300); do [ -e "$one/drive_c/leave/mine.txt.ready" ] && break; sleep 0.1; done
    of "$one" --stop; wait $mine; code=$?
    [ "$how" = leave.exe ] || code=${code/137/0}
    check "从 Mac 上开的有窗口的（${how%% *}），停了不当它失败" "0 query(0,80000000) end(1,80000000) helper=1" "$code $(tr -d '\r' < "$one/drive_c/leave/mine.txt")"
done

# 正在开门的：环境头一回开要从头登记，门最慢。看得见它就停，一次比一次晚；说停了的，不许接着开起来
new="$work/new"
for late in 0 0.02 0.1 0.5 0 0.02 0.1 0.5; do
    rm -rf "${new:?}"
    mkdir -p "$new/drive_c/leave" "$new/dosdevices" && ln -s ../drive_c "$new/dosdevices/c:"
    cp "$one/drive_c/leave/leave.exe" "$new/drive_c/leave/"
    (cd "$new/drive_c/leave" && KEAINIE_BASE_HOME=$new exec "$base" --ntdll-start "$ntdll" leave.exe quiet < /dev/null > "$new/quiet.out" 2>> "$work/err.txt") &
    pid=$!
    for _ in $(seq 500); do [ -n "$(of "$new" --list)" ] && break; sleep 0.005; done
    of "$new" --wait 0.01; early=$?
    sleep $late
    of "$new" --stop; stopped=$?
    gone $pid; dead=$?; now=$(of "$new" --list)
    sleep 1
    check "看得见以后 $late 秒停：等不到、停得好、真的没了、没有再开起来" "1 0 0||" "$early $stopped $dead|$now|$(of "$new" --list)"
done
rm -rf "${new:?}"
rm -rf "${one:?}" "${two:?}" "${stage:?}"

# 程序的样子 × 怎么停，一格格都试
"$here/leave-states.sh" "$base" "$ntdll" "$work" || bad=1
exit $bad
