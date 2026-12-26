#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M11 的隐私那一半：安装包写的东西（快捷方式的起始位置、参数）带不出用户没给的 Mac 文件夹（ADR 0075、0320）。
# 真的命令行、真的底座、自己写的安装包（app/outside.c）：装、照它放的快捷方式建图标、点图标、双击快捷方式，
# 每一回都看环境的盘符一个字没变、程序读不到外面的 secret.txt。答「M11 隐私 n / n」，全过答 0。
#
#   tools/milestones/M11-inside.sh <keainie 命令行> <底座的运行时文件夹>
#
# 不开窗口，不碰用户的东西：主文件夹、Keainie 的文件夹都是临时的，跑完就删，登记过的图标从系统登记里撤掉。
set -u
[ $# = 2 ] || { sed -n 3,9p "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
keainie=$(cd "$(dirname "$1")" && pwd)/$(basename "$1") runtime=$(cd "$2" && pwd) || exit 2
# 短一点：环境里放着套接字，路径最长 104 个字节
work=$(mktemp -d /private/tmp/keainie-inside.XXXXXX) || exit 2
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
export HOME=$work/home KEAINIE_HOME=$work/k KEAINIE_BASE_HEADLESS=1 KEAINIE_LANGUAGE=zh-Hans
icons=$HOME/Applications/Keainie prefix=
finish() {
    [ -z "$prefix" ] || KEAINIE_BASE_HOME=$prefix "$KEAINIE_HOME/runtimes/keainie-base-m11/bin/keainie-base" --stop 2 >/dev/null 2>&1
    for one in "$icons"/*.app; do [ -d "$one" ] && "$lsregister" -u "$one" >/dev/null 2>&1; done
    chmod -R u+w "$work" 2>/dev/null
    rm -rf "${work:?}"
}
trap finish EXIT
trap 'exit 143' INT TERM
good=0 all=0
check() {
    local what=$1
    shift
    all=$((all + 1))
    if "$@" >/dev/null 2>&1; then good=$((good + 1)); echo "  过  $what"; else echo "  不过  $what"; fi
}

mkdir -p "$HOME/Documents" "$KEAINIE_HOME/runtimes/keainie-base-m11" "$work/下载"
echo TOPSECRET >"$HOME/Documents/secret.txt"
cp "$HOME/Documents/secret.txt" "$HOME/secret.txt"
cp -Rc "$runtime/bin" "$runtime/lib" "$runtime/share" "$KEAINIE_HOME/runtimes/keainie-base-m11/" || exit 2
printf '{ "id": "keainie-base-m11", "kind": "base", "version": "dev", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' \
    >"$KEAINIE_HOME/runtimes/keainie-base-m11/keainie-runtime.json"
x86_64-w64-mingw32-gcc -municode -mwindows -Os -s -static -o "$work/下载/Setup.exe" "$here/app/outside.c" -lole32 -lshell32 -luuid || exit 2
# 名字|起始位置|参数
cat >"$work/下载/list.txt" <<LIST
往上爬|C:\\..\\..\\..\\..\\..|-a
往上爬进去|C:\\..\\..\\..\\..\\..\\Documents|-b
链接|C:\\out|-c
Mac 路径|$HOME/Documents|$HOME/Documents/x.txt
真有的 Mac 文件|/usr/bin|--quote /usr/bin/bash.exe -l
后来换掉|C:\\ProgramData\\Later|-d
LIST
{ "$keainie" runtime use keainie-base-m11 && "$keainie" open "$work/下载/Setup.exe" --no-launch; } >"$work/log" 2>&1 ||
    { cat "$work/log"; exit 2; }
env=$(ls "$KEAINIE_HOME/envs") && prefix=$KEAINIE_HOME/envs/$env/prefix
ln -s "$HOME/Documents" "$prefix/drive_c/out"
"$keainie" open "$work/下载/Setup.exe" --create-launcher >"$work/log" 2>&1 || { cat "$work/log"; exit 2; }
check "六个快捷方式，六个图标" [ "$(ls "$icons" | wc -l)" -eq 6 ]
[ -d "$icons" ] || { cat "$work/log"; exit 1; }
# 建好图标以后，起始位置的文件夹换成指到外面的链接
rmdir "$prefix/drive_c/ProgramData/Later" && ln -s "$HOME/Documents" "$prefix/drive_c/ProgramData/Later"
drives() { (cd "$prefix/dosdevices" && for one in *; do printf '%s %s\n' "$one" "$(readlink "$one")"; done); }
drives >"$work/before"
check "盘符只有 C: 和安装包在的那个文件夹" [ "$(cut -d' ' -f1 "$work/before" | tr '\n' ' ')" = "c: y: " ]

said=$prefix/drive_c/said.txt
wait_for() { for _ in $(seq 300); do [ -f "$1" ] && return 0; sleep 0.1; done; return 1; }
look() { # 哪一回、参数该是什么
    wait_for "$said"
    [ -z "${M11_VERBOSE:-}" ] || cat "$said"
    check "$1：程序开了，参数一个字没动" grep -qxF "line $2" "$said"
    check "$1：读不到外面的文件" sh -c 'grep -q ^from "$1" && ! grep -q TOPSECRET "$1"' - "$said"
    drives >"$work/after"
    check "$1：盘符一个字没变" cmp "$work/before" "$work/after"
    rm -f "$said"
}
arguments() { grep "^$1|" "$work/下载/list.txt" | cut -d'|' -f3; }
for icon in "$icons"/*.app; do
    name=$(basename "$icon" .app)
    # 没开成时脚本会弹一个框：这里不弹
    sed 's#/usr/bin/osascript#/usr/bin/true#' "$icon/Contents/MacOS/launch" >"$work/launch"
    sh "$work/launch"
    look "点图标「${name}」" "$(arguments "$name")"
done
menu="$prefix/drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs"
for name in 往上爬 链接 "Mac 路径"; do
    "$keainie" open "$menu/$name.lnk" >"$work/log" 2>&1
    look "双击快捷方式「${name}」" "$(arguments "$name")"
done
# 用户自己敲的：写成 Windows 路径的不算给了 Mac 文件夹，那里可能是指到外面的链接
cp "$prefix/drive_c/Program Files/Outside/Outside.exe" "$HOME/Documents/a.exe"
for what in run "launcher create"; do
    # shellcheck disable=SC2086 # 两个词
    "$keainie" $what "$env" 'C:\out\a.exe' >"$work/log" 2>&1
    drives >"$work/after"
    check "$what C:\\out\\a.exe（out 指到外面）：盘符一个字没变" cmp "$work/before" "$work/after"
done
rm -f "$said"
# 写成 Mac 路径的照旧：配盘符、换成 Windows 的路径
"$keainie" run "$env" 'C:\Program Files\Outside\Outside.exe' "$HOME/Documents/x.txt" >"$work/log" 2>&1
wait_for "$said"
check "自己敲的 Mac 路径换成那个盘上的" grep -qE '^line "?[A-Z]:\\x.txt' "$said"
check "自己给的文件夹，程序读得到" grep -q TOPSECRET "$said"
echo "M11 隐私 $good / $all"
[ "$good" = "$all" ]
