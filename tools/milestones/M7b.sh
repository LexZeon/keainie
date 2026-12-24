#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M7b「自己写 D3D12 → Metal，影之刃零能进游戏」的验收（骨架，手册「总纲 v5」里程碑表和五级台阶的 D、E）：
# 照用户的路子从 Steam 里开游戏，从主菜单进关卡，混着打几遍（一直跑、镜头快速来回转、连着攻击、跳、换着出招），看帧率、显卡、停顿过不过门槛。
#
#   tools/milestones/M7b.sh [记录和截图放哪，默认仓库的 target/m7b/<时刻>：git 不收，cargo clean 会清掉，要长期留的自己给]
# 里面有整份存档的拷贝，文件夹名里常带账号：别放进会提交的地方。
#
# 会开窗口、发真的键盘鼠标、占满显卡十来分钟：没人在用电脑时才跑，跑以前退出 Steam。要「屏幕录制」「辅助功能」的权限。
# 要的东西：装好的 Keainie、名叫 steam 的环境（登录好、装了这款游戏）、存档停在能「继续游戏」的地方。
# 头一回从某个终端开，macOS 会替 Steam 问要不要给麦克风，没人点它会卡住，先自己开一次点掉。
#
# 过了要：主菜单认得出来；进得了关卡；每一遍都够帧率、显卡每帧不超、没有 60 毫秒以上的停顿；给了画对的那局时画的一样多；收得干净、环境的设置还原。
# 画面对不对这里只能查「画的东西少没少」：截图要人看，像素逐行和真 Windows 比是 tools/d3d12-probe/ours.sh，另跑。
# 正式进记分牌的帧率要另量一遍：这里为了算显卡、停顿开着交完记录，它自己也花一点时间。
#
# 门槛是照手册轮次账里「离验收还差」写的（真打稳 60 帧、显卡每帧 16 毫秒以内、没有停顿），用户还没定死，都能换：
#   M7B_FPS=59  M7B_GPU_MS=16  M7B_PAUSES=0（每一遍最多几次）  M7B_ROUNDS=3  M7B_SECONDS=30
#   M7B_RIGHT=<以前画对的那局的文件夹>（play.sh 留下的：里面有 log、marks.txt，段名也叫 混1、混2……）
#   M7B_KEAINIE=<keainie 命令>  M7B_ENV=steam  M7B_LEVEL='<看交完记录认进没进关卡的两个数>'  M7B_SAVES=<存档文件夹>  GAME_EXTRA=<换着出的招，见 drive.sh>
#   M7B_LOAD=600（开局到进关卡最多等几秒，加上每一遍的时间就是这一局最多开多久）
# 退出码：0 过；1 没过；2 没验成（开不了、有人在用电脑、半路被打断），不算没过。
# 打到一半游戏自己没了、显卡的命令卡死、被保险停掉，都是没过：这个验收最该抓的就是它们。前面已经有一样没过的，后面没验成也答 1。
# 还没做的：没有从头一个安装包验起（装 Keainie、建环境、登录 Steam）；只打存档停的那一关；不量功耗。
set -u
here=$(cd "$(dirname "$0")" && pwd)
drive=$here/../game-drive
out=${1:-$here/../../target/m7b/$(date +%m%d-%H%M%S)}
rounds=${M7B_ROUNDS:-3} seconds=${M7B_SECONDS:-30} load=${M7B_LOAD:-600}
want_fps=${M7B_FPS:-59} want_gpu=${M7B_GPU_MS:-16} want_pauses=${M7B_PAUSES:-0}
environment=${M7B_ENV:-steam}
saves=${M7B_SAVES:-$HOME/.keainie/envs/$environment/prefix/drive_c/Program Files (x86)/Steam/steamapps/common/PBZ/ProjectPBZ/Saved/SaveGames}
# 换着出招：头一回出的招要现编管线，停顿多半在这里
export GAME_EXTRA=${GAME_EXTRA-"k3@700+90*$((seconds * 10 / 15 + 1))/1500 k56@2500+300*$((seconds * 10 / 47 + 1))/4700"}
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
giveup() { say "  没验成 $*"; [ "$fail" = 0 ] || exit 1; exit 2; }
less() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a + 0 < b + 0) }'; }

