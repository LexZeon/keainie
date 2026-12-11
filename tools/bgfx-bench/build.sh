#!/bin/zsh
# 构建 bgfx 帧率测试（64 位、32 位，以及用 x87 浮点的 32 位对照版）。bgfx、bx、bimg 是 BSD-2 许可，按钉死的提交从 GitHub 官方仓库浅克隆到
# ~/.keainie/build/bgfx（不进本仓库），用 Homebrew 的 mingw-w64 交叉编译；我们自己的 bench.cpp（MIT）链接它们。
# 输出：target/bgfx-bench/bgfx-bench-{x86_64,i686,i686-x87}.exe，以及从 bgfx 仓库复制过来的立方体着色器 shaders/。
set -euo pipefail
BX_SHA=8f7b191c947a692ecd86077a253b15b7a73db6c0
BIMG_SHA=8ac8ecf85671fb4923bf8e4ca53c1af38563298a
BGFX_SHA=61b4c8ba29208d443000a970c15680b58a38b6e4

here=${0:A:h}; root=${here:h:h}
work=${KEAINIE_BUILD:-$HOME/.keainie/build}/bgfx
out=$root/target/bgfx-bench
mingw=$(brew --prefix mingw-w64)
mkdir -p "$work" "$out"

for spec in bx:$BX_SHA bimg:$BIMG_SHA bgfx:$BGFX_SHA; do
    repo=${spec%%:*}; sha=${spec#*:}
    if [ "$(git -C "$work/$repo" rev-parse HEAD 2>/dev/null)" != "$sha" ]; then
        rm -rf "${work:?}/$repo"
        git init -q "$work/$repo"
        git -C "$work/$repo" fetch -q --depth 1 "https://github.com/bkaradzic/$repo.git" "$sha"
        git -C "$work/$repo" checkout -q FETCH_HEAD
    fi
done

# GENie 生成的 makefile 用 $(MINGW)/bin/x86_64-w64-mingw32-g++ 和 $(MINGW)/bin/ar；Homebrew 的工具名不一样，用一层链接对上。
# 32 位也用同样的名字，链接到 i686 的工具（GENie 在 macOS 上只认这个名字）。
for arch in x86_64 i686; do
    shim=$work/mingw-$arch/bin; mkdir -p "$shim"
    for t in gcc g++; do ln -sf "$mingw/toolchain-$arch/bin/$arch-w64-mingw32-$t" "$shim/x86_64-w64-mingw32-$t"; done
    ln -sf "$mingw/toolchain-$arch/bin/$arch-w64-mingw32-ar" "$shim/ar"
done

cd "$work/bgfx"
[ -f .build/projects/gmake-mingw-gcc/Makefile ] || ../bx/tools/bin/darwin/genie --gcc=mingw-gcc gmake >/dev/null
# 三个版本：x86_64；i686 用 SSE 做浮点运算（现代编译器的常见做法）；i686-x87 用 x87 浮点指令（老游戏常见，
# Rosetta 模拟 x87 很慢，见 docs/research/bgfx-d3d11.md）。bgfx 的 32 位库默认是 x87，要换就得清掉重编。
jobs=$(sysctl -n hw.ncpu)
for variant in x86_64 i686-x87 i686; do
    arch=${variant%%-*}
    if [ $arch = x86_64 ]; then config=release64; libdir=win64_mingw-gcc; fpmath=""; else config=release32; libdir=win32_mingw-gcc; fpmath="-mfpmath=sse"; fi
    [ $variant = i686-x87 ] && fpmath=""
    if [ $arch = i686 ]; then MINGW=$work/mingw-$arch make -R -s -C .build/projects/gmake-mingw-gcc config=$config clean; fi
    CFLAGS="$fpmath" MINGW=$work/mingw-$arch make -R -s -C .build/projects/gmake-mingw-gcc config=$config -j"$jobs" bx bimg bgfx
    m32=(); [ $arch = i686 ] && m32=(-msse4.2 -mstackrealign)
    "$mingw/toolchain-$arch/bin/$arch-w64-mingw32-g++" -O2 -std=c++20 $m32 ${=fpmath} -DBX_CONFIG_DEBUG=0 -DNDEBUG \
        -D__STDC_LIMIT_MACROS -D__STDC_FORMAT_MACROS -D__STDC_CONSTANT_MACROS \
        -I"$work/bgfx/include" -I"$work/bx/include" -I"$work/bx/include/compat/mingw" -I"$work/bimg/include" \
        -o "$out/bgfx-bench-$variant.exe" "$here/bench.cpp" \
        -L".build/$libdir/bin" -lbgfxRelease -lbimgRelease -lbxRelease -lgdi32 -lpsapi \
        -static -static-libgcc -static-libstdc++ -s
done

# 立方体着色器（bgfx 仓库里已编译好的二进制，BSD-2），放在 exe 旁边。
for kind in dxbc spirv glsl; do
    mkdir -p "$out/shaders/$kind"
    cp "examples/runtime/shaders/$kind/vs_cubes.bin" "examples/runtime/shaders/$kind/fs_cubes.bin" "$out/shaders/$kind/"
done
cp LICENSE "$out/LICENSE-bgfx"
ls -l "$out"
