#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 拼一份底座的运行时，App 装上就能用：base/pack.sh <编好的 Wine> <依赖库来源> <DXMT> <放哪> [编好的底座] [Mesa 夹]
#   编好的 Wine：KEAINIE_BASE=1 scripts/build-wine.sh 的产物（带 patches/wine 和 base/wine-patches 的那一份），里面是 lib/ share/
#   依赖库来源：base/deps.sh 从源码编出来的那个文件夹（lib/、licenses/、SOURCE.txt）
#   DXMT：keainie component install dxmt 装下的文件夹（自己编、已经发布的那一份），或者 dxmt.yml 编出来还没发布的
#   放哪：<放哪>/<id>/{keainie-runtime.json,bin,lib,share}，已经有了就停下
#   编好的底座：keainie-base、libbase_host.dylib 和三个替身库、webview.so 在一起的文件夹；不给就在这里编
#   Mesa 夹：scripts/build-mesa-gl.sh 的 mesa/，含许可证和驱动。不指定底座时第五项传空串。
# 从哪来的每一样写进 share/doc/keainie-base/SOURCE.txt。没有服务进程、没有 wine 这个程序：底座不用它们。
set -euo pipefail
wine=${1:?编好的 Wine} deps=${2:?依赖库来源} dxmt=${3:?DXMT} out=${4:?放哪} built=${5:-} mesa=${6:-}
here=$(cd "$(dirname "$0")" && pwd)
id=keainie-base-$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
dest=$out/$id
[ ! -e "$dest" ] && [ ! -L "$dest" ] || { echo "$dest 已经有了"; exit 1; }
for need in "$wine/lib/wine/x86_64-windows/ntdll.dll" "$wine/lib/wine/x86_64-windows/wow64.dll" "$deps/lib/libfreetype.6.dylib" "$dxmt/x86_64-unix/winemetal.so"; do
    [ -f "$need" ] || { echo "缺 $need"; exit 1; }
