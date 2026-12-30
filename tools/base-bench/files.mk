# SPDX-License-Identifier: MIT
# 在仓库根目录 nice make -j 4 -f tools/base-bench/files.mk
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR=$(CURDIR)/target-cx
B=$(CARGO_TARGET_DIR)/filebench
SRC=tools/base-bench
T=x86_64-apple-darwin
CFLAGS=-O2 -Wall -Wextra -Werror
.PHONY: all mac win nt
all: mac win nt
$(B):
	mkdir -p $@
mac: | $(B)
	clang $(CFLAGS) $(SRC)/files-mac.c -o $(B)/mac
win: | $(B)
	x86_64-w64-mingw32-gcc -static $(CFLAGS) $(SRC)/files.c -lntdll -o $(B)/files.exe
# 直接接到这一份底座，和 tests/questions 用同一套分派。
nt: | $(B)
	clang -arch x86_64 $(CFLAGS) -DFILES_NT -c $(SRC)/files-mac.c -o $(B)/files.o
	cargo build --manifest-path base/Cargo.toml --offline --release --target $(T) -p base-host --lib --message-format=json-render-diagnostics > $(B)/artifacts
	python3 -I $(SRC)/files-link.py $(B) < $(B)/artifacts
