#!/bin/sh
# 把构建好的 Keainie.app 装到指定位置（B90，顾问 issue #2，ADR 0099）。MIT。
# 用法：scripts/install-app.sh <构建好的 Keainie.app> <装到哪> [另一处的旧副本]
# 没有默认位置：装到哪由调用的人（build-app.sh --install）给，自测只给临时目录。
# 先复制到同一个文件夹里的临时位置、核对完整，再把旧的挪开、新的换上，成功后才删旧的：
# 复制或核对失败时原来那份原样留着，换的时候失败就把旧的放回去。成功时最后一行是「已安装到 <位置>」。
set -eu
[ $# -ge 2 ] || {
    echo "用法：$0 <构建好的 Keainie.app> <装到哪> [另一处的旧副本]" >&2
    exit 2
}
src=$1
dest=$2
other=${3:-}
# KEAINIE_LSREGISTER 只给自测用：换成假命令，免得把临时目录里的假 App 登记进系统的「打开方式」
lsregister=${KEAINIE_LSREGISTER:-/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister}
# 登记、注销「打开方式」：系统的提示对用户没用，不打出来
register() { "$lsregister" "$@" >/dev/null 2>&1 || true; }
# 是不是 Keainie 自己的应用包（只动自己的）
is_keainie() {
    [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null)" = io.github.lexzeon.keainie ]
}

is_keainie "$src" || {
    echo "错误：$src 不是构建好的 Keainie.app" >&2
    exit 1
}
if [ -e "$dest" ] && ! is_keainie "$dest"; then
    echo "错误：$dest 已经存在，但不是 Keainie，没有动它" >&2
    exit 1
fi
parent=$(dirname "$dest")
mkdir -p "$parent"

# 临时位置和装的位置在同一个文件夹里（同一个卷），换的时候只是改名
work=$(mktemp -d "$parent/.Keainie.app.XXXXXX")
cleanup() { rm -rf "${work:?}"; }
trap cleanup EXIT
new="$work/Keainie.app"
if ! cp -R "$src" "$new"; then
    echo "错误：复制到 $parent 没成功（磁盘满了或者没有权限？），原来的 Keainie.app 没有动" >&2
    exit 1
fi
# 核对：内容和构建好的一模一样、命令行能跑起来
if ! diff -rq "$src" "$new" >/dev/null 2>&1; then
    echo "错误：复制出来的和构建好的不一样，原来的 Keainie.app 没有动" >&2
    exit 1
fi
if ! "$new/Contents/Helpers/keainie" --version >/dev/null 2>&1; then
    echo "错误：新的 Keainie.app 里的命令行跑不起来，原来的 Keainie.app 没有动" >&2
    exit 1
fi

# 正在运行的 Keainie（窗口、或者启动器用着里面的 keainie）不强行退出：退出 Keainie.app 可能连带关掉它开着的游戏。
# 旧的只是改名、删掉，正在跑的那份照常跑到退出为止，下次打开就是新版本（顾问审查 649f884，ADR 0076 第 7 条实测）
running=
if pgrep -f "$dest/Contents/" >/dev/null 2>&1; then
    running=yes
fi
if [ -e "$dest" ]; then
    mv "$dest" "$work/old.app"
fi
if ! mv "$new" "$dest"; then
    [ -e "$work/old.app" ] && mv "$work/old.app" "$dest"
    echo "错误：换上新的 Keainie.app 没成功，已经放回原来的" >&2
    exit 1
fi
register -f "$dest"

# 另一处的旧副本（以前装在 ~/Applications）删掉；删不掉（比如没权限）就只提醒，以后的命令用新装的这份
if [ -n "$other" ] && [ "$other" != "$dest" ] && [ -e "$other" ] && is_keainie "$other"; then
    register -u "$other"
    if rm -rf "${other:?}" 2>/dev/null; then
        echo "删掉了旧的 $other"
    else
        echo "提醒：旧的 $other 删不掉，可以在访达里手动移到废纸篓" >&2
    fi
fi
# 访达和程序坞重新读图标
touch "$dest"
if [ -n "$running" ]; then
    echo "提醒：Keainie 正开着，它会照常运行到你退出为止；下次打开就是新版本"
fi
echo "已安装到 $dest"
