#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M10「安装包装得上、32 位程序开得了」里安装包那一份的验收：自己做一个安装包，像人一样一页页点着装、开、卸，
# 再和真 Windows 2025 上同一个包的样子逐行比，答「安装包 n / n」，全过答 0。
#
#   tools/milestones/M10-install.sh <keainie-base> <ntdll.dll> <材料夹> [截图放哪]
#
# 只跑几样：M10_ONLY="msi inno"（nsis、msi、sfx、inno、old、restart、steps），平常全跑。
#
# 材料夹里要三样，没有的从官方的地方下来（一共 10 MB，核对 sha256），留着下回用；都不进仓库：
# - nsis-3.13/：NSIS 官方的免安装包，makensis.exe 是 32 位程序（https://nsis.sourceforge.io/Download）；
# - lzma-sdk-26.06/：7-Zip 的 LZMA SDK，公有领域，bin/7zr.exe、bin/7zSD.sfx 是 32 位程序（https://www.7-zip.org/sdk.html）；
# - DittoSetup_3_25_113_0.exe：开源的剪贴板工具 Ditto（GPL-3.0），Inno Setup 6.4 做的、没有许可页的安装包。只装、卸，不开它。
#
# 装的东西都是自己的（install/：装下去的小程序 app.c、写成 dll 的自定义动作 step.c、做内容的 payload.py、安装脚本 setup.nsi、自己写的许可页文字），不牵涉别人的许可。
# 不开 Mac 窗口、不碰真的鼠标键盘（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）。
# C: 盘、登记项都在临时文件夹里，跑完就删。平常三分钟。
# 裁判：装下的文件在 Mac 这边逐字节比；页上的字是控件自己的字，头一页的画面另由 Mac 认一遍（screen.m）；
# 登记项、快捷方式、开起来的程序看到的参数和当前文件夹由 install/look.c 打出来，和真 Windows 的答案（install/*.windows-2025.txt）比。
set -u
[ $# -ge 3 ] || { sed -n 3,22p "$0"; exit 2; }
base=$1 ntdll=$2 shots=${4:-}
here=$(cd "$(dirname "$0")" && pwd)
parts=$here/install
mkdir -p "$3" && things=$(cd "$3" && pwd) || exit 2
fetch() { # 存成什么、从哪下、sha256
    [ -f "$things/$1" ] || curl -fsSL -m 300 -o "$things/$1" "$2" || { echo "没下来 $2"; exit 2; }
    [ "$(shasum -a 256 "$things/$1" | cut -d' ' -f1)" = "$3" ] || { echo "$things/$1 的 sha256 不对，没用它"; exit 2; }
}
nsis=$things/nsis-3.13 sdk=$things/lzma-sdk-26.06 inno=$things/DittoSetup_3_25_113_0.exe
want() { case " ${M10_ONLY:-nsis msi sfx inno old restart steps} " in *" $1 "*) return 0 ;; esac; return 1; }
if want nsis && [ ! -f "$nsis/makensis.exe" ]; then
    fetch nsis.zip "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip" ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8
    bsdtar xf "$things/nsis.zip" -C "$things" && rm "$things/nsis.zip" || exit 2
fi
if want sfx && [ ! -f "$sdk/bin/7zSD.sfx" ]; then
    fetch lzma-sdk.7z https://github.com/ip7z/7zip/releases/download/26.06/lzma2606.7z 1d9da340870b12712e9068be178a4436fbad785486b62aed6e2aa88ea1e3bb65
    mkdir -p "$sdk" && bsdtar xf "$things/lzma-sdk.7z" -C "$sdk" && rm "$things/lzma-sdk.7z" || exit 2
fi
want inno && fetch "${inno##*/}" "https://github.com/sabrogden/Ditto/releases/download/3.25.113.0/${inno##*/}" fc354f1e9b9d2984099d4da93b4c569866dfe9bf1f590c1313e85e07f41224d3
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
good=0 all=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
# 底座抄一份进临时文件夹再开：自己开的（连同它们开的，安装程序会开别的进程自己先退，照父子关系找不全）都认得出
mkdir -p "$work/bin" && cp "$base" "$work/bin/" || exit 2
for file in "$(dirname "$base")"/*.dylib "$(dirname "$base")"/*.so; do [ -f "$file" ] && cp "$file" "$work/bin/"; done
base=$work/bin/$(basename "$base")
# 底座每次启动把自己的号记在这一回新建的空目录里。只查这些号，退出了的划掉。
export KEAINIE_BASE_TEST_PIDS=$work/pids
mkdir "$KEAINIE_BASE_TEST_PIDS" || exit 2
ours() {
    case $1 in ''|*[!0-9]*|0) return 1 ;; esac
    [ -f "$KEAINIE_BASE_TEST_PIDS/$1" ] && [ "$(ps -o comm= -p "$1" 2>/dev/null)" = "$base" ]
}
mine() {
    local file p
    for file in "$KEAINIE_BASE_TEST_PIDS"/[0-9]*; do
        [ -f "$file" ] || continue
        p=${file##*/}
        if ours "$p"; then echo "$p"; else rm -f "$file"; fi
    done
}
# 停以前再对一眼，号还是这份底座的才停。
halt() {
    local how=$1 p
    shift
    for p; do ours "$p" && kill "-$how" "$p" 2>/dev/null; done
}
halt_all() {
    local p
    while read -r p; do halt "$1" "$p"; done < <(mine)
}
finish() {
    local p
    halt_all TERM
    sleep 0.3
    halt_all KILL
    for p in "$work"/keep*/volume; do [ -d "$p" ] && hdiutil detach "$p" -quiet -force 2>/dev/null; done
    rm -rf "${work:?}"
}
trap finish EXIT
trap 'exit 130' INT TERM
export KEAINIE_HOME=$work/home
make=$work/make stage=$work/stage c=$KEAINIE_HOME/base/drive_c
system=$(dirname "$ntdll")
start=$system/start.exe # 照外壳的办法打开（双击就是这样）
mkdir -p "$KEAINIE_HOME" "$make" "$stage"
[ -n "$shots" ] && mkdir -p "$shots"
frameworks=(-framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO)
clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" "${frameworks[@]}" || exit 2
for pair in x86_64:demo64 i686:demo32; do
    "${pair%:*}-w64-mingw32-gcc" -Os -s -municode -mwindows -Wl,--no-insert-timestamp -o "$make/${pair#*:}.exe" "$parts/app.c" -lgdi32 || exit 2
done
x86_64-w64-mingw32-gcc -O1 -static -o "$make/look.exe" "$parts/look.c" \
    -lole32 -loleaut32 -luuid -lshell32 -lshlwapi -ladvapi32 -luser32 -lversion -lmsi || exit 2
python3 -I "$parts/payload.py" "$make/payload" >/dev/null || exit 2
TZ=UTC touch -t 202601020304.06 "$make/demo32.exe" "$make/demo64.exe" # 和 payload.py 给的一样
cp "$parts/setup.nsi" "$parts/words.txt" "$make/"

windows_path() { printf 'Z:%s' "${1//\//\\}"; }
on_c() { printf 'C:%s' "${1#"$c"}" | tr / '\\'; } # C: 盘上的文件，程序那边叫什么
run() { # 在 $make 里跑一个程序：run <最多几秒> <程序> 参数…
    local limit=$1
    shift
    (cd "$make" && timeout "$limit" "$base" --ntdll-start "$ntdll" "$@" </dev/null)
}
launch() { # 开一个程序，不等它
    : >"$stage/in"
    : >"$stage/out"
    (cd "$make" && KEAINIE_BASE_LANG=zh-Hans KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" "$@") \
        >>"$work/run.txt" 2>>"$work/err.txt" </dev/null &
}
# 给舞台一行命令，等有窗口的那个进程做完，答它的回话
stage() {
    local before
    before=$(grep -c '^\.$' "$stage/out")
    printf '%s\n' "$1" >>"$stage/in"
    for _ in $(seq 100); do
        [ "$(grep -c '^\.$' "$stage/out")" -gt "$before" ] && break
        sleep 0.05
    done
    awk -v b="$before" '/^\.$/ { c++; next } c >= b && !/^> /' "$stage/out"
}
# 等窗口里（看得见的控件）出现这几样字，最多 $1 秒；没有的写进 missed
sees() {
    local until=$((SECONDS + $1)) word
    shift
    while :; do
        tree=$(stage tree | awk '$7 == 1')
        missed=
        for word in "$@"; do case $tree in *"$word"*) ;; *) missed="${missed}「${word}」" ;; esac; done
        [ -z "$missed" ] && return 0
        [ $SECONDS -ge "$until" ] && return 1
        sleep 0.2
    done
}
# 点写着 $1 的那个控件的正中
press() {
    local at
    at=$(printf '%s\n' "$tree" | awk -v word="$1" 'index($0, "Button] ") && index($0, word) { print int($3 + $5 / 2), int($4 + $6 / 2); exit }')
    [ -n "$at" ] || return 1
    stage "click $at" >/dev/null
}
keep() {
    [ -n "$shots" ] || return 0
    local frame file
    frame=$(stage windows | awk '/^window/ && $7 == 1 { print $3, $4, $5, $6; exit }')
    stage "shot $work/$1.bmp" >/dev/null
    # shellcheck disable=SC2086 # 四个数
    # 父进程开的程序存成 <文件>.<进程号>.bmp
    for file in "$work/$1".*bmp; do
        [ -n "$frame" ] && [ -s "$file" ] && "$work/screen" save "$file" "$shots/$1.png" $frame
    done
}
# 一页：page <第几张> <说法> <点哪个> <这页上的字…>
page() {
    local shot=$1 name=$2 button=$3
    shift 3
    if sees 20 "$@" "$button"; then
        keep "$shot"
        press "$button" && ok "$name" || bad "${name}：没有「${button}」"
    else
        keep "$shot"
        bad "${name}：没有${missed}"
    fi
}
# 等文件夹、文件没了
gone() { for _ in $(seq 150); do [ -e "$1" ] || return 0; sleep 0.1; done; return 1; }
# 等这份环境里的程序都退了
quiet() { for _ in $(seq 100); do [ -z "$(mine)" ] && return 0; sleep 0.1; done; return 1; }

