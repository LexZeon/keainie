#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M9「日常的大软件」里 VLC 那一份的验收：在底座上开 VLC 3.0.24，放一段片子，像人一样点一遍，答「VLC n / n」，全过答 0。
#
#   tools/milestones/M9-vlc.sh <keainie-base> <ntdll.dll> <VLC 的文件夹> <片子> [截图放哪]
#
# VLC 的文件夹：官方的 vlc-3.0.24-win64.zip 解开的 vlc-3.0.24（里面有 vlc.exe），从
#   https://get.videolan.org/vlc/3.0.24/win64/vlc-3.0.24-win64.zip 下，
#   sha256 fcf30850371ad10c9373cc4f0f4501e7dee49e3e9ae9f20c72fb2661a1ca6323（同一处的 .sha256 文件里也写着）。不进仓库。
# 片子：随便一个 10 秒到 1 小时、画面一直在动的，比如 ffmpeg -f lavfi -i testsrc2=duration=20:size=1280x720:rate=30 片子.mp4。
#
# 不开 Mac 窗口、不碰真的鼠标键盘（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）、不出声（--aout=dummy），
# 不联网（关掉更新检查、封面查询）。C: 盘在临时文件夹里，跑完就删。一分钟以内。窗口不跟着片子变大：不然 720p 的就伸到屏幕外了。
# 裁判是截图：字由 Mac 自己认（screen.m，公开的 Vision 框架），动没动比两张图；认字有时差一两个字，所以每处给几个词，认出要的几个就算。
set -u
[ $# -ge 4 ] || { sed -n 3,15p "$0"; exit 2; }
base=$1 ntdll=$2 app=$3 film=$4 shots=${5:-}
here=$(cd "$(dirname "$0")" && pwd)
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_LANG=zh-Hans
k=${KEAINIE_BASE_SCALE:-1} # 主屏几倍：下面写死的几十像素都按一倍写，用时乘它
[ -f "$app/vlc.exe" ] && [ -f "$film" ] || { echo "没有 $app/vlc.exe 或者没有 $film"; exit 2; }
film=$(cd "$(dirname "$film")" && pwd -P)/$(basename "$film")
good=0 all=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }

work=$(mktemp -d) || exit 1
pid=
trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; rm -rf "$work"' EXIT
export KEAINIE_HOME=$work/home
mkdir -p "$KEAINIE_HOME"
[ -n "$shots" ] && mkdir -p "$shots"
frameworks=(-framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO)
clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" "${frameworks[@]}" || exit 2

