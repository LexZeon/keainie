#!/bin/bash
# 从钉死的 DXMT 源码加 patches/dxmt/ 的补丁，构建 Keainie 版 DXMT（LGPL-2.1-or-later）。
#
# 用法：scripts/build-dxmt.sh <工作目录> <Wine>
#   工作目录：放 LLVM、DXMT 的源码、中间文件和产物，要约 3 GB 空间。
#   Wine：两种都行，DXMT 的 winemetal.so 链接的就是这份 Wine 的 ntdll.so、winemac.so。
#     - scripts/build-wine.sh 留下的构建目录 <工作目录>/build；
#     - scripts/build-wine-devkit.sh 拼出的开发包 <工作目录>/devkit（CI 用这个，不用整个重编 Wine）。
#
# 需要：Xcode 和它的 Metal 工具链（xcodebuild -downloadComponent MetalToolchain）；Homebrew 的 meson、ninja、cmake、
# mingw-w64；Rosetta 2（LLVM 的构建工具是 x86_64 的）。
# LLVM 15.0.7（DXMT 要求的版本）从官方源码构建，只要 x86_64 的库，第一次约 15 分钟，之后复用。
# 结果：<工作目录>/dist/keainie-dxmt-<版本>/，目录结构和官方发布包一样（x86_64-unix、x86_64-windows、i386-windows）。
#
# 测试版（ADR 0148、0170）：环境变量 DXMT_FEATURES 写要多编的部分，空格或逗号隔开，只认 d3d12、nvapi、nvngx，
# 对应 DXMT 的 meson 开关 enable_d3d12、enable_nvapi、enable_nvngx（默认都关）。只开在 64 位上（上游 CI 也是），
# 包名加 -<部分>-preview，和默认的包分开放；patches/dxmt/<部分>/ 里的补丁只在开了这一部分时才打。不设就和以前编出来的一样。
set -euo pipefail

DXMT_VERSION=v0.81
DXMT_SHA=ca4f7fb1865e8b5bf4e09026ed1763898b2e6709  # v0.81 标签指向的提交
KEAINIE_REV=k4  # k2：32 位不用异常的源文件关掉异常登记（ADR 0163）；k3：交换链的转向照真 Windows 答（ADR 0295）；k4：等垂直同步真的等
LLVM_TAG=llvmorg-15.0.7
LLVM_SHA=8dfdcc7b7bf66834a761bd8de445840ef68e4d1a
# llvm-install 的内容格式；改了就会重新构建 LLVM（CI 的缓存键也含它）。2：安装目录里也放 LLVM 的许可证，复用时不需要源码。
LLVM_LAYOUT=2
# 最低系统版本：和官方 v0.81 的 winemetal.so、我们发布的 Keainie Wine 一样是 15.0。
# 不写的话会按构建机的系统版本编，旧系统用不了。
export MACOSX_DEPLOYMENT_TARGET=15.0

work=${1:?工作目录}
wine_build=${2:?Wine 构建目录或开发包}
mkdir -p "$work"
work=$(cd "$work" && pwd)
wine_build=$(cd "$wine_build" && pwd)
here=$(cd "$(dirname "$0")/.." && pwd)
name="keainie-dxmt-$DXMT_VERSION-$KEAINIE_REV"
feature_opts=()
feature_names=()
features=${DXMT_FEATURES:-}
for f in ${features//,/ }; do
    case "$f" in
        d3d12 | nvapi | nvngx) ;;
        *) echo "DXMT_FEATURES 只认 d3d12、nvapi、nvngx，不认 $f" >&2; exit 1 ;;
    esac
    [[ " ${feature_names[*]-} " == *" $f "* ]] && continue
    feature_opts+=("-Denable_$f=true")
    feature_names+=("$f")