[ ! -e "$out" ] || { say "$out 已经有了，换个新的" >&2; exit 2; }
mkdir -p "$out" || exit 2
out=$(cd "$out" && pwd)
round=$out/round
player=
# shellcheck disable=SC2329 # 下面的 trap 会叫它
cleanup() {
    local one
    [ -n "$player" ] || return
    trap '' INT TERM HUP PIPE # 接着管道时，Ctrl-C 可能先停掉了读的那头：一说话就被 PIPE 停掉，后面的就没人管了
    say "收局，等它收干净"
    # play.sh 还在排队、还没建好局的文件夹时放 stop 没人看：信号一起发，排队的直接不排了，跑着的转给 play.sh 收局；操控的那个也停
    [ ! -d "$round" ] || : > "$round/stop"
    for one in $(jobs -pr); do kill "$one" 2> /dev/null; done
    trap 'exit 2' INT TERM HUP # 都叫停了，不想等的再按一次就走，play.sh 自己会收完
    wait
}
trap cleanup EXIT
trap 'exit 2' INT TERM HUP

say "存档先留一份"
if [ -d "$saves" ]; then "$drive/saves.sh" keep "$saves" "$out/saves" || exit 2; else say "  没有存档文件夹，这一样不查"; fi

say "开游戏"
# 主菜单五项（继续游戏、新游戏……）右边的光晕量亮度：高亮在第一项上才按空格，免得按进「新游戏」
menu="python3 -I '$drive/glow.py' \"\$SHOT\" --x 55:70 --rows 266,294,321,349,404 --want 1"
inside="python3 -I '$drive/inside.py' \"\$LOG\" ${M7B_LEVEL:-5 90}"
"$drive/play.sh" --process 'platform.steam.PB[Z].exe' --title Phantom \
    --also-stop 'common.PB[Z].*PBZ.exe' --also-stop 'ProjectPB[Z]/Binaries' --also-stop '[Ss]team\.exe' \
    --graphics keainie-d3d12 --ready "${M7B_MENU:-$menu}" --press 49 --inside "$inside" \
    --seconds $((load + rounds * (seconds + 15))) ${M7B_KEAINIE:+--keainie "$M7B_KEAINIE"} \
    "$round" "$environment" 'C:\Program Files (x86)\Steam\steam.exe' -applaunch 4115450 > "$out/play.txt" 2>&1 &
player=$!
why() { grep -h "$1" "$round/play.txt" 2> /dev/null | tail -1 | cut -d' ' -f2-; } # play.sh 记的那一步，去掉时刻
stopped_us='被叫停\|叫收局\|磁盘只剩'                                              # 不怪游戏的
broken='有命令做不完\|内存保险停的\|停的原因：内核\|停的原因：新编译服务\|查 GPU：坏' # 只能怪游戏（或者我们）的
until [ -e "$round/ready" ]; do
    if ! kill -0 "$player" 2> /dev/null; then
        wait "$player"
        code=$?
        player=
        case $code in 2 | 3 | 75) giveup "开不了：$(tail -1 "$out/play.txt")" ;; esac
        if [ -z "$(why "$broken")" ]; then
            [ -z "$(why "$stopped_us")" ] || giveup "$(why "$stopped_us")"
            [ -z "$(why "有人在用电脑")" ] || giveup "到主菜单时有人在用电脑，没替他按，等到最后也没进关卡：$(why "到 .* 秒了\|游戏没了")"
        fi
        if grep -q "到主菜单了" "$round/play.txt" 2> /dev/null; then ok "到主菜单"; else bad "没到主菜单，最后的画面 $round/menu.png"; fi
        bad "没进关卡：$(why "$broken\|游戏没了\|到 .* 秒了\|看门狗停了\|换不了\|记不下")（每一步在 $round/play.txt）"
        exit 1
    fi
    sleep 2
done
ok "到主菜单，$round/menu.png"
ok "进了关卡，$round/inside.png"

