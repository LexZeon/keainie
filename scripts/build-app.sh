#!/bin/sh
# 构建 Keainie.app（B50b，ADR 0051）：在访达里双击 exe 就用 keainie open 运行。MIT。
# 要 Xcode 的 swiftc。输出 target/Keainie.app（不进 git）。
# 加 --install：复制到 ~/Applications/Keainie.app，并登记到系统的「打开方式」里。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
app="$root/target/Keainie.app"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

cargo build --release --locked --manifest-path "$root/Cargo.toml" -p keainie
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)

rm -rf "${app:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers"
xcrun swiftc -O -swift-version 5 -target arm64-apple-macos15 \
    -o "$app/Contents/MacOS/Keainie" "$root/apps/macos/main.swift"
# 命令行放在 Helpers 里：和 MacOS/Keainie 放一起的话，大小写不敏感的磁盘上 keainie 和 Keainie 会撞名
cp "$root/target/release/keainie" "$app/Contents/Helpers/keainie"
sed "s/@VERSION@/$version/g" "$root/apps/macos/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null
# 本机自签（ad-hoc），没有开发者证书
codesign --force --sign - "$app/Contents/Helpers/keainie"
codesign --force --sign - "$app"
echo "已构建 ${app}（版本 ${version}）"

if [ "${1:-}" = --install ]; then
    dest="$HOME/Applications/Keainie.app"
    mkdir -p "$HOME/Applications"
    rm -rf "${dest:?}"
    cp -R "$app" "$dest"
    "$lsregister" -f "$dest"
    # target 里的那份不再登记，免得「打开方式」里出现两个 Keainie
    "$lsregister" -u "$app" || true
    echo "已安装到 $dest"
fi
