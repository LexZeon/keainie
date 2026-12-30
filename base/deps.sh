#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 从源码编底座运行时要的几个外面的库：base/deps.sh <源码包放哪> <装到哪>
# 借来的 Wine 只有三处要外面的库：bcrypt、crypt32、secur32 要 GnuTLS（它又要 nettle、hogweed、gmp），dwrite 要 FreeType，
# winebus（手柄）要 SDL2。别人编好的那份为了它们带着 21 个库，多出来的 15 个是可选的功能（压缩、国际化域名、PKCS#11、翻译……），
# 借来的 Wine 一样也用不到，这里都关掉，只剩 6 个动态库。libtasn1 和 libpng 静态并入，七份源码都保留。
# 每个包钉死版本和 sha256，从官方的地方下；许可证原文一起装到 <装到哪>/licenses，源码地址写进 <装到哪>/SOURCE.txt。
set -euo pipefail
trap 'echo "deps.sh 停在第 $LINENO 行"' ERR
here=$(cd "$(dirname "$0")" && pwd)
tars=${1:?源码包放哪} to=${2:?装到哪}
[ ! -e "$to" ] || { echo "$to 已经有了"; exit 1; }
mkdir -p "$tars" "$to"/{lib,licenses}
tars=$(cd "$tars" && pwd) to=$(cd "$to" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-deps.XXXXXX") || exit 1
work=$(cd "$work" && pwd) # TMPDIR 末尾带斜杠时上面拼出两个，编出来的库里记的是一个，不理平后面对不上
trap '[ -n "${KEEP:-}" ] && echo "留着 $work" || rm -rf "${work:?}"' EXIT
jobs=${JOBS:-$(sysctl -n hw.ncpu)}
# 要传给 configure：gmp 带的老 libtool 看不到它就当成 10.0，链成扁平名字空间，自己叫自己的函数也绕跳板。Xcode 16.4 的链接器
# 还会把「跳进 mpn_mul_1 中间」改成「跳板 + 4」，一生成 RSA 密钥就崩（2026-12-26，GitHub 编的包里）
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-15.0}
flags="-arch x86_64 -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
root=$work/root
export CC="clang $flags" CXX="clang++ $flags" CFLAGS="-O2" CXXFLAGS="-O2"
export PKG_CONFIG_LIBDIR="$root/lib/pkgconfig" PKG_CONFIG_PATH=""

fetch() { # 名-版本 后缀 sha256 地址…：头一个下得到、摘要对的就用
    local name=$1 file=$1.$2 sum=$3 url
    shift 3
    if [ ! -f "$tars/$file" ]; then
        for url in "$@"; do
            curl --fail --silent --show-error --location --retry 3 --proto '=https' --max-time 300 -o "$tars/$file.part" "$url" \
                && mv "$tars/$file.part" "$tars/$file" && break
        done
    fi
    [ "$(shasum -a 256 "$tars/$file" | cut -d' ' -f1)" = "$sum" ] || { echo "$file 的摘要不对"; exit 1; }
    # 下载重试的残片不交给上传作业。镜像和首选地址必须对应同一份源码。
    rm -f "$tars/$file.part"
    tar -xf "$tars/$file" -C "$work"
    echo "${name}：${1}（sha256 ${sum}）" >> "$to/SOURCE.txt"
}

make_it() { # 名-版本 configure 的参数…：编好装进 $root
    local dir=$work/$1
    shift
    (cd "$dir" && ./configure --build="$(uname -m)-apple-darwin" --host=x86_64-apple-darwin --prefix="$root" --disable-dependency-tracking "$@" \
        && make -j"$jobs" && make install) > "$dir.log" 2>&1 || { tail -40 "$dir.log"; echo "$(basename "$dir") 没编成"; exit 1; }
}

fetch gmp-6.3.0 tar.xz a3c2b80201b89e68616f4ad30bc66aee4927c3ce50e33929ca819d5c43538898 \
    https://ftp.gnu.org/gnu/gmp/gmp-6.3.0.tar.xz https://gmplib.org/download/gmp/gmp-6.3.0.tar.xz
