#!/bin/bash
# SPDX-License-Identifier: MIT
# 网卡、地址、路由的题（q_adapters.c）在底座上跑一遍，逐行和真 Windows 的答案（adapters/windows-2025.tsv，tools/ask-windows/ask.sh 问的）对。
# 不发包、不改设置；要连着网。下面几行知道不一样，写着缘由；别的不一样就算错，退出 1。
#   tools/nt-answers/adapters.sh <底座的程序> <运行时文件夹>
set -euo pipefail
base=${1:?底座的程序} runtime=${2:?运行时文件夹}
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
x86_64-w64-mingw32-gcc -O1 -o "$work/adapters.exe" q_adapters.c -lws2_32 -liphlpapi
KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime timeout 120 "$base" --ntdll-start \
    "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/adapters.exe" 2> "$work/err" | tr -d '\r' | grep '^Adapters/' > "$work/ours" || { tail "$work/err"; exit 1; }
# 借来的 iphlpapi 自己不填、另有算法的：DHCP 那几格、compartment、环回的 IPv6 号、租期、DNS 后缀，网卡的价钱（它拿路由的），
# GetIfTable 里环回的 mtu，地址表里「是 DHCP 来的」那一位。它的 NotifyIpInterfaceChange、NotifyUnicastIpAddressChange 什么也不做。
# 借来的 kernelbase 的 GetFileType 把网络设备当磁盘。这台 Mac 走无线，问的那台是有线的（main_entry2_medium）
known='main_flags main_state main_unicast_v4 main_dhcp_server loop loop_state loop_metric loop_luid loop_unicast_v6 loop_unicast_v4'
known="$known if_table_loop addr_table_main notify_interface notify_address device_type_0 device_type_c0000000 main_entry2_medium"
awk -F '\t' -v known="$known" '
    BEGIN { n = split(known, k, " "); for (i = 1; i <= n; i++) skip["Adapters/" k[i]] = 1 }
    FNR == NR { want[$1] = $2; next }
    { seen[$1] = 1 }
    want[$1] == $2 { same++; if ($1 in skip) print "现在一样了，从名单里拿掉：" $1; next }
    $1 in skip { left++; next }
    { print $1 "\n  真 " want[$1] "\n  我 " $2; bad++ }
    END { for (w in want) if (!(w in seen)) { print "没跑到 " w; bad++ }
          print same + 0 " 行一样，" left + 0 " 行知道不一样，" bad + 0 " 行不对"; exit bad > 0 }' adapters/windows-2025.tsv "$work/ours"
