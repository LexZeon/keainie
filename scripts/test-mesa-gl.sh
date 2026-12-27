#!/bin/bash
# SPDX-License-Identifier: MIT
# ADR 0329。根目录运行 bash scripts/test-mesa-gl.sh mesa.tar.gz，留住来料和每轮原始记录。
set -euo pipefail
[ "$#" -eq 1 ] && [ -f "$1" ] || { echo "用法：$0 <kosmickrisp 作业的 mesa.tar.gz>" >&2; exit 2; }
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
run=$(mktemp -d "$CARGO_TARGET_DIR/m.XXXXXX")
echo "$run"
export TMPDIR="$run" CLANG_MODULE_CACHE_PATH="$run/modules" MESA_INCLUDE="$PWD/cx-things/mesa/include"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$run/home"
unset KEAINIE_KK_EAGER KEAINIE_KK_TIME
mkdir "$KEAINIE_HOME"
tar -xzf "$1" -C "$run"
rt="$run/rt"
cp -cR cx-things/rt "$rt"
cp -R "$run/mesa/lib/keainie" "$rt/lib/"
driver="$rt/lib/keainie/libvulkan_kosmickrisp.dylib"
egl="$rt/lib/keainie/mesa/libEGL.1.dylib"
lipo "$driver" -verify_arch x86_64
nice make -j 4 -f - <<'MAKE'
all: glprofile kkdraw kkpages
glprofile kkdraw: %: tools/base-bench/%.c
	clang -arch x86_64 -Wall -Wextra -Werror -O2 -I"$(MESA_INCLUDE)" "$<" -o "$(TMPDIR)/$@"
kkpages: tools/base-bench/kkpages.m
	clang -arch x86_64 -O3 -Wall -Werror -fobjc-arc -framework Foundation -framework Metal "$<" -o "$(TMPDIR)/$@"
.PHONY: all glprofile kkdraw kkpages
MAKE
# 首次取设备也会慢。另起进程交替测，不清系统缓存。下游失败仍跑完其余题。
failed=0
measure() {
    local label=$1
    shift
    echo "== $label"
    nice "$@" 2>&1 | tee "$run/$label.log" || failed=1
}
measure lazy1 env KEAINIE_KK_TIME=1 "$run/glprofile" "$egl" --init
measure eager1 env KEAINIE_KK_TIME=1 KEAINIE_KK_EAGER=1 "$run/glprofile" "$egl" --init
measure eager2 env KEAINIE_KK_TIME=1 KEAINIE_KK_EAGER=1 "$run/glprofile" "$egl" --init
measure lazy2 env KEAINIE_KK_TIME=1 "$run/glprofile" "$egl" --init
if ! grep -q 'KK 内部管线' "$run/eager1.log"; then
    echo "没测到内部管线，请核对驱动和设备" >&2
    failed=1
fi
measure pages "$run/kkpages"
measure draw "$run/kkdraw" "$driver"
measure frame env KEAINIE_KK_TIME=1 "$run/glprofile" "$egl" --frame
measure compare python3 tools/base-bench/glcompare.py "$rt" "$run/c"
measure glmesa python3 tools/nt-answers/glmesa.py "$rt" "$run/g"
echo "原始记录在 $run"
exit "$failed"
