#!/bin/sh
# 编译查内核模块列表的探针驱动（ADR 0093），用 scripts/wine-dev.sh setup 建好的开发树（要它的头文件和 ntoskrnl 导入库）：
#   tools/kmodlist-probe/build.sh <dev> <输出目录>
# 输出 <输出目录>/kmodlist-probe.sys（64 位）。像真正的驱动一样只导入 ntoskrnl.exe、入口就是 DriverEntry、不带 DLL 标志。
# 用法：测试环境里 sc create <名字> type= kernel binpath= <路径>，再 sc start；WINEDEBUG 加 warn+debugstr 才看得到 DbgPrint。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dev=${1:?usage: build.sh <dev> <outdir>}
out=${2:?usage: build.sh <dev> <outdir>}
src="$dev/src/wine"
build="$dev/build"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -o "$out/kmodlist-probe.sys" "$here/main.c" \
    -I"$build/include" -I"$src/include" -D__WINESRC__ -Wall -Werror -O2 -fno-builtin \
    -nostdlib -shared -Wl,--subsystem,native -Wl,--entry,DriverEntry \
    "$build/dlls/ntoskrnl.exe/x86_64-windows/libntoskrnl.a"
# 清掉 IMAGE_FILE_DLL（0x2000）：带着的话 Wine 会先把入口当 DllMain 调一次
perl -e 'open(my $f, "+<", $ARGV[0]) or die; binmode $f; seek($f, 0x3c, 0); read($f, my $o, 4); $o = unpack("V", $o);
    seek($f, $o + 22, 0); read($f, my $c, 2); $c = unpack("v", $c) & ~0x2000; seek($f, $o + 22, 0); print $f pack("v", $c); close $f' \
    "$out/kmodlist-probe.sys"
echo "==> $out/kmodlist-probe.sys"
