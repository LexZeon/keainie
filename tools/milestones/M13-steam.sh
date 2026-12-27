#!/bin/bash
# SPDX-License-Identifier: MIT
# Steam 的 Windows 客户端那一份的验收：在底座上从安装程序装起，自己更新，开到登录页，答「Steam n / n」，全过答 0。
#
#   tools/milestones/M13-steam.sh <keainie-base> <ntdll.dll> <SteamSetup.exe> [截图放哪]
#
# SteamSetup.exe：官方的安装程序，从 https://store.steampowered.com/about/ 上的「安装 Steam」下，不进仓库。写这份脚本时是
#   sha256 7d3654531c32d941b8cae81c4137fc542172bfa9635f169cb392f245a0a12bcb（2380800 字节，Valve Corp. 签的名）。
#   它只装一个引子，头一回开时自己从官方下最新的客户端（二百多 MB），所以要联网，版本跟着官方走，界面上的字改了这里要跟着改。
#
# 到登录页为止：不填账号密码，不点「Sign in」，不点注册。安装时出现要点同意的许可条款就停下来答 3，那一页要人自己看过再点
# （2026-12-25 的安装程序没有这一页）。登录页的截图上有一个登录用的二维码，几分钟就作废，要给人看的话先遮掉。
#
# 运行时要带 base/wine-patches 的两份：0057（rpcrt4，缺了弹「Steam Service Error」）、0056（kernelbase，
# 缺了、运行时里又没有 DXMT，登录页一直出不来）。
#
# 不开 Mac 窗口、不碰真的鼠标键盘（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）。C: 盘在临时文件夹里，跑完就删，
# 用户自己的 Steam 不受影响：只停这一份底座、KEAINIE_HOME 在临时文件夹里的进程。盘上要空 3 GB，三分钟左右，看网快不快。
# STEAM_KEEP=<还没有的文件夹>：不删，整个挪到那里（里面的 home 是 KEAINIE_HOME，run*.txt、err*.txt 是底座说的话），用来查毛病。
# 裁判是截图：字由 Mac 自己认（screen.m），勾没勾上看点。
set -u
[ $# -ge 3 ] || { sed -n 3,21p "$0"; exit 2; }
base=$1 ntdll=$2 setup=$3 shots=${4:-}
here=$(cd "$(dirname "$0")" && pwd)
[ -f "$setup" ] || { echo "没有 $setup"; exit 2; }
good=0 all=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }
check() { local what=$1; shift; if "$@"; then ok "$what"; else bad "$what"; fi; }

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_HOME=$work/home
mkdir -p "$KEAINIE_HOME" "$work/setup"
[ -n "$shots" ] && mkdir -p "$shots"
# 这一份底座的、KEAINIE_HOME 在 $work 里的都算：Steam 是一串进程，服务管理器和服务不是它的子进程
alive() {
    ps -axEww -o pid=,command= |
        awk -v base="$base " -v home="KEAINIE_HOME=$work/home" '{ pid = $1; sub(/^ *[0-9]+ /, "") } index($0, base) == 1 && index($0, home) { print pid }'
}
clean() {
    local left
    left=$(alive)
    [ -n "$left" ] && kill -9 $left 2>/dev/null
    if [ -n "${STEAM_KEEP:-}" ]; then mv "$work" "$STEAM_KEEP"; else rm -rf "${work:?}"; fi
}
trap clean EXIT
clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" -framework Foundation -framework Vision -framework CoreGraphics \
    -framework ImageIO || exit 2
cp "$setup" "$work/setup/setup.exe" || exit 2

