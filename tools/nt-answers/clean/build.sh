#!/bin/bash
# SPDX-License-Identifier: MIT
# 仓库根下运行。只出题，不生成标准答案。固定位置的一份和可重定位的一份用同一份源码。
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=target-cx/clean-a
mkdir -p "$out"
export TMPDIR="$PWD/$out"
for arch in x86_64 i686; do
    compiler=$arch-w64-mingw32-gcc
    flags=(-std=c11 -O1 -static -Wall -Wextra -Werror)
    for test in core zero exception text dispatch messages devices graphics system objects fixed; do
        source=$test
        libs=(-lkernel32)
        case "$test" in
            dispatch) libs=(-lopengl32 -lgdi32 -luser32) ;;
            messages) libs=(-luser32) ;;
            devices) libs=(-lhttpapi -liphlpapi -lws2_32) ;;
            fixed)
                source=core
                at=0x400000
                if [ "$arch" = x86_64 ]; then at=0x140000000; fi
                libs=("-DFIXED_AT=$at" "-Wl,--image-base,$at,--disable-dynamicbase,--disable-reloc-section")
                ;;
        esac
        "$compiler" "${flags[@]}" "tools/nt-answers/clean/$source.c" "${libs[@]}" -o "$out/$test-$arch.exe"
        echo "$arch $test OK"
    done
done
# 与 threads-large.c 一样，单列 32 位可用大地址的构建。
i686-w64-mingw32-gcc "${flags[@]}" tools/nt-answers/clean/core.c -Wl,--large-address-aware -o "$out/large-i686.exe"
echo "i686 large OK"
# cmd 的每次调用单独留退出码，一份出错不吞掉其余的卷。只收程序自己的输出。
sed 's/$/\r/' tools/nt-answers/clean/run.cmd > "$out/run.cmd"
