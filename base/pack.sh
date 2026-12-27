#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 拼一份底座的运行时，App 装上就能用：base/pack.sh <编好的 Wine> <依赖库来源> <DXMT> <放哪> [编好的底座] [Mesa 夹]
#   编好的 Wine：KEAINIE_BASE=1 scripts/build-wine.sh 的产物（带 patches/wine 和 base/wine-patches 的那一份），里面是 lib/ share/
#   依赖库来源：base/deps.sh 从源码编出来的那个文件夹（lib/、licenses/、SOURCE.txt）
#   DXMT：keainie component install dxmt 装下的文件夹（自己编、已经发布的那一份），或者 dxmt.yml 编出来还没发布的
#   放哪：<放哪>/<id>/{keainie-runtime.json,bin,lib,share}，已经有了就停下
#   编好的底座：keainie-base、libbase_host.dylib 和三个替身库在一起的文件夹；不给就在这里编
#   Mesa 夹：scripts/build-mesa-gl.sh 的 mesa/，含许可证和驱动。不指定底座时第五项传空串。
# 从哪来的每一样写进 share/doc/keainie-base/SOURCE.txt。没有服务进程、没有 wine 这个程序：底座不用它们。
set -euo pipefail
wine=${1:?编好的 Wine} deps=${2:?依赖库来源} dxmt=${3:?DXMT} out=${4:?放哪} built=${5:-} mesa=${6:-}
here=$(cd "$(dirname "$0")" && pwd)
id=keainie-base-$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
to=$out/$id
[ ! -e "$to" ] || { echo "$to 已经有了"; exit 1; }
for need in "$wine/lib/wine/x86_64-windows/ntdll.dll" "$wine/lib/wine/x86_64-windows/wow64.dll" "$deps/lib/libfreetype.6.dylib" "$dxmt/x86_64-unix/winemetal.so"; do
    [ -f "$need" ] || { echo "缺 $need"; exit 1; }
done
if [ -z "$built" ]; then
    target=${CARGO_TARGET_DIR:-$here/../target/base-pack}
    (cd "$here" && CARGO_TARGET_DIR=$target cargo build --release --target x86_64-apple-darwin)
    built=$target/x86_64-apple-darwin/release
    # 替身库在编译脚本自己的文件夹里，那个路径写在成品里；成品里别的路径（源码 …/out….rs）也长这样，要真有替身库的才算
    stand=
    while IFS= read -r folder; do
        [ ! -f "$folder/ntdll.so" ] || stand=$folder
    done < <(strings -a "$built/libbase_host.dylib" | grep -oE '/[^ ]*/out' | sort -u)
    [ -n "$stand" ] || { echo "找不到编译脚本放替身库的文件夹"; exit 1; }
else
    stand=$built
