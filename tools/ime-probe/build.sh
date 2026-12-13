#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译输入法探针（Windows 64 位和 32 位）和送按键的工具（macOS 原生），输出到 target/ime-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/ime-probe"
mkdir -p "$out"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -municode -o "$out/ime-probe-$arch.exe" "$here/probe.c" -limm32 -lgdi32 -luser32
done
clang -fobjc-arc -O2 -Wall -Wextra -o "$out/ime-keys" "$here/ime-keys.m" -framework AppKit -framework Carbon

# 测 macOS 什么时候来问光标位置的小程序。要用 open 启动才能到前台，所以包成 .app：
#   open -W --stdout 结果.txt target/ime-probe/ime-position.app
app="$out/ime-position.app/Contents"
mkdir -p "$app/MacOS"
cat >"$app/Info.plist" <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.lexzeon.keainie.ime-position</string>
<key>CFBundleExecutable</key><string>ime-position</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
END
clang -fobjc-arc -O2 -Wall -Wextra -Wno-deprecated-declarations -o "$app/MacOS/ime-position" "$here/ime-position.m" \
    -framework AppKit -framework Carbon
