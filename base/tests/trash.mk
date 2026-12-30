# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0344。仓库根下运行，用已经编好的底座和两种位数的 shell32。
CARGO_TARGET_DIR ?= $(CURDIR)/target-cx
BASE = $(CARGO_TARGET_DIR)/x86_64-apple-darwin/debug/keainie-base
NTDLL = cx-things/rt/lib/wine/x86_64-windows/ntdll.dll
SHELL32 = $(CARGO_TARGET_DIR)/trash344/build/dlls/shell32
CCFLAGS = -O2 -Wall -Werror
LIBS = -lshell32 -lole32 -luuid

.PHONY: test batch
test: $(CARGO_TARGET_DIR)/trash64.exe $(CARGO_TARGET_DIR)/trash32.exe batch
	python3 base/tests/trash.py "$(BASE)" "$(NTDLL)" "$<" "$(SHELL32)/x86_64-windows/shell32.dll"
	python3 base/tests/trash.py "$(BASE)" "$(NTDLL)" "$(CARGO_TARGET_DIR)/trash32.exe" "$(SHELL32)/x86_64-windows/shell32.dll" "$(SHELL32)/i386-windows/shell32.dll"

$(CARGO_TARGET_DIR)/trash64.exe: base/tests/trash.c
	x86_64-w64-mingw32-gcc $(CCFLAGS) -o "$@" "$<" $(LIBS)

$(CARGO_TARGET_DIR)/trash32.exe: base/tests/trash.c
	i686-w64-mingw32-gcc $(CCFLAGS) -o "$@" "$<" $(LIBS)

# ADR 0344。真机也问同一份题，底座的判断只用自己的回收规则。
batch: $(CARGO_TARGET_DIR)/trashbatch64.exe $(CARGO_TARGET_DIR)/trashbatch32.exe
	python3 -I base/tests/trash.py --batch "$(BASE)" "$(NTDLL)" "$<" "$(SHELL32)/x86_64-windows/shell32.dll"
	python3 -I base/tests/trash.py --batch "$(BASE)" "$(NTDLL)" "$(CARGO_TARGET_DIR)/trashbatch32.exe" "$(SHELL32)/x86_64-windows/shell32.dll" "$(SHELL32)/i386-windows/shell32.dll"

$(CARGO_TARGET_DIR)/trashbatch64.exe: tools/nt-answers/trashbatch.c
	x86_64-w64-mingw32-gcc $(CCFLAGS) -std=c11 -static -o "$@" "$<" $(LIBS)

$(CARGO_TARGET_DIR)/trashbatch32.exe: tools/nt-answers/trashbatch.c
	i686-w64-mingw32-gcc $(CCFLAGS) -std=c11 -static -o "$@" "$<" $(LIBS)

# 从自己临时拷出的源码里取打过补丁的删除分支，确认和直删都用替身。
SOURCE = $(CARGO_TARGET_DIR)/trash344/src/dlls/shell32/shlfileop.c
.PHONY: confirm
confirm:
	awk '/^static int delete_files\(/ { p=1 } p { print } p && /^}/ { exit }' "$(SOURCE)" > "$(CARGO_TARGET_DIR)/trash-delete.inc"
	clang $(CCFLAGS) -I"$(CARGO_TARGET_DIR)" -o "$(CARGO_TARGET_DIR)/trash-confirm" base/tests/trash-confirm.c
	"$(CARGO_TARGET_DIR)/trash-confirm"

.PHONY: reenter
reenter:
	awk '/^struct file_operation$$/ || /^static HRESULT WINAPI file_operation_PerformOperations\(/ { p=1 } p { print } /^}/ { p=0 }' "$(SOURCE)" > "$(CARGO_TARGET_DIR)/trash-perform.inc"
	clang $(CCFLAGS) -I"$(CARGO_TARGET_DIR)" -o "$(CARGO_TARGET_DIR)/trash-reenter" base/tests/trash-reenter.c
	"$(CARGO_TARGET_DIR)/trash-reenter"

WINE_INCLUDE ?= cx-things/wine/include
.PHONY: sink
sink:
	awk '/^struct file_operation(_sink)?$$/ || /^static HRESULT (file_operation_notify|WINAPI file_operation_(Unadvise|Advise))\(/ { p=1 } p { print } /^}/ { p=0 }' "$(SOURCE)" > "$(CARGO_TARGET_DIR)/trash-sink.inc"
	clang $(CCFLAGS) -fsanitize=address -I"$(WINE_INCLUDE)" -I"$(CARGO_TARGET_DIR)" -o "$(CARGO_TARGET_DIR)/trash-sink" base/tests/trash-sink.c
	ASAN_OPTIONS=symbolize=0 "$(CARGO_TARGET_DIR)/trash-sink"