start() { # <第几回> <文件夹> <程序>：开一个，舞台在 $stage
    stage=$work/stage$1
    mkdir -p "$stage" && : >"$stage/in" && : >"$stage/out"
    (cd "$2" && KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" "$3") >"$work/run$1.txt" 2>"$work/err$1.txt" </dev/null &
}
# 给舞台几行命令，打出回话。几个进程各答各的，谁会答说不准，所以等一会儿，不数回话
stage() {
    local before
    before=$(wc -l <"$stage/out")
    printf '%s\n' "$@" >>"$stage/in"
    sleep 1
    tail -n +$((before + 1)) "$stage/out" | grep -v '^[>.]'
}
# 标题对得上 $1（正则）的看得见的窗口在哪：左 上 宽 高，放进 window；最多等 $2 秒
wait_window() {
    local until=$((SECONDS + $2))
    while [ $SECONDS -lt $until ]; do
        window=$(stage windows | awk -v want="$1" '/^window/ && $7 == 1 && $0 ~ want { print $3, $4, $5, $6; exit }')
        [ -n "$window" ] && return 0
        [ -n "$(alive)" ] || return 1
    done
    return 1
}
# 截图，要在 $1（左 上 宽 高）那一块认得出后面这几个词；对得上的那张留成 $work/$2.bmp。没认出来的写进 missed
reads() {
    local where=$1 name=$2 one text word
    shift 2
    rm -f "$work"/by*.bmp
    stage "shot $work/by.bmp" >/dev/null
    missed="一张都没截到"
    for one in "$work"/by*.bmp; do
        [ -f "$one" ] || continue
        text=$("$work/screen" text "$one" $where)
        missed=
        for word in "$@"; do case $text in *"$word"*) ;; *) missed="${missed}「${word}」" ;; esac; done
        [ -z "$missed" ] && mv "$one" "$work/$name.bmp" && return 0
    done
    return 1
}
wait_reads() { # <最多几秒> <哪一块> <截图名> <词…>
    local until=$((SECONDS + $1))
    shift
    while [ $SECONDS -lt $until ]; do reads "$@" && return 0; done
    return 1
}
keep() { [ -n "$shots" ] && "$work/screen" save "$work/$1.bmp" "$shots/$1.png" $window; }
leaves() { # 最多等 $1 秒，都退干净没有；left 是剩下的
    local until=$((SECONDS + $1))
    while left=$(alive | tr '\n' ' ') && [ -n "$left" ] && [ $SECONDS -lt $until ]; do sleep 0.2; done
    [ -z "$left" ]
}
in_windows() { "$base" --ntdll-start "$ntdll" "$(dirname "$ntdll")/$1" "${@:2}" 2>/dev/null </dev/null; }

say "M13 Steam（$(date '+%F %T')）"
SECONDS=0

# 一、安装程序：欢迎、挑语言、装在哪、装完
start 1 "$work/setup" ./setup.exe
if wait_window 'Steam Setup$' 60; then ok "安装程序开出来了（$SECONDS 秒）"; else bad "安装程序没开出来"; tail -5 "$work/err1.txt"; say "Steam $good / $all"; exit 1; fi
for _ in 1 2 3 4 5 6; do
    words=$(stage tree)
    case $words in *"&Finish"*) break ;; esac
    if printf '%s' "$words" | grep -qiE 'licen[sc]e agreement|terms of|I (agree|accept)'; then
        reads "$window" license || true
        say "这一版的安装程序有要点同意的许可条款，停在这一页，要人自己点头"
        exit 3
    fi
    button=$(printf '%s\n' "$words" | awk '/Button\] &(Next >|Install)$/ && $7 == 1 { print $3 + int($5 / 2), $4 + int($6 / 2); exit }')
    [ -n "$button" ] && stage "click $button" >/dev/null
done
for _ in $(seq 60); do
    words=$(stage tree)
    case $words in *"&Finish"*) break ;; esac
done
case $words in *"has been installed"*) ok "装好了（$SECONDS 秒）" ;; *) bad "没装完" ;; esac
service=$(in_windows reg.exe query 'HKLM\SYSTEM\CurrentControlSet\Services\Steam Client Service')
case $service in *LocalSystem*) ok "服务登记上了" ;; *) bad "服务没登记上" ;; esac