steer() { # <drive.sh 的做法>…：放后台跑再等（前台跑着时 bash 要等它完才理信号，光标还会一直动），说的话留一份在 $out/drive.txt
    "$drive/drive.sh" "$round" "$@" > "$out/drive.txt" 2>&1 &
    wait $!
    local code=$?
    cat "$out/drive.txt"
    return $code
}
interrupted() { # <干什么的时候>：打不下去了。分清是有人在用、是我们自己收的局，还是游戏没了
    local said
    said=$(grep -m 1 "有人\|停手" "$out/drive.txt" || tail -1 "$out/drive.txt")
    for _ in 1 2 3 4 5 6 7 8; do # 崩了的、被保险停的，进程要过一会儿才没
        [ -n "$(pgrep -f -- "$(cat "$round/process")")" ] || break
        sleep 1
    done
    if [ -n "$(pgrep -f -- "$(cat "$round/process")")" ] && kill -0 "$player" 2> /dev/null; then giveup "$1：$said"; fi
    wait "$player" # 它也看见了，等它收完局、把缘由写全
    player=
    if [ -z "$(why "$broken")" ]; then
        [ -z "$(why "$stopped_us\|到 .* 秒了")" ] || giveup "$1：$(why "$stopped_us\|到 .* 秒了")"
        case $said in *有人*) giveup "$1：${said}。这时候游戏也没了，分不清是不是他关的" ;; esac
    fi
    bad "$1，游戏没了：$(why "$broken")（每一步在 $round/play.txt）"
    exit 1
}
steer raise || interrupted "让它到最前面"
for i in $(seq 1 "$rounds"); do
    say "混着打第 $i 遍，$seconds 秒"
    steer mix "混$i" "$seconds" || interrupted "混着打第 $i 遍"
    told=$("$drive/drive.sh" "$round" tell "混$i")
    printf '%s\n' "$told" >> "$out/frames.txt"
    fps=$(printf '%s\n' "$told" | sed -n "s/^混${i}：.* 秒 \([0-9.]*\) 帧.*/\1/p" | sed -n 1p)
    gpu=$(printf '%s\n' "$told" | sed -n 's/^ *显卡每帧忙 \([0-9.]*\) 毫秒.*/\1/p' | sed -n 1p)
    pauses=$(printf '%s\n' "$told" | sed -n 's/^ *超过 60 毫秒的停顿 \([0-9]*\) 次，共 \([0-9]*\) 毫秒.*/\1 \2/p' | sed -n 1p)
    if [ -z "$fps" ] || [ -z "$gpu" ]; then bad "没有数：$(tail -1 "$round/frames.txt")"; continue; fi
    if less "$fps" "$want_fps"; then bad "$fps 帧/秒，要 $want_fps"; else ok "$fps 帧/秒"; fi
    if less "$want_gpu" "$gpu"; then bad "显卡每帧 $gpu 毫秒，要 $want_gpu 以内"; else ok "显卡每帧 $gpu 毫秒"; fi
    count=${pauses%% *}
    if [ "${count:-0}" -gt "$want_pauses" ]; then bad "停顿 $count 次，共 ${pauses#* } 毫秒，最多 $want_pauses 次"; else ok "停顿 ${count:-0} 次"; fi
done
if [ -n "${M7B_RIGHT:-}" ]; then
    say "和画对的那局比画了多少"
    if GAME_RIGHT=$M7B_RIGHT "$drive/drive.sh" "$round" tell > "$out/against-right.txt"; then ok "一样多"; else bad "差得多，见 $out/against-right.txt：少画了东西的帧率不算数"; fi
fi

say "收局"
"$drive/drive.sh" "$round" stop
wait "$player"
code=$?
player=
if [ "$code" = 0 ]; then ok "收得干净，GPU 好，环境的设置还原了"; else bad "play.sh 答 ${code}，见 $out/play.txt"; fi
if [ -d "$out/saves" ]; then
    say "存档变了哪几个（只报，不算过没过：打的时候游戏自己会存）"
    "$drive/saves.sh" compare "$saves" "$out/saves"
fi
say "截图要人看：$round/混1-*.png……  每一段的数：$out/frames.txt"
exit $fail
