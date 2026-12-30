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
    "$root/apps/macos/ProgressText.swift" "$root/apps/macos/SettingsChoice.swift" "$root/apps/macos/DiagnoseReport.swift" \
    "$root/apps/macos/OpenWith.swift" "$root/apps/macos/Installed.swift" "$root/apps/macos/AppScript.swift" "$root/apps/macos/Texts.swift"
# 界面文字：每种语言一个 .lproj（ADR 0213）
cp -R "$root"/locales/*.lproj "$root/locales/cli" "$app/Contents/Resources/"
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
# 自己写的 D3D12 → Metal（base/d3d12，图形后端 keainie-d3d12，试验）和 H.264、AAC 解码器（base/media）：现编一份放进去。要 mingw-w64，没装就不带
#（别的照常能用，设置里不列这一项），编不过也不带，说一句；发布用的设 KEAINIE_REQUIRE_D3D12=1，那时没装、编不过都停下，不发缺一块的
if command -v x86_64-w64-mingw32-g++ >/dev/null; then
    d3d12_work="$target/keainie-d3d12"
    rm -rf "${d3d12_work:?}"
    mkdir -p "$d3d12_work"
    if { "$root/base/d3d12/build.sh" "$d3d12_work" && "$root/base/media/build.sh" "$d3d12_work"; } >"$d3d12_work/build.log" 2>&1; then
        mkdir -p "$app/Contents/Resources/d3d12"
        cp -R "$d3d12_work/x86_64-windows" "$d3d12_work/i386-windows" "$d3d12_work/x86_64-unix" "$app/Contents/Resources/d3d12/"
        for lib in "$app"/Contents/Resources/d3d12/x86_64-unix/*.so; do sign "$lib"; done
    elif [ "${KEAINIE_REQUIRE_D3D12:-0}" = 1 ]; then
        cat "$d3d12_work/build.log" >&2
        exit 1
    else
        echo "自己写的 D3D12 没编过（记录在 ${d3d12_work}/build.log），这份 Keainie.app 不带它，别的照常能用"
    fi
elif [ "${KEAINIE_REQUIRE_D3D12:-0}" = 1 ]; then
    echo "没有 mingw-w64（brew install mingw-w64），编不了自己写的 D3D12" >&2
    exit 1
else
    echo "没装 mingw-w64，这份 Keainie.app 不带自己写的 D3D12（要的话先 brew install mingw-w64）"
fi
# 许可证：Keainie 自己的，和命令行静态链接的第三方 crate 的（分发编好的程序要附上，ADR 0105）
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE"
sh "$root/scripts/third-party-licenses.sh" >"$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
sed "s/@VERSION@/$version/g" "$root/apps/macos/Info.plist" > "$app/Contents/Info.plist"
# 验收用的那一份换个包 ID，和用户装着的互不相干（tools/milestones/M11-app.sh）
if [ -n "${KEAINIE_BUNDLE_ID:-}" ]; then
    plutil -replace CFBundleIdentifier -string "$KEAINIE_BUNDLE_ID" "$app/Contents/Info.plist"
    # 能打开的文件都排在最后（Alternate）：登记了也不会变成用户双击 exe 时的默认程序。一样都不声明的话系统不让它开 exe
    sed -i '' -E 's#<string>(Owner|Default)</string>#<string>Alternate</string>#' "$app/Contents/Info.plist"
fi
plutil -lint "$app/Contents/Info.plist" > /dev/null
sign "$app/Contents/Helpers/keainie"
sign "$app"
echo "已构建 ${app}（版本 ${version}）"

if [ "${1:-}" = --install ]; then
    if [ -w /Applications ]; then
        dest=/Applications/Keainie.app
        other="$HOME/Applications/Keainie.app"
    else
        dest="$HOME/Applications/Keainie.app"
        other=/Applications/Keainie.app
    fi
    # 先复制到同一个文件夹里的临时位置、核对完整再换上；失败时原来那份原样留着（B90，ADR 0099）。
    # 另一处的旧副本（以前装在 ~/Applications）也由它删，删不掉只提醒
    sh "$root/scripts/install-app.sh" "$app" "$dest" "$other"
    # 装在哪告诉 install.sh（它给了 KEAINIE_INSTALLED_TO 时），不让它自己猜：另一处有删不掉的旧副本时会猜错
    if [ -n "${KEAINIE_INSTALLED_TO:-}" ]; then
        printf '%s\n' "$dest" >"$KEAINIE_INSTALLED_TO"
    fi
    # target 里的那份不再登记，免得「打开方式」里出现两个 Keainie（换过 CARGO_TARGET_DIR 时，默认 target 里以前构建的也注销）
    register -u "$app"
    register -u "$root/target/Keainie.app"
fi
