# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0350。在根目录运行，BIN 是 cargo test --no-run 打出的 base-host 库测试。
.PHONY: sequence
sequence:
	TMPDIR="$(CARGO_TARGET_DIR)" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 \
	"$(BIN)" --exact calls::panels::tests::panel_sequence \
	    calls::file_drop::paths::tests::panel_sequence_drive_changes \
	    calls::panels::tests::panel_write_conflict calls::file_drop::paths::nested::drop_write_conflict \
	    --test-threads=1 --nocapture

.PHONY: pack
pack:
	python3 base/tests/panels.py "$(SRC)" > "$(CARGO_TARGET_DIR)/panels.inc"
	clang -Wall -Werror -fshort-wchar -I"$(CARGO_TARGET_DIR)" base/tests/panels.c -o "$(CARGO_TARGET_DIR)/panels-test"
	"$(CARGO_TARGET_DIR)/panels-test"

.PHONY: probe x86_64 i686
probe: x86_64 i686
x86_64 i686:
	$@-w64-mingw32-gcc -Wall -Werror -O1 -o "$(CARGO_TARGET_DIR)/panels-$@.exe" tools/nt-answers/filepanels.c -lcomdlg32 -lshell32 -lole32 -luuid

# ADR 0350。配套运行时放在仓库根的 rt/。只替代用户在面板里做的选择。
.PHONY: pe
pe: export CARGO_TARGET_DIR := $(CURDIR)/target-cx
pe: export CARGO_INCREMENTAL := 0
pe: export CARGO_PROFILE_DEV_DEBUG := 0
pe: export CARGO_PROFILE_TEST_DEBUG := 0
pe:
	mkdir -p "$(CARGO_TARGET_DIR)"
	cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
	$(MAKE) -f base/tests/panels.mk probe
	python3 -I base/tests/panels-pe.py
