#!/bin/sh
# scripts/install-app.sh 的自测（B90，顾问 issue #2，ADR 0099）：只在临时目录里装假的 Keainie.app，不碰「应用程序」。MIT。
# 要点：复制或核对失败时，原来装好的那份原样留着；成功时新的换上、旧的删掉、不留临时目录。CI 里跑。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-install-app-test.XXXXXX")
trap 'chmod -R u+rwx "${work:?}" 2>/dev/null; rm -rf "${work:?}"' EXIT
fails=0

# fake <目录> <版本> [坏的 helper]：一个假的 Keainie.app，Helpers/keainie --version 打出版本
fake() {
    mkdir -p "$1/Contents/MacOS" "$1/Contents/Helpers"
    cat >"$1/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.lexzeon.keainie</string>
<key>CFBundleShortVersionString</key><string>$2</string>
</dict></plist>
EOF
    if [ "${3:-}" = broken ]; then
        printf '#!/bin/sh\nexit 3\n' >"$1/Contents/Helpers/keainie"
    else
        printf '#!/bin/sh\necho "keainie %s"\n' "$2" >"$1/Contents/Helpers/keainie"
    fi
    chmod +x "$1/Contents/Helpers/keainie"
    printf '%s' "$2" >"$1/Contents/MacOS/Keainie"
}

version() { cat "$1/Contents/MacOS/Keainie" 2>/dev/null || echo 无; }
leftovers() { find "$1" -maxdepth 1 -name '.Keainie.app.*' | wc -l | tr -d ' '; }

expect() {
    if [ "$2" = "$3" ]; then
        echo "ok   $1"
    else
        echo "FAIL ${1}：应为「$3」，得到「$2」"
        fails=$((fails + 1))
    fi
}

# 登记「打开方式」用假命令，只记下参数：不能把假 App 登记进系统（第一次写这个自测时真登记进去过，已注销）
printf '#!/bin/sh\necho "$*" >>"%s"\n' "$work/registered" >"$work/lsregister"
chmod +x "$work/lsregister"
install_app() { KEAINIE_LSREGISTER="$work/lsregister" sh "$root/scripts/install-app.sh" "$@" >"$work/out" 2>&1; }

apps="$work/Applications"
mkdir -p "$apps"

# 1. 第一次装
fake "$work/v1" 1
install_app "$work/v1" "$apps/Keainie.app" && code=0 || code=$?
expect "第一次装：退出码" "$code" 0
expect "第一次装：装上的版本" "$(version "$apps/Keainie.app")" 1

# 2. 正常更新：换成新版，旧的删掉，不留临时目录
fake "$work/v2" 2
install_app "$work/v2" "$apps/Keainie.app" && code=0 || code=$?
expect "更新：退出码" "$code" 0
expect "更新：装上的版本" "$(version "$apps/Keainie.app")" 2
expect "更新：不留临时目录" "$(leftovers "$apps")" 0

# 3. 复制到一半失败（新包里有读不了的文件）：报错，原来的 v2 原样留着
fake "$work/v3" 3
printf x >"$work/v3/Contents/MacOS/unreadable"
chmod 000 "$work/v3/Contents/MacOS/unreadable"
install_app "$work/v3" "$apps/Keainie.app" && code=0 || code=$?
expect "复制失败：以错误退出" "$([ "$code" -ne 0 ] && echo 是 || echo 否)" 是
expect "复制失败：原来的版本还在" "$(version "$apps/Keainie.app")" 2
expect "复制失败：不留临时目录" "$(leftovers "$apps")" 0

# 4. 新包的命令行跑不起来：不换上，原来的 v2 原样留着
fake "$work/v4" 4 broken
install_app "$work/v4" "$apps/Keainie.app" && code=0 || code=$?
expect "核对失败：以错误退出" "$([ "$code" -ne 0 ] && echo 是 || echo 否)" 是
expect "核对失败：原来的版本还在" "$(version "$apps/Keainie.app")" 2
expect "核对失败：不留临时目录" "$(leftovers "$apps")" 0

# 5. 装的位置已经有一个不是 Keainie 的同名 App：不动它
mkdir -p "$work/other-apps/Keainie.app/Contents"
printf 'not keainie' >"$work/other-apps/Keainie.app/Contents/marker"
install_app "$work/v2" "$work/other-apps/Keainie.app" && code=0 || code=$?
expect "别人的同名 App：以错误退出" "$([ "$code" -ne 0 ] && echo 是 || echo 否)" 是
expect "别人的同名 App：原样留着" "$(cat "$work/other-apps/Keainie.app/Contents/marker")" "not keainie"

# 6. 另一处有删不掉的旧副本：装好新的、提醒，最后一行报的是新装的位置
old="$work/locked/Keainie.app"
fake "$old" 0
chmod a-w "$work/locked"
fake "$work/v5" 5
install_app "$work/v5" "$apps/Keainie.app" "$old" && code=0 || code=$?
chmod u+w "$work/locked"
expect "旧副本删不掉：退出码" "$code" 0
expect "旧副本删不掉：装上的版本" "$(version "$apps/Keainie.app")" 5
expect "旧副本删不掉：有提醒" "$(grep -c '删不掉' "$work/out" | tr -d ' ')" 1
expect "旧副本删不掉：报的是新装的位置" "$(tail -1 "$work/out")" "已安装到 $apps/Keainie.app"
expect "登记的是新装的位置" "$(grep -c -- "^-f $apps/Keainie.app\$" "$work/registered" | tr -d ' ')" 3

if [ "$fails" -ne 0 ]; then
    echo "$fails 项失败"
    exit 1
fi
echo "全部通过"
