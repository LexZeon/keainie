#!/bin/bash
# SPDX-License-Identifier: MIT
# 管道的题（pipes.c）在底座上跑一遍，逐行和真 Windows 的答案（pipes/windows-2025.tsv，tools/ask-windows/ask.sh 问的）对。
# 同名的行按第几次出现对。下面几行知道不一样，写着缘由；别的不一样就算错，退出 1。
#   tools/nt-answers/pipes.sh <底座的程序> <运行时文件夹>
set -euo pipefail
base=${1:?底座的程序} runtime=${2:?运行时文件夹}
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
x86_64-w64-mingw32-gcc -O1 -static -o "$work/pipes.exe" pipes.c -lshell32
KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT=$runtime timeout 120 "$base" --ntdll-start \
    "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/pipes.exe" 2> "$work/err" | tr -d '\r' > "$work/ours" || tail "$work/err"
# 有意的：写进 Mac 的缓冲就算写完，不照配额等（为快），还剩多少地方也不减掉对面没读的
known='anon_write_3 nowait_write_big nowait_peek anon_read_closed full_waits full_shape full_read_1000 big_write big_read'
known="$known big_cancel big_cancel_peek big_cancel_read no_quota_write no_quota_read other_closed_write disconnect_write"
known="$known sync_write_full their_shape"
# 借来的 kernelbase 换不出：异步句柄上看一眼要答 103，它的 PeekNamedPipe 会当成失败；FILE_FLAG_FIRST_PIPE_INSTANCE 它没往下传；
# 最多几个实例它没换成 255
known="$known raw_peek_none raw_peek_empty raw_peek_three raw_peek_two raw_peek_half raw_peek_no_room raw_peek_part"
known="$known their_name_first listening_state"
# 现在几个实例只数这个进程的
known="$known their_name_join"
awk -F '\t' -v known="$known" '
    BEGIN { n = split(known, k, " "); for (i = 1; i <= n; i++) skip["Pipes/" k[i]] = 1 }
    FNR == NR { want[$1, ++times[$1]] = $2; next }
    { at = ++seen[$1] }
    (($1, at) in want) && want[$1, at] == $2 { same++; if ($1 in skip) print "现在一样了，从名单里拿掉：" $1; next }
    $1 in skip { left++; next }
    { print $1 "\n  真 " want[$1, at] "\n  我 " $2; bad++ }
    END { for (w in times) if (seen[w] < times[w]) { print "没跑到 " w; bad++ }
          print same + 0 " 行一样，" left + 0 " 行知道不一样，" bad + 0 " 行不对"; exit bad > 0 }' pipes/windows-2025.tsv "$work/ours"