# 同一个包和真 Windows 逐行比。知道不一样的先抹平：
# - 装下去的程序自己：两边是两回编出来的，内容在第三项里逐字节比过
# - 机器自己的：剩多少地方、开始菜单里原来有几个文件夹（多了就有滚动条）
# - 快捷方式文件里几块可有可无的（图标的环境变量写法、属性、是谁的哪个文件夹），盘那一项的记号
# - 控件样式：不自画的组合框真 Windows 自己带 CBS_HASSTRINGS；图标控件不把资源号当文字；进度条没有凹边；
#   看不见的「显示细节」不是默认按钮；列表的表头藏着算不算看得见；消息框的图标、字的样式和图标的号
# - MSI：只有一个功能的包，登记的「装在哪个功能」真 Windows 省着不写；文件类型的说明真 Windows 没写；估的大小算法不一样（差一成以内）；
#   C:\windows、C:\users 真 Windows 头一个字母大写，所以小程序写下当前文件夹的那两份报告长短也不一样（里面的字另外比）；
#   页面的控件，真 Windows 有号、有分组、能按回车的那颗另有样式，填字的用 RichEdit；
#   标题和勾选框，真 Windows 把属性后面的字丢了（库的代码页是 65001 时它算错长短），底座照包里写的全显示
# - MSI 自己的小窗口：真 Windows 先用系统的语言、再换成包的语言，两边都算英文的那一份，同一个窗口只看一回，换标题那一下抓到空的不算；进度条露没露出来、走到哪看快慢，不比；
#   问「要不要卸」的框里控件的号，只能点「确定」的框里头是怎么搭的；装着的产品，属性 Installed 真 Windows 写成 00:00:00（条件里只看有没有）
# - Inno：登记的「谁装的」跟着用户名走，卸载用的清单里也记着它
# - 答题那台机器的临时文件夹是短名字
level() {
    tr -d '\r' <"$1" | sed -E -e 's/(文件 .demo(32|64).exe [0-9]+ 字节) [0-9a-f]+/\1/' \
        -e '/^  里头：块 /d' -e 's/(里头：第 2 项 [0-9]+ 字节).*/\1/' -e 's/(记号 (0{8} )?0000)40ff/\100ff/' \
        -e 's/Space available: .*GB/Space available/' -e 's/(ListBox #1004 样式 44)[02]1?[01]?0103(.*”) [0-9]+ 条/\1\2/' \
        -e 's/(ComboBox #[0-9]+ 样式 40010)3/\11/' -e 's/(ComboBox #[0-9]+ 样式 40010)2/\10/' \
        -e 's/(Static #1039 .*“).*”/\1”/' -e 's/(Button #1027 样式 4000000)[01]/\1/' \
        -e 's/(msctls_progress32 #[0-9]+ 样式 40000001\/000)2/\10/' -e 's/(SysHeader32 #0 .*) 看不见/\1/' \
        -e 's/(#32770 样式 94c801c)[45]/\1/' -e '/Static #(1088|20) 样式 400[02]0003/d' -e 's/(Static #-1 样式 4002)[02]080/\1080/' \
        -e 's/,CC!Main>/,CC!>/' -e 's/(EstimatedSize DWORD = 0000)04[0-9a-f]{2}$/\1大约/' -e 's/C:.[Ww]indows/C:\\Windows/g' -e 's/C:.[Uu]sers/C:\\Users/g' \
        -e 's/(文件 .(report|verb)\.txt) .* 属性/\1 属性/' \
        -e '/MsiDialogCloseClass/,/^[^ ]/{/^  /{s/ #[0-9]+ 样式 [0-9a-f]+.[0-9a-f]+//;s/ 样式 [0-9a-f]+.[0-9a-f]+//;s/RichEdit20W/Edit/;s/ 安装”$/”/;s/\(&R\)” 勾/” 勾/;}' -e '}' \
        -e 's/(unins000.dat) .* 属性/\1 属性/' -e 's/(Inno Setup: User SZ) = .*/\1/' \
        -e '/^    值 （默认） SZ = 捏捏包的文件$/d' -e 's/C:.Users.RUNNER~1.AppData.Local.Temp/<临时文件夹>/' \
        -e 's/装着 00:00:00，/装着 1，/' -e 's/(msctls_progress32 .*“”) 到 [0-9]+$/\1/' | awk '
            function flush() { if (block != "" && !(block in seen)) printf "%s", block; seen[block] = 1; block = "" }
            function same() { # 小窗口里的一行
                gsub(/取消/, "Cancel"); gsub(/正在准备安装/, "Preparing to install"); gsub(/正在准备删除/, "Preparing to remove")
                gsub(/正在Cancel/, "Cancelling"); gsub(/Windows 正在配置/, "Please wait while Windows configures")
                gsub(/94c80[01]c4?.0001010[19]/, "94c80xc4")
                if (/&Yes|&No|Are you sure/) gsub(/ #[-0-9]+ 样式 [0-9a-f]+.[0-9a-f]+/, "")
                return !/msctls_progress32|Button #3003|Static #11 /
            }
            /^  出来 / { flush(); same(); block = $0 "\n"; skip = /”$|“”/; if (skip) block = ""; if (/\[OK\]$/) { flush(); skip = 1 }; next }
            (block != "" || skip) && /^    / { if (same() && !skip) block = block $0 "\n"; next }
            { flush(); skip = 0; if (!/^ /) split("", seen); print }
            END { flush() }'
}
like_windows() { # 哪一样、说法、最多几秒
    KEAINIE_BASE_LANG=en-US run "$3" look.exe "$1" "at:$(windows_path "$make")" >"$work/$1.txt" 2>"$work/$1.err"
    local code=$? real="$parts/$1.windows-2025.txt" same total
    level "$real" >"$work/$1.real"
    level "$work/$1.txt" >"$work/$1.ours"
    total=$(tr -d '\r' <"$real" | wc -l | tr -d ' ')
    same=$((total - $(diff <(tr -d '\r' <"$real") <(tr -d '\r' <"$work/$1.txt") | grep -c '^<')))
    if [ $code = 0 ] && diff "$work/$1.real" "$work/$1.ours" >"$work/$1.diff"; then
        ok "${2}：$total 行里 $same 行一字不差，别的都是知道的那几样"
    else
        bad "${2}：退出码 ${code}，$total 行里 $same 行一样，头几处：$(grep '^[<>]' "$work/$1.diff" 2>/dev/null | head -4 | cut -c1-160 | tr '\n' ' ')"
        [ -n "$shots" ] && cp "$work/$1.txt" "$shots/$1.txt"
    fi
}

say "M10 安装包（$(date '+%F %T')）"
SECONDS=0

# 一、NSIS：拿 32 位的 makensis 编出安装包
nsis_part() {
    if run 120 "$nsis/makensis.exe" /V2 setup.nsi >"$work/makensis.txt" 2>&1 && [ -s "$make/nsis-setup.exe" ]; then
        ok "makensis（32 位程序）编出了安装包，$(($(stat -f %z "$make/nsis-setup.exe") / 1024)) KB"
    else
        bad "makensis 没编出来：$(tail -2 "$work/makensis.txt" | cut -c1-200)"
        return
    fi

    # 点着装，中文界面
    to="$c/Program Files (x86)/捏捏演示" menu="$c/ProgramData/Microsoft/Windows/Start Menu/Programs/捏捏演示"
    desk=
    launch ./nsis-setup.exe
    page 01-language "挑语言" OK "Please select a language"
    if sees 20 欢迎使用 "下一步(&N)"; then
        keep 02-welcome
        stage "shot $work/look.bmp" >/dev/null
        seen=$("$work/screen" text "$work/look.bmp" 0 0 1920 1080)
        case $seen in *捏捏演示*下一步* | *下一步*捏捏演示*) ok "欢迎页，画面上的字 Mac 也认得出" ;; *) bad "欢迎页：控件上有字，画面上 Mac 没认出来" ;; esac
        press "下一步(&N)"
    else
        bad "欢迎页：没有${missed}"
    fi
    page 03-license "许可页（自己写的）" "我接受(&I)" 许可
    page 04-components "挑装哪几样" "下一步(&N)" 选择组件
    page 05-folder "装到哪" "下一步(&N)" 选择安装位置 安装目录
    page 06-menu "开始菜单放哪" "安装(&I)" 选择开始菜单文件夹
    page 07-done "装完" "下一步(&N)" 安装完成
    if sees 20 "完成(&F)" "运行 捏捏演示"; then
        keep 08-finish
        press "完成(&F)"
        if sees 30 "捏捏演示 1.2.3"; then
            keep 09-program
            ok "最后一页勾着「运行」：程序开出来了"
            stage "key 12 down" >/dev/null && stage "key 73" >/dev/null && stage "key 12 up" >/dev/null # Alt+F4
            quiet && ok "Alt+F4 关掉，安装程序和它都退了" || bad "还有没退的：$(mine | tr '\n' ' ')"
        else
            bad "最后一页勾着「运行」：程序没开出来"
        fi
    else
        bad "最后一页：没有${missed}"
    fi

    # 装下的逐字节比：安装脚本删的一个、改名的一个先照样做
    expect=$work/expect
    cp -R "$make/payload" "$expect"
    rm -f "$expect/资料/小文件 19.dat"
    mv "$expect/资料/小文件 09.dat" "$expect/资料/改过名.dat"
    cp -R "$expect/资料/一层" "$expect/抄一份"
    cp "$make/demo32.exe" "$make/demo64.exe" "$expect/"
    diff -r "$expect" "$to" 2>&1 | grep -v ": \(setup.ini\|write.log\|report.txt\|uninstall.exe\)\$" >"$work/diff.txt"
    count=$(find "$to" -type f 2>/dev/null | wc -l | tr -d ' ')
    [ -d "$to" ] && [ ! -s "$work/diff.txt" ] && ok "装下的 $count 个文件逐字节对，中文名、空文件夹都在" ||
        bad "装下的不对：$(head -3 "$work/diff.txt" | tr '\n' ' ' | cut -c1-300)"
    desk=$(find "$c/Users" -name '捏捏演示.lnk' -path '*Desktop*' 2>/dev/null | head -1)
    [ -n "$desk" ] && [ -f "$menu/捏捏演示.lnk" ] && [ -f "$menu/卸载.lnk" ] && ok "桌面和开始菜单的快捷方式都在" || bad "快捷方式少了：桌面「${desk}」"

    # 双击桌面上的快捷方式
    if [ -n "$desk" ]; then
        launch "$start" "$(on_c "$desk")"
        if sees 30 "捏捏演示 1.2.3"; then
            keep 10-from-shortcut
            ok "从桌面的快捷方式开出来了"
            stage "key 12 down" >/dev/null && stage "key 73" >/dev/null && stage "key 12 up" >/dev/null
            quiet
        else
            bad "从桌面的快捷方式开不出来"
        fi
    fi

    # 从开始菜单点着卸
    launch "$start" "$(on_c "$menu/卸载.lnk")"
    page 11-uninstall "从开始菜单的「卸载」开：要不要卸" "卸载(&U)" 从本机卸载
    page 12-uninstalled "卸完" "下一步(&N)" 卸载完成
    page 13-uninstall-finish "卸载的最后一页" "完成(&F)" 卸载程序结束
    if gone "$to" && gone "$menu" && gone "$desk" && quiet; then ok "清干净了：文件夹、快捷方式都没了，没留下进程"; else
        bad "没清干净：$(ls -d "$to" "$menu" "$desk" 2>/dev/null | tr '\n' ' ')进程 $(mine | tr '\n' ' ')"
    fi

    like_windows nsis-silent "NSIS 静默装、开、卸、装到别处，和真 Windows 比" 200
    like_windows nsis "NSIS 点着装、开、卸，和真 Windows 比" 200

}

