#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M6「osu!lazer 在底座上能玩」的验收（手册「总纲 v5」里程碑表）：一个空的 C: 盘（KEAINIE_HOME 指到临时文件夹），
# 用合成输入在底座上打一张自己做的谱面，四项都过答 0：
#   1 导入    把自己做的 .osz 当参数交给 osu!，日志说导入了 1 张
#   2 声音    打的时候游戏进程在往输出设备送声音（CoreAudio 按进程问，audio-running.c）
#   3 打完    放完一首进了结算（日志 entered SoloResultsScreen）
#   4 得分    结算按 F2 存的回放（.osr）里 72 个圈一个没漏
#
#   tools/milestones/M6.sh <keainie-base> <ntdll.dll> <osu! 的 app 文件夹> [截图放哪]
#
# app 文件夹是官方 GitHub 发布的 osu.Desktop.Windows 的 full.nupkg 解开后的 lib/app，里面要放 DXMT 的 d3d11.dll、dxgi.dll、
# winemetal.dll。跑两次：头一次只导入谱面、量窗口多大（合成输入照它算鼠标该点哪），第二次打。按键照谱面时间点按，和游戏时钟对时：
# 看 osu! 的日志等游戏时钟起来（osu.py sync）；对时晚一点（本机量的 60～80 毫秒，全部落在同一档判定里），按键提前
# KEAINIE_M6_OFFSET 毫秒（默认 -70）。截图用 `screencapture -l <窗口号>` 只截 osu! 的窗口（要录屏权限：只查不问，没有就答 2）。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。会出声音（40 秒）。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 app=$3
shots=${4:-$(pwd)/m6-shots}
offset=${KEAINIE_M6_OFFSET:--70}
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
here=$(cd "$(dirname "$0")" && pwd)
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }

work=$(mktemp -d) || exit 1
pid=
sync=
# KEAINIE_M6_KEEP=1 留下临时文件夹（osu! 的日志、C: 盘）查哪一步没走到
trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; [ -n "$sync" ] && kill "$sync" 2>/dev/null; [ -n "${KEAINIE_M6_KEEP:-}" ] && echo "留下了 $work" || rm -rf "$work"' EXIT
export KEAINIE_HOME=$work/home
c=$KEAINIE_HOME/base/drive_c
mkdir -p "$shots" "$c/keainie-test" "$work/m"
m=$work/m
python3 -I "$here/osu.py" map "$c/keainie-test/beat.osz" >/dev/null || exit 2
clang -O2 -o "$work/audio-running" "$here/audio-running.c" -framework CoreAudio || exit 2
clang -O2 -o "$work/window-of" "$here/window-of.c" -framework CoreGraphics -framework CoreFoundation || exit 2
# 等 osu! 的 runtime 日志（文件夹 $3）里出现一行字，最多等 $2 秒
wait_for() {
    for _ in $(seq 1 $(($2 * 10))); do grep -qs "$1" "$3"/*.runtime.log && return 0; sleep 0.1; done
    return 1
}

say "M6 osu!lazer（$(date '+%F %T')）"
cd "$app" || exit 2

# 头一次：导入谱面，量窗口
"$base" --ntdll-start "$ntdll" "$app/osu!.exe" 'C:\keainie-test\beat.osz' > "$shots/import-out.txt" 2>&1 &
pid=$!
logs=
for _ in $(seq 1 600); do
    logs=$(find "$c" -type d -name logs -path '*AppData/Roaming/osu/*' 2>/dev/null | head -1)
    [ -n "$logs" ] && break
    sleep 0.1
done
[ -n "$logs" ] || { bad "osu! 没起来（没写日志）"; exit 1; }
if wait_for 'Imported 1 of 1 beatmaps' 90 "$logs"; then ok "导入：日志说导入了自己做的谱面"; else bad "导入：90 秒里没导入谱面"; fi
size=$("$work/window-of" "$pid")
case $size in noaccess) say "没有录屏权限，截不了 osu! 的画面"; exit 2 ;; esac
kill "$pid"; wait "$pid" 2>/dev/null; pid=
read -r _ width height <<< "$size"
[ -n "${height:-}" ] || { bad "没找到 osu! 的窗口"; exit 1; }
data=$(dirname "$logs")
# 头一次启动会弹设置向导，第二次不要
if grep -qs '^ShowFirstRunSetup' "$data/game.ini"; then
    sed -i '' 's/^ShowFirstRunSetup.*/ShowFirstRunSetup = False/' "$data/game.ini"
else
    printf 'ShowFirstRunSetup = False\n' >> "$data/game.ini"
fi

# 第二次：打
python3 -I "$here/osu.py" script "$work/input.txt" "$offset" "$m" "$width" "$height"
python3 -I "$here/osu.py" sync "$logs" "$m" &
sync=$!
KEAINIE_BASE_FAKE_INPUT=$work/input.txt "$base" --ntdll-start "$ntdll" "$app/osu!.exe" > "$shots/play-out.txt" 2>&1 &
pid=$!
for _ in $(seq 1 1200); do [ -e "$m/go-play" ] && break; sleep 0.1; done
[ -e "$m/go-play" ] || { bad "打：两分钟里没开始（合成输入没走到）"; exit 1; }
sound=0
for gap in 5 10 10; do
    sleep "$gap"
    [ "$("$work/audio-running" "$pid")" = 1 ] && sound=1
done
if [ $sound = 1 ]; then ok "声音：打的时候游戏进程在往输出设备送声音"; else bad "声音：打的时候游戏进程没在出声"; fi
# 截结算、等存回放
for step in result saved; do
    for _ in $(seq 1 600); do [ -e "$m/$step" ] && break; sleep 0.1; done
    window=$("$work/window-of" "$pid")
    [ -n "$window" ] && screencapture -x -o -l "${window%% *}" "$shots/$step.png" 2>/dev/null
    touch "$m/$step.done"
done
if grep -qs 'entered SoloResultsScreen' "$logs"/*.runtime.log; then ok "打完：放完一首进了结算"; else bad "打完：没进结算"; fi
osr=$(find "$data/exports" -name '*.osr' 2>/dev/null | head -1)
score=$([ -n "$osr" ] && python3 -I "$here/osu.py" replay "$osr")
case $score in
    *" miss=0 "*) ok "得分：$score" ;;
    *) bad "得分：${score:-没存下回放}" ;;
esac
kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; pid=
say "截图在 $shots"
exit $fail