# 开一次 VLC：每次一个新的舞台文件夹
open_vlc() {
    stage=$work/stage$1
    mkdir -p "$stage"
    : >"$stage/in"
    : >"$stage/out"
    # 在 VLC 自己的文件夹里开；exec 让 $! 就是底座自己，退出码也是它的
    (cd "$app" && KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" ./vlc.exe --no-qt-updates-notif \
        --no-metadata-network-access --no-qt-privacy-ask --aout=dummy --no-qt-video-autoresize --input-repeat=999 "Z:${film//\//\\}") \
        >"$work/run$1.txt" 2>"$work/err$1.txt" </dev/null &
    pid=$!
}
# 给舞台几行命令，等做完，答它们的回话
stage() {
    local before want=$#
    before=$(grep -c '^\.$' "$stage/out")
    printf '%s\n' "$@" >>"$stage/in"
    for _ in $(seq 200); do
        [ "$(grep -c '^\.$' "$stage/out")" -ge $((before + want)) ] && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
    done
    awk -v b="$before" '/^\.$/ { c++; next } c >= b && !/^> /' "$stage/out"
}
# 看得见的窗口里头一个类名、标题对得上 $1（正则）的：左 上 宽 高；$2 是 tree 时连子窗口一起找
place() { stage "${2:-windows}" | awk -v want="$1" '/^ *window/ && $7 == 1 && $0 ~ want { print $3, $4, $5, $6; exit }'; }
# 等到有（$1 是 0）或者没有（$1 是 1）这样的窗口，最多 $3 秒
wait_place() {
    for _ in $(seq $(($3 * 10))); do
        kill -0 "$pid" 2>/dev/null || return 1
        if [ -n "$(place "$2")" ]; then [ "$1" = 0 ] && return 0; else [ "$1" = 1 ] && return 0; fi
        sleep 0.1
    done
    return 1
}
# 等主窗口和里面的画面，画面在哪放进 video
wait_picture() {
    wait_place 0 "$main" 30 || return 1
    for _ in $(seq 100); do
        video=$(place 'VLC video output' tree)
        [ -n "$video" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
    done
    return 1
}
shot() { stage "shot $work/$1.bmp" >/dev/null; }
# 截图 $1 的 $2（左 上 宽 高）那块上的字
text() { "$work/screen" text "$work/$1.bmp" $2; }
# screen find 答的 $2 里词 $1 在哪：横 竖
spot_of() { awk -v want="$1" '$1 == want { print $2, $3; exit }' <<<"$2"; }
# 截图 $1 的 $2 那块上有没有这几个词，认出 $3 个就算；没认出的写进 missed
reads() {
    local name=$1 where=$2 need=$3 seen word hit=0
    shift 3
    missed=
    seen=$(text "$name" "$where")
    for word in "$@"; do case $seen in *"$word"*) hit=$((hit + 1)) ;; *) missed="$missed $word" ;; esac; done
    [ "$hit" -ge "$need" ]
}
# 偏好设置的六页，每页四个只有它才有的词。左下角的「显示设置」页页都有，没翻过去也认得出，不能用
pages=("界面 菜单语言 原生样式 实例管理 继续播放" "音频 启用音频 输出模块 回放增益 可视化" "视频 启用视频 反交错 强制宽高比 视频截图"
    "字幕 启用字幕 字幕语言 轮廓宽度 强制字幕位置" "输入 光盘驱动器 默认光盘设备 录制目录 x264" "热键 配置热键 鼠标滚轮 音量控制 退出全屏")
# 截图 pref-$1 的 $2 那块是不是 $1 这一页：它的词认出两个，别的页的一个也没有；哪儿不对写进 missed
on_page() {
    local name=$1 seen one word hit=0 stray=
    seen=$(text "pref-$name" "$2")
    missed=
    for one in "${pages[@]}"; do
        for word in ${one#* }; do
            if [ "${one%% *}" = "$name" ]; then
                case $seen in *"$word"*) hit=$((hit + 1)) ;; *) missed="$missed $word" ;; esac
            else
                case $seen in *"$word"*) stray="$stray $word" ;; esac
            fi
        done
    done
    [ -z "$stray" ] || missed="${missed}，却有别的页的$stray"
    [ "$hit" -ge 2 ] && [ -z "$stray" ]
}
# 隔 $1 毫秒截两张，画面那块有几个点不一样
moved() {
    stage "shot $work/m1.bmp" "wait $1" "shot $work/m2.bmp" >/dev/null
    "$work/screen" diff "$work/m1.bmp" "$work/m2.bmp" $video
}
# 画面最后停住（$1 是 still）还是动着（moving），给它 2 秒
becomes() {
    local n
    for _ in 1 2 3 4; do
        n=$(moved 300)
        if [ "$1" = still ]; then [ "$n" = 0 ] && return 0; else [ "${n:-0}" -gt 200 ] && return 0; fi
    done
    return 1
}
seconds() { awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }' <<<"$1"; }
# 进度条左边的时间：几秒
now_at() {
    shot time
    seconds "$(text time "$slider" | grep -oE '[0-9]+:[0-9]{2}(:[0-9]{2})?' | head -1)"
}
cpu() { ps -o time= -p "$pid" | awk -F'[:.]' '{ print ($1 * 60 + $2) * 100 + $3 }'; }
keep() { [ -n "$shots" ] && "$work/screen" save "$work/$1.bmp" "$shots/$1.png" $2; }
# 等它自己退，退出码放进 code；10 秒没退的停掉、写「还没退」
leaves() {
    for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid"
        wait "$pid" 2>/dev/null
        code=还没退
    else
        wait "$pid"
        code=$?
    fi
    pid=
}
main='VLC media player$'
popup='Popup'