# 半路取消、不成的时候，用户原来就有的东西动没动（install/keep.c），和真 Windows 2025 的回答比。keeps <位数> <编译器>
keeps() {
    local bits=$1 cc=$2 real=$parts/keep.windows-2025.txt
    # 知道的不同有两样，两边都换成一个写法再比。还原 ini 时整份文件放回去，用户原来的次序不变，真 Windows 是删了键再写回，次序会变；
    # 有文件被别的程序开着、装到一半又不成时，真 Windows 在夹里多留两样，我们不留。
    # 要另一个卷的那段给它一个小映像；底座建不了链接（CreateSymbolicLinkW），要链接的那段先在 Mac 上摆好
    same_order() {
        tr -d '\r' <"$1" | sed -e 's#Other=user//K=user//#K=user//Other=user//#' -e '/^十三.*不成$/,/^十五/s/一共 [0-9]* 样/一共若干样/'
    }
    "$cc" -O1 -static -o "$make/keep$bits.exe" "$parts/keep.c" -lmsi -ladvapi32 2>/dev/null
    local things=$work/keep$bits x
    for x in 成 不成; do
        mkdir -p "$things/links/$x" "$things/links/${x}的"
        ln -sf "../${x}的/solo.ini" "$things/links/$x/solo.ini"
    done
    hdiutil create -size 40m -fs APFS -volname "nienie-keep$bits" -quiet "$things/volume.dmg" && hdiutil attach "$things/volume.dmg" -nobrowse -quiet -mountpoint "$things/volume"
    # 题里认英文的安装消息（「: After.」），答案也是英文系统上的
    (cd "$make" && KEAINIE_BASE_LANG=en-US run 300 "keep$bits.exe" "volume=$(windows_path "$things/volume")" "links=$(windows_path "$things/links")") >"$work/keep$bits.txt" 2>"$work/keep$bits.err"
    hdiutil detach "$things/volume" -quiet -force
    if diff <(same_order "$real") <(same_order "$work/keep$bits.txt") >"$work/keep$bits.diff"; then
        ok "MSI 半路取消、不成、换新版、修、卸，$bits 位的 msi.dll：盘上和登记项 $(wc -l <"$real" | tr -d ' ') 行和真 Windows 一样"
    else
        bad "MSI 半路取消、不成、换新版、修、卸，$bits 位的 msi.dll：$(grep '^[<>]' "$work/keep$bits.diff" 2>/dev/null | head -4 | cut -c1-160 | tr '\n' ' ')"
    fi
}

# 二、MSI：在底座上拿公开的 msi.dll 接口做一个包（大文件小一点），msiexec 装、修、卸
msi_part() {
    make=$work/msi
    mkdir -p "$make"
    python3 -I "$parts/payload.py" "$make/payload" 64 >/dev/null
    cp -p "$work"/make/demo*.exe "$work/make/look.exe" "$make/"
    for pair in x86_64:64 i686:32; do # 自定义动作的 dll，两种位数
        "${pair%:*}-w64-mingw32-gcc" -Os -s -shared -Wl,--no-insert-timestamp -Wl,--kill-at -o "$make/step${pair#*:}.dll" "$parts/step.c" -lmsi || exit 2
    done
    if x86_64-w64-mingw32-gcc -O1 -static -o "$make/msi.exe" "$parts/msi.c" -lmsi -lcabinet -lole32 2>/dev/null &&
        run 120 msi.exe "at:$(windows_path "$make")" >"$work/msi.txt" 2>"$work/msi.err" && [ -s "$make/demo.msi" ]; then
        ok "拿 msi.dll 做出了 MSI 包，$(($(stat -f %z "$make/demo.msi") / 1024)) KB，$(tr -d '\r' <"$work/msi.txt")"
        launch "$system/msiexec.exe" /i "$(windows_path "$make/demo.msi")"
        page 14-msi-welcome "MSI 的欢迎页" "下一步(&N)" "欢迎安装 捏捏演示包"
        page 15-msi-folder "MSI 装到哪" "安装(&I)" 装到哪
        if sees 60 "完成(&F)" "运行 捏捏演示包"; then
            keep 16-msi-finish
            press "完成(&F)"
            sees 30 "捏捏演示 1.2.3" && ok "MSI 装完，勾着「运行」：程序开出来了" || bad "MSI 装完，程序没开出来"
            stage "key 12 down" >/dev/null && stage "key 73" >/dev/null && stage "key 12 up" >/dev/null
            quiet
        else
            bad "MSI 的最后一页：没有${missed}"
        fi
        diff -r "$make/payload" "$c/Program Files/捏捏演示包" 2>&1 | grep -v ": \(setup.ini\|report.txt\|demo..\.exe\)\$" >"$work/diff.txt"
        [ -f "$c/Program Files/捏捏演示包/demo64.exe" ] && [ ! -s "$work/diff.txt" ] && ok "MSI 装下的逐字节对" || bad "MSI 装下的不对：$(head -3 "$work/diff.txt" | cut -c1-300)"
        # 包里写的环境变量，装完新开的程序就有
        case $(run 30 "$system/cmd.exe" /c "echo %NIENIE_MSI%" 2>/dev/null) in *"C:\Program Files\\"*) ok "包里写的环境变量，装完新开的程序认得" ;; *) bad "新开的程序没有包里写的环境变量" ;; esac
        run 120 "$system/msiexec.exe" /x "{4E1E4E1E-0000-4D53-8000-000000000001}" /qn >/dev/null 2>&1 && gone "$c/Program Files/捏捏演示包" && ok "msiexec /x 卸干净了" || bad "msiexec /x 没卸干净"
        like_windows msi-silent "MSI 静默装、开、弄坏了修、卸，和真 Windows 比" 200
        like_windows msi "MSI 点着装、开、点着卸，和真 Windows 比" 200
        like_windows steps "写成 dll 的自定义动作：装、半路不成退回来、换新版、取消、登记的那句卸载，和真 Windows 比" 200
        keeps 64 x86_64-w64-mingw32-gcc
        keeps 32 i686-w64-mingw32-gcc
    else
        bad "没做出 MSI 包：$(tail -2 "$work/msi.txt" | cut -c1-200)"
    fi

}

