#!/bin/bash
# 苹果沙盒里能做什么（docs/research/app-store.md）：run.sh <放哪个空文件夹> <架构 arm64|x86_64> [硬化 0|1] [多给的权限…]
# 例：run.sh /tmp/sbx x86_64 1 cs.allow-jit
# 会留下 ~/Library/Containers/org.keainie.sbxprobe，看完自己删。不映射沙盒里写的文件：那一步系统会弹框。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?放哪} arch=${2:?架构} hard=${3:-0}
shift $(($# < 3 ? $# : 3))
app=$out/probe.app
mkdir -p "$app/Contents/MacOS"
clang -w -O1 -arch "$arch" -o "$app/Contents/MacOS/probe" "$here/probe.c"
cat > "$app/Contents/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.keainie.sbxprobe</string>
<key>CFBundleExecutable</key><string>probe</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
P
{
    echo '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>'
    for key in app-sandbox network.client network.server "$@"; do
        echo "<key>com.apple.security.$key</key><true/>"
    done
    echo '</dict></plist>'
} > "$out/rights.plist"
options=()
[ "$hard" = 1 ] && options=(-o runtime)
codesign -f -s - --entitlements "$out/rights.plist" ${options[@]+"${options[@]}"} "$app"
"$app/Contents/MacOS/probe"
