#!/bin/bash
# SPDX-License-Identifier: MIT
# 套接字的题（net.c）在底座上跑一遍，逐行和真 Windows 的答案（net/windows-2025.tsv，tools/ask-windows/ask.sh 问的）对。
# 不联外网，只用 127.0.0.1 和 ::1。下面几行知道不一样，写着缘由；别的不一样就算错，退出 1。
#   tools/nt-answers/net.sh <底座的程序> <运行时文件夹>
set -euo pipefail
base=${1:?底座的程序} runtime=${2:?运行时文件夹}
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
x86_64-w64-mingw32-gcc -O1 -static -o "$work/net.exe" net.c -lws2_32
KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime timeout 120 "$base" --ntdll-start \
    "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/net.exe" 2> "$work/err" | tr -d '\r' > "$work/ours" || { tail "$work/err"; exit 1; }
# 借来的 ws2_32 换不出、自己答的：错误号 10042、10047，IPV6_V6ONLY 答几个字节，收不下的收了多少，WSAPoll 连不上时多说的两位，
# 族是 0 时先挑 IPv4。Mac 做不到的：没定对面的 UDP 不知道端口没人收，几个数据报加起来多长。
# 有意的：对面硬关以前发来的，Windows 丢掉，我们照样给程序；没说过不发了、没发完就关了的，没关就结束了的，Windows 硬断，
# 我们照样送完再正常收尾
known='opt_SO_KEEPALIVE opt_SO_BROADCAST opt_SO_ACCEPTCONN opt_SO_OOBINLINE bind_other_family opt_IPV6_V6ONLY udp_too_long'
known="$known recvmsg_cut refused_nonblock create_0_1_6 udp_unreachable udp_fionread reset_with_data"
known="$known close_sending_many exit_sending_small exit_sending_big exit_sending_over"
# Mac 的硬断碰上路上还有数据有时会丢，对面看到什么不一定
sometimes=close_sending_hard
awk -F '\t' -v known="$known" -v sometimes="Net/$sometimes" '
    BEGIN { n = split(known, k, " "); for (i = 1; i <= n; i++) skip["Net/" k[i]] = 1 }
    FNR == NR { want[$1] = $2; next }
    { seen[$1] = 1 }
    $1 == sometimes { left++; next }
    want[$1] == $2 { same++; if ($1 in skip) print "现在一样了，从名单里拿掉：" $1; next }
    $1 in skip { left++; next }
    { print $1 "\n  真 " want[$1] "\n  我 " $2; bad++ }
    END { for (w in want) if (!(w in seen)) { print "没跑到 " w; bad++ }
          print same + 0 " 行一样，" left + 0 " 行知道不一样，" bad + 0 " 行不对"; exit bad > 0 }' net/windows-2025.tsv "$work/ours"
