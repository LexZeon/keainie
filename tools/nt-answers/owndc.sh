#!/bin/bash
# SPDX-License-Identifier: MIT
# 有配套 rt 的 Mac 上，从仓库根运行 bash tools/nt-answers/owndc.sh。只查同进程，不打开 Mac 窗口。
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/owndc.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
export TMPDIR="$work" KEAINIE_HOME="$work/managed" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
unset KEAINIE_BASE_BATCH
disk="$KEAINIE_BASE_HOME/drive_c"
mkdir -p "$disk" "$KEAINIE_BASE_HOME/dosdevices" "$work/trash" "$work/bin"
ln -s ../drive_c "$KEAINIE_BASE_HOME/dosdevices/c:"

# 用本次构建对应的宿主库，不能混进别的功能组合的产物。
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host \
    --message-format=json-render-diagnostics) > "$work/build"
out=$(python3 -I -c '
import json, sys
out, = (m["out_dir"] for m in map(json.loads, sys.stdin)
        if m["reason"] == "build-script-executed" and "#base-host@" in m["package_id"])
print(out)' < "$work/build")
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "$out"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/nt-answers/owndc.c \
        -lgdi32 -luser32 -o "$disk/$arch.exe"
    echo "$arch"
    (cd "$disk" && HOME="$work" "$work/bin/keainie-base" --ntdll-start \
        "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$arch.exe") | tr -d '\r' | tee "$work/$arch"
    # 「Private Display Device Contexts」「GetDCEx」和自绘黑白样本。类 DC、ReleaseDC 返回值另问真机。
    grep -Eq '^own release=[01] same=1 brush=1 font=1 color=1 mode=1 clip=1$' "$work/$arch"
    grep -Fxq 'own cache=1 default=1 other=1 inherited=0 owner=1' "$work/$arch"
    grep -Eq '^own paint=1 erase=[01] color=1 visible=101 pixels=000000,ffffff,000000 after=10 saved=1 restore=1 opaque=1$' "$work/$arch"
    grep -Fxq 'own first_gone=1 second_same=1 both_gone=1' "$work/$arch"
    grep -Eq '^common .*brush=0 font=0 color=0 mode=0 clip=0$' "$work/$arch"
    grep -Fq 'pixels=ffffff,ffffff,ffffff after=11 saved=0 restore=0 opaque=1' "$work/$arch"
    test "$(wc -l < "$work/$arch")" -eq 8
done
cmp "$work/x86_64" "$work/i686"
echo 'owndc OK'
