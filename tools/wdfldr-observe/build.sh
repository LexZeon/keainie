#!/bin/sh
# 编译观察用的 wdfldr.sys（ADR 0087、0090），用 scripts/wine-dev.sh setup 建好的开发树：
#   tools/wdfldr-observe/build.sh <dev>
# 输出到 <dev>/dlls/x86_64-windows/wdfldr.sys，配合 WINEDLLPATH_PREPEND=<dev>/dlls 用。只有 64 位会记录调用。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dev=${1:?usage: build.sh <dev>}
src="$dev/src/wine"
build="$dev/build"
out="$dev/dlls/x86_64-windows"
obj="$build/keainie-wdfldr"
mkdir -p "$out" "$obj"
x86_64-w64-mingw32-gcc -c -o "$obj/main.o" "$here/main.c" \
    -I"$build/include" -I"$src/include" -I"$src/include/msvcrt" -D_UCRT -D__WINESRC__ -D__WINE_PE_BUILD \
    -Wall -Werror -fno-strict-aliasing -mcx16 -mcmodel=small -O2
cd "$build"
tools/winegcc/winegcc -o "$out/wdfldr.sys" --wine-objdir . -b x86_64-w64-mingw32 -Wl,--wine-builtin -shared \
    "$here/wdfldr.sys.spec" -Wl,--subsystem,native "$obj/main.o" \
    dlls/ntoskrnl.exe/x86_64-windows/libntoskrnl.a dlls/winecrt0/x86_64-windows/libwinecrt0.a \
    dlls/ucrtbase/x86_64-windows/libucrtbase.a dlls/kernel32/x86_64-windows/libkernel32.a \
    dlls/ntdll/x86_64-windows/libntdll.a
echo "==> $out/wdfldr.sys"
