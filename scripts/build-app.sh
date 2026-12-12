#!/bin/sh
# 构建 Keainie.app（B50b，ADR 0051）：在访达里双击 exe 就用 keainie open 运行。MIT。
# 要 Xcode 命令行工具的 swiftc。输出 target/Keainie.app（不进 git），图标构建时用 apps/macos/icon.swift 画（ADR 0076）。
# 加 --install：装到「应用程序」（/Applications 能写就装那里，不然装到 ~/Applications），并登记到系统的「打开方式」里；
# 另一处的旧 Keainie.app 删掉，免得「打开方式」里出现两个。
# CARGO_TARGET_DIR 设了就用它（比如别的程序正在用 target/release/keainie 时）。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
# 在源码目录里跑 cargo：rustup 按当前目录找 rust-toolchain.toml
cd "$root"
target=${CARGO_TARGET_DIR:-$root/target}
app="$target/Keainie.app"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
# 登记、注销「打开方式」：系统的提示（比如 Spotlight 扫不到 target 里那份）对用户没用，不打出来
register() { "$lsregister" "$@" >/dev/null 2>&1 || true; }
# 本机自签（ad-hoc），没有开发者证书。「replacing existing signature」这类提示不打出来，失败时才打出来
sign() {
    out=$(codesign --force --sign - "$1" 2>&1) || {
        printf '%s\n' "$out" >&2
        return 1
    }
}

cargo build --release --locked --manifest-path "$root/Cargo.toml" -p keainie
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)

rm -rf "${app:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
xcrun swiftc -O -swift-version 5 -target arm64-apple-macos15 \
    -o "$app/Contents/MacOS/Keainie" "$root/apps/macos/main.swift" "$root/apps/macos/LauncherScale.swift" \
    "$root/apps/macos/ProgressText.swift" "$root/apps/macos/SettingsChoice.swift"
# 图标：先画成 iconset，再打包成 icns
icon_work="$target/keainie-icon"
rm -rf "${icon_work:?}"
mkdir -p "$icon_work"
xcrun swiftc -O -swift-version 5 -target arm64-apple-macos15 -o "$icon_work/icon" "$root/apps/macos/icon.swift"
"$icon_work/icon" "$icon_work/AppIcon.iconset"
iconutil -c icns "$icon_work/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
rm -rf "${icon_work:?}"
# 命令行放在 Helpers 里：和 MacOS/Keainie 放一起的话，大小写不敏感的磁盘上 keainie 和 Keainie 会撞名
cp "$target/release/keainie" "$app/Contents/Helpers/keainie"
sed "s/@VERSION@/$version/g" "$root/apps/macos/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null
sign "$app/Contents/Helpers/keainie"
sign "$app"
echo "已构建 ${app}（版本 ${version}）"

# 是不是 Keainie 自己的应用包（只删自己的旧副本）
is_keainie() {
    [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null)" = io.github.lexzeon.keainie ]
}

if [ "${1:-}" = --install ]; then
    if [ -w /Applications ]; then
        dest=/Applications/Keainie.app
        other="$HOME/Applications/Keainie.app"
    else
        dest="$HOME/Applications/Keainie.app"
        other=/Applications/Keainie.app
        mkdir -p "$HOME/Applications"
    fi
    if [ -e "$dest" ] && ! is_keainie "$dest"; then
        echo "错误：$dest 已经存在，但不是 Keainie，没有动它" >&2
        exit 1
    fi
    # 正在运行的 Keainie（窗口、或者启动器用着里面的 keainie）不强行退出：退出 Keainie.app 可能连带关掉它开着的游戏。
    # 先删再复制，文件都是新的，正在跑的那份照常跑到退出为止，下次打开就是新版本（顾问审查 649f884，ADR 0076 第 7 条实测）
    running=
    if pgrep -f "$dest/Contents/" >/dev/null 2>&1; then
        running=yes
    fi
    rm -rf "${dest:?}"
    cp -R "$app" "$dest"
    register -f "$dest"
    # 另一处的旧副本（以前装在 ~/Applications）删掉；删不掉（比如没权限）就只提醒
    if [ -e "$other" ] && is_keainie "$other"; then
        register -u "$other"
        if rm -rf "${other:?}"; then
            echo "删掉了旧的 $other"
        else
            echo "提醒：旧的 $other 删不掉，可以在访达里手动移到废纸篓" >&2
        fi
    fi
    # target 里的那份不再登记，免得「打开方式」里出现两个 Keainie（换过 CARGO_TARGET_DIR 时，默认 target 里以前构建的也注销）
    register -u "$app"
    register -u "$root/target/Keainie.app"
    # 访达和程序坞重新读图标
    touch "$dest"
    echo "已安装到 $dest"
    if [ -n "$running" ]; then
        echo "提醒：Keainie 正开着，它会照常运行到你退出为止；下次打开就是新版本"
    fi
fi
