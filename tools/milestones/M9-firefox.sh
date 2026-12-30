#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M9「日常的大软件」里火狐那一份的验收：在底座上开 Firefox 162.0.2，开到头一次启动的条款页为止，答「火狐 n / n」，全过答 0。
#
#   tools/milestones/M9-firefox.sh <keainie-base> <ntdll.dll> <火狐的文件夹> [截图放哪]
#   FIREFOX_TERMS=agreed tools/milestones/M9-firefox.sh …                 接着点「Continue」，往下验真的用起来的样子
#   FIREFOX_AGREED_PROFILE=<个人文件夹> tools/milestones/M9-firefox.sh …  同上，拿已经同意过的个人文件夹的拷贝，不点「Continue」
#
# 火狐的文件夹：官方的 Firefox Setup 162.0.2.exe（win64、en-US）拿 7z 解开的 core（里面有 firefox.exe），从
#   https://releases.mozilla.org/pub/firefox/releases/162.0.2/win64/en-US/ 下，
#   sha256 5c5920bc40f1bc130adfefa1a97ccf39153f9fac7ebcacbb40788f605a7d7b93（往上两层的 SHA256SUMS 里也写着）。不进仓库。
#
# 运行时要带 patches/wine 的 0020（ntdll.dll）、0017（dwrite.so）和 base/wine-patches 的 0009（kernelbase.dll）：缺 0020 子进程一开头就崩，
# 缺 0009 键盘鼠标不理、关不掉，缺 0017 偶尔崩。同意以后的还要 base/wine-patches 的 0011（kernelbase、userenv、advapi32）、0012（dwmapi）：
# 缺前一个放带声音的 mp4 时整个崩掉，缺后一个菜单四周是黑的；0013（dbghelp）：崩溃报告里的转储不是空的；
# patches/wine/0018（ntdll）：缺它偶尔卡死。放 H.264 要、带声音的 mp4 要把 base/media/build.sh 编的几个文件也放进运行时。
#
# 条款页上的「Continue」就是同意 Mozilla 的使用条款和隐私声明，要人自己点头。平常这里不点，不按会替它按下去的回车、空格，
# 也不拿企业策略绕过去。带上 FIREFOX_TERMS=agreed，就是跑脚本的人自己说：我同意 Firefox 的使用条款和隐私声明。
# 只替他点这一下：诊断数据的两个勾不动，登录、设成默认浏览器这些一律不点。
# 同意以后那一段放的片子拿 ffmpeg 现做，没有 ffmpeg 就不测那几样，照实写出来。
#
# 不开 Mac 窗口、不碰真的鼠标键盘（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）。遥测、更新关掉，代理指到没人听的口，
# 不联网。C: 盘和火狐的个人文件夹都在临时文件夹里，跑完就删。沙箱照火狐默认的开着。一两分钟，带同意以后的三分钟以内。
# 裁判是截图：字由 Mac 自己认（screen.m），颜色直接看点。
set -u
[ $# -ge 3 ] || { sed -n 3,29p "$0"; exit 2; }
base=$1 ntdll=$2 app=$3 shots=${4:-}
here=$(cd "$(dirname "$0")" && pwd)
export KEAINIE_BASE_HEADLESS=1
[ -f "$app/firefox.exe" ] || { echo "没有 $app/firefox.exe"; exit 2; }
agreed_profile=${FIREFOX_AGREED_PROFILE:-}
[ -z "$agreed_profile" ] || [ -f "$agreed_profile/prefs.js" ] || { echo "没有 $agreed_profile/prefs.js"; exit 2; }
case ${FIREFOX_TERMS:-} in
    '' | agreed) ;;
    *) echo "FIREFOX_TERMS 只认 agreed：我同意 Firefox 的使用条款和隐私声明"; exit 2 ;;
