#!/bin/bash
# SPDX-License-Identifier: MIT
# build.sh <KosmicKrisp 的 x86_64 目录>：把 CI（.github/workflows/kosmickrisp.yml）编出来的驱动和 shim.c 放到
# target/kosmickrisp-shim/，测试时这样用（只给测试，见 docs/research/kosmickrisp.md）：
#   CX_ACTIVE_GRAPHICS_BACKEND=wined3d CX_LIBVULKAN=<仓库>/target/kosmickrisp-shim/libkeainie-kk.dylib keainie run <环境> <程序>
set -euo pipefail
[ $# -eq 1 ] || { echo "用法：$0 <KosmicKrisp 的 x86_64 目录（里面有 lib/libvulkan_kosmickrisp.dylib）>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/kosmickrisp-shim"
driver="$1/lib/libvulkan_kosmickrisp.dylib"
[ -f "$driver" ] || { echo "找不到 $driver" >&2; exit 1; }
mkdir -p "$out"
cp "$driver" "$out/libvulkan_kosmickrisp.dylib"
# CI 上的安装名是构建机的绝对路径，改成跟着 shim 找
install_name_tool -id @rpath/libvulkan_kosmickrisp.dylib "$out/libvulkan_kosmickrisp.dylib" 2>/dev/null
codesign -f -s - "$out/libvulkan_kosmickrisp.dylib"
clang -arch x86_64 -mmacosx-version-min=26.0 -O2 -Wall -Werror -dynamiclib -o "$out/libkeainie-kk.dylib" "$here/shim.c" \
    -L"$out" -lvulkan_kosmickrisp -Wl,-rpath,@loader_path -install_name @rpath/libkeainie-kk.dylib
echo "$out/libkeainie-kk.dylib"