# 三、自解压的：拿 7zr 压好，前面接上 7zSD.sfx 和说明（SDK 的 DOC/installer.txt），开起来先问一句，解开、跑里面的程序、收拾干净
sfx_part() {
    make=$work/sfx
    mkdir -p "$make"
    python3 -I "$parts/payload.py" "$make/payload" 64 >/dev/null
    cp -p "$work"/make/demo*.exe "$work/make/look.exe" "$make/"
    run 60 "$sdk/bin/7zr.exe" a -y sfx.7z payload demo32.exe demo64.exe >"$work/7zr.txt" 2>&1
    if bsdtar tf "$make/sfx.7z" >/dev/null 2>&1; then
        cat "$sdk/bin/7zSD.sfx" "$parts/sfx.txt" "$make/sfx.7z" >"$make/sfx-setup.exe"
        ok "7zr（32 位程序）压出了自解压包，$(($(stat -f %z "$make/sfx-setup.exe") / 1024)) KB"
        launch ./sfx-setup.exe
        if sees 20 "要装捏捏演示吗"; then
            keep 17-sfx
            press "是(&Y)" || press "Yes"
            report=$c/Users/Public/nienie-sfx.txt
            for _ in $(seq 100); do [ -s "$report" ] && break; sleep 0.1; done
            quiet
            grep -q 自解压 "$report" 2>/dev/null && ok "自解压：点了「是」，解开、跑了里面的程序" || bad "自解压：里面的程序没跑"
        else
            bad "自解压：没有${missed}"
        fi
        like_windows sfx "自解压：先问的、带 -y 的，和真 Windows 比" 120
    else
        bad "7zr 没压出来：$(tail -2 "$work/7zr.txt" | cut -c1-200)"
    fi

}

# 四、Inno Setup 做的：别人的开源软件（没有许可页），中文界面一页页点着装，卸也点着卸
inno_part() {
    to="$c/Program Files/Ditto"
    launch "$inno"
    page 18-inno-language "Inno：挑语言" 确定 选择安装时要使用的语言
    page 19-inno-folder "Inno：装到哪" "下一步(&N)" 选择目标位置
    page 20-inno-tasks "Inno：附加任务" "下一步(&N)" 选择附加任务
    if sees 60 "完成(&F)" "Ditto 安装完成"; then
        # 头一项「运行 Ditto」去掉勾：它是盯剪贴板的，不开
        at=$(printf '%s\n' "$tree" | awk '/\[TNewCheckListBox\]/ { print int($3 + 9), int($4 + 10); exit }')
        stage "click $at" >/dev/null
        sleep 0.5
        keep 21-inno-finish
        press "完成(&F)"
        quiet && ok "Inno 装完，去了「运行」的勾，没留下进程" || bad "Inno 装完还有进程没退"
    else
        keep 21-inno-finish
        bad "Inno 的最后一页：没有${missed}"
    fi
    count=$(find "$to" -type f 2>/dev/null | wc -l | tr -d ' ')
    [ -s "$to/Ditto.exe" ] && [ -s "$c/ProgramData/Microsoft/Windows/Start Menu/Programs/Ditto/Ditto.lnk" ] && ok "Inno 装下了 ${count} 个文件，开始菜单里有" || bad "Inno 没装下来（${count} 个文件）"
    launch "$to/unins000.exe"
    page 22-inno-uninstall "Inno：要不要卸" "是(&Y)" Ditto
    if sees 60 确定 Ditto; then keep 23-inno-uninstalled; press 确定; fi
    gone "$to" && gone "$c/ProgramData/Microsoft/Windows/Start Menu/Programs/Ditto" && ok "Inno 卸干净了" || bad "Inno 没卸干净：$(find "$to" 2>/dev/null | head -3 | tr '\n' ' ')"
    quiet
    make=$work/inno
    mkdir -p "$make"
    cp -p "$inno" "$work/make/look.exe" "$make/"
    like_windows inno "Inno 点着装、卸，和真 Windows 比" 200

}