esac
good=0 all=0
k=${KEAINIE_BASE_SCALE:-1} # 主屏几倍：下面写死的几十像素都按一倍写，用时乘它
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
pid=
# 火狐是一串进程：开它的 → 浏览器 → 显卡、标签页、崩溃报告这些。这一份底座的、个人文件夹在 $work 里的都算，爹没了的也认得出
alive() {
    ps -axEww -o pid=,command= |
        awk -v base="$base " -v home="KEAINIE_HOME=$work/home" '{ pid = $1; sub(/^ *[0-9]+ /, "") } index($0, base) == 1 && index($0, home) { print pid }'
}
clean() {
    local left
    left=$(alive)
    [ -n "$left" ] && kill -9 $left 2>/dev/null
    rm -rf "${work:?}"
}
trap clean EXIT
export KEAINIE_HOME=$work/home
mkdir -p "$KEAINIE_HOME" "$work/profile"
[ -n "$shots" ] && mkdir -p "$shots"
frameworks=(-framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO)
clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" "${frameworks[@]}" || exit 2

# 东西都放在左边：条款那一页盖在正中间
cat >"$work/page.html" <<'E'
<!doctype html><meta charset=utf-8><title>底座验收页</title>
<body style="margin:0;background:#fff;font:24px Arial">
<style>div { position: absolute; width: 100px; height: 80px; top: 20px }</style>
<div style="left:20px;background:#e02020"></div><div style="left:130px;background:#20a020"></div>
<div style="left:240px;background:linear-gradient(90deg,#2020e0,#e0e020)"></div>
<p style="position:absolute;left:20px;top:120px">Hello Keainie 12345</p>
<p style="position:absolute;left:20px;top:170px">网页里的中文字</p>
<svg style="position:absolute;left:20px;top:260px" width=200 height=200><circle cx=100 cy=100 r=80 fill=orange stroke=black stroke-width=4 /></svg>
<p id=late style="position:absolute;left:20px;top:480px"></p>
<script>document.getElementById("late").textContent = "Script " + [3, 4].map(n => n * n).join(" and ")</script>
E
# 「cfr」那两个是设置页里的「浏览时推荐扩展、功能」：开着会在新标签上盖一张推荐的窗口，脚本打的回车就点到它的按钮上了。条款页不归它管
cat >"$work/user.js" <<'E'
user_pref("toolkit.telemetry.enabled", false);
user_pref("toolkit.telemetry.unified", false);
user_pref("toolkit.telemetry.server", "");
user_pref("toolkit.telemetry.firstShutdownPing.enabled", false);
user_pref("toolkit.telemetry.newProfilePing.enabled", false);
user_pref("toolkit.telemetry.shutdownPingSender.enabled", false);
user_pref("datareporting.healthreport.uploadEnabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("datareporting.usage.uploadEnabled", false);
user_pref("app.update.auto", false);
user_pref("app.update.background.enabled", false);
user_pref("app.update.staging.enabled", false);
user_pref("app.normandy.enabled", false);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons", false);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.features", false);
user_pref("extensions.update.enabled", false);
user_pref("extensions.systemAddon.update.enabled", false);
user_pref("browser.search.update", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.couldRestoreSession.count", -1);
user_pref("browser.region.network.url", "");
user_pref("browser.safebrowsing.malware.enabled", false);
user_pref("browser.safebrowsing.phishing.enabled", false);
user_pref("browser.crashReports.unsubmittedCheck.enabled", false);
user_pref("media.gmp-manager.updateEnabled", false);
user_pref("network.captive-portal-service.enabled", false);
user_pref("network.connectivity-service.enabled", false);
user_pref("network.trr.mode", 5);
user_pref("network.proxy.type", 1);
user_pref("network.proxy.http", "127.0.0.1");
user_pref("network.proxy.http_port", 9);
user_pref("network.proxy.ssl", "127.0.0.1");
user_pref("network.proxy.ssl_port", 9);
E
cp "$work/user.js" "$work/profile/"

windows_path() { local path=Z:$1; printf '%s' "${path//\//\\}"; }
# 开一次火狐：每次一个新的舞台文件夹。-wait-for-browser：开它的那个进程等浏览器退了才退，退出码也照着给
open_firefox() {
    stage=$work/stage$1 answering=1
    mkdir -p "$stage"
    : >"$stage/in"
    : >"$stage/out"
    (cd "$app" && KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" ./firefox.exe -wait-for-browser -no-remote \
        -profile "$(windows_path "$work/profile")" "file:///Z:$work/page.html") >"$work/run$1.txt" 2>"$work/err$1.txt" </dev/null &
    pid=$!
}
# 给舞台几行命令，等做完，答它们的回话。开火狐的那个进程总会答，浏览器有了看得见的窗口才答（answering 是几个在答）。
# 火狐没了就什么都不送：崩了以后开着的是它的崩溃报告窗口，键鼠不能落到那上面
stage() {
    local before want=$(($# * answering))
    kill -0 "$pid" 2>/dev/null || return 0
    before=$(grep -c '^\.$' "$stage/out")
    printf '%s\n' "$@" >>"$stage/in"
    for _ in $(seq 100); do
        [ "$(grep -c '^\.$' "$stage/out")" -ge $((before + want)) ] && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
    done
    awk -v b="$before" '/^\.$/ { c++; next } c >= b && !/^> /' "$stage/out"
}
# 看得见的窗口里头一个对得上 $1（正则）的：左 上 宽 高
place() { stage windows | awk -v want="$1" '/^ *window/ && $7 == 1 && $0 ~ want { print $3, $4, $5, $6; exit }'; }
# 万一崩了，火狐的崩溃报告窗口怎么关都不往外发：那几个勾它存在这个文件里，默认是勾着的
no_reports() {
    local folder
    for folder in "$KEAINIE_HOME"/base/drive_c/[Uu]sers/*/AppData/Roaming/Mozilla/Firefox; do
        [ -d "$folder" ] && mkdir -p "$folder/Crash Reports" &&
            echo '{"submit_report": false, "include_url": false, "test_hardware": false}' >"$folder/Crash Reports/crashreporter_settings.json"
    done
    return 0
}
# 等到有这样的窗口，最多 $2 秒；它在哪留在 window 里（再问一遍的话，机器忙时可能没答上来，拿到空的）
wait_place() {
    for _ in $(seq $(($2 * 5))); do
        kill -0 "$pid" 2>/dev/null || return 1
        window=$(place "$1")
        [ -n "$window" ] && answering=2 && no_reports && return 0
        sleep 0.2
    done
    return 1
}
# 截图存成 $1.bmp：台子把各个进程画的拼成一张
shot() {
    rm -f "$work/$1.bmp"
    stage "shot $work/$1.bmp" >/dev/null
    [ -f "$work/$1.bmp" ]
}
keep() { [ -n "$shots" ] && "$work/screen" save "$work/$1.bmp" "$shots/$1.png" $2; }
# 截图 $1 的 $2（左 上 宽 高）那块上有没有这几个词，全认出来才算；没认出的写进 missed
reads() {
    local name=$1 where=$2 text word
    shift 2
    missed=
    text=$("$work/screen" text "$work/$name.bmp" $where)
    for word in "$@"; do case $text in *"$word"*) ;; *) missed="${missed}「${word}」" ;; esac; done
    [ -z "$missed" ]
}
# 截图 $1 上横 $2 竖 $3 那个点：红 绿 蓝。舞台存的是 24 位、从下往上的 BMP，一行补齐到 4 的倍数
dot() {
    local file=$work/$1.bmp from wide high
    from=$(od -An -t u4 -j 10 -N 4 "$file") wide=$(od -An -t d4 -j 18 -N 4 "$file") high=$(od -An -t d4 -j 22 -N 4 "$file")
    od -An -t u1 -j $((from + (high - 1 - $3) * ((wide * 3 + 3) / 4 * 4) + $2 * 3)) -N 3 "$file" | awk '{ print $3, $2, $1 }'
}
# 退干净没有：等开它的那个进程自己退，退出码放进 code；再等别的进程，剩下的放进 left。30 秒没退的停掉
leaves() {
    for _ in $(seq 300); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid"
        wait "$pid" 2>/dev/null
        code=还没退
    else
        wait "$pid"
        code=$?
    fi
    pid=
    for _ in $(seq 50); do left=$(alive | tr '\n' ' '); [ -z "$left" ] && break; sleep 0.1; done
    [ -n "$left" ] && kill -9 $left 2>/dev/null
}
# 等条款那一页画出来，最多 $1 秒；截图留在 terms.bmp
wait_terms() {
    for _ in $(seq "$1"); do
        shot terms && reads terms "$window" "Welcome to Firefox" Continue && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 1
    done
    return 1
}
main='\\[MozillaWindowClass\\] 底座验收页 — Mozilla Firefox$'

say "M9 火狐（$(date '+%F %T')）"
SECONDS=0

# 一、开出来。沙箱开着，标签页、显卡这些进程各是各的
open_firefox 1
if wait_place "$main" 90; then
    ok "窗口开出来了，标题对（$SECONDS 秒）"
else
    bad "没开出窗口"
    grep -v '^底座' "$work/err1.txt" | tail -5 | cut -c1-200
    say "火狐 $good / $all"
    exit 1
fi
read -r x y _ <<<"$window"
wait_terms 60 || say "  条款页一直没画出来"
keep terms "$window"
reads terms "$x $y $((700 * k)) $((90 * k))" 底座验收页 && ok "标签上的字对" || bad "标签上没认出$missed"
reads terms "$((x + 250 * k)) $((y + 44 * k)) $((200 * k)) $((44 * k))" file && ok "地址栏上是那个文件" || bad "地址栏上没认出$missed"
reads terms "$window" "Welcome to Firefox" "you agree to the Firefox Terms of Use" "Privacy" Continue \
    "Read our Terms of Use" "Read our Privacy Notice" "Manage diagnostic and interaction data" &&
    ok "条款页的字和按钮都对" || bad "条款页没认出$missed"

# 二、条款页后面的网页（压暗了一层）是另一个进程画的：颜色、字、脚本写的字
left=$((x + 8 * k)) top=$((y + 85 * k))
read -r r1 g1 b1 <<<"$(dot terms $((left + 70 * k)) $((top + 60 * k)))"
read -r r2 g2 b2 <<<"$(dot terms $((left + 180 * k)) $((top + 60 * k)))"
colors=$("$work/screen" colors "$work/terms.bmp" $((left + 245 * k)) $((top + 40 * k)) $((90 * k)) $((30 * k)))
if [ "$r1" -gt $((g1 * 3)) ] && [ "$r1" -gt $((b1 * 3)) ] && [ "$g2" -gt $((r2 * 3)) ] && [ "$g2" -gt $((b2 * 3)) ] &&
    [ "$colors" -ge 20 ]; then
    ok "网页的颜色对，渐变有 $colors 种"
else
    bad "网页的颜色：红块 $r1 $g1 ${b1}，绿块 $r2 $g2 ${b2}，渐变 $colors 种"
fi
reads terms "$left $top $((350 * k)) $((560 * k))" "Hello Keainie 12345" "网页里的中文字" "Script 9 and 16" && ok "网页的字、脚本写的字都对" || bad "网页上没认出$missed"

# 三、进程：起得来、不反复重开
count=$(alive | wc -l | tr -d ' ')
broken=$(grep -c 'Failed to launch\|SpawnTarget' "$work/err1.txt")
[ "$broken" = 0 ] && [ "$count" -ge 5 ] && [ "$count" -le 20 ] && ok "沙箱开着，子进程都起得来（一共 $count 个进程）" ||
    bad "子进程起不来 $broken 次，一共 $count 个进程"

# 四、放着不动：每个进程的处理器时间（百分之一秒）、内存（KB）加起来
usage() {
    ps -o time=,rss= -p "$(alive | paste -sd, -)" |
        awk '{ split($1, t, /[:.]/); spent += (t[1] * 60 + t[2]) * 100 + t[3]; memory += $2 } END { print spent, int(memory / 1024) }'
}
# 刚开出来还有收尾的活，机器忙的时候要做好一阵：最多等一分钟，看它安不安静得下来
for _ in $(seq 12); do
    read -r spent _ <<<"$(usage)"
    sleep 5
    read -r spent2 memory <<<"$(usage)"
    percent=$(((spent2 - spent) / 5))
    [ "$percent" -lt 20 ] && break
done
[ "$percent" -lt 20 ] && ok "放着 5 秒：处理器 $percent%，一共占 $memory MB" || bad "一分钟了还在忙：处理器 $percent%，一共占 $memory MB"

# 五、鼠标点得到：条款页最底下那一栏点开有两条说明，再点一下收回去。只看，不动里头的勾
# 那一栏在图上的正中间是哪个点
row() { "$work/screen" find "$work/$1.bmp" $window "Manage diagnostic" | awk '{ print $(NF - 1), $NF }'; }
at=$(row terms)
if [ -n "$at" ]; then
    stage "move $at" "wait 200" "click $at" >/dev/null
    for _ in $(seq 10); do
        sleep 1
        shot opened && reads opened "$window" "Automatically send crash reports" && break
    done
    keep opened "$window"
    if reads opened "$window" "Send technical and interaction data" "Automatically send crash reports"; then
        at=$(row opened)
        stage "move $at" "wait 200" "click $at" >/dev/null
        back=
        for _ in $(seq 10); do
            sleep 1
            if shot closed && reads closed "$window" "Manage diagnostic" && ! reads closed "$window" "Automatically send crash reports"; then
                back=1
                break
            fi
        done
        [ "$back" ] && ok "鼠标：点一下说明展开，再点一下收回去" || bad "鼠标：点开了，收不回去"
    else
        bad "鼠标：点了说明没展开，没认出$missed"
    fi
else
    bad "鼠标：没找到要点的那一栏"
fi

# 六、Alt+F4 退；同一个个人文件夹再开一次：没同意过，还是条款页；再退
stage "key A4 down" "key 73" "key A4 up" >/dev/null
leaves
[ "$code" = 0 ] && [ -z "$left" ] && ok "Alt+F4：退出码 0，没留下进程" || bad "Alt+F4：退出码 ${code}，留下的进程：${left:-没有}"
open_firefox 2
if wait_place "$main" 90 && wait_terms 60; then
    ok "再开一次：还停在条款页"
else
    bad "再开一次：没开出来，或者不在条款页"
fi
if [ -z "${FIREFOX_TERMS:-}" ] || [ -n "$agreed_profile" ]; then
    stage "key A4 down" "key 73" "key A4 up" >/dev/null
    leaves
    [ "$code" = 0 ] && [ -z "$left" ] && ok "再退：退出码 0，没留下进程" || bad "再退：退出码 ${code}，留下的进程：${left:-没有}"
fi

# 七、同意以后
if [ -n "$agreed_profile" ]; then
    rm -rf "${work:?}/profile"
    cp -R "$agreed_profile" "$work/profile" && cp "$work/user.js" "$work/profile/"
    # 上回开着的标签不要
    rm -rf "$work/profile/parent.lock" "$work/profile/sessionstore.jsonlz4" "$work/profile/sessionstore-backups"
    open_firefox 3
    wait_place "$main" 90 && window=$(place "$main")
fi
# shellcheck source=tools/milestones/M9-firefox-agreed.sh
[ -n "${FIREFOX_TERMS:-}$agreed_profile" ] && . "$here/M9-firefox-agreed.sh"
# 火狐崩的时候自己写的：转储，还有崩溃时间（LastCrash，转储没写成也有）
crash=$(find "$work/profile" "$KEAINIE_HOME" \( -name '*.dmp' -o -name LastCrash \) 2>/dev/null)
[ -z "$crash" ] && ok "没有崩溃报告" || bad "留下了崩溃报告 $crash"

[ -n "${FIREFOX_TERMS:-}$agreed_profile" ] ||
    say "  没测（要先同意条款，见开头的 FIREFOX_TERMS）：地址栏打字、填表单、开关标签、菜单、右键、滚动、下载、设置页、放视频"
[ -n "$shots" ] && say "截图在 $shots"
say "火狐 $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
