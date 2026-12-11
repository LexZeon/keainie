#!/bin/sh
# 编译音视频解码探针（64 位和 32 位），输出到 target/media-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/media-probe"
mkdir -p "$out"
libs="-lmfplat -lmfreadwrite -lmfuuid -lole32"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/media-probe-x86_64.exe" "$here/probe.c" $libs
i686-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/media-probe-i686.exe" "$here/probe.c" $libs
