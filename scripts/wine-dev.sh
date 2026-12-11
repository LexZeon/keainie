#!/bin/bash
# 在本机重编 Wine 的 Windows 侧模块（PE 的 DLL、驱动），测补丁用，不用 Rosetta、不用等 CI（ADR 0089）。
#
# Wine 的构建工具（winebuild、winegcc）在 build-wine.sh 的构建目录里是 x86_64 的，没有 Rosetta 跑不了；
# 这里从同一份源码编一份本机（arm64）的换进去。Windows 侧的代码本来就用 mingw 交叉编译，不需要 Rosetta。
# 只适合改 Windows 侧代码的补丁（kernelbase、ntoskrnl 这类）；改 Mac 侧（.so）的还是要走 build-wine.sh 或 CI。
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

case ${1:-} in
    setup) shift; setup "$@" ;;
    build) shift; build "$@" ;;
    *) sed -n '2,20p' "$0" >&2; exit 2 ;;
esac