fetch nettle-4.0 tar.gz 3addbc00da01846b232fb3bc453538ea5468da43033f21bb345cb1e9073f5094 \
    https://ftp.gnu.org/gnu/nettle/nettle-4.0.tar.gz https://ftpmirror.gnu.org/nettle/nettle-4.0.tar.gz
fetch libtasn1-4.21.0 tar.gz 1d8a444a223cc5464240777346e125de51d8e6abf0b8bac742ac84609167dc87 \
    https://ftp.gnu.org/gnu/libtasn1/libtasn1-4.21.0.tar.gz https://ftpmirror.gnu.org/libtasn1/libtasn1-4.21.0.tar.gz
fetch gnutls-3.8.14 tar.xz 7e2d258071f5db9620aa7ff34259331d004f7beafa3eb18560cfaf60acfbf02a \
    https://www.gnupg.org/ftp/gcrypt/gnutls/v3.8/gnutls-3.8.14.tar.xz
fetch libpng-1.6.59 tar.xz d80dd2a38a37f803cb9b6ac7b14bd6e74ddc3b654780a8380bdf93523fdb4389 \
    https://downloads.sourceforge.net/project/libpng/libpng16/1.6.59/libpng-1.6.59.tar.xz https://download.sourceforge.net/libpng/libpng-1.6.59.tar.xz
fetch freetype-2.15.0 tar.xz 93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5 \
    https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz https://downloads.sourceforge.net/project/freetype/freetype2/2.15.0/freetype-2.15.0.tar.xz
fetch SDL2-2.32.10 tar.gz 5f5993c530f084535c65a6879e9b26ad441169b3e25d789d83287040a9ca5165 \
    https://github.com/libsdl-org/SDL/releases/download/release-2.32.10/SDL2-2.32.10.tar.gz

# 三条互不相干，并排编
(
    # 它的 configure 拿老写法的 C 试编译器，新的 clang 照 C23 读会答不行，所以指明 C17
    CFLAGS="-O2 -std=gnu17" make_it gmp-6.3.0 --enable-shared --disable-static --with-pic
    # fat：跑起来再看处理器有没有 AES、SHA 指令
    CPPFLAGS="-I$root/include" LDFLAGS="-L$root/lib" \
        make_it nettle-4.0 --enable-shared --disable-static --enable-fat --disable-documentation --disable-openssl --libdir="$root/lib"
    # 只有 GnuTLS 用，静态的并进去，不多一个文件
    make_it libtasn1-4.21.0 --disable-shared --enable-static --with-pic --disable-doc
    GMP_CFLAGS="-I$root/include" GMP_LIBS="-L$root/lib -lgmp" CPPFLAGS="-I$root/include" LDFLAGS="-L$root/lib" \
        make_it gnutls-3.8.14 --enable-shared --disable-static --with-included-unistring --without-p11-kit --without-idn \
        --without-zlib --without-brotli --without-zstd --without-tpm --without-tpm2 --disable-nls --disable-doc --disable-tools --disable-tests \
        --disable-cxx --disable-libdane --disable-openssl-compatibility
) &
crypto=$!
(
    # 苹果的表情字体里是一张张 PNG：不带颜色地画（普通的 DrawGlyphRun）时要 FreeType 解开它，静态的并进去；zlib 用系统的
    make_it libpng-1.6.59 --disable-shared --enable-static --with-pic --disable-tools
    LIBPNG_CFLAGS="-I$root/include/libpng16" LIBPNG_LIBS="-L$root/lib -lpng16 -lz" ZLIB_CFLAGS=" " ZLIB_LIBS="-lz" \
        make_it freetype-2.15.0 --enable-shared --disable-static --with-zlib=yes --with-png=yes --without-bzip2 --without-brotli --without-harfbuzz --without-librsvg
) &
fonts=$!
# 只用它认手柄：画面、声音那些不编
make_it SDL2-2.32.10 --enable-shared --disable-static --disable-video --disable-render --disable-audio --disable-power --disable-filesystem &
pads=$!
wait "$crypto"
wait "$fonts"
wait "$pads"

