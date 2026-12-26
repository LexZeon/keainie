#!/bin/bash
# SPDX-License-Identifier: MIT
# 从 ICU 官方源码编系统自带的那份 ICU：base/icu/build.sh <源码包放哪> <装到哪>
# Windows 10 1903 起自带 icu.dll（文档「International Components for Unicode (ICU)」），导出不带版本号的 C 函数。
# 导出哪些照真 Windows 2025 问来的 names.txt（数是哪几个 dll 有：1 icu、2 icuuc、4 icuin，加起来；tools/nt-answers/icunames.c；它是 72.1，我们是 79.1，它有的我们都有）。
# 出两样：
#   lib/wine/{x86_64,i386}-windows/icu.dll    代码，两种位数各一个；旁边的 icuin.dll 是转手的壳
#   share/icu/icudt79l.dat                    数据，两种位数共用一份；底座挂成 C:\windows\Globalization\ICU，和真 Windows 摆的地方一样
# 数据是官方包里编好的，不用编，不裁（33.5 MB，压缩后 8 MB；真 Windows 那份 31 MB，语言、货币、时区这些一样是全的）。
# 许可证（Unicode-3.0）装到 share/doc/keainie-base/licenses。要 mingw-w64，一分半钟。
set -euo pipefail
tars=${1:?源码包放哪} out=${2:?装到哪}
here=$(cd "$(dirname "$0")" && pwd)
version=79.1 sum=06fa63ecb521048f8082f12ad988f6b678d90cbd88aafce24cbc94902b191d99
mkdir -p "$tars" "$out"/share/{icu,doc/keainie-base/licenses}
tar=$tars/icu4c-$version-sources.tgz
[ -f "$tar" ] || { curl -fsSL --retry 3 --proto '=https' --max-time 600 -o "$tar.part" \
    "https://github.com/unicode-org/icu/releases/download/release-$version/icu4c-$version-sources.tgz" && mv "$tar.part" "$tar"; }
[ "$(shasum -a 256 "$tar" | cut -d' ' -f1)" = "$sum" ] || { echo "ICU 源码包的摘要不对"; exit 1; }
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-icu.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
tar -xf "$tar" -C "$work" icu/LICENSE icu/source/common icu/source/i18n icu/source/data/in
src=$work/icu/source
cp "$src/data/in/icudt${version%.*}l.dat" "$out/share/icu/"
cp "$work/icu/LICENSE" "$out/share/doc/keainie-base/licenses/ICU.txt"
# 数据只在 Windows 文件夹下面那一处找（putil.cpp 的 ICU_DATA_DIR_WINDOWS 就是给系统自带的那份用的）
flags=(-O2 -DNDEBUG -DU_DISABLE_RENAMING=1 -DU_COMMON_IMPLEMENTATION -DU_I18N_IMPLEMENTATION -DU_STATIC_IMPLEMENTATION
    '-DICU_DATA_DIR_WINDOWS="\\Globalization\\ICU\\"' -I "$src/common" -I "$src/i18n" -ffile-prefix-map="$work=." -w)
for arch in x86_64 i386; do
    tool=$arch
    [ "$arch" = i386 ] && tool=i686
    dir=$work/$arch to=$out/lib/wine/$arch-windows
    mkdir -p "$dir" "$to"
    { echo EXPORTS; cut -d' ' -f1 "$here/names.txt"; } > "$dir/icu.def"
    find "$src/common" "$src/i18n" -maxdepth 1 -name '*.cpp' -print0 \
        | xargs -0 -P "${JOBS:-$(sysctl -n hw.ncpu)}" -I{} sh -c 'cc=$1 dir=$2 f=$3; shift 3; "$cc" -std=c++17 -c "$@" -o "$dir/$(basename "$f" .cpp).o" "$f"' \
            sh "$tool-w64-mingw32-g++" "$dir" {} "${flags[@]}"
    "$tool-w64-mingw32-g++" -shared -static -Wl,--strip-all,--no-insert-timestamp,--disable-auto-image-base,--gc-sections \
        -o "$to/icu.dll" "$dir"/*.o "$dir/icu.def" -ladvapi32
    python3 -I "$here/../d3d12/mark_builtin.py" "$to/icu.dll"
    # icuin.dll 是老名字（国际化那一半），真 Windows 上也只是转给 icu.dll 的壳（names.txt 里 4 是它有）；icuuc.dll 见 base/dlls/build.sh
    { echo EXPORTS; awk 'int($2 / 4) % 2 { print $1 " = icu." $1 }' "$here/names.txt"; } > "$dir/icuin.def"
    echo 'int __stdcall DllMain(void *a, unsigned b, void *c) { (void)a, (void)b, (void)c; return 1; }' > "$dir/icuin.c"
    "$tool-w64-mingw32-gcc" -shared -static -Wl,--strip-all,--no-insert-timestamp,--disable-auto-image-base,--kill-at \
        -o "$to/icuin.dll" "$dir/icuin.c" "$dir/icuin.def"
    python3 -I "$here/../d3d12/mark_builtin.py" "$to/icuin.dll"
    ls -l "$to/icu.dll" "$to/icuin.dll"
done
