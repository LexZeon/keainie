# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0349。在仓库根运行。BUILD 指向打了底座补丁的 Wine 构建目录。
CARGO_TARGET_DIR ?= $(CURDIR)/target-cx
BASE = $(CARGO_TARGET_DIR)/x86_64-apple-darwin/debug/keainie-base
BUILD = $(CARGO_TARGET_DIR)/open349/build
RT = cx-things/rt
FLAGS = -O2 -Wall -Werror -municode -lshell32 -lshlwapi -lole32 -ladvapi32

.PHONY: test
test: $(CARGO_TARGET_DIR)/open64.exe $(CARGO_TARGET_DIR)/open32.exe
	python3 base/tests/open.py "$(BASE)" "$(RT)" "$(BUILD)" $^

$(CARGO_TARGET_DIR)/open64.exe: base/tests/open.c
	x86_64-w64-mingw32-gcc -o "$@" "$<" $(FLAGS)

$(CARGO_TARGET_DIR)/open32.exe: base/tests/open.c
	i686-w64-mingw32-gcc -o "$@" "$<" $(FLAGS)

.PHONY: check
check: $(CARGO_TARGET_DIR)/open-check
	KEAINIE_BASE_HEADLESS=1 python3 -c 'import subprocess, tempfile; t = tempfile.TemporaryDirectory(dir="$(CARGO_TARGET_DIR)"); subprocess.run(["$<", t.name], check=True)'

$(CARGO_TARGET_DIR)/open-check: base/tests/open-check.m base/crates/host/src/cocoa/workspace.m
	clang -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Wall -Werror -o "$@" "$<"
