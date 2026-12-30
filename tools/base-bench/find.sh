#!/bin/bash
# SPDX-License-Identifier: MIT
# 在仓库根跑 bash tools/base-bench/find.sh。用本地 rt/，两种位数各一张新盘。
# 配对复测可传已编好的 x86_64-apple-darwin/release 目录，让两版的临时家在同一层。
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_SCALE=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
bin=$(mktemp -d "$CARGO_TARGET_DIR/find.XXXXXX")
trap 'rm -rf "${bin:?}"' EXIT
export TMPDIR="$bin" KEAINIE_HOME="$bin"
arch=x86_64-apple-darwin
if [ "$#" -eq 0 ]; then
    (cd base && cargo build --release --offline --target "$arch" -p base-host --lib --bin keainie-base -j 3)
    build="$CARGO_TARGET_DIR/$arch/release"
else
    build=${1:?发布构建目录}
fi
out=$(find "$build/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$build/keainie-base" "$build/libbase_host.dylib" "${out%/*}"/*.so "$bin/"
for arch in x86_64 i686; do
    home="$bin/$arch"
    mkdir "$home"
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/find.c -o "$home/find.exe"
    (cd "$home" && HOME="$home" TMPDIR="$home" KEAINIE_HOME="$home" timeout --foreground 50 \
        "$bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$home/find.exe" </dev/null) \
        | tr -d '\r' | tee "$bin/$arch.tsv"
    python3 -I - "$bin/$arch.tsv" "$arch" <<'PY'
from pathlib import Path
from statistics import median
import sys

rows = Path(sys.argv[1]).read_text().splitlines()
if len(rows) != 50 or rows[-1] != "END":
    sys.exit("结果不完整")
samples = {}
for row in rows[:-1]:
    _, name, count, us = row.split()
    samples.setdefault((name, count), []).append(float(us))
if len(samples) != 7 or any(len(values) != 7 for values in samples.values()):
    sys.exit("组数或轮数不对")
for (name, count), values in samples.items():
    print(sys.argv[2], name, count, "中位微秒", median(values), sep="\t")
PY
done
