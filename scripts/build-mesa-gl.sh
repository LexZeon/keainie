#!/bin/sh
# SPDX-License-Identifier: MIT
# B149：scripts/build-mesa-gl.sh <工作目录>。先按 build-kosmickrisp.sh 编过 x86_64 的驱动。
# 另解一份源码编 EGL 和 Gallium，带上同一组补丁编的驱动，产物在 <工作目录>/mesa。
set -eu
[ "$#" -eq 1 ] || { echo "用法：$0 <工作目录>" >&2; exit 2; }
mkdir -p "$1"
work=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
version=$(sed -n 's/^MESA_VERSION=//p' "$here/build-kosmickrisp.sh")
sum=$(sed -n 's/^MESA_SHA256=//p' "$here/build-kosmickrisp.sh")
tarball="$work/mesa-$version.tar.xz"
[ -f "$tarball" ] || curl -fL --retry 3 --proto '=https' --tlsv1.2 -sS -o "$tarball" "https://archive.mesa3d.org/mesa-$version.tar.xz"
echo "$sum  $tarball" | shasum -a 256 -c - >/dev/null || { echo "源码和钉死的 sha256 对不上" >&2; exit 1; }
src="$work/mesa-gl-$version"
if ! cat "$here"/../patches/mesa/*-kk-*.patch | shasum -a 256 | cmp -s - "$work/x86_64/kk-patches.sha256"; then
    echo "请先用本版 build-kosmickrisp.sh 重编 x86_64 驱动" >&2
    exit 1
fi
sh "$here/patch-mesa.sh" "$tarball" "$src" gl
venv="$work/venv"
if [ ! -x "$venv/bin/meson" ]; then
    python3 -m venv "$venv"
    "$venv/bin/pip" install -q "meson==1.12.1" "mako==1.4.3" "packaging==26.4" "pyyaml==6.0.4"
fi
PATH="$(brew --prefix bison)/bin:$(brew --prefix flex)/bin:$venv/bin:$PATH"
cross="$work/gl-mac.cross"
cat >"$cross" <<EOF
[binaries]
c = ['clang', '-arch', 'x86_64']
cpp = ['clang++', '-arch', 'x86_64']
objc = ['clang', '-arch', 'x86_64']
objcpp = ['clang++', '-arch', 'x86_64']
ar = 'ar'
strip = 'strip'

[built-in options]
c_args = ['-include', '$here/../patches/mesa/version.h']

[properties]
pkg_config_libdir = ['$work/empty-pkgconfig']

[host_machine]
system = 'darwin'
subsystem = 'macos'
kernel = 'xnu'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
EOF
mkdir -p "$work/empty-pkgconfig"
export MACOSX_DEPLOYMENT_TARGET=15.0
# Zink 在 Mac 上非要 MoltenVK 的头文件不可，用到的只有 Vulkan 自己的那几份；没有 MVK_VERSION，专给它绕路的代码就不编
mvk="$work/no-moltenvk/include/MoltenVK"
mkdir -p "$mvk"
printf '#define VK_USE_PLATFORM_METAL_EXT 1\n#include <vulkan/vulkan.h>\n' >"$mvk/mvk_vulkan.h"
for h in mvk_config mvk_deprecated_api mvk_private_api; do : >"$mvk/$h.h"; done
build="$work/build-gl-mac"
[ -f "$build/build.ninja" ] || meson setup "$build" "$src" --cross-file "$cross" --prefix "$work/gl-mac" \
    --buildtype=release -Db_ndebug=true -Dplatforms=macos -Dgallium-drivers=zink -Dvulkan-drivers= --prefer-static \
    -Dllvm=disabled -Dopengl=true -Degl=enabled -Dglx=disabled -Dgbm=disabled -Dmoltenvk-dir="$work/no-moltenvk" \
    -Dvulkan-loader-rpath=@loader_path -Dgles1=disabled -Dgles2=enabled \
    -Dzstd=disabled -Dvideo-codecs= -Dspirv-tools=disabled -Dbuild-tests=false
nice ninja -j 4 -C "$build" install
out="$work/mesa"
mkdir -p "$out/lib/keainie/mesa"
cp "$src/docs/license.rst" "$out/MESA-LICENSE.rst"
cp "$work/x86_64/lib/libvulkan_kosmickrisp.dylib" "$out/lib/keainie/"
gl="$out/lib/keainie/mesa"
gallium="libgallium-$version.dylib"
cp "$work/gl-mac/lib/libEGL.1.dylib" "$work/gl-mac/lib/$gallium" "$gl/"
# dyld 的 @loader_path 从请求者所在文件夹算，不靠运行时的全局搜索路径。
old=$(otool -L "$gl/libEGL.1.dylib" | awk '/libgallium-/{print $1}')
[ -n "$old" ] || exit 1
if [ "$old" != "@loader_path/$gallium" ]; then
    install_name_tool -change "$old" "@loader_path/$gallium" "$gl/libEGL.1.dylib"
fi
for lib in "$gl"/*.dylib "$out/lib/keainie"/*.dylib; do
    lipo "$lib" -verify_arch x86_64
    otool -L "$lib"
    if otool -L "$lib" | tail -n +3 | grep -vE '^[[:space:]]+(/usr/lib/|/System/Library/|@loader_path/)'; then
        echo "$lib 依赖了包外的库" >&2
        exit 1
    fi
    codesign --force --sign - "$lib"
done
printf 'Mesa %s，https://archive.mesa3d.org/mesa-%s.tar.xz，sha256 %s；补丁 patches/mesa，编法 scripts/build-{kosmickrisp,mesa-gl}.sh。\n' "$version" "$version" "$sum" > "$out/SOURCE.txt"
du -sh "$out/lib/keainie"
