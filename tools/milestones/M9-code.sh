#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M9「日常的大软件」里 VS Code 那一份的验收：在底座上开 VS Code 1.151.1，打开一个文件夹，像人一样改一个文件、存盘、找字、退出，
# 答「VS Code n / n」，全过答 0。
#
#   tools/milestones/M9-code.sh <keainie-base> <ntdll.dll> <VS Code 的文件夹> [截图放哪]
#
# VS Code 的文件夹：官方的免安装包 VSCode-win32-x64-1.151.1.zip 解开的（里面有 Code.exe），从 https://code.visualstudio.com 下
# （https://update.code.visualstudio.com/api/versions/1.151.1/win32-x64-archive/stable 给出地址和 sha256）。不进仓库，不往里面写。
#
# 沙箱、多进程、显卡都照它默认的，一个开关也不关。更新、遥测、扩展商店、试验功能、AI 功能在设置里关掉，所以要联网的一样没有。
# 不开 Mac 窗口、不碰真的鼠标键盘和剪贴板（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）。
# C: 盘、用户数据、要改的文件夹都在临时文件夹里，跑完就删。平常半分钟，Mac 的 Vision 偶尔认一张图要 55 秒，
# 那一回整份量到过 122 秒。
# 裁判：存下来的文件逐字节比；标题栏上的字是窗口自己的标题；画面上的字由 Mac 自己认（screen.m，公开的 Vision 框架），
# 认字有时差一两个，所以每处给几个词，认出要的几个就算。
# 打的字里有一个表情：只比盘上的字节，不查画面（运行时带了补丁 0021 的画出来是彩色的，没带的是方框）。
set -u
[ $# -ge 3 ] || { sed -n 3,16p "$0"; exit 2; }
base=$1 ntdll=$2 app=$3 shots=${4:-}
here=$(cd "$(dirname "$0")" && pwd)
[ -f "$app/Code.exe" ] || { echo "没有 $app/Code.exe"; exit 2; }
export KEAINIE_BASE_HEADLESS=1
k=${KEAINIE_BASE_SCALE:-1} # 主屏几倍：下面写死的几十像素都按一倍写，用时乘它
good=0 all=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
pid='' family=''
# 主进程和它的子孙，此刻活着的
tree_of() {
    ps -axo pid=,ppid= | awk -v root="$1" '{ up[$1] = $2 } END { for (p in up) { q = p; while (q in up && q != root) q = up[q]; if (q == root) print p } }'
}
# shellcheck disable=SC2046 # 就是要按空白拆开
remember() { [ -n "$pid" ] && family=$(printf '%s\n' $family $(tree_of "$pid") | sort -un); }
# 收尾只停自己开的这一家
finish() {
    remember
    for p in $family; do kill "$p" 2>/dev/null; done
    sleep 0.3
    for p in $family; do kill -9 "$p" 2>/dev/null; done
    rm -rf "${work:?}"
}
trap finish EXIT
trap 'exit 130' INT TERM
export KEAINIE_HOME=$work/home
mkdir -p "$KEAINIE_HOME" "$work/data/User" "$work/extensions" "$work/project/sub"
[ -n "$shots" ] && mkdir -p "$shots"
frameworks=(-framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO)
clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" "${frameworks[@]}" || exit 2

cat >"$work/data/User/settings.json" <<'JSON'
{
    "update.mode": "none",
    "telemetry.telemetryLevel": "off",
    "extensions.autoCheckUpdates": false,
    "extensions.autoUpdate": false,
    "workbench.enableExperiments": false,
    "workbench.startupEditor": "none",
    "chat.disableAIFeatures": true
}
JSON
printf 'def greet(name):\n    return "hello, " + name\n\n\nprint(greet("world"))\n' >"$work/project/hello.py"
printf 'one\r\ntwo zebra\r\n' >"$work/project/sub/notes.txt"
cp "$work/project/hello.py" "$work/before"
# 改完该是什么样：最后多两行，一行是一个个键打的，一行是直接送的中文和表情
{ cat "$work/before" && printf 'total = 1 + 2\n# 你好，世界 😀'; } >"$work/after"

windows_path() { printf 'Z:%s' "${1//\//\\}"; }
open_code() {
    stage=$work/stage$1
    mkdir -p "$stage"
    : >"$stage/in"
    : >"$stage/out"
    # exec 让 $! 就是底座自己，退出码也是它的
    (cd "$app" && KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" ./Code.exe --disable-updates --disable-telemetry \
        --disable-crash-reporter --disable-workspace-trust --skip-welcome --skip-release-notes \
        "--user-data-dir=$(windows_path "$work/data")" "--extensions-dir=$(windows_path "$work/extensions")" \
        "$(windows_path "$work/project")") >"$work/run$1.txt" 2>"$work/err$1.txt" </dev/null &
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
# 主窗口（看得见的顶层窗口里头一个 Chromium 的）：左 上 宽 高；标题
frame() { stage windows | awk '/^window/ && $7 == 1 && $8 == "[Chrome_WidgetWin_1]" { print $3, $4, $5, $6; exit }'; }
title() { stage windows | awk '/^window/ && $7 == 1 && $8 == "[Chrome_WidgetWin_1]" { sub(/^.*\[Chrome_WidgetWin_1\] /, ""); print; exit }'; }
# 等标题对得上 $1（正则），最多 $2 秒
wait_title() {
    for _ in $(seq $(($2 * 10))); do
        kill -0 "$pid" 2>/dev/null || return 1
        [[ $(title) =~ $1 ]] && return 0
        sleep 0.1
    done
    return 1
}
shot() { stage "shot $work/$1.bmp" >/dev/null; }
keep() { [ -n "$shots" ] && "$work/screen" save "$work/$1.bmp" "$shots/$1.png" $window; }
# 截图 $1 的 $2（左 上 宽 高）那块上有没有这几个词，认出 $3 个就算；没认出的写进 missed
reads() {
    local name=$1 where=$2 need=$3 seen word hit=0
    shift 3
    missed=
    seen=$("$work/screen" text "$work/$name.bmp" $where)
    for word in "$@"; do case $seen in *"$word"*) hit=$((hit + 1)) ;; *) missed="$missed $word" ;; esac; done
    [ "$hit" -ge "$need" ]
}
# 截图、认字，不对就过一会儿再来，最多 $1 秒；后面和 reads 一样。截止照截图的时刻算（taken）：Vision 偶尔认一张要 55 秒，
# 那是裁判慢，不能算到程序头上
wait_reads() {
    local until=$((SECONDS + $1))
    shift
    while :; do
        shot "$1"
        taken=$SECONDS
        reads "$@" && return 0
        [ $taken -ge $until ] && return 1
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.2
    done
}
# 截图 $1 的 $2 那块上词 $3 在哪：横 竖
spot() { "$work/screen" find "$work/$1.bmp" $2 "$3" | awk 'NR == 1 { print $(NF - 1), $NF }'; }
hold() { # 按着 Ctrl（和 Shift）按一个键：hold <虚拟键> [shift]
    local down=("key A2 down") up=("key A2 up")
    [ "${2:-}" = shift ] && down+=("key A0 down") up=("key A0 up" "key A2 up")
    stage "${down[@]}" "key $1" "${up[@]}" >/dev/null
}
# 等它自己退，退出码放进 code；15 秒没退的写「还没退」
leaves() {
    for _ in $(seq 150); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    if kill -0 "$pid" 2>/dev/null; then
        code=还没退
    else
        wait "$pid"
        code=$?
    fi
}
# 这一家用了多少处理器（百分之一秒）、占多少内存（KB，footprint 说的实占：
# ps 的常驻内存在别的程序抢内存时忽高忽低，挤出去的一换回来就像是涨了）
spent() { ps -o time= -p "$(echo $family | tr ' ' ,)" | awk -F'[:.]' '{ s += ($1 * 60 + $2) * 100 + $3 } END { print s }'; }
# shellcheck disable=SC2046 # 就是要按空白拆开
memory() { footprint -f bytes $(printf -- '-p %s ' $family) 2>/dev/null | awk '/\]: .*Footprint: [0-9]+ B/ { for (i = 1; i < NF; i++) if ($i == "Footprint:") s += $(i + 1) } END { print int(s / 1024) }'; }

say "M9 VS Code（$(date '+%F %T')）"
SECONDS=0

# 一、开出来：菜单、资源管理器里的文件夹和文件
open_code 1
if wait_title '^project - Visual Studio Code$' 40; then
    window=$(frame)
    read -r x y w h <<<"$window"
    # 框别又扁又宽：1456 × 40 的一条 Vision 每次都认错，截一半就全对
    menu="$x $y $((w / 2)) $((40 * k))" upper="$x $y $((w / 2)) $h" middle="$((x + w / 4)) $y $((w / 2)) $((h / 2))" side="$((x + 48 * k)) $y $((w / 5)) $h"
    wait_reads 15 main "$side" 4 project hello.py sub Outline Timeline && ok "开出来了，左边列着文件夹里的文件（$taken 秒）" ||
        bad "开出来了，左边没认出$missed"
    wait_reads 5 main "$menu" 6 File Edit Selection View Go Run Terminal && ok "菜单栏" || bad "菜单栏：没认出$missed"
    keep main
else
    bad "没开出来：标题是「$(title)」"
    tail -5 "$work/err1.txt" | cut -c1-200
    say "VS Code $good / $all"
    exit 1
fi

# 二、点开文件
at=$(spot main "$side" hello.py)
stage "click $at" >/dev/null
edit="$((x + w / 4)) $((y + 36)) $((w * 3 / 4)) $((h - 60))"
wait_title '^hello.py - project' 8 && wait_reads 8 file "$edit" 3 greet return hello print world && ok "点左边的 hello.py：打开了，字对" ||
    bad "点左边的 hello.py：点的是「${at}」（空的是裁判没找到字），标题「$(title)」，没认出${missed:-}"
keep file

# 三、改：点到字上，到文件末尾，一个个键打一行，直接送一行中文
stage "click $(spot file "$edit" return)" >/dev/null
hold 23
stage "text total = 1 + 2" "key 0D" "say # 你好，世界 😀" >/dev/null
# 英文、中文各要认出一个：只数一共几个，中文没画出来也凑得够
if wait_reads 5 typed "$edit" 1 "total" "1 + 2" && wait_reads 5 typed "$edit" 1 你好 世界 && cmp -s "$work/project/hello.py" "$work/before"; then
    ok "打的字、中文都在画面上，还没存盘"
else
    bad "打字：没认出${missed}，或者没存就写了盘"
fi
keep typed
# 四、Ctrl+S 存盘，逐字节比
hold 53
for _ in $(seq 50); do cmp -s "$work/project/hello.py" "$work/after" && break; sleep 0.1; done
cmp "$work/project/hello.py" "$work/after" >"$work/cmp.txt" 2>&1 && ok "Ctrl+S：盘上的文件一个字节不差" ||
    bad "Ctrl+S：盘上的文件不对，$(sed "s#$work/##g" "$work/cmp.txt")"

# 五、撤销到头、再存：和原来一模一样
for _ in $(seq 25); do hold 5A; done
stage "wait 200" >/dev/null
hold 53
for _ in $(seq 50); do cmp -s "$work/project/hello.py" "$work/before" && break; sleep 0.1; done
cmp "$work/project/hello.py" "$work/before" >"$work/cmp.txt" 2>&1 && ok "撤销、再存：和改以前一模一样" ||
    bad "撤销、再存：$(sed "s#$work/##g" "$work/cmp.txt")"

# 六、File 菜单、命令面板
stage "click $(spot main "$menu" File)" >/dev/null
wait_reads 5 menu "$upper" 4 "New File" "Open File" "Open Folder" "Save As" Exit && ok "File 菜单" || bad "File 菜单：没认出$missed"
keep menu
stage "key 1B" "key 1B" >/dev/null
hold 50 shift
stage "text toggle word" >/dev/null
wait_reads 6 palette "$middle" 1 "Toggle Word Wrap" && ok "Ctrl+Shift+P：命令面板搜得到命令" || bad "Ctrl+Shift+P：没认出$missed"
keep palette
stage "key 1B" >/dev/null

# 七、整个文件夹里找字（它开 rg.exe）
hold 46 shift
stage "wait 300" "text zebra" >/dev/null
wait_reads 10 search "$side" 2 "notes.txt" "two zebra" "1 result" && ok "Ctrl+Shift+F：在别的文件里找到了" || bad "Ctrl+Shift+F：没认出$missed"
keep search

# 八、放着不动：不空转，内存不涨
sleep 1
remember
before=$(spent) held=$(memory)
sleep 4
used=$((($(spent) - before) / 4)) now=$(memory)
count=$(wc -w <<<"$family" | tr -d ' ')
[ "$count" -ge 5 ] && [ "$used" -lt 60 ] && [ $((now - held)) -lt 51200 ] && ok "放着 4 秒：$count 个进程，处理器 $used%，内存 $((now / 1024)) MB" ||
    bad "放着 4 秒：$count 个进程，处理器 $used%（要不到 60%），内存 $((held / 1024)) → $((now / 1024)) MB"

# 九、点右上角的叉退出
remember
stage "click $((x + w - 25)) $((y + 18))" >/dev/null
leaves
[ "$code" = 0 ] && ok "点叉：退出码 0" || bad "点叉：退出码 $code"
left=
for _ in $(seq 20); do
    left=
    for p in $family; do kill -0 "$p" 2>/dev/null && left="$left $p"; done
    [ -z "$left" ] && break
    sleep 0.1
done
[ "$count" -ge 5 ] && [ -z "$left" ] && ok "没留下进程" || bad "留下的进程：$left"

[ -n "$shots" ] && say "截图在 $shots"
say "VS Code $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
