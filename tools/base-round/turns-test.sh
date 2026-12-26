#!/bin/bash
# turns.sh 的检查：同时几个在编、独占的等谁谁等它、主人没了收回、退出码、停止信号。约 35 秒
T=$(cd "$(dirname "$0")" && pwd)/turns.sh; D=$(mktemp -d) || exit 1; export KEAINIE_TURNS=$D KEAINIE_TURNS_BUILDS=2
log=$D/log; : >"$log"; ok=0; no=0
say() { if [ "$2" = "$3" ]; then ok=$((ok+1)); else no=$((no+1)); echo "没过：${1}：要 ${2}，得 ${3}"; fi; }
work() { echo "+ $1" >>"$log"; sleep "$2"; echo "- $1" >>"$log"; }; export -f work; export log
most() { awk '/^\+ '"$1"'/{n++; if (n>m) m=n} /^- '"$1"'/{n--} END{print m+0}' "$log"; }
for i in 1 2 3 4 5; do bash "$T" build bash -c "work b$i 0.6" & done; wait
say "同时最多两个在编" 2 "$(most b)"; say "五个都跑了" 5 "$(grep -c '^- b' "$log")"
: >"$log"; bash "$T" build bash -c "work b1 1.5" & sleep 0.4; bash "$T" alone bash -c "work a 1.5" >/dev/null & sleep 0.6; bash "$T" build bash -c "work b2 0.2" & wait
say "独占的等在编的编完，后来的编译等独占的" "+ b1 - b1 + a - a + b2 - b2" "$(tr '\n' ' ' <"$log" | sed 's/ $//')"
: >"$log"; for i in 1 2; do bash "$T" alone bash -c "work a$i 0.5" >/dev/null & done; wait; say "独占的一次一个" 1 "$(most a)"; say "两个都跑了" 2 "$(grep -c '^- a' "$log")"
sleep 5; echo 999999 >"$D/alone"; echo 999998 >"$D/builds/1"; echo 999997 >"$D/builds/2"; timeout 20 bash "$T" build true; say "主人没了的号收回" 0 $?
rm -f "$D/last"; timeout 20 bash "$T" alone bash "$T" alone bash "$T" build true >/dev/null; say "套着的直接跑" 0 $?
bash "$T" build bash -c 'exit 7'; say "退出码照原样（编）" 7 $?; sleep 5; bash "$T" alone bash -c 'exit 6' >/dev/null; say "退出码照原样（独占）" 6 $?
KEAINIE_TURNS_DISK=99999 bash "$T" build true 2>/dev/null; say "磁盘不够不编" 9 $?
sleep 5; bash "$T" alone sleep 30 >/dev/null & p=$!; sleep 1; kill $p; sleep 0.5; say "收到停止信号放开号" "" "$(cat "$D/alone" 2>/dev/null)"; say "里头的命令也停了" "" "$(pgrep -P $p)"; say "标准输入传得进去" 你好 "$(echo 你好 | bash "$T" build cat)"
say "编的号都放开" 0 "$(find "$D/builds" -type f | wc -l | tr -d ' ')"
echo "对 ${ok}，没过 ${no}"; rm -rf "${D:?}"
[ "$no" = 0 ]