# 装的名字、互相找的路都改成「就在旁边」，去掉符号表（函数名还在，崩了认得出在哪个函数）
for lib in libgmp libnettle libhogweed libgnutls libfreetype libSDL2-2.0; do
    real=$(readlink -f "$(find "$root/lib" -maxdepth 1 -name "$lib.*dylib" | sort | head -1)")
    name=$(basename "$(otool -D "$real" | tail -1)")
    cp "$real" "$to/lib/$name"
done
# 按 pack.sh 和 SONAME 逐个核对，避免版本升级后装进包的名字和运行时找的不同。
for file in "$to"/lib/{libgmp.10,libnettle.9,libhogweed.7,libgnutls.30,libfreetype.6,libSDL2-2.0.0}.dylib; do
    [ -s "$file" ] || { echo "缺 $file"; exit 1; }
    install_name_tool -id "@loader_path/$(basename "$file")" "$file" 2> /dev/null
    # 照第二行起的每一条看，里头也有它自己：先改名，再改别人的
    otool -L "$file" | awk -v root="$root/" 'index($1, root) == 1 { print $1 }' | while read -r dep; do
        [ -f "$to/lib/$(basename "$dep")" ] || { echo "$(basename "$file") 还要 $(basename "$dep")"; exit 1; }
        install_name_tool -change "$dep" "@loader_path/$(basename "$dep")" "$file" 2> /dev/null
    done
    strip -x "$file" 2> /dev/null
    codesign --force --sign - "$file" 2> /dev/null
    # 除了旁边的和系统的，谁也不许再要
    strange=$(otool -L "$file" | awk 'NR > 1 && $1 !~ "^(@loader_path/|/usr/lib/|/System/)" { print $1 }')
    [ -z "$strange" ] || { echo "$(basename "$file") 连着外面的库：$strange"; exit 1; }
    while read -r dep; do
        [ -s "$to/lib/$dep" ] || { echo "$file 还要 $dep"; exit 1; }
    done < <(otool -L "$file" | awk '$1 ~ /^@loader_path\// { sub(/^@loader_path\//, "", $1); print $1 }')
    [[ $(otool -hv "$file") = *TWOLEVEL* ]] || { echo "$(basename "$file") 链成了扁平名字空间，自己的函数会被别的库里同名的顶掉"; exit 1; }
done

# 编得出、装得上还不算：加密库真用一遍（deps-check.c）
$CC -O1 -Wall -Wno-deprecated-declarations -I"$root/include" -o "$work/deps-check" "$here/deps-check.c" "$to/lib/libgnutls.30.dylib"
install_name_tool -change "@loader_path/libgnutls.30.dylib" "$to/lib/libgnutls.30.dylib" "$work/deps-check" 2> /dev/null
codesign --force --sign - "$work/deps-check" 2> /dev/null
"$work/deps-check"
cp "$work"/gmp-6.3.0/COPYING.LESSERv3 "$to/licenses/gmp-LGPL-3.0.txt"
cp "$work"/gmp-6.3.0/COPYINGv3 "$to/licenses/GPL-3.0.txt"
cp "$work"/nettle-4.0/COPYING.LESSERv3 "$to/licenses/nettle-LGPL-3.0.txt"
# 这两个版本带的原文完全一样。以后若有变化，先更新清单再分开装。
cmp "$work"/gnutls-3.8.14/COPYING.LESSERv2 "$work"/libtasn1-4.21.0/COPYING.LESSERv2
cp "$work"/gnutls-3.8.14/COPYING.LESSERv2 "$to/licenses/gnutls-libtasn1-LGPL-2.1.txt"
cp "$work"/libpng-1.6.59/LICENSE "$to/licenses/libpng.txt"
cp "$work"/freetype-2.15.0/docs/FTL.TXT "$to/licenses/freetype-FTL.txt"
cp "$work"/SDL2-2.32.10/LICENSE.txt "$to/licenses/SDL2-Zlib.txt"
du -ch "$to"/lib/*.dylib | tail -1 | cut -f1