done
if [ ${#feature_names[@]} -gt 0 ]; then
    name="$name-$(IFS=-; echo "${feature_names[*]}")-preview"
fi

log() { printf '\n==> %s\n' "$*"; }

if [ -x "$wine_build/bin/winebuild" ]; then
    wine_opt="-Dwine_install_path=$wine_build"
    need=(bin/winebuild lib/wine/x86_64-unix/ntdll.so lib/wine/x86_64-unix/winemac.so)
else
    wine_opt="-Dwine_build_path=$wine_build"
    need=(tools/winebuild/winebuild dlls/ntdll/ntdll.so dlls/winemac.drv/winemac.so)
fi
for f in "${need[@]}"; do
    [ -e "$wine_build/$f" ] || { echo "$wine_build 里没有 $f" >&2; exit 1; }
done
if ! xcrun metal --version >/dev/null 2>&1; then
    [ -d /Applications/Xcode.app ] && export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
    xcrun metal --version >/dev/null 2>&1 || {
        echo "找不到 Metal 编译器：要装 Xcode，再运行 xcodebuild -downloadComponent MetalToolchain" >&2
        exit 1
    }
fi

# 取钉死的提交（浅克隆），核对提交号。
fetch_pinned() { # <目录> <仓库> <提交>
    if [ ! -d "$1/.git" ]; then
        git init -q "$1"
        git -C "$1" fetch -q --depth 1 "$2" "$3"
        git -C "$1" checkout -q FETCH_HEAD
    fi
    [ "$(git -C "$1" rev-parse HEAD)" = "$3" ] || { echo "$1 不是钉死的提交 $3" >&2; exit 1; }
}

# 1. LLVM 15：只要 x86_64 的静态库和头文件
llvm="$work/llvm-install"
llvm_stamp="$LLVM_SHA macos-$MACOSX_DEPLOYMENT_TARGET layout-$LLVM_LAYOUT"
if [ ! -f "$llvm/lib/libLLVMCore.a" ] || [ "$(cat "$llvm/.keainie-stamp" 2>/dev/null)" != "$llvm_stamp" ]; then
    rm -rf -- "$work/llvm-build" "$llvm"
    log "构建 LLVM ${LLVM_TAG}（x86_64，只要库）"
    fetch_pinned "$work/llvm-src" https://github.com/llvm/llvm-project.git "$LLVM_SHA"
    cmake -B "$work/llvm-build" -S "$work/llvm-src/llvm" -G Ninja \
        -DCMAKE_INSTALL_PREFIX="$llvm" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_OSX_ARCHITECTURES=x86_64 \
        -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" \
        -DLLVM_HOST_TRIPLE=x86_64-apple-darwin \
        -DLLVM_ENABLE_ASSERTIONS=On \
        -DLLVM_ENABLE_ZSTD=Off \
        -DLLVM_TARGETS_TO_BUILD="" \
        -DLLVM_BUILD_TOOLS=Off \
        -DLLVM_INCLUDE_TESTS=Off -DLLVM_INCLUDE_BENCHMARKS=Off -DLLVM_INCLUDE_EXAMPLES=Off \
        -DLLVM_VERSION_PRINTER_SHOW_HOST_TARGET_INFO=Off \
        -DCMAKE_POLICY_VERSION_MINIMUM=3.5
    cmake --build "$work/llvm-build"
    cmake --install "$work/llvm-build"
    cp "$work/llvm-src/llvm/LICENSE.TXT" "$llvm/LICENSE.TXT"
    echo "$llvm_stamp" > "$llvm/.keainie-stamp"
fi

# 2. DXMT 源码：钉死的提交 + 子模块（提交号由 DXMT 的源码树钉死）+ 我们的补丁。每次从干净的源码开始。
src="$work/dxmt-src"
fetch_pinned "$src" https://github.com/3Shain/dxmt.git "$DXMT_SHA"
git -C "$src" reset -q --hard
git -C "$src" clean -qfdx
git -C "$src" submodule update -q --init --depth 1
applied=()
for p in "$here"/patches/dxmt/*.patch; do
    log "补丁 $(basename "$p")"
    git -C "$src" apply -p1 "$p"
    applied+=("$(basename "$p")")
done
for f in ${feature_names[@]+"${feature_names[@]}"}; do
    for p in "$here/patches/dxmt/$f"/*.patch; do
        [ -e "$p" ] || continue
        log "补丁 $f/$(basename "$p")（只给开了 $f 的测试版）"
        git -C "$src" apply -p1 "$p"
        applied+=("$f/$(basename "$p")")
    done
done

# 3. 64 位（PE 加 unixlib）和 32 位 PE，构建目录每次重建
stage="$work/stage"
rm -rf -- "$work/build64" "$work/build32" "$stage"
log "构建 64 位${feature_opts[*]+（多编：${feature_opts[*]}）}"
(cd "$src" && meson setup --cross-file build-win64.txt --buildtype release --prefix="$stage" \
    -Dnative_llvm_path="$llvm" "$wine_opt" ${feature_opts[@]+"${feature_opts[@]}"} "$work/build64")
meson compile -C "$work/build64"
meson install --strip -C "$work/build64"
log "构建 32 位"
# Homebrew 的 i686 GCC 用 SJLJ 方式处理 C++ 异常：带清理动作的函数每次进出都要登记、注销，Rosetta 下
# 一次 D3D11 调用要多花约 45 纳秒（ADR 0163）。所以源码里不用异常（没有 throw、try、catch）的文件加
# -fno-exceptions 编；用到的文件编译器会拒绝，就照常编，名单写进 build32/keeps-exceptions.txt。64 位的异常
# 处理查表，不登记，照旧。
gxx32="$work/i686-g++-keainie"
cat > "$gxx32" <<'SH'
#!/bin/bash
# scripts/build-dxmt.sh 生成：32 位 DXMT 的 C++ 编译器，不用异常的文件关掉异常（ADR 0163）
src=
prev=
for a in "$@"; do
    [ "$prev" = -c ] && src=$a
    prev=$a
done
if [ -n "$src" ]; then
    i686-w64-mingw32-g++ "$@" -fno-exceptions 2>/dev/null && exit 0
    echo "$src" >> "${KEAINIE_EXCEPTIONS_LIST:-/dev/null}"
fi
exec i686-w64-mingw32-g++ "$@"
SH
chmod +x "$gxx32"
sed "s|^cpp = .*|cpp = '$gxx32'|" "$src/build-win32.txt" > "$work/build-win32-keainie.txt"
grep -q "^cpp = '$gxx32'" "$work/build-win32-keainie.txt" || { echo "build-win32.txt 里没有 cpp 一行" >&2; exit 1; }
(cd "$src" && meson setup --cross-file "$work/build-win32-keainie.txt" --buildtype release --prefix="$stage" \
    "$wine_opt" "$work/build32")
export KEAINIE_EXCEPTIONS_LIST="$work/build32/keeps-exceptions.txt"
: > "$KEAINIE_EXCEPTIONS_LIST"
meson compile -C "$work/build32"
unset KEAINIE_EXCEPTIONS_LIST
meson install --strip -C "$work/build32"
log "32 位照常带异常的源文件（其余都关掉了）："
sort -u "$work/build32/keeps-exceptions.txt" | sed 's|^\(\.\./\)*||'
for d in d3d11 dxgi d3d10core; do
    echo "$d.dll：SJLJ 登记 $(i686-w64-mingw32-objdump -d "$stage/i386-windows/$d.dll" | grep -c 'call .*_Unwind_SjLj_Register>') 处"
done

# 4. 打包：只要 DLL 和 .so，附上许可证和来源说明
dist="$work/dist/$name"
rm -rf -- "$dist"
mkdir -p "$dist"
for d in x86_64-unix x86_64-windows i386-windows; do
    mkdir -p "$dist/$d"
    find "$stage/$d" -maxdepth 1 \( -name '*.dll' -o -name '*.so' \) -exec cp {} "$dist/$d/" \;
done
# meson 的 --strip 对 macOS 的 .so 不去局部符号（多 20 MB），这里补上。
strip -x "$dist/x86_64-unix/winemetal.so"
cp "$src/LICENSE" "$src/LICENSE.OLD" "$src/COPYING.LIB" "$dist/"
# winemetal.so 静态链接了 LLVM；DXMT 源码里还带着微软以 MIT 许可开源的 DXBCParser。两者的许可证也随包附上。
cp "$llvm/LICENSE.TXT" "$dist/LICENSE-LLVM.txt"
cat > "$dist/THIRD-PARTY.txt" <<'TXT'
本包里的二进制还包含：

- LLVM 15.0.7（静态链接进 x86_64-unix/winemetal.so）：Apache License 2.0 with LLVM Exceptions，全文见 LICENSE-LLVM.txt。
- DXBCParser（DXMT 源码 libs/DXBCParser/）：Copyright (c) Microsoft Corporation，MIT 许可证：

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
TXT
{
    echo "Keainie DXMT $DXMT_VERSION-$KEAINIE_REV"
    echo "源码：https://github.com/3Shain/dxmt 提交 ${DXMT_SHA}（${DXMT_VERSION}）"
    echo "补丁：https://github.com/LexZeon/keainie/tree/main/patches/dxmt"
    for p in "${applied[@]}"; do echo "  $p"; done
    echo "许可证：LGPL-2.1-or-later（见 LICENSE、COPYING.LIB）"
    if [ ${#feature_names[@]} -gt 0 ]; then
        echo "测试版：64 位多编了 ${feature_names[*]}（meson ${feature_opts[*]}），不是默认的 DXMT"
    fi
} > "$dist/SOURCE.txt"
# 打过的补丁随包附上（LGPL：改了什么要能看到）
for p in "${applied[@]}"; do
    mkdir -p "$dist/patches/$(dirname "$p")"
    cp "$here/patches/dxmt/$p" "$dist/patches/$p"
done
log "完成：$dist"
find "$dist" -type f | sort
