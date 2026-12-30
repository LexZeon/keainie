# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0346。从仓库根目录运行，SRC 是打好补丁的 Wine 源码，GEN 放生成的头。
# 测试驱动不链接声音框架。WoW64 的指针槽要放在 4 GB 以下。
OUT ?= target-cx
INC ?= $(SRC)/include
FLAGS = -arch x86_64 -O2 -fshort-wchar -D__WINESRC__ -D_WIN64 -DWINE_UNIX_LIB \
    -I$(SRC)/dlls/winecoreaudio.drv -I$(SRC)/include -I$(GEN) -I$(INC) \
    -Wl,-dead_strip -Wl,-no_pie -Wl,-pagezero_size,0x10000

.PHONY: check
check:
	test -n "$(SRC)" && test -n "$(GEN)"
	mkdir -p "$(OUT)"
	python3 base/tests/audio-switch.py "$(SRC)" "$(OUT)/audio-switch.c"
	clang $(FLAGS) $(SAN) -o "$(OUT)/audio-switch" "$(OUT)/audio-switch.c"
	"$(OUT)/audio-switch" 32 check
	"$(OUT)/audio-switch" 64 check
