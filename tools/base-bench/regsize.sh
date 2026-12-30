#!/bin/bash
# SPDX-License-Identifier: MIT
# 仓库根跑 bash tools/base-bench/regsize.sh。也可传一份先前摆好的底座目录（主程序、dylib 和 .so）。
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reg.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work"
if [ "$#" -eq 0 ]; then
    arch=x86_64-apple-darwin
    (cd base && cargo build --release --offline --target "$arch" -p base-host --lib --bin keainie-base -j 3)
    build="$CARGO_TARGET_DIR/$arch/release"
    out=$(find "$build/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$out"
    cp -c "$build/keainie-base" "$build/libbase_host.dylib" "${out%/*}"/*.so "$work/"
    bin=$work
else
    bin=$(cd "$1" && pwd)
fi
for arch in x86_64 i686; do
    home="$work/$arch"
    mkdir "$home"
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static "tools/base-bench/regsize.c" -ladvapi32 -lntdll -o "$home/values.exe"
    echo "$arch 每次纳秒（七轮中位数）"
    (cd "$home" && HOME="$home" TMPDIR="$home" KEAINIE_HOME="$home" timeout --foreground 50 \
        "$bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$home/values.exe" </dev/null) \
        | tr -d '\r' | tee "$work/$arch.tsv"
    test "$(tail -1 "$work/$arch.tsv")" = END
done
