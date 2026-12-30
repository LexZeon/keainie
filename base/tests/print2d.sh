#!/bin/sh
# 从打过补丁的 Wine 树取命令布局，和 DLL 共用重放代码。只在新目录用内存生成 PDF。
set -eu
src="$1/dlls/d2d1"
out=$(mktemp -d "$CARGO_TARGET_DIR/print2d.XXXXXX")
sed -n '/^enum d2d_command_type$/,/^struct rest_extended$/p' "$src/command_list.c" | sed '$d' > "$out/print_types.h"
sed -n '/^struct print_page_data$/,/^};/p' "$src/d2d1_private.h" >> "$out/print_types.h"
sed -n '/^#define PSF /,/^\/\* IStream::Stat/{ /^\/\* IStream::Stat/!p; }' "$1/dlls/prntvpt/schema.c" > "$out/schema-test.h"
sed -n '/^#define CANCELLED /p; /^#define EMPTY_JOB /p
    /^static HRESULT complete(/,/^static const IPrintDocumentPackageTargetVtbl/{ /^static const /!p; }
    /^static HRESULT apply_ticket(/,/^static const struct package_ops/{ /^static const /!p; }' "$1/dlls/prntvpt/package.c" > "$out/package-test.h"
nice make -j 3 -f - src="$src" out="$out" <<'MAKE'
FLAGS = -mmacosx-version-min=15 -O2 -fobjc-arc -Wall -Werror -I"$(out)"
all: check ticket package
.PHONY: all check ticket package
check:
	@clang $(FLAGS) -fblocks -I"$(src)" base/tests/print2d.m -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$(out)/check"
ticket:
	@clang $(FLAGS) base/tests/print-ticket.m -framework Foundation -o "$(out)/ticket"
package:
	@clang -O2 -Wall -Werror -I"$(out)" base/tests/print-package.c -o "$(out)/package"
MAKE
echo "$out/check"
cd "$out"
./package
./ticket
./check