say "M9 VLC（$(date '+%F %T')）"
SECONDS=0

# 一、开出来，画面在动，是中文
open_vlc 1
if wait_picture; then
    becomes moving && ok "开出来了，在放片子（$SECONDS 秒）" || bad "开出来了，画面不动"
else
    bad "没开出来，或者没有画面"
    tail -5 "$work/err1.txt" | cut -c1-200
    say "VLC $good / $all"
    exit 1
fi
window=$(place "$main")
read -r x y w h <<<"$window"
controls=$(stage tree | awk '/\[Qt5QWindowIcon\] ControlsWidgetClassWindow/ && $7 == 1 { print $3, $4, $5, $6; exit }')
slider=$(place InputControlsWidgetClassWindow tree)
read -r cx cy cw ch <<<"$controls"
read -r sx sy sw sh <<<"$slider"
read -r vx vy vw vh <<<"$video"
shot main
keep main "$window"
reads main "$x $y $w $((60 * k))" 6 媒体 播放 音频 视频 字幕 工具 视图 帮助 && ok "菜单栏是中文" || bad "菜单栏的字：没认出$missed"

# 二、空格、按钮：停、接着放
stage "key 20" >/dev/null
becomes still && stopped=1 || stopped=
stage "key 20" >/dev/null
[ -n "$stopped" ] && becomes moving && ok "空格：停住、接着放" || bad "空格：没停住或者没接着放"
stage "click $((cx + 19 * k)) $((cy + ch / 2))" >/dev/null
becomes still && ok "点暂停按钮：停住了" || bad "点暂停按钮：没停住"

# 三、停着拖进度条：从头拖到八成
full=$(shot time; text time "$slider" | grep -oE '[0-9]+:[0-9]{2}(:[0-9]{2})?' | tail -1)
full=$(seconds "$full")
left=$((sx + 53 * k)) right=$((sx + sw - 51 * k)) middle=$((sy + sh / 2))
stage "move $left $middle" "left down $left $middle" "wait 60" "move $((left + (right - left) / 2)) $middle" "wait 60" \
    "move $((left + (right - left) * 8 / 10)) $middle" "wait 60" "left up $((left + (right - left) * 8 / 10)) $middle" \
    "move $((x + w / 2)) $((y + h + 40 * k))" "wait 700" >/dev/null
at=$(now_at)
keep time "$window"
if [ "${full:-0}" -gt 0 ] && [ $((at * 100)) -ge $((full * 74)) ] && [ $((at * 100)) -le $((full * 86)) ]; then
    ok "拖进度条到八成：$at / $full 秒"
else
    bad "拖进度条到八成：停在 $at / $full 秒"
fi
stage "click $((cx + 19 * k)) $((cy + ch / 2))" >/dev/null
becomes moving && ok "点播放按钮：接着放" || bad "点播放按钮：没接着放"

# 四、音量：点靠右、再拖到靠左，滑块上写的百分数跟着变
loud() { shot volume; "$work/screen" text "$work/volume.bmp" $((cx + cw - 95 * k)) "$cy" $((75 * k)) "$ch" | grep -oE '[0-9]+ ?(%|％)' | tr -dc 0-9; }
stage "click $((cx + cw - 35 * k)) $((cy + ch - 10 * k))" "wait 300" >/dev/null
high=$(loud)
keep volume "$window"
stage "left down $((cx + cw - 35 * k)) $((cy + ch - 10 * k))" "wait 60" "move $((cx + cw - 60 * k)) $((cy + ch - 10 * k))" "wait 60" \
    "left up $((cx + cw - 75 * k)) $((cy + ch - 10 * k))" "wait 300" >/dev/null
