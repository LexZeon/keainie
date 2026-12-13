#!/bin/bash
# 在本机重编 Wine 的 Windows 侧模块（PE 的 DLL、驱动），测补丁用，不用 Rosetta、不用等 CI（ADR 0089）。
#
# Wine 的构建工具（winebuild、winegcc）在 build-wine.sh 的构建目录里是 x86_64 的，没有 Rosetta 跑不了；
# 这里从同一份源码编一份本机（arm64）的换进去。Windows 侧的代码本来就用 mingw 交叉编译，不需要 Rosetta。
# build 只编 Windows 侧的模块。Mac 侧的（.so）也能这样编：在 <开发目录>/build 里 `make dlls/win32u/win32u.so`（2026-12-12 试过 win32u、winemac.drv，
# 链接的库和 CI 编的一样），再换进一份运行时的副本里测；正式发布还是走 build-wine.sh 或 CI。
# 例外是 wineserver（单独一个程序，ADR 0114）：在 <开发目录>/build 里 `make server/wineserver`，测试前先手动启动它，
# `WINEPREFIX=<测试环境的 prefix> WINEMSYNC=1 server/wineserver -p120`，之后启动的程序会连上它；用完用同样的
# WINEPREFIX 运行 `server/wineserver -k`（直接 kill 会留下一堆 Wine 进程）。
#
# 用法：
#   scripts/wine-dev.sh setup <构建工作目录> <开发目录>
#       构建工作目录：跑过 build-wine.sh 的那个（里面有 src/ 和 build/）。用 APFS 克隆复制一份到开发目录，
#       几秒钟、几乎不占空间；原来的目录不动。
#   scripts/wine-dev.sh build <开发目录> <模块>...
#       例如 kernelbase、ntoskrnl.exe。改好 <开发目录>/src/wine 里的源码后运行，64 位和 32 位都编，
#       结果复制到 <开发目录>/dlls/x86_64-windows/ 和 i386-windows/。
#   测试：WINEDLLPATH_PREPEND=<开发目录>/dlls keainie run <测试环境> <程序>
#       （补丁 0001：先找这里的 DLL。环境的图形后端是 DXMT 时它会被换掉，测试环境用 --graphics wined3d。）
#   scripts/wine-dev.sh test <开发目录> <模块>...
#       编 Wine 自带的测试（正式构建关掉了），例如 ntoskrnl.exe（ADR 0114）。先打上 patches/wine-tests/ 里的补丁
#       （上游测试里对应我们移植的接口的部分），结果在 <开发目录>/tests/x86_64-windows/ 和 i386-windows/。
#       运行：WINETEST_PLATFORM=wine keainie run <测试环境> <开发目录>/tests/x86_64-windows/ntoskrnl.exe_test.exe ntoskrnl
#       （最后的参数是测试名，也就是 tests/ 里 .c 文件的名字）。只在测试环境里跑：测试会装驱动、改注册表。
set -euo pipefail

log() { printf '==> %s\n' "$*"; }

native_tools() {
    local src=$1 build=$2 out=$3
    local flags=(-I"$build/include" -I"$src/include" -D__WINESRC__ -DWINE_UNIX_LIB -O1 -w)
    local f
    mkdir -p "$out"
    for f in import main parser relay res16 res32 spec16 spec32 utils; do
        clang -c -o "$out/wb_$f.o" "$src/tools/winebuild/$f.c" -I"$src/tools/winebuild" "${flags[@]}"
    done
    clang -o "$out/winebuild" "$out"/wb_*.o
    clang -c -o "$out/winegcc.o" "$src/tools/winegcc/winegcc.c" -I"$src/tools/winegcc" "${flags[@]}" \
        -DINCLUDEDIR='"/usr/local/include/wine"' -DBINDIR='"/usr/local/bin"' -DLIBDIR='"/usr/local/lib"' \
        -DCC='"clang"' -DCPP='"cpp"' -DCXX='"clang++"' -DLD='"ld"'
    clang -o "$out/winegcc" "$out/winegcc.o"
}