# 五、开起来就要是管理员的：清单里写了的照它说的，两种位数一样；没写要不要管理员的老安装包，名字像安装包的 32 位程序照要管理员的开，别的不动。
# 被人有意关起来的（完整性低、收窄过）谁也换不成。
# 裁判是文档（「Application manifests」的 requestedExecutionLevel、「User Account Control architecture」的 Installer detection technology）：
# 答题的机器关着 UAC，问不到
old_part() {
    make=$work/old
    mkdir -p "$make"
    local bits got want_line name
    for bits in i686 x86_64; do
        "$bits-w64-mingw32-gcc" -Os -s -o "$make/$bits.exe" "$parts/old.c" -ladvapi32 -lshell32 || return
        for name in requireAdministrator highestAvailable; do # 注释里的那一句不算
            printf '%s' "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges><!-- <requestedExecutionLevel level=\"asInvoker\"/> --><requestedExecutionLevel level=\"$name\" uiAccess=\"false\"/></requestedPrivileges></security></trustInfo></assembly>" >"$make/$name.xml"
            printf '1 24 "%s"\n' "$make/$name.xml" >"$make/$name.rc"
            "$bits-w64-mingw32-windres" "$make/$name.rc" -o "$make/$name.o" && "$bits-w64-mingw32-gcc" -Os -s -o "$make/$name-$bits.exe" "$parts/old.c" "$make/$name.o" -ladvapi32 -lshell32 || return
        done
    done
    printf '%s' '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo></assembly>' >"$make/level.xml"
    printf '1 24 "%s"\n' "$make/level.xml" >"$make/level.rc"
    printf '1 VERSIONINFO\nBEGIN BLOCK "StringFileInfo" BEGIN BLOCK "040904b0" BEGIN VALUE "FileDescription", "Paint Setup" END END END\n' >"$make/version.rc"
    for name in level version; do i686-w64-mingw32-windres "$make/$name.rc" -o "$make/$name.o" && i686-w64-mingw32-gcc -Os -s -o "$make/$name.exe" "$parts/old.c" "$make/$name.o" -ladvapi32 -lshell32 || return; done
    cp "$make/i686.exe" "$make/old-setup.exe" && cp "$make/i686.exe" "$make/paint.exe" && cp "$make/x86_64.exe" "$make/old-setup64.exe" && cp "$make/level.exe" "$make/new-setup.exe" && mv "$make/version.exe" "$make/named.exe"
    got=$(for name in old-setup paint old-setup64 new-setup named; do printf '%s：%s\n' "$name" "$(run 30 "./$name.exe" 2>/dev/null | tr -d '\r')"; done
        printf '别的程序开的 old-setup：%s\n' "$(run 30 "$system/cmd.exe" /c old-setup.exe 2>/dev/null | tr -d '\r')")
    want_line="old-setup：管理员 1，令牌 2
paint：管理员 0，令牌 3
old-setup64：管理员 0，令牌 3
new-setup：管理员 0，令牌 3
named：管理员 1，令牌 2
别的程序开的 old-setup：管理员 1，令牌 2"
    [ "$got" = "$want_line" ] && ok "没写要不要管理员的老安装包照管理员开，64 位的、写明了的、不像安装包的不动" || bad "老安装包：$(diff <(printf '%s\n' "$want_line") <(printf '%s\n' "$got") | grep '^>' | tr '\n' ' ')"
    got=$(for name in requireAdministrator highestAvailable; do for bits in i686 x86_64; do printf '%s-%s：%s\n' $name $bits "$(run 30 "./$name-$bits.exe" 2>/dev/null | tr -d '\r')"; done; done)
    [ "$(printf '%s\n' "$got" | grep -c '：管理员 1，令牌 2$')" = 4 ] && ok "清单里写了要管理员的，两种位数开起来都是" || bad "清单里写了要管理员的：$(printf '%s\n' "$got" | tr '\n' ' ')"
    # 换令牌：给的是长度对的 64 位那种摆法，32 位的由 wow64 转
    got=$(for bits in i686 x86_64; do for name in old-setup requireAdministrator-x86_64; do run 60 "./$bits.exe" closed $name.exe 2>/dev/null | tr -d '\r'; done; done)
    [ "$(printf '%s\n' "$got" | grep -c '：换令牌 c0000061，runas 1005，管理员 0，令牌 3，完整性 [12]000，只准管理员的 5$')" = 16 ] && ok "关起来的程序（完整性低、收窄过）怎么换都不是管理员" || bad "关起来的程序：$(printf '%s\n' "$got" | tr '\n' ' ')"
    # 连着的令牌：文档「CheckTokenMembership」只收冒充令牌；没有 SeTcbPrivilege 的只拿得到识别级的（微软的文档没写，答题的机器关着 UAC 问不到，
    # 出处是 James Forshaw 讲令牌的公开演讲稿），所以抄不成主令牌（1346）。提了权的那个连着的是没提权的
    got=$(for bits in i686 x86_64; do run 30 "./$bits.exe" linked 2>/dev/null | tr -d '\r'; run 30 "./requireAdministrator-$bits.exe" linked 2>/dev/null | tr -d '\r'; done | sort | uniq -c | tr -s ' ')
    [ "$got" = " 2 种类 2，级别 1，令牌 2，管理员 1（0），抄成主令牌 1346
 2 种类 2，级别 1，令牌 3，管理员 0（0），抄成主令牌 1346" ] && ok "连着的令牌是识别级的冒充令牌，查得出是不是管理员组的人" || bad "连着的令牌：$(printf '%s\n' "$got" | tr '\n' ' ')"
    # runas：平常的、已经是管理员的，开起来都是管理员，环境变量里不多东西
    got=$(for one in i686 x86_64 requireAdministrator-i686; do for name in i686 x86_64; do run 60 "./$one.exe" runas "$name.exe" 2>/dev/null | tr -d '\r'; done; done)
    [ "$(printf '%s\n' "$got" | grep -c '^runas 100$')" = 6 ] && ok "ShellExecuteEx 的 runas 开起来的是管理员" || bad "runas：$(printf '%s\n' "$got" | tr '\n' ' ')"
}

# 六、正用着的文件说好重启以后再换（ADR 0321）：环境里一个程序都没有了，再开头一个时换好，用户看着和重启过一样
restart_programs() {
    make=$work/restart
    mkdir -p "$make"
    x86_64-w64-mingw32-gcc -O1 -static -municode -o "$make/restart.exe" "$parts/restart.c" -ladvapi32 -luser32 &&
        x86_64-w64-mingw32-gcc -O2 -static -municode -DEDITION='"新"' -o "$make/newer.exe" "$parts/restart.c" -ladvapi32 -luser32 &&
        i686-w64-mingw32-gcc -O1 -static -municode -o "$make/older.exe" "$parts/restart.c" -ladvapi32 -luser32 &&
        x86_64-w64-mingw32-gcc -O1 -static -municode -mwindows -o "$make/window.exe" "$parts/restart.c" -ladvapi32 -luser32 &&
        x86_64-w64-mingw32-gcc -O1 -static -municode -o "$make/register64.exe" "$parts/register.c" &&
        i686-w64-mingw32-gcc -O1 -static -municode -o "$make/register32.exe" "$parts/register.c"
}
restart_part() {
    restart_programs || { bad "没编成重启验收程序"; return; }
    local before after where p tries=0 cut=0 groups=400 todo=$KEAINIE_HOME/base/reboot.todo
    x86_64-w64-mingw32-gcc -O1 -static -o "$make/keep.exe" "$parts/keep.c" -lmsi -ladvapi32 || { bad "没编成占用文件的验收程序"; return; }
    quiet
    # 从头到尾一回：别的程序开着用户的 a.txt，装一个要换它的包
    run 60 keep.exe before >"$work/before.txt" 2>"$work/restart.err" # 占着文件的那个还拿着管道，写成 $( ) 会一直等到它退
    before=$(tr -d '\r' <"$work/before.txt")
    case $before in *3010*"a.txt 「user a」"*"重启再换的单子：有"*) ok "换一个正开着的文件：装得上，答要重启（3010），文件先不动" ;; *) bad "换一个正开着的文件：$(printf '%s\n' "$before" | tr '\n' ' ' | cut -c1-600)" ;; esac
    after=$(run 60 keep.exe after 2>/dev/null | tr -d '\r')
    [ -n "$after" ] && [ "$after" = "$(printf '%s\n' "$before" | sed -n '/^-- 现在/,$p')" ] && ok "占着文件的还开着，再开一个程序：都没动" || bad "占着文件的还开着就动了：$(printf '%s\n' "$after" | tr '\n' ' ' | cut -c1-600)"
    halt_all KILL
    quiet
    after=$(run 60 keep.exe after 2>/dev/null | tr -d '\r')
    printf '%s\n' "$before" "== 重启以后" "$after" >"$work/restart.txt"
    # 除了 a.txt、单子、收着旧文件的夹，别的和重启以前一字不差
    unmoved() { printf '%s\n' "$1" | sed -n '/^-- 现在/,$p' | grep -v 'a\.txt\|单子\|收着旧文件的夹\|一共'; }
    case $after in *"a.txt 「package 1」"*"重启再换的单子：没有"*"收着旧文件的夹 0"*)
        [ "$(unmoved "$before")" = "$(unmoved "$after")" ] && ok "都关掉再开：换成新的，单子空了，用户别的文件和登记项没动" || bad "重启以后别的也变了：$(diff <(unmoved "$before") <(unmoved "$after") | tr '\n' ' ' | cut -c1-400)" ;;
    *) bad "都关掉再开：$(printf '%s\n' "$after" | tr '\n' ' ' | cut -c1-600)" ;; esac
    # 换的就是用户要开的那个程序：头一回开就是新的。旧的 32 位、新的 64 位，拿着旧的开头去开新的就开不起来
    # C: 上一回，别的盘上一回（那个盘符登记时指着哪也要记得）
    for where in "$c/捏捏重启" "$make/盘 外"; do
        mkdir -p "$where" && cp "$make/older.exe" "$where/app.exe" && cp "$make/newer.exe" "$where/is-1.tmp"
        case $where in "$c"/*) p=$(on_c "$where/is-1.tmp") ;; *) p=$(windows_path "$where/is-1.tmp") ;; esac
        before=$(run 60 "$where/app.exe" swap "$p" 2>/dev/null | tr -d '\r')
        quiet
        after=$(for _ in 1 2; do run 60 "$where/app.exe" which 2>/dev/null | tr -d '\r'; done | tr '\n' ' ')
        [ "$before/$after" = "1/新 新 " ] && [ ! -e "$where/is-1.tmp" ] && ok "程序换掉正跑着的自己（${p%%\\*} 盘上）：再开头一回就是新的" || bad "程序换掉正跑着的自己（${p%%\\*} 盘上）：$before/$after"
    done
    rm -rf "${c:?}/捏捏重启"
    # 做到一半被杀，再开再杀，直到做完：每一件正好做一遍
    run 60 restart.exe list $groups >/dev/null 2>&1
    quiet
    while [ $tries -lt 200 ]; do
        tries=$((tries + 1))
        "$base" --ntdll-start "$ntdll" "$make/restart.exe" </dev/null >/dev/null 2>&1 &
        p=$!
        # 头几回等它动手（那一本出来了）再杀，每回多给一点时间
        for _ in $(seq 200); do [ -f "$todo" ] && break; kill -0 "$p" 2>/dev/null || break; sleep 0.01; done
        sleep "0.0$((tries % 9 + 1))"
        halt KILL "$p"
        wait $p 2>/dev/null
        [ -f "$todo" ] || break
        cut=$((cut + 1))
    done
    after=$(run 60 restart.exe check $groups 2>/dev/null | tr -d '\r')
    [ "$after" = "不对的 0 个，单子空了" ] && [ $cut -ge 3 ] && ok "换到一半被杀了 $cut 回，$((groups * 7)) 件每件正好做一遍" || bad "换到一半被杀了 $cut 回：$(printf '%s\n' "$after" | tr '\n' ' ')"
    # 八个程序一起开，抢着当头一个：只做一遍，都等做完才跑起来
    rm -rf "${c:?}/捏捏重启"
    run 60 restart.exe list 50 >/dev/null 2>&1
    quiet
    for p in 1 2 3 4 5 6 7 8; do (cd "$make" && timeout 60 "$base" --ntdll-start "$ntdll" restart.exe check 50 </dev/null >"$work/race.$p" 2>/dev/null) & done
    # shellcheck disable=SC2046 # 故意拆开
    wait $(jobs -p) 2>/dev/null
    after=$(cat "$work"/race.? | tr -d '\r' | sort | uniq -c | tr -s ' ')
    [ "$after" = " 8 不对的 0 个，单子空了" ] && ok "八个程序一起开：单子只做一遍，每个看到的都是换好了的" || bad "八个程序一起开：$(printf '%s\n' "$after" | head -5 | tr '\n' ' ')"
    # 安装包自己要重启（ExitWindowsEx）：没开特权的不许；开了的先问每个程序，都肯走就全关掉、换文件、跑登录时该跑的，再什么都不留。被问到的先开一个帮手、等它跑完才答
    local log=$c/捏捏重启/log.txt
    asks() { # 开着的那个答走不走，占多少 MB 内存
        quiet
        rm -rf "${c:?}/捏捏重启"
        run 60 restart.exe open "$@" >/dev/null 2>&1 &
        for _ in $(seq 100); do [ -s "$log" ] && break; sleep 0.05; done
        run 60 restart.exe leave >/dev/null 2>"$work/leave.err" &
    }
    # 第二回开着的占 1.5 GB：进程没了以后它的内存还要收几十毫秒，这时账本的锁还占着，得等它放了再重来，不能说成结束不掉
    for p in 0 1500; do
        asks 1 $p
        for _ in $(seq 200); do grep -q '用户' "$log" && break; sleep 0.1; done
        quiet
        after=$(cat "$log"; grep '底座：' "$work/leave.err")
        [ "$after" = "开着
登记换 held.txt：1
没开特权要重启：0 1314
要重启：1 0，又要一回：0 1115
问走不走，走
说了走
慢 一：held.txt「new」
二：held.txt「new」
三：held.txt「new」
慢 用户：held.txt「new」" ] && [ -z "$(mine)" ] && ok "安装包要重启，开着的占 $p MB：问过、都关掉，文件换好，留到登录时跑的一条条跑完（Run 里的不跑），没留下进程" || bad "安装包要重启，开着的占 $p MB：$(printf '%s\n' "$after" | tr '\n' '|')"
    done
    run 60 restart.exe mark 再开 >/dev/null 2>&1
    [ "$(sed -n '11,$p' "$log")" = "再开：held.txt「new」" ] && ok "再开程序：留到登录时跑的没有再跑一遍" || bad "再开程序：$(sed -n '11,$p' "$log" | tr '\n' '|')"
    asks 0
    for _ in $(seq 100); do grep -q '不走了' "$log" && break; sleep 0.1; done
    sleep 1
    after=$(sed -n '4,$p' "$log")
    [ "$after" = "要重启：1 0，又要一回：0 1115
问走不走，不走
说了不走了" ] && [ "$(mine | wc -l)" -ge 2 ] && ok "有程序说不走：不重启，一个都不关，单子留着" || bad "有程序说不走：$(printf '%s\n' "$after" | tr '\n' '|')，还有 $(mine | wc -l) 个"
    halt_all KILL
    quiet
    # 用户自己关了再开：先跑留到登录时跑的，所有人的跑完才轮到他开的程序
    run 60 restart.exe mark 用户开的 >/dev/null 2>&1
    quiet
    after=$(sed -n '7,$p' "$log" | LC_ALL=C sort | tr '\n' '|')
    [ "$(sed -n '7,9p' "$log" | tr '\n' '|')" = "慢 一：held.txt「new」|二：held.txt「new」|三：held.txt「new」|" ] && [ "$after" = "$(printf '%s：held.txt「new」\n' 三 二 '慢 一' '慢 用户' 用户开的 | LC_ALL=C sort | tr '\n' '|')" ] &&
        ok "用户自己关了再开：先接着装，再开他要的程序" || bad "用户自己关了再开：$(sed -n '7,$p' "$log" | tr '\n' '|')"
}

# 七、重启和登录时的步骤（ADR 0321）碰上难缠的：步骤自己又要重启、跑着的时候用户又开别的、开的正是要换的那个、要重启的在作业里、
# 旧版留下的单子、要靠外壳才开得了的命令；问的过程中有人存盘、有人新开，几个安装包同时登记
steps_part() {
    restart_programs || { bad "没编成重启验收程序"; return; }
    local folder=$c/捏捏重启 log=$c/捏捏重启/log.txt state=$KEAINIE_HOME/base p how after tries
    # 开一个用户的程序：等它完，答退出码
    user() { (cd "$make" && timeout 60 "$base" --ntdll-start "$ntdll" "$@" </dev/null >/dev/null 2>>"$work/user.err"); }
    # 等日志里有这几个字
    seen() { for _ in $(seq "${2:-200}"); do grep -q "$1" "$log" 2>/dev/null && return; sleep 0.05; done; return 1; }
    clean() { quiet; rm -rf "${folder:?}"; : >"$work/user.err"; }
    # 没重启成的：开着的都关掉，留下的单子和步骤用掉
    drop() {
        halt_all KILL
        wait
        quiet
        user restart.exe
    } 2>/dev/null
    # 第一步开了子进程、等它跑完，又要重启，要完马上退或者不退；这时用户又开了两个。都该排在第二步后面，第一个的退出码是它自己的
    for how in 0 1; do
        clean
        run 60 restart.exe steps $how >/dev/null 2>&1
        quiet
        user restart.exe mark 用户开的 7 & p=$!
        seen 第一步
        user restart.exe mark 又开的 &
        user restart.exe mark 又开的 &
        wait $p; p=$?
        wait
        quiet
        after=$(cat "$log")
        [ "$p" = 7 ] && [ "$(printf '%s\n' "$after" | head -4)" = "第一步：held.txt「one」
孩子：held.txt「one」
孩子答 5
慢 第二步：held.txt「two」" ] && [ "$(printf '%s\n' "$after" | tail -n +5 | LC_ALL=C sort | tr '\n' '|')" = "又开的：held.txt「two」|又开的：held.txt「two」|用户开的：held.txt「two」|" ] &&
            ok "登录时的一步又要重启（要完$([ $how = 0 ] && echo 马上退 || echo 不退)）：再重启一回，第二步也跑完，用户开的三个程序都排在后面" || bad "登录时的一步又要重启（${how}）：退出码 ${p}，$(printf '%s\n' "$after" | tr '\n' '|')$(head -c 300 "$work/user.err")"
    done
    # 一步卡住了：到时限说一声，先开用户要的
    clean
    run 60 restart.exe slow >/dev/null 2>&1
    quiet
    KEAINIE_BASE_LOG_ON_LIMIT=2 user restart.exe mark 用户开的 &
    sleep 0.5
    KEAINIE_BASE_LOG_ON_LIMIT=1 user restart.exe mark 又开的
    wait
    seen 很慢 && quiet
    after=$(tr '\n' '|' <"$log")
    [ "$after" = "又开的：held.txt「old」|用户开的：held.txt「old」|很慢的一步：held.txt「old」|" ] && [ "$(grep -c '不等了' "$work/user.err")" = 2 ] &&
        ok "登录时的一步卡住了：到时限说一声，先开用户要的程序" || bad "登录时的一步卡住了：$after $(head -c 400 "$work/user.err")"
    # 直接开不了、外壳开得了的（真 Windows 也都跑：tools/nt-answers/runshell.c）；谁都开不了的说一声，接着跑后面的
    clean
    run 60 restart.exe shell >/dev/null 2>&1
    quiet
    user restart.exe mark 用户开的
    quiet
    after=$(sed 's/：.*//' "$log" | tr '\n' '|')
    [ "$after" = "登记过的名字|文档|script|最后|用户开的|" ] && grep -q 'nothing.exe' "$work/user.err" &&
        ok "登录时跑的是登记过的名字、文档、脚本：都跑了；开不了的那条说了一声" || bad "登录时跑的要靠外壳：$after $(head -c 400 "$work/user.err")"
    # 要重启的安装包在「关了就全结束」的作业里：开它的人等着它，或者它一退就把作业关了
    for how in "" now; do
        clean
        run 60 restart.exe open 1 >/dev/null 2>&1 &
        seen 开着
        # shellcheck disable=SC2046 # 故意拆开
        run 60 $([ -z "$how" ] && echo restart.exe || echo older.exe) boss $how >/dev/null 2>&1 &
        seen 用户
        wait
        quiet
        after=$(sed -n '4,$p' "$log" | tr '\n' '|')
        [ "$after" = "要重启：1 0，又要一回：0 1115|问走不走，走|说了走|慢 一：held.txt「new」|二：held.txt「new」|三：held.txt「new」|慢 用户：held.txt「new」|" ] &&
            ok "要重启的安装包在作业里（开它的人$([ -z "$how" ] && echo 一直等着 || echo 等它一退就关掉作业，都是 32 位的)）：照样重启" || bad "要重启的安装包在作业里（${how}）：$after"
    done
    # 只关机、不重启的：都肯走就都结束，换文件、登录时的步骤留到下回开
    clean
    run 60 restart.exe open 1 >/dev/null 2>&1 &
    seen 开着
    run 60 restart.exe off >/dev/null 2>&1
    wait
    quiet
    how=$(cat "$folder/held.txt")
    user restart.exe mark 用户开的
    quiet
    after=$(tr '\n' '|' <"$log")
    [ "$how/$after" = "old/开着|要关机：1|问走不走，走|说了走|下回才跑：held.txt「new」|用户开的：held.txt「new」|" ] &&
        ok "程序要关机：问过、都关掉，没有自己重来，换文件和登录时的步骤下回开时做" || bad "程序要关机：$how/$after"
    # 答了走、正在存盘的超过 5 秒，弹框问要不要结束它。点「取消」：这回不重启，它照常存完留下来；什么都不点：存完再重启。
    # 窗口一直藏着的（托盘里的）也一样：它最后才轮到收，5 秒没存完不替用户丢。程序是一起问、一起走的，谁先谁后不一定
    told() { sed '1,/又要一回/d' "$log" | head -5 | LC_ALL=C sort | tr '\n' '|'; }
    local talk busy left late
    for how in "在存盘的 12" "在存盘的 7" "藏着的 12" "藏着的 7"; do
        busy=${how% *} how=${how#* }
        # 没有窗口的安装包剩着；轮到收藏着窗口的时候它也走了，这时谁都进不来，藏着的开不了帮手
        [ $busy = 藏着的 ] && left=1 late=，帮手没跑成 || left=2 late=
        talk=$(printf '%s\n' 早答应的问走不走，走 早答应的说了走 "${busy}问走不走，走$late" "${busy}说了走" "${busy}存完" | LC_ALL=C sort | tr '\n' '|')
        clean
        mkdir -p "$folder" && printf old >"$folder/held.txt"
        user window.exe work 早答应的 1 0 0 2>/dev/null &
        seen 早答应的开着
        user window.exe work $busy 1 0 $how 2>/dev/null &
        seen ${busy}开着
        launch restart.exe leave
        if [ $how = 12 ]; then
            sees 20 取消 && press 取消
            seen ${busy}存完 400
            sleep 1
            after="$(grep -c line "$folder/save.txt") $(tail -1 "$folder/save.txt") $(cat "$folder/held.txt")，还开着 $(mine | wc -l | tr -d ' ')，$(told)"
            [ "$after" = "24 END old，还开着 ${left}，$talk" ] && [ "$(tail -1 "$log")" = "${busy}存完" ] &&
                ok "程序正在存盘（${busy}），用户说别结束它：存完了留下来，这回不重启" || bad "程序正在存盘（${busy}），用户说别结束它：$after"
            drop
        else
            seen 用户 400
            quiet
            after="$(grep -c line "$folder/save.txt") $(tail -1 "$folder/save.txt") $(cat "$folder/held.txt")，$(told)$(sed "1,/${busy}存完/d" "$log" | tr '\n' '|')"
            [ "$after" = "14 END new，${talk}慢 一：held.txt「new」|二：held.txt「new」|三：held.txt「new」|慢 用户：held.txt「new」|" ] &&
                ok "程序存盘要 7 秒（${busy}），用户没理那个框：等它存完再重启" || bad "程序存盘要 7 秒（${busy}），用户没理那个框：$after"
        fi
        wait
    done
    # 有一个再也不理人：弹框问用户，标题是它的名字。点「中断进程」：只结束它，别的问过了一起走，重启。窗口藏着的收的时候才轮到，也一样
    for busy in 不理人的 藏着不理人的; do
        clean
        mkdir -p "$folder" && printf old >"$folder/held.txt"
        user window.exe work 早答应的 1 0 0 2>/dev/null &
        seen 早答应的开着
        user window.exe hang $busy 2>/dev/null &
        seen ${busy}开着
        launch restart.exe leave
        sees 20 中断进程 window.exe && press 中断进程
        seen 用户 400
        quiet
        after="$(cat "$folder/held.txt")，$(sed '1,/又要一回/d' "$log" | tr '\n' '|')"
        [ "$after" = "new，早答应的问走不走，走|早答应的说了走|慢 一：held.txt「new」|二：held.txt「new」|三：held.txt「new」|慢 用户：held.txt「new」|" ] &&
            ok "有一个不理人（${busy}），用户说结束它：别的只问一遍，照样重启" || bad "有一个不理人（${busy}），用户说结束它：${after}，$(printf '%s' "$tree" | tr '\n' '|' | cut -c1-300)"
        wait 2>/dev/null
    done
    # 早答应走的，等别人的时候用户又在里面写了字、它又开了一扇窗口：走以前再问它一遍，它改了主意就都留着。没动过的不问第二遍：
    # 用户点过「不存」的那个框不再弹（挪鼠标、按 Shift、松开键不算动过）
    for how in 写字 开窗 不动; do
        clean
        rm -rf "${work:?}/typing"
        mkdir -p "$work/typing" "$folder" && printf old >"$folder/held.txt"
        case $how in 写字) after="0 0" ;; 开窗) after="0 0 1" ;; *) after="1 1" ;; esac
        # shellcheck disable=SC2086 # 几个参数
        KEAINIE_BASE_STAGE="$work/typing" user window.exe edit 早答应的 $after 2>/dev/null &
        seen 早答应的开着
        user window.exe work 想一会儿的 1 3 0 2>/dev/null &
        seen 想一会儿的开着
        run 60 restart.exe leave >/dev/null 2>&1 &
        seen '早答应的没改过\|早答应的问存不存'
        sleep 1
        [ $how = 写字 ] && printf 'click 60 60\nkey 41\n' >>"$work/typing/in"
        [ $how = 不动 ] && printf 'move 60 60\nkey 10\nkey 41 up\n' >>"$work/typing/in"
        if [ $how = 不动 ]; then
            seen 用户 400
            quiet
            after="$(cat "$folder/held.txt")，$(grep 早答应的 "$log" | tail -n +2 | tr '\n' '|')"
            [ "$after" = "new，早答应的问存不存，用户点了不存|早答应的说了走|" ] && ok "早答应的（点过「不存」）没再动过：只问一遍，照样重启" || bad "早答应的没再动过：$after"
        else
            seen 早答应的说了
            sleep 1
            after="$(cat "$folder/held.txt")，还开着 $(mine | wc -l | tr -d ' ')，说了走的 $(grep -c 说了走 "$log")，$(grep 早答应的 "$log" | tail -n +3 | tr '\n' '|')"
            how=$([ $how = 写字 ] && echo 早答应的又写了字 || echo 早答应的又开了一扇窗口)
            [ "$after" = "old，还开着 3，说了走的 0，$how|早答应的说了不走了|早答应的问存不存，用户点了取消|早答应的说了不走了|" ] ||
                [ "$after" = "old，还开着 3，说了走的 0，$how|早答应的说了不走了|早答应的问存不存，用户点了取消|" ] &&
                ok "答应走以后，${how}：再问一遍，说不走就一个都不关，这回不重启" || bad "答应走以后，${how}：$after"
            drop
        fi
        wait
    done
    # 问的过程中新开的也要问到：答应走的启动器这时开了一个，另一个还在想。它答不走就都留着，答走就重启。慢的那个都答完了窗口才出来
    for how in "它开的 0" "慢出来的 0" "它开的 1"; do
        clean
        mkdir -p "$folder" && printf old >"$folder/held.txt"
        # shellcheck disable=SC2086 # 两个参数
        user window.exe work 启动器 1 0 0 $how 2>/dev/null &
        seen 启动器开着
        user window.exe work 想一会儿的 1 2 0 2>/dev/null &
        seen 想一会儿的开着
        run 60 restart.exe leave >/dev/null 2>&1 &
        if [ "${how#* }" = 0 ]; then
            seen 启动器说了
            sleep 1
            after="$(cat "$folder/held.txt")，还开着 $(mine | wc -l | tr -d ' ')，$(tail -2 "$log" | tr '\n' '|')"
            [[ $after == "old，还开着 4，"* ]] && grep -q "${how% *}问走不走，不走" "$log" && ! grep -q '说了走' "$log" && ok "问的过程中新开的（${how% *}）答不走：问到它了，一个都没关，这回不重启" || bad "问的过程中新开的（${how% *}）答不走：$after"
            drop
        else
            seen 用户
            quiet
            # 三个都答了才有人走
            after="$(cat "$folder/held.txt")，$(sed '1,/又要一回/d' "$log" | grep -Eo '(问走不走，走|说了走|^慢 一.*)$' | head -7 | tr '\n' '|')"
            [ "$after" = "new，问走不走，走|问走不走，走|问走不走，走|说了走|说了走|说了走|慢 一：held.txt「new」|" ] && ok "问的过程中新开的答走：问过它再重启" || bad "问的过程中新开的答走：$after"
        fi
        wait
    done
    # 在外面等满时限才放进来的，也一样
    clean
    mkdir -p "$folder" && printf old >"$folder/held.txt"
    user window.exe work 想一会儿的 1 4 0 2>/dev/null &
    seen 想一会儿的开着
    run 60 restart.exe leave >/dev/null 2>&1 &
    seen 要重启
    KEAINIE_BASE_LOG_ON_LIMIT=1 user window.exe work 等不及的 0 0 0 2>/dev/null &
    seen 想一会儿的说了
    sleep 1
    after="$(cat "$folder/held.txt")，还开着 $(mine | wc -l | tr -d ' ')，$(tail -2 "$log" | tr '\n' '|')"
    [ "$after" = "old，还开着 3，想一会儿的问走不走，走|想一会儿的说了不走了|" ] && grep -q 等不及的问走不走，不走 "$log" && ok "等满时限才进来的答不走：问到它了，一个都没关，这回不重启" || bad "等满时限才进来的答不走：$after"
    drop
    # 有一个看门狗，叫它结束以后走掉一个再开一个：不跟着它没完没了，开着的每一个又都问过
    clean
    mkdir -p "$folder" && printf old >"$folder/held.txt"
    user window.exe watch &
    seen 开着
    user window.exe work 想一会儿的 1 2 0 2>/dev/null &
    seen 想一会儿的开着
    run 60 restart.exe leave >/dev/null 2>&1
    seen 用户
    wait
    quiet
    how=$(grep -c 走掉的开着 "$log")
    after="$(cat "$folder/held.txt")，问过 $(grep -c 走掉的问走不走 "$log")"
    [ "$after" = "new，问过 $how" ] && [ "$how" -ge 8 ] && [ "$how" -lt 40 ] && ok "有看门狗走掉一个再开一个：开出来的 $how 个都问过，照样重启" || bad "有看门狗走掉一个再开一个：${after}，开了 ${how}，$(tail -3 "$log" | tr '\n' '|')"
    # 开的正是要换的那个：位数换了，四个一起开
    for how in 1 2 3; do
        clean
        mkdir -p "$folder" && cp "$make/older.exe" "$folder/app.exe" && cp "$make/newer.exe" "$folder/new.tmp"
        run 60 "$folder/app.exe" far 'C:\捏捏重启\new.tmp' 60 >/dev/null 2>&1
        quiet
        for p in 1 2 3 4; do (cd "$make" && timeout 60 "$base" --ntdll-start "$ntdll" "$folder/app.exe" which </dev/null >"$work/which.$p" 2>&1) & done
        wait
        after=$(cat "$work"/which.? | tr -d '\r' | sort | uniq -c | tr -s ' ' | tr '\n' ' ')
        [ "$after" = " 4 新 " ] || break
    done
    [ "$after" = " 4 新 " ] && ok "要换的程序 32 位换成 64 位，四个一起开（三回）：都是新的" || bad "要换的程序四个一起开：第 $how 回 $after"
    # 换到一半被杀，它的名字正空着；再开它：先换完
    tries=0
    while [ $tries -lt 30 ]; do
        tries=$((tries + 1))
        clean
        mkdir -p "$folder" && cp "$make/older.exe" "$folder/app.exe" && cp "$make/newer.exe" "$folder/new.tmp"
        run 60 "$folder/app.exe" far 'C:\捏捏重启\new.tmp' 60 >/dev/null 2>&1
        quiet
        (cd "$make" && exec "$base" --ntdll-start "$ntdll" restart.exe) </dev/null >/dev/null 2>&1 &
        p=$!
        for _ in $(seq 500); do [ -e "$folder/app.exe" ] || break; kill -0 "$p" 2>/dev/null || break; sleep 0.005; done
        halt KILL "$p"
        wait $p 2>/dev/null
        [ -e "$folder/app.exe" ] || break
    done
    [ -e "$folder/app.exe" ] && bad "没能杀在名字空着的时候" || {
        quiet
        after=$(run 60 "$folder/app.exe" which 2>&1 | tr -d '\r')
        [ "$after" = 新 ] && ok "换到一半被杀，程序的名字正空着：再开它，先换完再开" || bad "名字正空着时开它：$after"
    }
    # 名字上本来什么都没有，重启以后才有
    clean
    mkdir -p "$folder" && cp "$make/newer.exe" "$folder/new.tmp"
    run 60 restart.exe place 'C:\捏捏重启\new.tmp' 'C:\捏捏重启\新装的.exe' >/dev/null 2>&1
    quiet
    after=$(run 60 "$folder/新装的.exe" which 2>&1 | tr -d '\r')
    [ "$after" = 新 ] && ok "重启以后才有的程序：直接开得了" || bad "重启以后才有的程序：$after"
    # 换掉的里面有登记种子，从头再来时得另开一个底座进程重建：它不能停在门外，门正是等着它的那个关着的
    clean
    run 60 restart.exe place "Z:$(printf '%s' "$state/runtime-registry.seed" | tr / '\\')" 'C:\捏捏重启的种子' >/dev/null 2>&1
    quiet
    after=$(date +%s)
    user restart.exe mark 用户开的
    after=$(($(date +%s) - after))
    [ -s "$c/捏捏重启的种子" ] && [ -s "$state/runtime-registry.seed" ] && [ $after -lt 20 ] && [ ! -s "$work/user.err" ] &&
        ok "从头再来时要重建登记种子：不互相等" || bad "从头再来时要重建登记种子：等了 $after 秒，$(head -c 300 "$work/user.err") $(ls "$c" | tr '\n' ' ')"
    rm -f "$c/捏捏重启的种子"
    # 照单子做的那个被杀了，在等的里头有一个被停住（Ctrl-Z）：没停的接着做完再放人，不能等它，也不能做到一半就进来
    for how in 2 5; do
        clean
        run 60 restart.exe list 800 >/dev/null 2>&1
        quiet
        started=()
        for p in $(seq $how); do
            (cd "$make" && exec "$base" --ntdll-start "$ntdll" restart.exe check 800 </dev/null >"$work/stop.$p" 2>/dev/null) &
            started+=($!)
        done
        # 只在刚开起来的这几个里认拿着单子的那个。
        p=
        for _ in $(seq 300); do
            for candidate in "${started[@]}"; do
                if lsof -a -p "$candidate" "$state/reboot.todo" >/dev/null 2>&1; then p=$candidate; break 2; fi
            done
            sleep 0.01
        done
        sleep 0.3
        tries=0
        if [ -z "$p" ]; then bad "没认出拿着单子的进程"; drop; continue; fi
        for halted in "${started[@]}"; do [ "$halted" != "$p" ] && halt STOP "$halted" && break; done
        halt KILL "$p" && [ -s "$state/reboot.todo" ] || tries=没停在半路
        run 40 restart.exe check 800 >"$work/stop.0" 2>/dev/null
        for _ in $(seq 100); do [ "$(mine | wc -l)" -le 1 ] && break; sleep 0.1; done
        [ "$(mine | tr -d ' \n')" = "$halted" ] || tries="还有 $(mine | wc -l | tr -d ' ') 个没开起来"
        halt CONT "$halted"
        wait 2>/dev/null
        after=$(cat "$work"/stop.? | tr -d '\r' | sort | uniq -c | tr -s ' ' | tr '\n' '|')
        [ "$after/$tries" = " ${how} 不对的 0 个，单子空了|/0" ] &&
            ok "照单子做到一半被杀，${how} 个里在等的一个被停住：没停的接着做完，都开得了" || bad "照单子做到一半被杀，${how} 个里停住一个：$after $tries"
        rm -f "$work"/stop.?
    done
    # 几个安装包同时登记：答了成功的一笔不丢。先登记删旧的、再登记把新的挪过去，丢了后一笔，那个 dll 重启以后就没了
    clean
    how=$(run 60 register64.exe race 200 register64.exe register32.exe | tr -d '\r')
    quiet
    after=$(run 60 register64.exe look 2 200 2>/dev/null | tr -d '\r')
    [ "$how/$after" = "单子上 800 笔，答失败 0 笔，一共 800 笔/新的 400，旧的 0，没了 0" ] &&
        ok "两个进程同时登记（一个 32 位）各二百个：一笔不丢，重启以后都是新的" || bad "两个进程同时登记：$how/$after"
    quiet
    for _ in 1 2 3; do
        rm -rf "${c:?}/捏捏登记"
        how=$(run 60 register64.exe race 5 register{64,32,64,32,64,32,64,32}.exe | tr -d '\r' | tail -1)
        quiet
        after=$(run 60 register64.exe look 8 5 2>/dev/null | tr -d '\r')
        quiet
        [ "$(printf '%s' "$how" | tr -dc '0-9 ' | awk '{ print $1 + $2 - $3 }')/$after" = "0/新的 40，旧的 0，没了 0" ] || break
    done
    [ "$after" = "新的 40，旧的 0，没了 0" ] && ok "八个进程同时登记（三回）：答了成功的都在单子上" || bad "八个进程同时登记：$how/$after"
    # 正登记着的那个被杀了：后来的等到它没了接着登记，不能一直等，也不能不等
    (cd "$make" && exec "$base" --ntdll-start "$ntdll" register64.exe hold 30) </dev/null >"$work/hold.txt" 2>&1 &
    holder=$!
    for _ in $(seq 100); do grep -q 拿着 "$work/hold.txt" && break; sleep 0.05; done
    (sleep 1.5; halt KILL "$holder") &
    how=$(date +%s)
    run 60 register32.exe one 9 1 >/dev/null 2>&1
    after="$? $(($(date +%s) - how))"
    wait
    case $after in "0 1" | "0 2" | "0 3") ok "正登记着的那个被杀了：后来的接着登记" ;; *) bad "正登记着的那个被杀了：退出码、秒数 ${after}，$(tr -d '\r' <"$work/hold.txt")" ;; esac
    quiet
    rm -rf "${c:?}/捏捏登记"
    # 程序要重启，重来的那个一回来登记种子就没了：另开来重建的那个不能因为正在重启就不进来
    clean
    user window.exe work 想一会儿的 1 3 0 2>/dev/null &
    seen 想一会儿的开着
    run 60 restart.exe leave >/dev/null 2>&1 &
    seen 要重启
    sleep 1.5 # 问到它时它先开一个帮手，等帮手跑完
    rm -f "$state/runtime-registry.seed"
    after=$(date +%s)
    seen 用户 400
    after=$(($(date +%s) - after))
    [ -s "$state/runtime-registry.seed" ] && [ $after -lt 15 ] && [ "$(tail -1 "$log")" = "慢 用户：held.txt「new」" ] &&
        ok "重启的时候要重建登记种子：不互相等" || bad "重启的时候要重建登记种子：等了 $after 秒，$(tr '\n' '|' <"$log")"
    halt_all KILL
    wait 2>/dev/null
    # 以前的版本登记的没有记号：不照做，单子留在旁边，说一声
    clean
    mkdir -p "$folder" && cp "$make/older.exe" "$folder/app.exe" && cp "$make/newer.exe" "$folder/new.tmp"
    run 60 "$folder/app.exe" swap 'C:\捏捏重启\new.tmp' >/dev/null 2>&1
    quiet
    rm -f "$state/reboot.drives"
    after=$(for _ in 1 2; do user "$folder/app.exe" which; run 60 "$folder/app.exe" which 2>/dev/null | tr -d '\r'; done | tr '\n' ' ')
    [ "$after" = "旧 旧 " ] && [ "$(cat "$state/reboot.old" 2>/dev/null)" = '\??\C:\捏捏重启\new.tmp
!\??\C:\捏捏重启\app.exe' ] && [ "$(grep -c 'reboot.old' "$work/user.err")" = 1 ] &&
        ok "以前的版本登记的单子：不照做，留在旁边，说一声" || bad "以前的版本登记的单子：$after $(cat "$state/reboot.old" 2>&1 | tr '\n' '|') $(head -c 300 "$work/user.err")"
    clean
}

for part in nsis msi sfx inno old restart steps; do want $part && ${part}_part; done
quiet && ok "没留下进程" || bad "留下的进程：$(mine | tr '\n' ' ')"
[ -n "$shots" ] && say "截图在 $shots"
say "安装包 $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
