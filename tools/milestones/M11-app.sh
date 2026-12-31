#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M11「从 Keainie.app 里双击安装包、装完点图标就开，全程走底座」的验收：开真窗口，每一步拿截图和文件两样证。
# 答「M11 n / n」，全过答 0。
#
#   KEAINIE_BUNDLE_ID=io.github.lexzeon.keainie.m11 CARGO_TARGET_DIR=<编译夹> scripts/build-app.sh
#   tools/milestones/M11-app.sh <编译夹>/Keainie.app <底座的运行时文件夹> <材料夹> [截图放哪]
#
# 只跑几样：M11_ONLY="exe icon"（exe、icon、again、uninstall、msi、big、setup、broken、stop、others、speed），平常全跑；后面的要前面装好的，会先装。
#   开真窗口，没人用电脑时才开始，有人来就停、收干净（idle.sh）。hold 不开窗口、停在那里不走，试半路被停掉时收不收得干净。
#   big 要 M11_BIG 给几个绿色版软件的 exe（一行一个，比如 VS Code 的 Code.exe、vlc.exe、firefox.exe），不给就跳过，
#   要先装别的东西的后面写 |文件夹（放进 Program Files，比如解开的 dotnet）；M11_SETTLE 是过几秒再看一眼（平常 12）；
#   setup 要 M11_SETUP 给安装程序，一行一个：安装程序|装好后图标叫什么|它的 exe|按几下回车到装完那一页|窗口里要认得出的字（可以不写；许可页要人点头，有许可页的别给），
#   双击装好、点图标开、截最大的那扇窗口；头一回开自己要更新的（Steam）另给 M11_FIRST 秒等它（平常 60）。不给就跳过；
#   speed 要 M11_WINE 给默认运行时的文件夹（旁边的 components 也用），照抄一份来并排量，不给就只量底座的。
#
# 材料夹里要 7-Zip 26.06 的两个安装包、PuTTY 0.85 的 msi，没有的从官方网站下（一共 8 MB，核对 sha256），留着下回用，不进仓库。
# 不碰用户的东西：App 是另编的一份、换了包 ID、能打开的文件排在最后；环境、图标都在 /Users/Shared 里一个临时的文件夹
#（系统不让临时文件夹里的 App 打开文件），卸载时进了废纸篓的照 inode 认出来拿回来，跑完整个删掉。窗口优先开在副屏（KEAINIE_BASE_SHOW_ON=1），键鼠是进程自己造的，不动真的。
# 有「同意」许可的页一概不点，停在那一页说出来。
set -u
[ $# -ge 3 ] || { sed -n 3,18p "$0"; exit 2; }
# 没人在用电脑时才开窗口；hold 不开窗口，不用等
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || [ "${M11_ONLY:-}" = hold ] ||
    exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
here=$(cd "$(dirname "$0")" && pwd)
app=$(cd "$1" && pwd) runtime=$(cd "$2" && pwd)
mkdir -p "$3" && things=$(cd "$3" && pwd) || exit 2
shots=${4:-$things/shots}
mkdir -p "$shots" && shots=$(cd "$shots" && pwd) || exit 2
only=${M11_ONLY:-exe icon again uninstall msi big setup broken stop speed others}
wants() { case " $only " in *" $1 "*) ;; *) return 1 ;; esac; }
good=0 all=0
say() { printf '%s\n' "$*"; }
# 判一条：check <说什么> <命令…>
check() {
    local what=$1
    shift
    all=$((all + 1))
    if "$@" >/dev/null 2>&1; then good=$((good + 1)); say "  过  $what"; else say "  不过  $what"; fi
}
id=$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist") || exit 2
[ "$id" != io.github.lexzeon.keainie ] || { say "这是平常的 Keainie.app：设 KEAINIE_BUNDLE_ID 另编一份"; exit 2; }

