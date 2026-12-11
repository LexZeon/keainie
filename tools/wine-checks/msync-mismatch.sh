#!/bin/sh
# 检查 msync 开关和正在运行的 wineserver 不一致时，新进程能不能正常启动（MIT）。
# 用法：msync-mismatch.sh <wine 可执行文件> <WINEPREFIX>
# 先用 `wineserver -p` 让服务端常驻（开或不开 msync），再用开或不开 msync 的客户端跑 `cmd /c echo`，
# 输出四种组合的退出码。期望全部是 0。
set -u
wine=$1
export WINEPREFIX=$2 WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
server="$(dirname "$wine")/wineserver"
# 客户端的输出写进文件：服务端常驻时它带起来的后台进程会一直开着，用管道接输出会永远等不到结束。
log=$(mktemp -t msync-mismatch)
fail=0
for s in 0 1; do
    for c in 0 1; do
        "$server" -k >/dev/null 2>&1
        "$server" -w
        WINEMSYNC=$s "$server" -p
        WINEMSYNC=$c "$wine" cmd /c echo client-ok >"$log" 2>&1
        code=$?
        note=$(grep -aE "^msync: |msync_init|WINEMSYNC" "$log" | grep -v "up and running" | head -1)
        printf 'server_msync=%s client_msync=%s exit=%s %s\n' "$s" "$c" "$code" "$note"
        [ "$code" -eq 0 ] && grep -q client-ok "$log" || fail=1
        "$server" -k >/dev/null 2>&1
        "$server" -w
    done
done
rm -f "$log"
[ "$fail" -eq 0 ] && echo "RESULT ok" || echo "RESULT bad"
exit "$fail"