low=$(loud)
[ -n "$high" ] && [ -n "$low" ] && [ "$high" -gt $((low + 20)) ] && ok "音量滑块：点到 $high%，拖到 $low%" ||
    bad "音量滑块：点到 ${high:-?}%，拖到 ${low:-?}%"

# 五、八个菜单：在菜单栏上按字找到，点开头一个，后面的滑过去就换（开着的时候再点是收起来，和 Windows 一样）
how=click
bar=$("$work/screen" find "$work/main.bmp" "$x" "$y" "$w" $((60 * k)) 媒体 播放 音频 视频 字幕 工具 视图 帮助)
menu() { # 名字，词…
    local name=$1 where
    shift
    where=
    for _ in $(seq 20); do where=$(place "$popup"); [ -n "$where" ] && [ "$where" != "${last:-}" ] && break; sleep 0.05; done
    last=$where
    [ -n "$where" ] || { bad "菜单「${name}」：没弹出来"; return; }
    stage "wait 150" "shot $work/menu-$name.bmp" >/dev/null
    keep "menu-$name" "$window"
    reads "menu-$name" "$where" $(($# - 1)) "$@" && ok "菜单「${name}」：字对" || bad "菜单「${name}」：没认出$missed"
}
for one in "媒体 打开文件 打开多个文件 打开光盘 退出" "播放 自定义书签 速度 向前跳转 停止" "音频 音轨 音频设备 增大音量 静音" \
    "视频 视频轨道 全屏 总在最前 截图" "字幕 添加字幕文件 字幕轨道" "工具 媒体信息 消息 插件及扩展 偏好设置" \
    "视图 播放列表 停靠播放列表 高级控制 状态栏" "帮助 帮助 关于"; do
    spot=$(spot_of "${one%% *}" "$bar")
    [ -n "$spot" ] && stage "$how $spot" >/dev/null
    how=move
    menu $one
done
stage "key 1B" >/dev/null
wait_place 1 "$popup" 2 && ok "Esc 收了菜单" || bad "Esc 收不了菜单"

# 六、右键菜单
last=
stage "rclick $((vx + vw / 3)) $((vy + vh / 4))" >/dev/null
menu 右键 播放 停止 视图 工具 退出
stage "key 1B" >/dev/null
wait_place 1 "$popup" 2 || bad "Esc 收不了右键菜单"

# 七、Ctrl+O 打开文件，Esc 关
stage "key A2 down" "key 4F" "key A2 up" >/dev/null
if wait_place 0 '#32770' 8; then
    # 出来以后才变成它该有的大小
    stage "wait 700" "shot $work/open.bmp" >/dev/null
    where=$(place '#32770')
    keep open "$where"
    reads open "$where" 5 桌面 我的电脑 文件名 类型 打开 取消 && ok "Ctrl+O：打开文件的对话框，字对" || bad "Ctrl+O：没认出$missed"
    stage "key 1B" >/dev/null
    wait_place 1 '#32770' 3 && ok "Esc 关了对话框" || bad "Esc 关不了对话框"
else
    bad "Ctrl+O：没有对话框"
fi

# 八、Ctrl+P 偏好设置：六页都翻到，Esc 关
stage "key A2 down" "key 50" "key A2 up" >/dev/null
if wait_place 0 '偏好设置' 8; then
    stage "wait 500" "shot $work/pref.bmp" >/dev/null
    where=$(place '偏好设置')
    read -r px py pw ph <<<"$where"
    # 同一张图换个裁法，认字的就可能漏掉另一个小字：三种裁法各认一遍，有一遍认得出就算
    tabs=$(for high in 124 130 160; do
        "$work/screen" find "$work/pref.bmp" "$px" "$py" "$pw" $((high * k)) 界面 音频 视频 字幕 输入 热键
    done)
    wrong=
    for page in "${pages[@]}"; do
        page=${page%% *}
        spot=$(spot_of "$page" "$tabs")
        [ -n "$spot" ] || { wrong="$wrong 找不到「${page}」这一页"; continue; }
        stage "click $spot" >/dev/null
        # 音频页头一次打开要列声音设备，一两秒才换过去
        there=
        for _ in 1 2 3 4 5 6; do
            stage "wait 300" "shot $work/pref-$page.bmp" >/dev/null
            on_page "$page" "$px $((py + 120 * k)) $pw $((ph - 120 * k))" && there=1 && break
        done
        [ -n "$there" ] || wrong="$wrong $page 页没认出$missed"
        keep "pref-$page" "$where"
    done
    [ -z "$wrong" ] && ok "Ctrl+P：偏好设置六页都对" || bad "Ctrl+P：$wrong"
    stage "key 1B" >/dev/null
    wait_place 1 '偏好设置' 3 && ok "Esc 关了偏好设置" || bad "Esc 关不了偏好设置"
else
    bad "Ctrl+P：没有偏好设置"
fi

# 九、双击画面进全屏，再双击回来
stage "double $((vx + vw / 2)) $((vy + vh / 2))" "wait 600" "shot $work/full.bmp" >/dev/null
big=$(place "$main")
keep full "0 0 $((1920 * k)) $((1080 * k))"
stage "double 960 500" "wait 600" >/dev/null
back=$(place "$main")
[ "$big" = "0 0 $((1920 * k)) $((1080 * k))" ] && [ "$back" = "$window" ] && ok "双击画面：全屏，再双击回来" || bad "双击画面：全屏时 ${big}，回来 ${back}，原来 $window"

# 十、放着的时候内存、处理器
memory=$(ps -o rss= -p "$pid") spent=$(cpu)
sleep 5
memory2=$(ps -o rss= -p "$pid") spent=$(($(cpu) - spent))
[ $((memory2 - memory)) -lt 20480 ] && [ "$memory2" -lt 716800 ] && [ "$spent" -lt 250 ] &&
    ok "放 5 秒：内存 $((memory2 / 1024)) MB，多了 $(((memory2 - memory) / 1024)) MB，处理器 $((spent / 5))%" ||
    bad "放 5 秒：内存 $((memory / 1024)) → $((memory2 / 1024)) MB，处理器 $((spent / 5))%"

# 十一、Ctrl+Q 退；再开一次不提上回崩了；Alt+F4 退
children=$(pgrep -P "$pid")
stage "key A2 down" "key 51" "key A2 up" >/dev/null
leaves
left=
for p in $children; do kill -0 "$p" 2>/dev/null && left="$left $p"; done
[ "$code" = 0 ] && [ -z "$left" ] && ok "Ctrl+Q：退出码 0，没留下进程" || bad "Ctrl+Q：退出码 ${code}，留下的进程：${left:-没有}"
crash=$(find "$KEAINIE_HOME" -name 'crashdump' -path '*vlc*' 2>/dev/null)
[ -z "$crash" ] && ok "没有崩溃报告" || bad "留下了崩溃报告 $crash"
open_vlc 2
if wait_picture && becomes moving; then
    seen=$(stage windows | awk '$7 == 1' | wc -l | tr -d ' ')
    [ "$seen" = 1 ] && ok "再开一次：只有主窗口，在放片子" || bad "再开一次：看得见的窗口有 $seen 个"
else
    bad "再开一次：没开出来"
fi
stage "key A4 down" "key 73" "key A4 up" >/dev/null
leaves
[ "$code" = 0 ] && ok "Alt+F4：退出码 0" || bad "Alt+F4：退出码 $code"

[ -n "$shots" ] && say "截图在 $shots"
say "VLC $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
