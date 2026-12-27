#!/bin/sh
# 从钉死的 Mesa 官方源码构建 KosmicKrisp（LunarG 写的 Vulkan 驱动，跑在 Metal 4 上；B92，ADR 0110）。MIT。
#
#   scripts/build-kosmickrisp.sh native <工作目录>   苹果芯片原生（arm64）的驱动，另外装上 mesa_clc 这些构建工具
#   scripts/build-kosmickrisp.sh x86_64 <工作目录>   给 Rosetta 下的 Wine 用的 x86_64 驱动（交叉编译，要先跑 native）
#
# 官方文档只写了原生构建（https://docs.mesa3d.org/drivers/kosmickrisp.html）。我们的 Wine 是 x86_64 的，Vulkan 驱动也得是
# x86_64：mesa_clc（把驱动里的 OpenCL C 编成 SPIR-V）只在构建机上运行，用 native 那次装好的；目标库就不用 LLVM 和
# SPIRV-Tools。要 Xcode 26 起（Metal 4）、Homebrew 的 llvm libclc spirv-llvm-translator spirv-tools（只给构建机上的
# mesa_clc 用，不进产物）。产物：<工作目录>/<native|x86_64>/ 下的 libvulkan_kosmickrisp.dylib 和 ICD 清单。
set -eu

MESA_VERSION=26.3.3
# Mesa 26.3.3 发布说明里的 SHA256（https://docs.mesa3d.org/relnotes/26.3.3.html）
MESA_SHA256=36d5dd6f96244ceb3ab27e93cd20da63c8c57800151d032955d4d7adc81df025
MESA_URL="https://archive.mesa3d.org/mesa-$MESA_VERSION.tar.xz"
# KosmicKrisp 要 macOS 26 起（Metal 4）
export MACOSX_DEPLOYMENT_TARGET=26.0

die() {
    printf '错误：%s\n' "$*" >&2
    exit 1
}

[ $# -eq 2 ] || die "用法：$0 native|x86_64 <工作目录>"
mode=$1
case "$mode" in
native | x86_64) ;;
*) die "第一个参数要是 native 或 x86_64" ;;
esac
mkdir -p "$2"
work=$(cd "$2" && pwd)

# 1. 源码：钉死版本和 sha256，下载过的复用
tarball="$work/mesa-$MESA_VERSION.tar.xz"
if [ ! -f "$tarball" ]; then
    curl -fL --retry 3 --proto '=https' --tlsv1.2 -sS -o "$tarball.part" "$MESA_URL"
    mv "$tarball.part" "$tarball"
fi
echo "$MESA_SHA256  $tarball" | shasum -a 256 -c - >/dev/null || die "$tarball 和钉死的 sha256 对不上"
src="$work/mesa-$MESA_VERSION"
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/patch-mesa.sh" "$tarball" "$src" kk

# 2. Python 工具（版本钉死，装在工作目录里的虚拟环境，不动系统的 Python）
venv="$work/venv"
if [ ! -x "$venv/bin/meson" ]; then
    python3 -m venv "$venv"
    "$venv/bin/pip" install -q "meson==1.12.1" "mako==1.4.3" "packaging==26.4" "pyyaml==6.0.4"
fi
PATH="$venv/bin:$PATH"

common="--buildtype=release -Dplatforms=macos -Dvulkan-drivers=kosmickrisp -Dgallium-drivers= -Dopengl=false
    -Dzstd=disabled --prefer-static -Db_ndebug=true"

# setup <构建目录> <选项…>：已经配置过就 --reconfigure（改了选项也生效），没有就新建
setup() {
    dir=$1
    shift
    if [ -f "$dir/build.ninja" ]; then
        meson setup --reconfigure "$dir" "$src" "$@"
    else
        meson setup "$dir" "$src" "$@"
    fi
}

out_dir="$work/$mode"
if [ "$mode" = native ]; then
    # LLVM 是 Homebrew 的 keg-only 包，要自己加进 PATH；meson 靠 llvm-config 找它
    llvm=$(brew --prefix llvm)
    PATH="$llvm/bin:$PATH"
    echo "LLVM $(llvm-config --version)"
    # shellcheck disable=SC2086 # common 是多个选项，要拆开
    setup "$work/build-native" $common --prefix "$work/native" -Dinstall-mesa-clc=true -Dinstall-precomp-compiler=true
    nice ninja -j 4 -C "$work/build-native" install
else
    tools="$work/native/bin"
    [ -x "$tools/mesa_clc" ] || die "没有 $tools/mesa_clc：先运行 $0 native $work"
    PATH="$tools:$PATH"
    # 交叉编译：同一个 clang 加 -arch x86_64。pkg-config 只看一个空目录，免得找到 Homebrew 的 arm64 库
    cross="$work/x86_64.cross"
    cat >"$cross" <<EOF
[binaries]
c = ['clang', '-arch', 'x86_64']
cpp = ['clang++', '-arch', 'x86_64']
objc = ['clang', '-arch', 'x86_64']
objcpp = ['clang++', '-arch', 'x86_64']
ar = 'ar'
strip = 'strip'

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
    # shellcheck disable=SC2086 # 同上
    setup "$work/build-x86_64" $common --prefix "$work/x86_64" --cross-file "$cross" \
        -Dmesa-clc=system -Dprecomp-compiler=system -Dllvm=disabled -Dspirv-tools=disabled
    nice ninja -j 4 -C "$work/build-x86_64" install
fi

# Mesa 是 MIT 许可：产物（包括 Actions 的构建产物）带上许可证原文
mkdir -p "$out_dir"
cp "$src/docs/license.rst" "$out_dir/MESA-LICENSE.rst"

# 只有完整编过同一组驱动补丁，才让 OpenGL 脚本把这份库放进包。
cat "$here"/../patches/mesa/*-kk-*.patch | shasum -a 256 > "$out_dir/kk-patches.sha256"

# 3. 报告：架构、依赖的库（不能依赖 Homebrew 里的东西，换台 Mac 就没有）、ICD 清单
out=$out_dir
lib=$(find "$out" -name 'libvulkan_kosmickrisp*.dylib' -type f | head -1)
[ -n "$lib" ] || die "没找到 libvulkan_kosmickrisp 的 dylib"
echo "== $lib"
lipo -archs "$lib"
otool -L "$lib"
# 没定义的弱符号每个都让 dyld 把所有映像找一遍，三千个要 190 毫秒（patches/mesa/0004）
weak=$(nm -m "$lib" | grep -c 'weak external .*dynamically looked up' || true)
[ "$weak" -eq 0 ] || die "$lib 有 $weak 个没定义的弱符号，开头会慢"
if otool -L "$lib" | grep -q -e /opt/homebrew -e /usr/local; then
    # native 这份只是为了装上 mesa_clc 这些构建工具（mesa_clc 要 SPIRV-Tools，驱动也跟着链上 Homebrew 的），不拿去用；
    # 要用的 x86_64 那份不许依赖 Homebrew（ADR 0110）
    if [ "$mode" = x86_64 ]; then
        die "$lib 依赖 Homebrew 的库，换台 Mac 就用不了"
    fi
    echo "提醒：native 这份依赖 Homebrew 的库，只当构建工具用，不拿去分发"
fi
find "$out" -name '*kosmickrisp*.json' -exec sh -c 'echo "== $1"; cat "$1"' _ {} \;
echo "KosmicKrisp（Mesa ${MESA_VERSION}，${mode}）构建好了：${lib}"
