#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M10「安装包装得上、32 位程序开得了」里安装包那一份的验收：自己做一个安装包，像人一样一页页点着装、开、卸，
# 再和真 Windows 2025 上同一个包的样子逐行比，答「安装包 n / n」，全过答 0。
#
#   tools/milestones/M10-install.sh <keainie-base> <ntdll.dll> <材料夹> [截图放哪]
#
# 只跑几样：M10_ONLY="msi inno"（nsis、msi、sfx、inno、old），平常全跑。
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
if [ ! -f "$nsis/makensis.exe" ]; then
    fetch nsis.zip "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip" ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8
    bsdtar xf "$things/nsis.zip" -C "$things" && rm "$things/nsis.zip" || exit 2
fi
if [ ! -f "$sdk/bin/7zSD.sfx" ]; then
    fetch lzma-sdk.7z https://github.com/ip7z/7zip/releases/download/26.06/lzma2606.7z 1d9da340870b12712e9068be178a4436fbad785486b62aed6e2aa88ea1e3bb65
    mkdir -p "$sdk" && bsdtar xf "$things/lzma-sdk.7z" -C "$sdk" && rm "$things/lzma-sdk.7z" || exit 2
fi
fetch "${inno##*/}" "https://github.com/sabrogden/Ditto/releases/download/3.25.113.0/${inno##*/}" fc354f1e9b9d2984099d4da93b4c569866dfe9bf1f590c1313e85e07f41224d3
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
good=0 all=0
want() { case " ${M10_ONLY:-nsis msi sfx inno old} " in *" $1 "*) return 0 ;; esac; return 1; }
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
# 底座抄一份进临时文件夹再开：自己开的（连同它们开的，安装程序会开别的进程自己先退，照父子关系找不全）都认得出
mkdir -p "$work/bin" && cp "$base" "$work/bin/" || exit 2
for file in "$(dirname "$base")"/*.dylib "$(dirname "$base")"/*.so; do [ -f "$file" ] && cp "$file" "$work/bin/"; done
base=$work/bin/$(basename "$base")
mine() { ps -axo pid=,comm= | awk -v b="$base" '{ p = $1; sub(/^ *[0-9]+ /, "") } $0 == b { print p }'; }
finish() {
    local p
    for p in $(mine); do kill "$p" 2>/dev/null; done
    sleep 0.3
    for p in $(mine); do kill -9 "$p" 2>/dev/null; done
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
    (cd "$make" && run 300 "keep$bits.exe" "volume=$(windows_path "$things/volume")" "links=$(windows_path "$things/links")") >"$work/keep$bits.txt" 2>"$work/keep$bits.err"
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

for part in nsis msi sfx inno old; do want $part && ${part}_part; done
quiet && ok "没留下进程" || bad "留下的进程：$(mine | tr '\n' ' ')"
[ -n "$shots" ] && say "截图在 $shots"
say "安装包 $good / ${all}（$SECONDS 秒）"
[ "$good" = "$all" ]