setup() {
    local work dev
    work=$(cd "${1:?构建工作目录}" && pwd)
    dev=${2:?开发目录}
    [ -f "$work/build/Makefile" ] || { echo "没找到 $work/build/Makefile：先跑 build-wine.sh" >&2; exit 1; }
    [ -e "$dev" ] && { echo "$dev 已经存在" >&2; exit 1; }
    mkdir -p "$dev"
    dev=$(cd "$dev" && pwd)
    log "克隆源码和构建目录（APFS 克隆）"
    cp -cR "$work/src" "$dev/src"
    cp -cR "$work/build" "$dev/build"
    # Makefile 里写的是绝对路径：改成指向这份源码
    perl -pi -e "s#\\Q$work/src\\E#$dev/src#g" "$dev/build/Makefile"
    log "编本机的 winebuild、winegcc"
    native_tools "$dev/src/wine" "$dev/build" "$dev/tools"
    local t
    for t in winebuild/winebuild winegcc/winegcc; do
        mv "$dev/build/tools/$t" "$dev/build/tools/$t.x86_64"
        cp "$dev/tools/$(basename "$t")" "$dev/build/tools/$t"
    done
    log "好了：改 $dev/src/wine 里的源码，再运行 $0 build $dev <模块>"
}

build() {
    local dev module file arch
    dev=$(cd "${1:?开发目录}" && pwd)
    shift
    [ $# -gt 0 ] || { echo "要给模块名，例如 kernelbase" >&2; exit 1; }
    for module in "$@"; do
        # 目录名带扩展名的（ntoskrnl.exe、winebus.sys）就是文件名，否则加 .dll
        case $module in
            *.*) file=$module ;;
            *) file=$module.dll ;;
        esac
        for arch in x86_64 i386; do
            [ -d "$dev/build/dlls/$module/$arch-windows" ] || continue
            make -s -C "$dev/build" "dlls/$module/$arch-windows/$file"
            mkdir -p "$dev/dlls/$arch-windows"
            cp "$dev/build/dlls/$module/$arch-windows/$file" "$dev/dlls/$arch-windows/"
            log "$arch-windows/$file"
        done
    done
}

tests() {
    local dev src build module file arch p changed=
    dev=$(cd "${1:?开发目录}" && pwd)
    shift
    [ $# -gt 0 ] || { echo "要给模块名，例如 ntoskrnl.exe" >&2; exit 1; }
    src=$dev/src/wine build=$dev/build
    for module in "$@"; do
        [ -f "$src/dlls/$module/tests/Makefile.in" ] || { echo "$module 没有测试" >&2; exit 1; }
    done
    for p in "$(dirname "$0")"/../patches/wine-tests/*.patch; do
        if patch -d "$src" -p1 -R -s -f --dry-run < "$p" >/dev/null 2>&1; then
            echo "已应用：$(basename "$p")"
        else
            log "应用测试补丁 $(basename "$p")"
            patch -d "$src" -p1 -s < "$p"
        fi
    done
    # configure 用了 --disable-tests，测试目录都列在 DISABLED_SUBDIRS 里、没有编译规则。把要编的拿出来，
    # 用本机编的 makedep 重新生成规则，不用重新跑 configure
    if [ ! -x "$dev/tools/makedep" ]; then
        log "编本机的 makedep"
        mkdir -p "$dev/tools"
        clang -o "$dev/tools/makedep" "$src/tools/makedep.c" -I"$src/tools" -I"$build/include" -I"$src/include" \
            -D__WINESRC__ -DWINE_UNIX_LIB -O1 -w
    fi
    for module in "$@"; do
        if grep '^DISABLED_SUBDIRS =' "$build/Makefile" | grep -F " dlls/$module/tests " >/dev/null; then
            MODULE=$module perl -pi -e 's{ dlls/\Q$ENV{MODULE}\E/tests(?=\s)}{} if /^DISABLED_SUBDIRS =/' "$build/Makefile"
            changed=1
        fi
    done
    if [ -n "$changed" ]; then
        log "重新生成 Makefile"
        (cd "$build" && "$dev/tools/makedep" -C)
    fi
    for module in "$@"; do
        file=${module%.dll}_test.exe
        for arch in x86_64 i386; do
            make -s -C "$build" "dlls/$module/tests/$arch-windows/$file"
            mkdir -p "$dev/tests/$arch-windows"
            cp "$build/dlls/$module/tests/$arch-windows/$file" "$dev/tests/$arch-windows/"
            log "tests/$arch-windows/$file"
        done
    done
}

case ${1:-} in
    setup) shift; setup "$@" ;;
    build) shift; build "$@" ;;
    test) shift; tests "$@" ;;
    *) sed -n '2,24p' "$0" >&2; exit 2 ;;
esac