fi
mkdir -p "$to/bin" "$to/lib" "$to/share/doc/keainie-base"
# 同一个盘上是克隆，不多占地方；别的盘上照样拷
cp -Rc "$wine/lib/wine" "$to/lib/" 2> /dev/null || cp -R "$wine/lib/wine" "$to/lib/"
cp -Rc "$wine/share/wine" "$to/share/" 2> /dev/null || cp -R "$wine/share/wine" "$to/share/"
chmod -R u+w "$to"
# 附件不进主包。Mono、Gecko 另补，PowerShell 只按需装（crates/keainie-wine/src/addons.rs）
rm -rf "${to:?}"/share/wine/{mono,gecko,powershell}
for folder in x86_64-windows i386-windows; do cp "$dxmt/$folder"/{d3d10core,d3d11,dxgi,winemetal}.dll "$to/lib/wine/$folder/"; done
cp "$dxmt/x86_64-unix/winemetal.so" "$to/lib/wine/x86_64-unix/"
# B150：直接覆盖借来的空壳，两种位数在各自的系统目录。
"$here/shell/build-powershell.sh" "$to/lib/wine"
"$here/shell/build-console.sh" "$to/lib/wine/x86_64-windows"
"$here/dlls/build.sh" "$to/lib/wine" > /dev/null
"$here/media/build.sh" "$to/lib/wine" > /dev/null
cp -p "$deps"/lib/*.dylib "$to/lib/"
mkdir -p "$to/share/doc/keainie-base/licenses"
# 系统自带的 ICU：源码包放在 KEAINIE_ICU_SRC（没给就放临时文件夹，每次重下 28 MB）
"$here/icu/build.sh" "${KEAINIE_ICU_SRC:-${TMPDIR:-/tmp}/keainie-icu-src}" "$to" > /dev/null
cp "$deps"/licenses/*.txt "$to/share/doc/keainie-base/licenses/"
if [ -n "$mesa" ]; then
    mkdir -p "$to/lib/keainie/mesa"
    cp "$mesa/lib/keainie/libvulkan_kosmickrisp.dylib" "$to/lib/keainie/"
    cp "$mesa/lib/keainie/mesa/"{libEGL.1,libgallium-26.3.3}.dylib "$to/lib/keainie/mesa/"
    cp "$mesa/MESA-LICENSE.rst" "$to/share/doc/keainie-base/licenses/"
    echo "Mesa 加上驱动共 $(du -sm "$to/lib/keainie" | cut -f1) MiB" >&2
fi
cp "$built/keainie-base" "$built/libbase_host.dylib" "$to/bin/"
for library in ntdll win32u winemac; do
    cp "$stand/$library.so" "$to/bin/"
done
# 底座自己的在 bin/，借来的这两个用不上；借来的 ntdll.so 要留：底座从它里头的版本串认借来的是哪一版（crates/host/src/wine.rs）
rm -f "$to/lib/wine/x86_64-unix/"{win32u,winemac}.so
{
    echo "底座（base/，自己写的，LGPL-2.1-or-later，部分文件 MIT）：仓库 LexZeon/keainie，提交 $(git -C "$here" rev-parse HEAD 2> /dev/null || echo 不明)。"
    echo "lib/wine、share/wine：从 CrossOver 的 LGPL 源码编的 Wine，补丁在 patches/wine 和 base/wine-patches，编法 KEAINIE_BASE=1 scripts/build-wine.sh。"
    echo "lib/wine/*/icu.dll、icuin.dll、share/icu：base/icu/build.sh 从 ICU 79.1 的官方源码编的，没有改过（https://github.com/unicode-org/icu/releases/tag/release-79.1）"
    echo "powershell.exe：base/shell/powershell.c（MIT），只转交命令，包里没有 PowerShell 引擎。"
    echo "keainie-console.exe：base/shell/console.c（MIT），控制台窗口。"
    echo "lib/*.dylib：base/deps.sh 从下面这些源码编的，没有改过；许可证在 licenses/ 里："
    cat "$deps/SOURCE.txt"
    if [ -n "$mesa" ]; then cat "$mesa/SOURCE.txt"; fi
    echo "d3d10core、d3d11、dxgi、winemetal：DXMT，来历见 $(basename "$dxmt")/SOURCE.txt。"
    echo "$(cd "$here/dlls" && for f in *.c; do printf '%s ' "${f%.c}"; done)：base/dlls；msmpeg2vdec、msauddecmft：base/media。"
} > "$to/share/doc/keainie-base/SOURCE.txt"
for f in COPYING.LIB LICENSE THIRD-PARTY.txt LICENSE-LLVM.txt SOURCE.txt; do [ ! -f "$dxmt/$f" ] || cp "$dxmt/$f" "$to/share/doc/keainie-base/dxmt-$f"; done
printf '{ "id": "%s", "kind": "base", "version": "%s", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' "$id" "${id#keainie-base-}" > "$to/keainie-runtime.json"
# 少一样都开不起来，宁可在这里停下：两种位数各要的那几个、替身、数据
for need in lib/wine/x86_64-windows/keainie-console.exe lib/wine/{x86_64,i386}-windows/{,WindowsPowerShell/v1.0/}powershell.exe bin/{keainie-base,libbase_host.dylib,ntdll.so,win32u.so,winemac.so} lib/wine/x86_64-windows/{ntdll,kernelbase,user32,wow64,wow64cpu,wow64win,icu,icuin,icuuc,httpapi,kbdus,winscard,conpty,msmpeg2vdec}.dll \
    lib/wine/i386-windows/{ntdll,kernelbase,user32,icu,icuin,icuuc,httpapi,kbdus,winscard,conpty,msauddecmft}.dll lib/wine/x86_64-unix/{winemetal,dwrite,msmpeg2vdec,msauddecmft}.so lib/{libgnutls.30,libfreetype.6,libSDL2-2.0.0}.dylib share/wine/{wine.inf,nls/locale.nls,fonts} share/icu/icudt79l.dat; do
    [ -e "$to/$need" ] || { echo "拼出来的缺 $need"; exit 1; }
done
# ADR 0319、0320。所有 dll 定下来以后才登记，安装路径和机器信息留到本机填。
KEAINIE_BASE_HEADLESS=1 "$to/bin/keainie-base" --pack-seed "$to/lib/wine/x86_64-windows/ntdll.dll"
echo "$to"
