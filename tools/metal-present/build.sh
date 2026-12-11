#!/bin/bash
# SPDX-License-Identifier: MIT
# 编出原生（arm64）和 Rosetta（x86_64）两份 metal-present，放到 target/metal-present/。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/metal-present"
mkdir -p "$out"
for arch in arm64 x86_64; do
    clang -arch "$arch" -O2 -fobjc-arc -mmacosx-version-min=15.0 -o "$out/metal-present-$arch" "$here/present.m" \
        -framework Cocoa -framework Metal -framework QuartzCore
done
# 包一个 .app：用 open 启动时它会成为前台应用（命令行直接运行的程序在后台，出图可能被限速）
app="$out/MetalPresent.app"
rm -rf "$app" && mkdir -p "$app/Contents/MacOS"
cp "$out/metal-present-arm64" "$app/Contents/MacOS/metal-present"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>metal-present</string>
<key>CFBundleIdentifier</key><string>io.github.lexzeon.keainie.metal-present</string>
<key>CFBundleName</key><string>MetalPresent</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign -f -s - "$app" 2>/dev/null
ls "$out"
