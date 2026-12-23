#!/bin/sh
# 用 mingw-w64 编译 64 位和 32 位的探针，和 64 位的 both.exe（D3D10、D3D11、Direct2D、D3D12 混着用），输出到 target/d3d11-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/d3d11-probe"
mkdir -p "$out"
for t in x86_64 i686; do
    "$t-w64-mingw32-gcc" -O2 -Wall -Wextra -o "$out/d3d11-probe-$t.exe" "$here/probe.c" -ld3d11 -ldxgi -ldxguid -luuid
done
x86_64-w64-mingw32-g++ -std=c++17 -O1 -Wall -Wextra -Wno-missing-field-initializers -Wno-cast-function-type -static \
    -o "$out/both.exe" "$here/both.cpp" -lole32 -luuid -ldxguid
# 同一份，d3d12.dll 写在延迟导入表里
printf 'LIBRARY d3d12.dll\nEXPORTS\nD3D12CreateDevice\n' > "$out/d3d12-late.def"
x86_64-w64-mingw32-dlltool -d "$out/d3d12-late.def" -y "$out/libd3d12-late.a"
x86_64-w64-mingw32-g++ -std=c++17 -O1 -Wall -Wextra -Wno-missing-field-initializers -Wno-cast-function-type -static -DLATE \
    -o "$out/both-late.exe" "$here/both.cpp" "$out/libd3d12-late.a" -ldelayimp -lole32 -luuid -ldxguid
ls -l "$out"