fetch() { # sha256 网址
    local file=$things/${2##*/}
    if [ "$(shasum -a 256 "$file" 2>/dev/null | cut -d' ' -f1)" != "$1" ]; then
        curl -fsSL -o "$file" "$2" || exit 2
        [ "$(shasum -a 256 "$file" | cut -d' ' -f1)" = "$1" ] || { say "${2##*/} 的 sha256 对不上"; exit 2; }
    fi
}
zip=https://github.com/ip7z/7zip/releases/download/26.06
fetch 9b697f65ecc2d9b0152f5ee96d72dde522a7827690349d9307935dacf40f42ec $zip/7z2606-x64.exe
fetch 6dc822569e777d9a3ecd5ffcbc22b55600af87e6c5d9810a64e8566cf5a4af9f $zip/7z2606-x64.msi
putty='putty-64bit-0.85-installer.msi'
fetch 2213ebacf962b709411d654a40087508a694756bc4e41c5a1c24ad86596b2511 https://the.earth.li/~sgtatham/putty/0.85/w64/$putty

work=$(mktemp -d /Users/Shared/keainie-m11.XXXXXX) || exit 2
# 用户原有的东西是什么样：装着的 App、图标按内容，环境、运行时按每个文件的大小和改动时间
real=$HOME
snapshot() {
    python3 -I - "$real" <<'PY'
import hashlib, os, sys
home = sys.argv[1]
def walk(top, content):
    for folder, folders, files in os.walk(top):
        folders.sort()
        for name in sorted(files) + [f for f in folders if os.path.islink(os.path.join(folder, f))]:
            path = os.path.join(folder, name)
            try:
                s = os.lstat(path)
                said = f"{s.st_size} {s.st_mtime_ns}"
                if content and os.path.isfile(path) and not os.path.islink(path):
                    said = hashlib.sha256(open(path, "rb").read()).hexdigest()
            except OSError as e:
                said = str(e.errno)
            print(path, said, sep="\t")
for top in ["/Applications/Keainie.app", home + "/Applications/Keainie", home + "/Applications/Keainie.app"]:
    walk(top, True)
for top in ["envs", "runtimes"]:
    walk(f"{home}/.keainie/{top}", False)
settings = home + "/.keainie/settings.json"
print(settings, open(settings).read() if os.path.exists(settings) else "-")
PY
}
snapshot >"$work/before.txt"

disk=$work/disk
base=$disk/keainie/runtimes/keainie-base-m11/bin/keainie-base
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
# 从这个文件夹里开起来的：Keainie、底座的程序（连程序坞里的壳）、默认运行时的
ours() { pgrep -f "^$disk/"; }
finish() {
    trap '' INT TERM
    # 都是用完就删的环境，不用等谁存盘：先让窗口都没了，再收别的。半路被停掉的时候，停的那边只等两秒
    local left
    left=$(ours)
    # shellcheck disable=SC2086 # 一个个进程号
    [ -z "$left" ] || kill -9 $left 2>/dev/null
    # Wine 的程序，命令行里是 Windows 的路径，认不出来：按环境停
    for prefix in "$disk"/keainie/envs/*/prefix; do
        [ -f "$prefix/system.reg" ] || continue
        WINEPREFIX=$prefix "$(find "$disk"/keainie/runtimes/keainie-wine-* -name wineserver -type f | head -1)" -k >/dev/null 2>&1
    done
    # 往系统登记过的撤掉，一次说完。从废纸篓拿回来的，系统有时跟着它改了路径
    local apps=()
    for one in "$app" "$disk"/home*/Applications/Keainie/*.app "$disk"/trashed-* "$disk"/keainie/envs/*/prefix/dock-1/*/*.app; do
        [ -d "$one" ] && apps+=("$one")
    done
    [ ${#apps[@]} = 0 ] || "$lsregister" -u "${apps[@]}" >/dev/null 2>&1
    # 刚才那一下以后又冒出来的（安装程序开的下一个）
    left=$(ours)
    # shellcheck disable=SC2086
    [ -z "$left" ] || kill -9 $left 2>/dev/null
    # 有没过的：每个程序的日志留下来查
    [ "$good" = "$all" ] || cp -R "$disk/keainie/logs" "$shots/" 2>/dev/null
    # 开门时里面的文件夹有改成只读的
    chmod -R u+w "$work" 2>/dev/null
    # 半路被停掉的，删文件夹交给后台：停的那边过两秒就不客气了，窗口和登记这时候都已经收好
    if [ -n "$stopped" ]; then
        rm -rf "${work:?}" >/dev/null 2>&1 &
    else
        rm -rf "${work:?}"
    fi
}
stopped=
trap finish EXIT
trap 'stopped=1; exit 143' INT TERM
mkdir -p "$disk/home" "$disk/keainie/runtimes/keainie-base-m11" "$disk/包"
cp -Rc "$app" "$disk/Keainie.app" && app=$disk/Keainie.app
cp -Rc "$runtime/bin" "$runtime/lib" "$runtime/share" "$disk/keainie/runtimes/keainie-base-m11/"
printf '{ "id": "keainie-base-m11", "kind": "base", "version": "dev", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' \
    >"$disk/keainie/runtimes/keainie-base-m11/keainie-runtime.json"
cp "$things"/7z2606-x64.exe "$things"/7z2606-x64.msi "$things/$putty" "$disk/包/"
xcrun swiftc -swift-version 5 -o "$work/dock" "$here/app/dock.swift" || exit 2

export HOME=$disk/home KEAINIE_HOME=$disk/keainie KEAINIE_BASE_SHOW_ON=1 KEAINIE_LANGUAGE=zh-Hans
keainie=$app/Contents/Helpers/keainie
now() { python3 -I -c 'import time; print(time.time())'; }
# 下面点的地方都按一倍屏写；底座收的是 Windows 的像素，两倍屏上（ADR 0331）要乘上倍数，不然点在空白处。每份只乘一回
scale=$("$work/dock" scale)
larger() {
    local file
    for file in "$@"; do
        [ -n "$file" ] && [ "$scale" -gt 1 ] && ! grep -q '^zero$' "$file" || continue
        awk -v k="$scale" 'BEGIN { print "zero" } $1 == "click" { $2 *= k; $3 *= k } 1' "$file" >"$file.new" && mv "$file.new" "$file"
    done
}
# 从系统的入口开：open_with <哪个 App> <Keainie 窗口里点什么的脚本> <Windows 窗口里点什么的脚本> <子进程的> [文件]
open_with() {
    local what=$1 script=$2 input=$3 child=$4
    shift 4
    larger "$input" "$child"
    /usr/bin/open -n -a "$what" --env "HOME=$HOME" --env "KEAINIE_HOME=$KEAINIE_HOME" --env KEAINIE_BASE_SHOW_ON=1 \
        --env KEAINIE_LANGUAGE=zh-Hans --env "KEAINIE_APP_SCRIPT=$script" --env "KEAINIE_BASE_FAKE_INPUT=$input" \
        --env "KEAINIE_BASE_FAKE_INPUT_CHILD=$child" "$@"
}
# 等到 <命令…> 成立，最多 <秒>
wait_for() {
    local most=$1
    shift
    for _ in $(seq $((most * 10))); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    return 1
}
scripted() { grep -q '^done$' "$1.log"; }
clicked() { scripted "$1" && ! grep -q '^no' "$1.log"; }
# 最后一件是 quit 的，退出了就写不了 done：看点到了它没有
left() { grep -q '^ok.quit$' "$1.log" && ! grep -q '^no' "$1.log"; }
# 环境里的都停掉，Keainie 跟着退
stop_all() {
    local one
    for one in "$disk"/keainie/envs/*/prefix; do KEAINIE_BASE_HOME=$one "$base" --stop 5 >/dev/null 2>&1; done
    wait_for 20 closed
}
closed() { ! pgrep -f "^$app/Contents/MacOS/Keainie"; }
pictures() {
    for f in "$shots"/*.bmp; do
        [ -f "$f" ] && sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"
    done
}
# 环境里开着的 <程序名.exe>：Mac 的进程号
running() { KEAINIE_BASE_HOME=$1 "$base" --list | grep -iF "\\$2" | head -1 | cut -f1; }
icons=$HOME/Applications/Keainie
manager="$icons/7-Zip File Manager.app"
# 系统的登记里还有没有 <路径> 里的
# shellcheck disable=SC2329 # check 叫的
registered() { "$lsregister" -dump | grep -qF "$1"; }
since() { python3 -I -c "import os, sys; print(round((os.stat(sys.argv[1]).st_birthtime - float(sys.argv[2])) * 1000))" "$1" "$2"; }

say "M11 从 App 里装、开、卸（$(date '+%F %T')）"
"$keainie" runtime use keainie-base-m11 >/dev/null || exit 2
check "选得上底座" test "$("$keainie" runtime use --json | plutil -extract runtime raw -)" = keainie-base-m11

# ① 双击安装包，头一回按 Esc 取消；再双击，点着装完；② 图标
cancel_exe() {
    printf 'mark %s/setup.mark\nwait 1500\nkey 35 down\nkey 35 up\n' "$work" >"$work/setup.txt"
    local start
    start=$(now)
    printf 'until 没有装完\nshot %s/1-cancelled.png\npress 关闭\n' "$shots" >"$work/app0.txt"
    open_with "$app" "$work/app0.txt" "$work/setup.txt" "" "$disk/包/7z2606-x64.exe"
    wait_for 60 test -e "$work/setup.mark" &&
        say "  双击到安装窗口出来 $(since "$work/setup.mark" "$start") 毫秒（头一回，连建环境）"
    wait_for 30 closed
}
install_exe() {
    rm -f "${work:?}/setup.mark"
    printf 'until 装好了\nshot %s/1-installed.png\npress 好\n' "$shots" >"$work/app1.txt"
    printf 'mark %s/setup.mark\nwait 1500\nshot %s/1-setup.bmp last\nclick 131 156\nwait 4000\nshot %s/1-done.bmp last\nclick 131 156\n' \
        "$work" "$shots" "$shots" >"$work/setup.txt"
    local start
    start=$(now)
    open_with "$app" "$work/app1.txt" "$work/setup.txt" "" "$disk/包/7z2606-x64.exe"
    wait_for 60 test -e "$work/setup.mark" &&
        say "  双击到安装窗口出来 $(since "$work/setup.mark" "$start") 毫秒（环境已经有了）"
    wait_for 60 scripted "$work/app1.txt"
    wait_for 10 closed
}
if wants exe || wants icon || wants again || wants uninstall; then
    say "① 双击 7-Zip 的安装包（exe），头一回取消，再来一回"
    cancel_exe
    check "取消了：说没有装完，点「关闭」就退" clicked "$work/app0.txt"
    check "什么都没装，没有图标" test -z "$(find "$disk"/keainie/envs/*/prefix/drive_c -iname "7zFM.exe" 2>/dev/null; ls "$icons" 2>/dev/null)"
    install_exe
    env=$(plutil -extract KeainieEnv raw "$manager/Contents/Info.plist" 2>/dev/null)
    [ -n "$env" ] || env=没建成
    prefix=$disk/keainie/envs/$env/prefix
    check "在 Keainie 的窗口里点到了最后，说装好了" clicked "$work/app1.txt"
    check "装完 Keainie 自己退了" closed
    check "7zFM.exe 装下了" test -f "$prefix/drive_c/Program Files/7-Zip/7zFM.exe"
    check "用的是底座" test -f "$prefix/runtime-registry.seed"
    say "② 图标"
    check "只有一个图标，名字照开始菜单的" test "$(ls "$icons")" = "7-Zip File Manager.app"
    check "有自己的图标" test -s "$manager/Contents/Resources/icon.icns"
    check "程序坞的壳先备好了，头一回点不用等" test -n "$(find "$prefix/dock-1" -path '*/7-Zip File Manager.app/Contents/MacOS/*' -type f)"
    check "系统登记了它" registered "$manager"
    sips -s format png "$manager/Contents/Resources/icon.icns" --out "$shots/2-icon.png" >/dev/null 2>&1
fi

# 从图标开，等窗口出来：launch <Windows 窗口里点什么> <子进程的> [哪个图标] [它的 exe]；进程号放在 pid
launch() {
    rm -f "${work:?}"/window.mark
    local start
    start=$(now)
    open_with "${3:-$manager}" "" "$1" "$2"
    wait_for 30 test -e "$work/window.mark" || return 1
    took=$(since "$work/window.mark" "$start")
    pid=$(running "$prefix" "${4:-7zFM.exe}")
}
in_dock() { "$work/dock" "$pid" "$1" >"$work/dock.txt"; grep -q "^${2:-7-Zip File Manager}"$'\t.*\ttrue$' "$work/dock.txt"; }
took=- pid=0

if wants icon; then
    say "③ 点图标开，压一个文件再解开"
    # 工具栏的图标不跟着倍数放大（真 Windows 上也这样），两倍屏上头一行文件靠上一些
    row=106 && [ "$scale" -gt 1 ] && row=86
    mkdir -p "$prefix/drive_c/m11"
    head -c 300000 /dev/urandom >"$prefix/drive_c/m11/数据 1.bin"
    # 7-Zip 自己记着上回看的文件夹，这里先替它写好
    "$keainie" run "$env" reg add 'HKCU\Software\7-Zip\FM' /v PanelPath0 /d 'C:\m11\' /f >/dev/null
    printf 'mark %s/window.mark\nwait 1500\nshot %s/3-open.bmp\nclick 30 %s\nwait 500\nclick 22 22\n' "$work" "$shots" "$row" >"$work/add.txt"
    printf 'wait 2000\nshot %s/3-add.bmp last\nkey 24 down\nkey 24 up\n' "$shots" >"$work/add-child.txt"
    check "窗口出来了" launch "$work/add.txt" "$work/add-child.txt"
    say "  点图标到窗口出来 $took 毫秒（头一回）"
    check "程序坞里是它自己的名字" in_dock "$shots/3-dock.png"
    say "  程序坞里叫：$(cat "$work/dock.txt")"
    archive="$prefix/drive_c/m11/数据 1.7z"
    wait_for 30 test -s "$archive"
    sleep 1
    mkdir -p "$disk/out"
    tar -xf "$archive" -C "$disk/out"
    check "压出来的 7z，Mac 自带的 tar 解开逐字节一样" cmp "$disk/out/数据 1.bin" "$prefix/drive_c/m11/数据 1.bin"
    KEAINIE_BASE_HOME=$prefix "$base" --stop 5
    mv "$prefix/drive_c/m11/数据 1.bin" "$disk/原来的.bin"
    printf 'mark %s/window.mark\nwait 1500\nclick 30 %s\nwait 500\nclick 67 22\n' "$work" "$row" >"$work/extract.txt"
    # 问解到哪里的是另一个程序 7zG；按回车就是 OK
    printf 'wait 2000\nshot %s/3-extract.bmp last\nkey 24 down\nkey 24 up\n' "$shots" >"$work/extract-child.txt"
    check "再开一回" launch "$work/extract.txt" "$work/extract-child.txt"
    say "  点图标到窗口出来 $took 毫秒"
    whole() { find "$prefix/drive_c/m11" -name '数据 1.bin' -exec cmp {} "$disk/原来的.bin" \; -print | grep -q bin; }
    wait_for 30 whole
    check "它自己解开，逐字节一样" whole
    KEAINIE_BASE_HOME=$prefix "$base" --stop 5
fi

if wants again; then
    say "④ 退掉 App 再开，图标还在"
    printf 'press 已装的程序…\nuntil 7-Zip File Manager\nwait 500\nshot %s/4-list.png\nquit\n' "$shots" >"$work/list.txt"
    open_with "$app" "$work/list.txt" "" ""
    wait_for 30 left "$work/list.txt"
    check "「已装的程序」里有它" left "$work/list.txt"
    wait_for 10 closed
    printf 'mark %s/window.mark\nwait 1000\nshot %s/4-open.bmp\n' "$work" "$shots" >"$work/open.txt"
    check "图标还开得了" launch "$work/open.txt" ""
    say "  点图标到窗口出来 $took 毫秒"
    wait_for 10 test -s "$shots/4-open.bmp"
    KEAINIE_BASE_HOME=$prefix "$base" --stop 5
fi

# 刚进废纸篓的 <inode> 拿回来，放到自己的文件夹里（同一个盘里移动，inode 不变）
take_back() {
    find "$real/.Trash" -maxdepth 1 -inum "$1" -exec mv {} "$disk/trashed-$1" \; 2>/dev/null
    [ -e "$disk/trashed-$1" ]
}
if wants uninstall; then
    say "⑤ 从 App 里卸"
    inodes="$(stat -f %i "$disk/keainie/envs/$env") $(stat -f %i "$manager")"
    printf 'press 已装的程序…\nselect 7-Zip File Manager\npress 卸载…\nuntil 会整个移到废纸篓\nshot %s/5-ask.png\npress 卸载\nuntil 还没有装过程序\nshot %s/5-gone.png\nquit\n' \
        "$shots" "$shots" >"$work/remove.txt"
    open_with "$app" "$work/remove.txt" "" ""
    wait_for 60 left "$work/remove.txt"
    check "点完了" left "$work/remove.txt"
    for inode in $inodes; do take_back "$inode" || say "  没在废纸篓里找到 ${inode}，请自己看一眼"; done
    check "图标没了" test ! -e "$manager"
    check "环境没了，连里面装的" test ! -e "$disk/keainie/envs/$env"
    # 图标、程序坞里的壳都撤掉了：留着的话「打开方式」、聚焦搜索里有点不开的
    unregistered() { ! registered "$disk/keainie/envs/$env/" && ! registered "$manager"; }
    # 撤登记是系统自己排队做的，等几秒
    check "系统的登记里也没有了" wait_for 10 unregistered
    check "别处没留它的文件" test -z "$(find "$disk/keainie" "$disk/home" -iname '*7zFM*')"
fi

if wants msi; then
    say "① 双击 PuTTY 的安装包（msi）"
    printf 'until 装好了\nshot %s/1-msi-installed.png\npress 好\n' "$shots" >"$work/app2.txt"
    # 四页都点平常的那个按钮：下一步、下一步、安装、完成。最后一页勾着「看说明」，留着：它自己拿记事本开
    printf 'wait 2500\nshot %s/1-msi.bmp last\nclick 352 336\nwait 1500\nclick 352 336\nwait 1500\nshot %s/1-msi-features.bmp last\nclick 336 336\nwait 6000\nshot %s/1-msi-done.bmp last\nclick 352 336\n' \
        "$shots" "$shots" "$shots" >"$work/msi.txt"
    open_with "$app" "$work/app2.txt" "$work/msi.txt" "" "$disk/包/$putty"
    wait_for 90 scripted "$work/app2.txt"
    check "点到了最后，说装好了" clicked "$work/app2.txt"
    # shellcheck disable=SC2012 # 名字是 Keainie 自己起的
    check "三个图标，名字照开始菜单的" test "$(ls "$icons" | tr '\n' '|')" = "Pageant.app|PuTTY.app|PuTTYgen.app|"
    check "有自己的图标" test -s "$icons/PuTTY.app/Contents/Resources/icon.icns"
    env=$(plutil -extract KeainieEnv raw "$icons/PuTTY.app/Contents/Info.plist" 2>/dev/null)
    [ -n "$env" ] || env=没建成
    prefix=$disk/keainie/envs/$env/prefix
    readme() { [ -n "$(running "$prefix" notepad.exe)" ]; }
    check "它的说明拿记事本开着" wait_for 10 readme
    printf 'mark %s/window.mark\nwait 1000\nshot %s/3-putty.bmp\n' "$work" "$shots" >"$work/putty.txt"
    check "点图标开得了" launch "$work/putty.txt" "" "$icons/PuTTY.app" putty.exe
    say "  点图标到窗口出来 $took 毫秒（头一回）"
    check "程序坞里是它自己的名字" in_dock "$shots/3-putty-dock.png" PuTTY
    say "  程序坞里叫：$(cat "$work/dock.txt")"
    wait_for 10 test -s "$shots/3-putty.bmp"
    inodes="$(stat -f %i "$disk/keainie/envs/$env") $(for one in "$icons"/*.app; do stat -f %i "$one"; done)"
    printf 'press 已装的程序…\nselect PuTTY\npress 卸载…\nuntil PuTTYgen\nshot %s/5-msi-ask.png\npress 卸载\nuntil 还没有装过程序\nquit\n' "$shots" >"$work/remove2.txt"
    open_with "$app" "$work/remove2.txt" "" ""
    wait_for 60 left "$work/remove2.txt"
    check "开着的时候卸，也说了一起没的是哪几个" left "$work/remove2.txt"
    for inode in $inodes; do take_back "$inode" || say "  没在废纸篓里找到 ${inode}，请自己看一眼"; done
    # shellcheck disable=SC2016
    check "图标、环境都没了" sh -c 'for one; do [ ! -e "$one" ] || exit 1; done' - "$disk/keainie/envs/$env" "$icons"/{PuTTY,PuTTYgen,Pageant}.app
    stop_all
fi

if wants big || wants setup; then
    clang -O2 -o "$work/window-of" "$here/window-of.c" -framework CoreGraphics -framework CoreFoundation || exit 2
fi

if wants hold; then
    say "不开窗口，停在这里：试被停掉时收不收得干净"
    "$keainie" env create hold >/dev/null
    KEAINIE_BASE_HEADLESS=1 "$keainie" run hold notepad >/dev/null 2>&1 &
    # 停住的那种，说什么都不听
    KEAINIE_BASE_HEADLESS=1 "$keainie" run hold winver >/dev/null 2>&1 &
    wait_for 20 test "$(ours | wc -l)" -ge 2
    kill -STOP "$(ours | tail -1)"
    "$lsregister" -f "$app"
    say "  $work"
    say "  开着：$(ours | tr '\n' ' ')"
    while :; do sleep 0.2; done
fi

if wants big; then
    say "⑥ 大软件从 App 里开"
    while IFS='|' read -r exe needs; do
        [ -f "$exe" ] || continue
        name=$(basename "$exe" .exe)
        # 要先装别的东西的（HandBrake 要 .NET 桌面运行时）：先把那个文件夹放进 Program Files，软件也放进这个环境里再双击
        if [ -n "$needs" ]; then
            "$keainie" env create "$name" >/dev/null || exit 2
            c=$disk/keainie/envs/$name/prefix/drive_c
            cp -Rc "$needs" "$c/Program Files/" && cp -Rc "${exe%/*}" "$c/app" || exit 2
            exe=$c/app/${exe##*/}
        fi
        start=$(now)
        open_with "$app" "" "" "" "$exe"
        found=$("$work/dock" window "$disk" "$app" 60)
        check "$name 的窗口出来了" test -n "$found"
        say "  双击到有窗口 $(python3 -I -c 'import sys; print(round((float(sys.argv[2]) - float(sys.argv[1])) * 1000))' "$start" "${found#*	}" 2>/dev/null) 毫秒（头一回，连建环境）"
        said=$("$work/dock" "${found%%	*}" "$shots/6-$name-dock.png")
        say "  程序坞里叫：$(printf '%s' "$said" | cut -f1)"
        # shellcheck disable=SC2016
        check "$name 在程序坞里是它自己的名字" sh -c 'printf "%s" "$1" | grep -q windows && ! printf "%s" "$1" | grep -qi "^keainie-base"' - "$said"
        # 画面多半是显卡画的，底座自己的 shot 读不到：截它自己那扇窗口。一片空的只有一两种颜色
        painted() {
            read -r id _ < <("$work/window-of" "${found%%	*}")
            /usr/sbin/screencapture -x -o -l "$id" "$shots/6-$name.png" && sips -s format bmp "$shots/6-$name.png" --out "$work/one.bmp" &&
                python3 -I -c 'import sys; b = open(sys.argv[1], "rb").read()[138:]; sys.exit(len({b[i:i + 4] for i in range(0, len(b) - 4, 4)}) < 200)' "$work/one.bmp"
        }
        check "$name 画出来了" wait_for 30 painted
        # 头一扇可能是开头的图、也可能是报错的框（Inkscape 找不到自己的资料时也有窗口、也画得出来）：
        # 过一会儿照最大的那扇再截一张，名字像报错的、已经没了的都不算
        settled() {
            local pid=${found%%	*} title
            sleep "${M11_SETTLE:-12}"
            kill -0 "$pid" 2>/dev/null || pid=$("$work/dock" window "$disk" "$app" 5 | cut -f1)
            read -r id _ _ title < <("$work/window-of" "$pid" title) && say "  最后那扇窗口叫：$title" >&3
            [ "$id" -gt 0 ] && ! printf '%s' "$title" | grep -qiE '^(fatal )?(error|错误|warning|警告)|crash|出错|已停止' && [ "$title" != "$name.exe" ] &&
                /usr/sbin/screencapture -x -o -l "$id" "$shots/6-$name-later.png"
        }
        check "$name 开好了，不是报错的框" settled 3>&1
        stop_all
        # 有的头一回开就往开始菜单里放自己的快捷方式（火狐的隐私窗口），Keainie 照建图标，说一声装好了，等着人点「好」
        # shellcheck disable=SC2046 # 一个个进程号
        closed || kill $(pgrep -f "^$app/Contents/MacOS/Keainie") 2>/dev/null
    done <<<"${M11_BIG:-}"
fi

if wants setup; then
    say "⑥ 别的安装程序，从双击装到点图标开"
    # 自己的程序里最大的那扇窗口截成 <名>；一片空的（只有一两种颜色）不算
    biggest() {
        local pid
        pid=$("$work/dock" window "$disk" "$app" 2 | cut -f1) && [ -n "$pid" ] || return 1
        read -r id _ _ title < <("$work/window-of" "$pid" title)
        [ "${id:-0}" -gt 0 ] && /usr/sbin/screencapture -x -o -l "$id" "$shots/$1.png" && sips -s format bmp "$shots/$1.png" --out "$work/one.bmp" &&
            python3 -I -c 'import sys; b = open(sys.argv[1], "rb").read()[138:]; sys.exit(len({b[i:i + 4] for i in range(0, len(b) - 4, 4)}) < 200)' "$work/one.bmp" || return 1
        # 有颜色、会动的不一定画对了：Steam 的登录表单在子窗口里，画不出来的时候开头的转圈照样转。说得出该有什么字的就认字
        [ -z "${2:-}" ] || "$work/screen" text "$work/one.bmp" 0 0 "$(sips -g pixelWidth "$work/one.bmp" | awk 'END {print $2}')" \
            "$(sips -g pixelHeight "$work/one.bmp" | awk 'END {print $2}')" | grep -qiE "$2"
    }
    clang -O2 -fobjc-arc -o "$work/screen" "$here/screen.m" -framework Foundation -framework Vision -framework CoreGraphics \
        -framework ImageIO || exit 2
    while IFS='|' read -r setup icon exe enters words; do
        [ -f "$setup" ] || continue
        cp "$setup" "$disk/包/"
        printf 'until 装好了\nshot %s/8-%s-installed.png\npress 好\n' "$shots" "$icon" >"$work/app8.txt"
        { printf 'wait 2500\nshot %s/8-%s-setup.bmp last\n' "$shots" "$icon"
          for _ in $(seq $((enters - 1))); do printf 'key 24 down\nkey 24 up\nwait 1500\n'; done
          printf 'wait 15000\nshot %s/8-%s-done.bmp last\nkey 24 down\nkey 24 up\n' "$shots" "$icon"; } >"$work/setup8.txt"
        open_with "$app" "$work/app8.txt" "$work/setup8.txt" "" "$disk/包/${setup##*/}"
        check "${icon}：图标出来了" wait_for 90 test -d "$icons/$icon.app"
        # 装完自己接着开的，等它更新完、窗口画出来
        sleep "${M11_FIRST:-60}"
        check "${icon}：装完接着开，窗口画出来了" wait_for 60 biggest "8-$icon-first" "$words"
        say "  那扇窗口叫：${title:-}"
        prefix=$disk/keainie/envs/$(plutil -extract KeainieEnv raw "$icons/$icon.app/Contents/Info.plist" 2>/dev/null)/prefix
        stop_all
        check "${icon}：停得干净，Keainie 跟着退了" closed
        # shellcheck disable=SC2046 # 一个个进程号
        closed || kill $(pgrep -f "^$app/Contents/MacOS/Keainie") 2>/dev/null
        start=$(now)
        open_with "$icons/$icon.app" "" "" ""
        found=$("$work/dock" window "$disk" "$app" 60)
        check "${icon}：点图标，窗口出来了" test -n "$found"
        say "  点图标到有窗口 $(python3 -I -c 'import sys; print(round((float(sys.argv[2]) - float(sys.argv[1])) * 1000))' "$start" "${found#*	}" 2>/dev/null) 毫秒"
        sleep "${M11_SETTLE:-12}"
        check "${icon}：窗口画出来了" wait_for 60 biggest "8-$icon-again" "$words"
        "$work/dock" "$("$work/dock" window "$disk" "$app" 2 | cut -f1)" "$shots/8-$icon-dock.png" >"$work/dock.txt"
        say "  程序坞里叫：$(cat "$work/dock.txt")"
        check "${icon}：它的 $exe 开着" test -n "$(running "$prefix" "$exe")"
        stop_all
    done <<<"${M11_SETUP:-}"
    pictures
fi

if wants broken; then
    say "⑦ 开不了的说人话"
    head -c 40000 "$things/7z2606-x64.exe" >"$disk/包/没下完.exe"
    head -c 100000 "$things/7z2606-x64.msi" >"$disk/包/没下完.msi"
    printf '<!DOCTYPE html><html></html>' >"$disk/包/网页.msi"
    was=$(ls "$disk/keainie/envs")
    i=0
    while IFS='|' read -r file words; do
        i=$((i + 1))
        printf 'until %s\nshot %s/7-%s.png\npress 关闭\n' "$words" "$shots" "$i" >"$work/broken$i.txt"
        open_with "$app" "$work/broken$i.txt" "" "" "$disk/包/$file"
        wait_for 30 scripted "$work/broken$i.txt"
        check "${file}：说$words" clicked "$work/broken$i.txt"
        wait_for 10 closed
    done <<<$'没下完.exe|不完整\n没下完.msi|不完整\n网页.msi|不是 Windows 安装包'
    check "没有白建环境" test "$(ls "$disk/keainie/envs")" = "$was"
    # 装着 Rosetta 的机器上只能让它看不到 Rosetta
    hidden='(version 1)(allow default)(deny file-read-metadata (literal "/Library/Apple/usr/libexec/oah/libRosettaRuntime"))'
    said=$(/usr/bin/sandbox-exec -p "$hidden" "$keainie" open "$disk/包/7z2606-x64.exe" --dry-run 2>&1)
    # shellcheck disable=SC2016
    check "没装 Rosetta：说怎么装" sh -c 'printf "%s" "$1" | grep -q "softwareupdate --install-rosetta"' - "$said"
fi

if wants stop; then
    say "⑧ 卸的时候程序还开着：没存的先问，答取消就不卸；不理人的问过才结束"
    x86_64-w64-mingw32-gcc -Os -s -static -o "$work/text.exe" "$here/app/text.c" -luser32 || exit 2
    # 另用一个主文件夹：下面要等到「已装的程序」里一个也不剩，前面开过的可能留了图标
    export HOME=$disk/home-stop
    icons=$HOME/Applications/Keainie
    mkdir -p "$HOME"
    # 开一个记事本、做一个图标：note <环境> <名字> <合成输入>；Mac 进程号在 pid
    note() {
        "$keainie" env create "$1" >/dev/null
        prefix=$disk/keainie/envs/$1/prefix
        cp "$work/text.exe" "$prefix/drive_c/text.exe"
        # 系统自带的那个不在环境的文件夹里，做不成图标
        cp "$disk/keainie/runtimes/keainie-base-m11/lib/wine/x86_64-windows/notepad.exe" "$prefix/drive_c/note.exe"
        "$keainie" launcher create "$1" 'C:\note.exe' --name "$2" >/dev/null
        rm -f "$work/note.mark"
        KEAINIE_BASE_FAKE_INPUT=$3 "$keainie" run "$1" 'C:\note.exe' >"$work/note.log" 2>&1 &
        wait_for 30 test -e "$work/note.mark"
        wait_for 10 words "a|"
        pid=$(running "$prefix" note.exe)
        inodes="$(stat -f %i "$disk/keainie/envs/$1") $(stat -f %i "$icons/$2.app")"
    }
    # 另开一个程序去看：记事本里的字、弹没弹框。直接叫底座：卸到一半的环境，keainie 不让再开程序
    words() {
        [ "$(KEAINIE_BASE_HOME=$prefix KEAINIE_BASE_HEADLESS=1 "$base" --ntdll-start "${base%/bin/*}/lib/wine/x86_64-windows/ntdll.dll" \
            'C:\text.exe' 2>/dev/null | tr -d '\r')" = "$1" ]
    }
    # 在「已装的程序」里卸它：uninstall <名字> <后面点什么、等什么>，写进 $script
    uninstall() {
        script=$work/$3.txt
        printf 'press 已装的程序…\nselect %s\npress 卸载…\nuntil 会整个移到废纸篓\npress 卸载\n%b\nquit\n' "$1" "$2" >"$script"
        open_with "$app" "$script" "" ""
    }
    gone() { ! kill -0 "$pid" 2>/dev/null; }

    printf 'mark %s/note.mark\nwait 800\nkey 0 down\nkey 0 up\nuntil %s/ask1\nshot %s/8-ask.bmp last\nkey 35 down\nkey 35 up\nuntil %s/ask2\nkey 2d down\nkey 2d up\n' \
        "$work" "$work" "$shots" "$work" >"$work/note.txt"
    note note 记事本 "$work/note.txt"
    check "记事本开着，打了字没存" words "a|"
    uninstall 记事本 "until 请先答它\nshot $shots/8-waiting.png\nuntil 可能有没存的东西\nshot $shots/8-refused.png\npress 先不卸" cancel
    check "没存的问了" wait_for 30 words "a|ask"
    # 比没响应的 5 秒、从前的 10 秒都长
    sleep 12
    check "用户没答，一直等着" words "a|ask"
    : >"$work/ask1"
    wait_for 30 left "$script"
    check "答了取消：说清是谁还开着" left "$script"
    wait_for 10 closed
    check "环境、程序、没存的字、图标都还在" words "a|"
    check "图标也在" test -d "$icons/记事本.app"
    uninstall 记事本 "until 还没有装过程序" discard
    check "再卸一回，又问了" wait_for 30 words "a|ask"
    : >"$work/ask2"
    wait_for 30 left "$script"
    check "答了不存：卸掉了" left "$script"
    check "程序走了，环境、图标没了" sh -c '! kill -0 "$1" 2>/dev/null && [ ! -e "$2" ] && [ ! -e "$3" ]' - "$pid" "$prefix" "$icons/记事本.app"
    for inode in $inodes; do take_back "$inode" || say "  没在废纸篓里找到 ${inode}，请自己看一眼"; done

    printf 'mark %s/note.mark\nwait 800\nkey 0 down\nkey 0 up\n' "$work" >"$work/still.txt"
    note still 停住的 "$work/still.txt"
    kill -STOP "$pid"
    uninstall 停住的 "until 没有响应\nshot $shots/8-silent.png\npress 先不卸" keep
    wait_for 60 left "$script"
    check "停住了的：说它没有响应，问要不要强行结束" left "$script"
    wait_for 10 closed
    kill -CONT "$pid"
    sleep 1
    check "先不卸：什么都没动，醒过来字还在" words "a|"
    kill -STOP "$pid"
    start=$(now)
    uninstall 停住的 "until 没有响应\npress 强行结束再卸\nuntil 还没有装过程序" force
    wait_for 60 left "$script"
    check "强行结束再卸：卸掉了" left "$script"
    say "  用了 $(python3 -I -c "import time; print(round(time.time() - $start, 1))") 秒"
    # 它的上家要来得及收尸
    check "停住了的也收掉了" wait_for 5 gone
    for inode in $inodes; do take_back "$inode" || say "  没在废纸篓里找到 ${inode}，请自己看一眼"; done
fi

if wants speed; then
    say "⑩ 双击安装包到看见窗口（毫秒）：Keainie 说「正在打开」、环境备好、安装包的窗口出来。头一个是新装好的运行时头一回开"
    measure() { # <运行时> <叫什么>
        "$keainie" runtime use "$1" >/dev/null || return
        local i file start mine found env made
        for i in 1 2 3 4 5; do
            # 每回一个没打开过的安装包，各建各的环境
            file=$disk/包/$2-$i.exe
            cp -c "$disk/包/7z2606-x64.exe" "$file"
            start=$(now)
            /usr/bin/open -n -a "$app" --env "HOME=$HOME" --env "KEAINIE_HOME=$KEAINIE_HOME" --env KEAINIE_BASE_SHOW_ON=1 \
                --env KEAINIE_LANGUAGE=zh-Hans "$file"
            "$work/dock" window "$app" "$app/none" 90 >"$work/mine" &
            mine=$!
            found=$("$work/dock" window "$disk" "$app" 90)
            wait "$mine"
            # shellcheck disable=SC2012 # 名字是 Keainie 自己起的
            env=$(ls -t "$disk/keainie/envs" | head -1)
            made=$(stat -f %Fm "$disk/keainie/envs/$env/prefix"/{runtime-registry.seed,system.reg} 2>/dev/null | head -1)
            python3 -I -c '
import sys
name, start, *rest = sys.argv[1:]
print("  " + name, *(what + " " + (str(round((float(at) - float(start)) * 1000)) if at else "没看到") for what, at in zip(("Keainie 的窗口", "环境", "安装包的窗口"), rest)), sep="  ")' \
                "$2 $i" "$start" "$(cut -f2 "$work/mine")" "$made" "${found#*	}"
            [ -n "$found" ] && kill "${found%%	*}" 2>/dev/null
            wait_for 30 closed
        done
    }
    # 当成刚装好：抄一份，Rosetta 没见过
    cp -R "$disk/keainie/runtimes/keainie-base-m11" "$disk/keainie/runtimes/keainie-base-new"
    /usr/bin/sed -i '' 's/keainie-base-m11/keainie-base-new/' "$disk/keainie/runtimes/keainie-base-new/keainie-runtime.json"
    rm -rf "${disk:?}/keainie/runtimes/keainie-base-new/share/keainie"
    start=$(now)
    "$keainie" runtime use keainie-base-new >/dev/null
    say "  选用的时候先备一遍：$(python3 -I -c "import time; print(round((time.time() - $start) * 1000))") 毫秒"
    measure keainie-base-new 底座
    if [ -d "${M11_WINE:-/nonexistent}" ]; then
        cp -Rc "$M11_WINE" "$disk/keainie/runtimes/"
        [ -d "$M11_WINE/../../components" ] && cp -Rc "$M11_WINE/../../components" "$disk/keainie/"
        measure "$(basename "$M11_WINE")" 默认的
    fi
fi

pictures
if wants others; then
    say "⑨ 用户别的东西没变"
    snapshot >"$work/after.txt"
    check "装着的 App、图标、环境、运行时一样" cmp "$work/before.txt" "$work/after.txt"
    diff "$work/before.txt" "$work/after.txt" | head -5
fi
say "M11 $good / $all"
[ "$good" = "$all" ]