# 二、点完成，它自己开、自己更新、重开，到登录页
button=$(printf '%s\n' "$words" | awk '/Button\] &Finish$/ && $7 == 1 { print $3 + int($5 / 2), $4 + int($6 / 2); exit }')
stage "click $button" >/dev/null
login() { # <最多几秒>：到登录页。window 是窗口在哪
    local until=$((SECONDS + $1))
    while [ $SECONDS -lt $until ]; do
        words=$(stage windows)
        case $words in *"Steam Service Error"*) missed="弹了 Steam Service Error"; return 1 ;; esac
        window=$(printf '%s\n' "$words" | awk '$7 == 1 && /Sign in to Steam$/ { print $3, $4, $5, $6; exit }')
        [ -n "$window" ] && wait_reads 60 "$window" "$2" "SIGN IN WITH ACCOUNT NAME" PASSWORD "Remember me" "Sign in" "Create a Free Account" && return 0
    done
    [ -n "$window" ] || missed="窗口没出来"
    return 1
}
if login 900 login; then ok "更新完，登录页画出来了，字认得出（$SECONDS 秒）"; keep login; else bad "登录页没出来：$missed"; tail -5 "$work/err1.txt"; fi

# 三、点得动：勾掉「Remember me」（那个勾是白的，在字左边），点密码框（没填字，框亮起来一点）
where=$("$work/screen" find "$work/login.bmp" $window Remember 2>/dev/null | head -1)
if [ -n "$where" ]; then
    set -- $where
    box="$(($2 - 58)) $(($3 - 12)) 26 24"
    stage "click $(($2 - 45)) $3" >/dev/null
    reads "$window" ticked "Remember me" && [ "$("$work/screen" diff "$work/login.bmp" "$work/ticked.bmp" $box)" -gt 20 ]
    check "点「Remember me」，勾没了" [ $? = 0 ]
    # shellcheck disable=SC2046 # 左 上 宽 高，要拆开
    set -- $("$work/screen" find "$work/login.bmp" $window PASSWORD | head -1)
    field="$(($2 + 20)) $(($3 + 20)) 100 30"
    stage "click $(($2 + 100)) $(($3 + 33))" >/dev/null
    reads "$window" focus PASSWORD && [ "$("$work/screen" diff "$work/ticked.bmp" "$work/focus.bmp" $field)" -gt 1000 ]
    check "点密码框，框亮了" [ $? = 0 ]
    keep focus
else
    bad "没找到「Remember me」"
fi
serving() { local all; all=$(ps -axww -o command= | grep -F "$work/home"); case $all in *[Ss]teamservice.exe*) ;; *) return 1 ;; esac; }
check "它的服务在跑" serving

# 四、点叉，连服务一起退干净
close_it() { [ -n "$window" ] && set -- $window || return 0; stage "click $(($1 + $3 - 17)) $(($2 + 16))" >/dev/null; }
close_it
if leaves 20; then ok "点叉，都退干净了"; else bad "点叉以后还剩 $left"; kill -9 $left; fi

# 五、再开一次，不用更新，也不弹服务的错
folder=$(ls -d "$KEAINIE_HOME"/base/drive_c/Program*x86*/Steam 2>/dev/null)
log=$folder/logs/service_log.txt
lines=$(wc -l 2>/dev/null <"$log" || echo 0)
began=$SECONDS
start 2 "$folder" ./steam.exe
if login 120 again; then ok "再开一次，到登录页 $((SECONDS - began)) 秒"; else bad "再开一次没到登录页：$missed"; fi
close_it
if leaves 20; then ok "又退干净了"; else bad "还剩 $left"; fi
# 每回开都有两行「Failed to load Steam Service (GLE 126)」：64 位的客户端先在自己的文件夹里找 steamservice.dll，它的包里只有 bin 下面
# 32 位的那份，本来就找不到，接着才走服务。更新完头一回开，服务刚换上，也会有几行连不上的。都不算，看的是再开的这一回
errors=$(tail -n +$((lines + 1)) "$log" | grep -v 'Failed to load Steam Service (GLE 126)')
check "再开的这一回，它自己的日志里没有服务的错" [ -z "$errors" ]
[ -z "$errors" ] || printf '%s\n' "$errors" | head -5

say "Steam $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
