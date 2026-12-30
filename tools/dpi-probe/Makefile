# SPDX-License-Identifier: MIT
# ADR 0331。在仓库根目录运行 nice make -j 4 -f tools/dpi-probe/Makefile。
# th 和 hidpi 不带感知清单，才能分清进程默认和线程覆盖。
OUT ?= target-cx/dpi-probe
CC64 = x86_64-w64-mingw32-gcc
CC32 = i686-w64-mingw32-gcc
FLAGS = -O2 -Wall -Wextra
USER = -luser32 -lgdi32
TH = $(USER) -limm32 -lcomctl32

.PHONY: all gpu
all: $(OUT)/hi.exe $(OUT)/th.exe $(OUT)/th32.exe $(OUT)/grid.exe $(OUT)/pl.exe
gpu: $(OUT)/pl.exe $(OUT)/gl.exe $(OUT)/vk.exe

$(OUT):
	mkdir -p "$@"

$(OUT)/hi.exe: tools/nt-answers/hidpi.c | $(OUT)
	$(CC64) $(FLAGS) -o "$@" $< $(USER) -lshcore
$(OUT)/th.exe: tools/nt-answers/th.c | $(OUT)
	$(CC64) $(FLAGS) -o "$@" $< $(TH)
$(OUT)/th32.exe: tools/nt-answers/th.c | $(OUT)
	$(CC32) $(FLAGS) -o "$@" $< $(TH)
$(OUT)/grid.exe: tools/dpi-probe/grid.c | $(OUT)
	$(CC64) $(FLAGS) -o "$@" $< $(USER) -limm32
$(OUT)/pl.exe: tools/dpi-probe/pl.c | $(OUT)
	$(CC64) $(FLAGS) -o "$@" $< $(USER)
$(OUT)/gl.exe: tools/gl-probe/window.c | $(OUT)
	$(CC64) -O1 -static -o "$@" $< -lopengl32 $(USER)
# 先找 Khronos 头文件，找不到才用来题里 Wine 生成的声明。
$(OUT)/vk.exe: tools/nt-answers/vktri.c | $(OUT)
	$(CC64) -O1 -static -idirafter cx-things/wine/include -o "$@" $< -luser32

.PHONY: screens
screens: $(OUT)/screens.exe $(OUT)/screens32.exe $(OUT)/pixels.exe
$(OUT)/screens.exe: tools/nt-answers/dpiscreens.c | $(OUT)
	$(CC64) $(FLAGS) -Werror -o "$@" $< $(USER) -lshcore
$(OUT)/screens32.exe: tools/nt-answers/dpiscreens.c | $(OUT)
	$(CC32) $(FLAGS) -Werror -o "$@" $< $(USER) -lshcore
$(OUT)/pixels.exe: tools/dpi-probe/screens.c | $(OUT)
	$(CC64) $(FLAGS) -Werror -o "$@" $< $(USER)

# 只在无窗口底座跑。captionmore 是交给真机的隐藏窗口题。
.PHONY: caption
caption: $(OUT)/caption.exe $(OUT)/captioncost.exe $(OUT)/captionmore.exe $(OUT)/captionmore32.exe

$(OUT)/caption.exe: tools/dpi-probe/caption.c | $(OUT)
	$(CC64) $(FLAGS) -Werror -o "$@" $< $(USER)
$(OUT)/captioncost.exe: tools/dpi-probe/captioncost.c | $(OUT)
	$(CC64) $(FLAGS) -Werror -o "$@" $< -luser32
$(OUT)/captionmore.exe: tools/nt-answers/captionmore.c | $(OUT)
	$(CC64) $(FLAGS) -Werror -o "$@" $< -luser32
$(OUT)/captionmore32.exe: tools/nt-answers/captionmore.c | $(OUT)
	$(CC32) $(FLAGS) -Werror -o "$@" $< -luser32

# 6b103f8a 的原题，分七组运行，会发鼠标输入。
caption: $(OUT)/cb.exe $(OUT)/cb32.exe
$(OUT)/cb.exe: tools/nt-answers/chromium/caption.c | $(OUT)
	$(CC64) -O2 -o "$@" $< $(USER)
$(OUT)/cb32.exe: tools/nt-answers/chromium/caption.c | $(OUT)
	$(CC32) -O2 -o "$@" $< $(USER)
