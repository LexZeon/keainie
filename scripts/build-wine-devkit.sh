#!/bin/bash
# 构建 DXMT 要用的那一小部分 Wine（「开发包」），不用整个重编 Wine。
#
# 用法：scripts/build-wine-devkit.sh <工作目录> <Keainie Wine 发布版目录>
#   Keainie Wine 发布版目录：解开的预编译版（里面有 lib/wine/x86_64-unix/ntdll.so、winemac.so）。
#
# 发布版只装了运行要用的文件（make install-lib），没有 winebuild 和导入库。这里用和发布版同一份 CrossOver 源码
# （版本和 sha256 取自 build-wine.sh），按最少的选项配置，只编 winebuild 和 winecrt0、ntdll、dbghelp 的导入库，
# 再从发布版复制 ntdll.so、winemac.so（DXMT 的 winemetal.so 链接它们），拼成 DXMT 的 -Dwine_install_path 要的结构：
#   <工作目录>/devkit/bin/winebuild
#   <工作目录>/devkit/lib/wine/{x86_64,i386}-windows/lib{winecrt0,ntdll,dbghelp}.a
#   <工作目录>/devkit/lib/wine/x86_64-unix/{ntdll,winemac}.so
# 需要：Homebrew 的 bison、mingw-w64；Rosetta 2（工具是 x86_64 的）。约 3 分钟。
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
eval "$(grep -E '^CX_(VERSION|SHA256|URL)=' "$here/scripts/build-wine.sh")"

work=${1:?工作目录}
release=${2:?Keainie Wine 发布版目录}
mkdir -p "$work"
work=$(cd "$work" && pwd)
release=$(cd "$release" && pwd)
jobs=$(sysctl -n hw.logicalcpu)

log() { printf '\n==> %s\n' "$*"; }

for so in ntdll.so winemac.so; do
    [ -f "$release/lib/wine/x86_64-unix/$so" ] || { echo "发布版里没有 lib/wine/x86_64-unix/$so" >&2; exit 1; }
done

# 1. 源码：和 build-wine.sh 同一个官方地址、同一个 sha256
tarball="$work/crossover-sources-$CX_VERSION.tar.gz"
if [ ! -f "$tarball" ]; then
    log "下载 CrossOver $CX_VERSION 源码"
    curl -fL --retry 3 --proto =https --tlsv1.2 -o "$tarball.part" "$CX_URL"
    mv "$tarball.part" "$tarball"
fi
echo "$CX_SHA256  $tarball" | shasum -a 256 -c -
src="$work/src"
if [ ! -f "$src/wine/configure" ]; then
    log "解包"
    rm -rf -- "$src"
    mkdir -p "$src"
    tar -xzf "$tarball" -C "$src" --strip-components=1 sources/wine
fi

# 2. 最少的配置：不要任何可选依赖，只要能编工具和 PE 导入库
build="$work/devkit-build"
if [ ! -f "$build/Makefile" ]; then
    log "配置"
    mkdir -p "$build"
    (cd "$build" && \
        CC="clang -arch x86_64" CFLAGS="-O2 -g0" \
        x86_64_CC=x86_64-w64-mingw32-gcc i386_CC=i686-w64-mingw32-gcc \
        BISON="$(brew --prefix bison)/bin/bison" \
        "$src/wine/configure" --host=x86_64-apple-darwin --enable-archs=i386,x86_64 --disable-tests \
        --without-x --without-wayland --without-freetype --without-gnutls --without-sdl --without-gstreamer \
        --without-ffmpeg --without-cups --without-oss --without-alsa --without-pulse --without-sane --without-usb \
        --without-v4l2 --without-pcap --without-capi --without-gphoto --without-krb5 --without-netapi \
        --without-dbus --without-udev --without-pcsclite --without-inotify --without-opencl --without-opengl \
        --without-vulkan --without-coreaudio \
        > "$work/devkit-configure.log" 2>&1 || true)
    [ -f "$build/Makefile" ] || { tail -30 "$work/devkit-configure.log"; exit 1; }
fi

# 3. 只编要的几个目标
targets=(tools/winebuild/winebuild)
for arch in x86_64 i386; do
    for lib in winecrt0 ntdll dbghelp; do targets+=("dlls/$lib/$arch-windows/lib$lib.a"); done
done
log "编译 ${#targets[@]} 个目标"
make -C "$build" -j"$jobs" -s "${targets[@]}" > "$work/devkit-make.log" 2>&1 \
    || { grep -E "error:|\*\*\*" "$work/devkit-make.log" | tail -20; exit 1; }

# 4. 拼成安装目录的结构
kit="$work/devkit"
rm -rf -- "$kit"
mkdir -p "$kit/bin" "$kit/lib/wine/x86_64-unix" "$kit/lib/wine/x86_64-windows" "$kit/lib/wine/i386-windows"
cp "$build/tools/winebuild/winebuild" "$kit/bin/"
for arch in x86_64 i386; do
    for lib in winecrt0 ntdll dbghelp; do cp "$build/dlls/$lib/$arch-windows/lib$lib.a" "$kit/lib/wine/$arch-windows/"; done
done
cp "$release/lib/wine/x86_64-unix/ntdll.so" "$release/lib/wine/x86_64-unix/winemac.so" "$kit/lib/wine/x86_64-unix/"
log "完成：$kit"
find "$kit" -type f | sort
