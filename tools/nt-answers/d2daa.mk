# SPDX-License-Identifier: MIT
# 在仓库根目录运行 nice make -j 4 -f tools/nt-answers/d2daa.mk
D ?= cx-things/wine/dlls/d2d1
OUT ?= target-cx/d2daa
SRC = tools/nt-answers/d2daa-cpu.c $(D)/raster.c
HDR = $(D)/raster.h $(D)/geom_flat.h $(D)/geom_stream.h $(D)/geom_stroke.h $(D)/geom_raster.h

.PHONY: check speed
check: $(OUT)/cpu
	$< stress
	$< > $(OUT)/pixels.tsv
	$< dash > $(OUT)/widths.tsv
	python3 -B tools/nt-answers/d2daa-compare.py $(OUT)/pixels.tsv $(OUT)/widths.tsv

$(OUT)/cpu: $(SRC) $(HDR)
	mkdir -p $(OUT)
	$(CC) -O2 $(CFLAGS) -I$(D) $(SRC) -lm -o $@

speed: $(OUT)/cpu $(OUT)/x86_64/d2dspeed.exe $(OUT)/i686/d2dspeed.exe
	$< bench

$(OUT)/%/d2dspeed.exe: tools/base-bench/d2dspeed.c
	mkdir -p $(@D)
	$*-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror $< -o $@ -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs
