#!/bin/bash
# 从 CodeWeavers 公开的 CrossOver LGPL 源码构建 Keainie 的 Wine 运行时（x86_64 + i386 PE，新式 WoW64）。
#
# 用法：scripts/build-wine.sh <工作目录> <依赖库来源>
#   工作目录：放源码、中间文件和产物，要几 GB 空间。
#   依赖库来源：一份 Gcenx 构建（社区维护的 x86_64 上游 Wine，Gcenx/macOS_Wine_builds）的 wine 目录，从它的 lib/ 里取
#               freetype、gnutls、SDL2、MoltenVK 等 x86_64 动态库来链接和打包。原型阶段的做法，以后换成从源码构建依赖。
# KEAINIE_BASE=1：再打上 base/wine-patches/ 里的补丁，编的是给自己写的底座（base/）借用的那一份，不给默认运行时用。
#
# 需要：Xcode 命令行工具；Homebrew 的 bison、pkgconf、mingw-w64，以及 gnutls、sdl2-compat（只用它们的头文件）；
# GStreamer 的官方 macOS 安装包（脚本自己下载，只用来链接 winegstreamer，不打包进运行时，ADR 0027）；
# Rosetta 2（配置阶段要运行 x86_64 测试程序，构建工具也是 x86_64 的）。
# 结果：<工作目录>/dist/keainie-wine-cx<版本>/，里面是 bin/ lib/ share/（没有 .app 包）。
set -euo pipefail

CX_VERSION=26.3.0
CX_SHA256=ac99c8ca4b3848f3e81784135f023df266b61c2345726ea55a50b3e030dd6872
CX_URL="https://media.codeweavers.com/pub/crossover/source/crossover-sources-$CX_VERSION.tar.gz"
# 32 位 PE 部分（i386_CFLAGS）用 SSE 做浮点运算，不用 x87：Rosetta 下 x87 慢几十到几百倍，老游戏常调用的 d3dx9 矩阵运算、
# msvcrt 的数学函数都在这一侧（ADR 0023，docs/research/x87-rosetta.md）。Mac 上的 32 位程序都跑在 Rosetta 下，SSE2 一定有。
# 最低系统版本：编译、链接都要带上（只在 configure 时设，make 时就会用 CI 机器的默认值）。和 DXMT 一样定为 15.0（ADR 0022）。
export MACOSX_DEPLOYMENT_TARGET=15.0
# winegstreamer 链接的 GStreamer：和 keainie 的 gstreamer 组件同一个版本（crates/keainie-wine/src/components.rs）。
GST_VERSION=1.28.9
GST_URL="https://gstreamer.freedesktop.org/data/pkg/osx/$GST_VERSION"
GST_RT_SHA256=05d27c8e9b4374bbcf1788cf1604bb4b1a4bdcbdc13bc37b67d3a225c8aa86a6
GST_DEV_SHA256=54e27ccc9af096f7f12cff32b6111b7f1b867d968cb8888e80719ad46a97c777
# 配置参数变了就要重新配置（只看 Makefile 在不在会沿用旧配置）。
config_stamp="cx$CX_VERSION gst$GST_VERSION i386-sse macos$MACOSX_DEPLOYMENT_TARGET"

work=${1:?工作目录}
deps_from=${2:?依赖库来源（Gcenx 构建的 wine 目录）}
mkdir -p "$work"
work=$(cd "$work" && pwd)
deps_from=$(cd "$deps_from" && pwd)
jobs=$(sysctl -n hw.logicalcpu)
bison=$(brew --prefix bison)/bin/bison
brew_prefix=$(brew --prefix)

log() { printf '\n==> %s\n' "$*"; }

# 1. 源码：只从官方地址下载，核对 sha256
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
    rm -rf "$src" && mkdir -p "$src"
    tar -xzf "$tarball" -C "$src" --strip-components=1 sources/wine sources/freetype
fi

# Keainie 的补丁（patches/wine/，LGPL-2.1-or-later），已经打过的跳过
patches=("$(dirname "$0")"/../patches/wine/*.patch)
[ -z "${KEAINIE_BASE:-}" ] || patches+=("$(dirname "$0")"/../base/wine-patches/*.patch)
for p in "${patches[@]}"; do
    # 底座会按自己的顺序打原件。有的移植只取了原件的一部分，不能靠反向试打判重。
    if [[ -n ${KEAINIE_BASE:-} && $p == */patches/wine/* ]] && grep -q '^移自 base/wine-patches/' "$p"; then
        continue
    fi
    if patch -d "$src/wine" -p1 -R -s -f --dry-run < "$p" >/dev/null 2>&1; then
        echo "已应用：$(basename "$p")"
    else
        log "应用补丁 $(basename "$p")"
        patch -d "$src/wine" -p1 -s < "$p"
    fi
done

if [ -n "${KEAINIE_BASE:-}" ]; then
    python3 "$(dirname "$0")/../base/gl-thunks.py" "$src/wine/dlls/opengl32/unix_thunks.c"
fi

# 编完才抄的文件现在就查：路写错了一分钟就停，不用等编完（2026-12-30 白编了三十五分钟）
vulkan_manifest=$src/wine/dlls/winevulkan/winevulkan.json
[ -f "$vulkan_manifest" ] || { echo "缺 $vulkan_manifest"; exit 1; }

# 2. 依赖：x86_64 动态库来自 Gcenx 构建，头文件来自源码或 Homebrew
deps="$work/deps"
rm -rf "$deps" && mkdir -p "$deps/lib" "$deps/include"
cp -a "$deps_from"/lib/*.dylib "$deps/lib/"
# Gcenx 构建发布前把这些库的安装名改成了不带路径的名字（比如 libfreetype.dylib），Wine 的 configure 从
# 安装名里取「/ 后面的文件名」作为运行时 dlopen 的名字，取不到就会记下一整行 otool 输出。
# 只在构建用的副本里改成绝对路径（再做 ad-hoc 签名），打包进运行时的仍是 Gcenx 构建里的原件。
for so in libfreetype.6.dylib libgnutls.30.dylib; do
    f="$deps/lib/$so"
    cp "$(cd "$deps/lib" && realpath "$so")" "$f.tmp" && rm -f "$f" && mv "$f.tmp" "$f"
    install_name_tool -id "$f" "$f" 2>/dev/null
    codesign -f -s - "$f" 2>/dev/null
done
ln -s "$src/freetype/include" "$deps/include/freetype2"
ln -s "$brew_prefix/opt/gnutls/include/gnutls" "$deps/include/gnutls"
ln -s "$brew_prefix/opt/sdl2-compat/include/SDL2" "$deps/include/SDL2"

# 2b. GStreamer：只取链接 winegstreamer 要的库（x86_64）和头文件。运行时用的 GStreamer 由 keainie 的组件另装，
#     winegstreamer.so 按 @rpath 找库，keainie 启动程序时用 DYLD_FALLBACK_LIBRARY_PATH 指过去。
fetch_gst() {
    local f="$work/$1"
    if [ ! -f "$f" ]; then
        log "下载 $1"
        curl -fL --retry 3 --proto =https --tlsv1.2 -o "$f.part" "$GST_URL/$1"
        mv "$f.part" "$f"
    fi
    echo "$2  $f" | shasum -a 256 -c -
}
fetch_gst "gstreamer-1.0-$GST_VERSION-universal.pkg" "$GST_RT_SHA256"
fetch_gst "gstreamer-1.0-devel-$GST_VERSION-universal.pkg" "$GST_DEV_SHA256"
gst="$deps/gstreamer"
gst_tmp="$work/gst-expand"
rm -rf "$gst_tmp" && mkdir -p "$gst_tmp" "$gst/lib" "$gst/include"
# 安装包的子包用 Apple 的 pbzx 压缩，tar 解不开，只能用 pkgutil 整个解开（devel 包解开后约 5 GB，用完就删）。
pkgutil --expand-full "$work/gstreamer-1.0-$GST_VERSION-universal.pkg" "$gst_tmp/rt"
for p in base-system-1.0 gstreamer-1.0-core; do
    ditto --arch x86_64 "$gst_tmp/rt/$p-$GST_VERSION-universal.pkg/Payload/lib" "$gst/lib"
done
pkgutil --expand-full "$work/gstreamer-1.0-devel-$GST_VERSION-universal.pkg" "$gst_tmp/dev"
gst_dev() { echo "$gst_tmp/dev/$1-devel-$GST_VERSION-universal.pkg/Payload"; }
ditto "$(gst_dev base-system-1.0)/include/glib-2.0" "$gst/include/glib-2.0"
ditto "$(gst_dev base-system-1.0)/lib/glib-2.0/include" "$gst/lib/glib-2.0/include"
ditto "$(gst_dev gstreamer-1.0-core)/include/gstreamer-1.0" "$gst/include/gstreamer-1.0"
rm -rf "$gst_tmp"

# 3. 主体：unix 部分和构建工具编成 x86_64（工具在 Rosetta 下运行；原生编工具需要 aarch64 的 PE 编译器），
#    PE 部分用 mingw-w64 GCC
build="$work/build"
prefix="$work/dist/keainie-wine-cx$CX_VERSION"
mkdir -p "$build"
if [ -f "$build/Makefile" ] && [ "$(cat "$build/.keainie-config" 2>/dev/null)" != "$config_stamp" ]; then
    log "配置参数变了（${config_stamp}），重新配置"
    rm -f "$build/Makefile"
fi
if [ ! -f "$build/Makefile" ]; then
    log "配置"
    (cd "$build" && \
        CC="clang -arch x86_64" CXX="clang++ -arch x86_64" \
        CFLAGS="-O2 -g0" CXXFLAGS="-O2 -g0" \
        CPPFLAGS="-I$deps/include" \
        LDFLAGS="-L$deps/lib -Wl,-rpath,@loader_path/ -Wl,-rpath,@loader_path/../../" \
        x86_64_CC=x86_64-w64-mingw32-gcc i386_CC=i686-w64-mingw32-gcc \
        i386_CFLAGS="-g -O2 -msse2 -mfpmath=sse" \
        BISON="$bison" \
        FREETYPE_CFLAGS="-I$deps/include/freetype2" FREETYPE_LIBS="-L$deps/lib -lfreetype" \
        GNUTLS_CFLAGS="-I$deps/include" GNUTLS_LIBS="-L$deps/lib -lgnutls" \
        SDL2_CFLAGS="-I$deps/include/SDL2" SDL2_LIBS="-L$deps/lib -lSDL2" \
        GSTREAMER_CFLAGS="-I$gst/include/gstreamer-1.0 -I$gst/include/glib-2.0 -I$gst/lib/glib-2.0/include" \
        GSTREAMER_LIBS="-L$gst/lib -lgstvideo-1.0 -lgstaudio-1.0 -lgsttag-1.0 -lgstbase-1.0 -lgstreamer-1.0 -lgobject-2.0 -lglib-2.0 -lintl" \
        "$src/wine/configure" --host=x86_64-apple-darwin --prefix="$prefix" \
        --enable-archs=i386,x86_64 --disable-tests \
        --without-x --without-wayland --with-gstreamer --without-ffmpeg --without-cups \
        --without-oss --without-alsa --without-pulse --without-sane --without-usb --without-v4l2 \
        --without-pcap --without-capi --without-gphoto --without-krb5 --without-netapi \
        --without-dbus --without-udev --without-pcsclite --without-inotify --without-opencl \
        > "$work/configure.log" 2>&1) || { tail -40 "$work/configure.log"; exit 1; }
    grep -A40 "configure: Finished" "$work/configure.log" || true
    # 运行时按这些名字 dlopen，名字不对字体和 TLS 都会坏掉，宁可在这里停下
    for lib in FREETYPE GNUTLS; do
        line=$(grep "define SONAME_LIB$lib " "$build/include/config.h") || { echo "没找到 $lib"; exit 1; }
        echo "$line"
        case "$line" in *'"lib'*'.dylib"') ;; *) echo "SONAME_LIB$lib 不对"; rm -f "$build/Makefile"; exit 1 ;; esac
    done
    echo "$config_stamp" > "$build/.keainie-config"
fi

log "编译（$jobs 线程）"
make -C "$build" -j"$jobs" -s > "$work/make.log" 2>&1 || { grep -E "error:|\*\*\*" "$work/make.log" | tail -30; exit 1; }

# 4. 安装，并把依赖库放进 lib/
log "安装到 $prefix"
rm -rf "$prefix"
make -C "$build" -s install-lib > "$work/install.log" 2>&1 || { tail -30 "$work/install.log"; exit 1; }
# Vulkan 的驱动清单跟着运行时走：底座里系统库那个夹写不进去，winevulkan.dll 登记时只认已经在的这份
for bits in x86_64 i386; do cp "$vulkan_manifest" "$prefix/lib/wine/$bits-windows/"; done
cp -a "$deps_from"/lib/*.dylib "$prefix/lib/"
# Mono（.NET）和 Gecko（网页控件）也用 Gcenx 构建里的同一份（版本要和 Wine 要求的一致，keainie 启动时会核对）。
# APFS 上 cp -c 是克隆，不多占空间。和 keainie runtime install 的做法一样。
for addon in mono gecko; do
    if [ -d "$deps_from/share/wine/$addon" ]; then cp -cR "$deps_from/share/wine/$addon" "$prefix/share/wine/"; fi
done
# 调试段和符号表都去掉：装进内存的每一节、每一张表一字不变（1579 个 dll 逐节比过），两种位数的 dll 又少三分之一
# （底座那份 566 → 360 MB，压缩后 103 → 64 MB，2026-12-25）。要对崩溃地址就自己编一份留着符号的
find "$prefix/lib/wine/x86_64-windows" -type f \( -name '*.dll' -o -name '*.exe' -o -name '*.sys' -o -name '*.drv' \) \
    -exec x86_64-w64-mingw32-strip --strip-all {} +
find "$prefix/lib/wine/i386-windows" -type f \( -name '*.dll' -o -name '*.exe' -o -name '*.sys' -o -name '*.drv' \) \
    -exec i686-w64-mingw32-strip --strip-all {} +

# 音视频解码：没编出 winegstreamer 就说明 GStreamer 没配上，宁可在这里停下
test -f "$prefix/lib/wine/x86_64-unix/winegstreamer.so" || { echo "没有 winegstreamer.so"; exit 1; }
grep -q '@rpath/libgstreamer-1.0.0.dylib' < <(otool -L "$prefix/lib/wine/x86_64-unix/winegstreamer.so") \
    || { echo "winegstreamer.so 没有按 @rpath 链接 libgstreamer"; exit 1; }

log "完成"
"$prefix/bin/wine" --version
du -sh "$prefix"
