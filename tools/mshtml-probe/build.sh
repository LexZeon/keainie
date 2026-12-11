#!/bin/zsh
# 用 mingw-w64 编译网页控件探针（64 位和 32 位）。输出在 target/mshtml-probe/。
set -eu
here=${0:A:h}; out=${here:h:h}/target/mshtml-probe; mkdir -p "$out"
for arch in x86_64 i686; do
  $arch-w64-mingw32-gcc -O2 -municode -o "$out/mshtml-probe-$arch.exe" "$here/probe.c" -lole32 -loleaut32 -luuid
done
ls -l "$out"