done
if [ -z "$built" ]; then
    target=${CARGO_TARGET_DIR:-$here/../target/base-pack}
    mkdir -p "$target"
    target=$(cd "$target" && pwd)
    # Cargo 的 build-script-executed 消息给出本次的 out_dir。从 dylib 猜路径会串上相邻的字符串。
    stand=$(cd "$here" && CARGO_TARGET_DIR=$target cargo build --release --locked --target x86_64-apple-darwin \
        --lib --bin keainie-base --message-format=json-render-diagnostics | python3 -I -c '
import json, pathlib, sys
for line in sys.stdin:
    msg = json.loads(line)
    if msg["reason"] == "build-script-executed" and (pathlib.Path(msg["out_dir"]) / "ntdll.so").is_file():
        print(msg["out_dir"])
')
    built=$target/x86_64-apple-darwin/release
    [ -n "$stand" ] || { echo "找不到编译脚本放替身库的文件夹"; exit 1; }
else
    stand=$built
fi
# 和安装器一样，验完才在同一个盘上改名。中断后下次另建临时目录，不接着写半包。
mkdir -p "$out"
stage=$(mktemp -d "$out/.pack.XXXXXX")
trap 'rm -rf "${stage:?}"' EXIT
to=$stage/$id
doc=$to/share/doc/keainie-base
mkdir -p "$to/bin" "$to/lib" "$to/share/wine" "$doc/licenses"
# 同一个盘上是克隆，不多占地方；别的盘上照样拷
cp -Rc "$wine/lib/wine" "$to/lib/" 2> /dev/null || cp -R "$wine/lib/wine" "$to/lib/"
# ADR 0322、B150。附件另装，连拼包时也不复制。
for item in fonts nls winmd wine.inf; do
    cp -Rc "$wine/share/wine/$item" "$to/share/wine/" 2> /dev/null || cp -R "$wine/share/wine/$item" "$to/share/wine/"
done
chmod -R u+w "$to"
# ADR 0119。底座自己起进程，不运行 Unix 的 wine、16 位程序或 VxD。
# 0018 已去掉外壳调用 winemenubuilder 的路径。Wine 的示例游戏也不分发。
rm -f "$to/lib/wine/x86_64-unix/wine" "$to"/lib/wine/*-windows/{winemine,winemenubuilder,winevdm}.exe \
    "$to"/lib/wine/i386-windows/*.{dll16,drv16,exe16,mod16,vxd}
for folder in x86_64-windows i386-windows; do cp "$dxmt/$folder"/{d3d10core,d3d11,dxgi,winemetal}.dll "$to/lib/wine/$folder/"; done
cp "$dxmt/x86_64-unix/winemetal.so" "$to/lib/wine/x86_64-unix/"
# B150：直接覆盖借来的空壳，两种位数在各自的系统目录。
"$here/shell/build-powershell.sh" "$to/lib/wine"
"$here/shell/build-systools.sh" "$to/lib/wine"
"$here/shell/build-console.sh" "$to/lib/wine/x86_64-windows"
"$here/dlls/build.sh" "$to/lib/wine" > /dev/null
"$here/media/build.sh" "$to/lib/wine" > /dev/null
# 自己写的 DirectX 12（ADR 0407）：只换 64 位的 d3d12，dxgi 用 DXMT 的。32 位的仍是 Wine 的那份，开不了
"$here/d3d12/build.sh" "$stage/d3d12" > /dev/null
cp "$stage/d3d12/x86_64-windows/d3d12.dll" "$to/lib/wine/x86_64-windows/"
cp "$stage/d3d12/x86_64-unix/d3d12.so" "$to/lib/wine/x86_64-unix/"
rm -rf "${stage:?}/d3d12"
cp -p "$deps"/lib/{libgmp.10,libnettle.9,libhogweed.7,libgnutls.30,libfreetype.6,libSDL2-2.0.0}.dylib "$to/lib/"
# 系统自带的 ICU：源码包放在 KEAINIE_ICU_SRC（没给就放临时文件夹，每次重下 28 MB）
icu_src=${KEAINIE_ICU_SRC:-${TMPDIR:-/tmp}/keainie-icu-src}
"$here/icu/build.sh" "$icu_src" "$to" > /dev/null
icu_sum=$(shasum -a 256 "$icu_src/icu4c-79.1-sources.tgz" | cut -d' ' -f1)
cp "$here/dlls/webview/LICENSE.txt" "$to/share/doc/keainie-base/licenses/WebView2-SDK.txt"
cp "$deps"/licenses/*.txt "$doc/licenses/"
cp "$here"/d3d12/licenses/*.txt "$doc/licenses/"
cp "$here/COPYING.LIB" "$here/../LICENSE" "$here/NOTICE" "$doc/"
# 三份 LGPL 原文相同才共用一份。wine-SOURCE 只取源码和提交，后两行是独立 Wine 包的安装方式。
cmp "$here/COPYING.LIB" "$wine/share/doc/keainie-wine/COPYING.LIB"
cmp "$here/COPYING.LIB" "$dxmt/COPYING.LIB"
head -n 4 "$wine/share/doc/keainie-wine/SOURCE.txt" > "$doc/wine-SOURCE.txt"
for f in AUTHORS LICENSE; do
    cp "$wine/share/doc/keainie-wine/$f" "$doc/wine-$f"
done
(cd "$here" && cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-apple-darwin) |
    python3 -I "$here/rust-licenses.py" > "$doc/rust.txt"
if [ -n "$mesa" ]; then
    mkdir -p "$to/lib/keainie/mesa"
    cp "$mesa/lib/keainie/libvulkan_kosmickrisp.dylib" "$to/lib/keainie/"
    cp "$mesa/lib/keainie/mesa/"{libEGL.1,libgallium-26.3.3}.dylib "$to/lib/keainie/mesa/"
    cp "$mesa/MESA-LICENSE.rst" "$to/share/doc/keainie-base/licenses/"
    echo "Mesa 加上驱动共 $(du -sm "$to/lib/keainie" | cut -f1) MiB" >&2
fi
cp "$built/keainie-base" "$built/libbase_host.dylib" "$to/bin/"
for library in ntdll win32u winemac webview; do
    cp "$stand/$library.so" "$to/bin/"
done
# 底座自己的在 bin/，借来的这两个用不上；借来的 ntdll.so 要留：底座从它里头的版本串认借来的是哪一版（crates/host/src/wine.rs）
rm -f "$to/lib/wine/x86_64-unix/"{win32u,winemac}.so
{
    echo "底座（base/，自己写的，LGPL-2.1-or-later，部分文件 MIT）：仓库 LexZeon/keainie，提交 $(git -C "$here" rev-parse HEAD 2> /dev/null || echo 不明)。"
    echo "lib/wine、share/wine：从 CrossOver 的 LGPL 源码编的 Wine，补丁在 patches/wine 和 base/wine-patches，编法 KEAINIE_BASE=1 scripts/build-wine.sh。"
    echo "lib/wine/*/icu.dll、icuin.dll、share/icu：base/icu/build.sh 从 ICU 79.1 的官方源码编的，没有改过（https://github.com/unicode-org/icu/releases/tag/release-79.1）"
    echo "icu4c-79.1：https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-sources.tgz（sha256 ${icu_sum}）"
    echo "bin/webview.so：base/crates/host/src/cocoa/webview.m。share/keainie/firstopen.bin：本包的 --pack-seed 生成。"
    echo "powershell.exe：base/shell/powershell.c（MIT），只转交命令，包里没有 PowerShell 引擎。"
    echo "where、choice、certutil、robocopy、clip、icacls、tar、curl、powercfg、netsh：base/shell/systools（MIT）。"
    echo "keainie-console.exe：base/shell/console.c（MIT），控制台窗口。"
    echo "lib/*.dylib：base/deps.sh 从下面这些源码编的，没有改过；许可证在 licenses/ 里："
    cat "$deps/SOURCE.txt"
    if [ -n "$mesa" ]; then cat "$mesa/SOURCE.txt"; fi
    echo "d3d10core、d3d11、dxgi、winemetal：DXMT，来历见 dxmt-SOURCE.txt。"
    echo "d3d12（64 位）：base/d3d12（MIT），直接翻成 Metal。"
    echo "$(cd "$here/dlls" && for f in *.c; do printf '%s ' "${f%.c}"; done)：base/dlls；msmpeg2vdec（64 位）、msauddecmft（两种位数）：base/media。"
} > "$to/share/doc/keainie-base/SOURCE.txt"
for f in LICENSE LICENSE.OLD THIRD-PARTY.txt LICENSE-LLVM.txt SOURCE.txt; do
    cp "$dxmt/$f" "$doc/dxmt-$f"
done
printf '{ "id": "%s", "kind": "base", "version": "%s", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' "$id" "${id#keainie-base-}" > "$to/keainie-runtime.json"
# ADR 0319、0320。两套文件全定下来后再登记。只发随包种子，本机种子和 C 盘都不带。
python3 -I "$here/package.py" prepare "$to"
KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 "$to/bin/keainie-base" --pack-seed "$to/lib/wine/x86_64-windows/ntdll.dll"
python3 -I "$here/package.py" check "$to" ${mesa:+--mesa} >&2
python3 -I -c 'import os, sys; os.rename(sys.argv[1], sys.argv[2])' "$to" "$dest"
echo "$dest"
