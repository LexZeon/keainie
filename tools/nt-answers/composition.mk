# SPDX-License-Identifier: MIT
# 在仓库根用 Wine 的公开 IDL 生成的头编译，运行只用系统 DLL。见 docs/research/composition.md。
build ?= target-cx/build
wine ?= cx-things/wine
out ?= target-cx/b160
probe ?= dispatchq
all: x86_64 i386
.PHONY: all x86_64 i386
x86_64: CC=x86_64-w64-mingw32-gcc
i386: CC=i686-w64-mingw32-gcc
x86_64 i386:
	mkdir -p "$(out)/$@"
	$(CC) -O2 -Wall -Wno-cast-function-type -I$(build)/include -I$(wine)/include -I$(wine)/include/msvcrt -D_UCRT -D__WINE_PE_BUILD -static tools/nt-answers/$(probe).c -o "$(out)/$@/$(probe).exe" -lruntimeobject -lole32 -luser32 -lgdi32 -ladvapi32 -lucrt -ld3d11 -ldxgi -ld2d1 -ldwmapi

.PHONY: sanitize
sanitize:
	mkdir -p $(out)
	python3 base/tests/dispatchq-sanitize.py $(wine) $(out)/schedule.inc
	clang -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I$(out) -idirafter $(wine)/include base/tests/dispatchq-sanitize.c -o $(out)/sanitize
	$(out)/sanitize

.PHONY: scene
scene:
	mkdir -p $(out)
	clang -std=c11 -Wall -Wextra -Werror -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I$(wine)/dlls/dcomp $(wine)/dlls/dcomp/scene.c base/tests/composition.c -o $(out)/scene
	$(out)/scene > $(out)/scene.txt
	python3 -I base/tests/composition.py $(out)/scene.txt

# 直接链接本次编的场景、目标和表面。在没有控制器 ABI 答案时按函数名测提交和重入。
.PHONY: winrt winrt-x86_64 winrt-i386
winrt: winrt-x86_64 winrt-i386
winrt-x86_64: CC=x86_64-w64-mingw32-gcc
winrt-i386: CC=i686-w64-mingw32-gcc
winrt-x86_64 winrt-i386: arch=$(patsubst winrt-%,%,$@)
winrt-x86_64 winrt-i386: obj=$(build)/dlls/dcomp/$(arch)-windows
winrt-x86_64 winrt-i386:
	mkdir -p "$(out)/$(arch)"
	$(CC) -O1 -Wall -Wno-cast-function-type -Wno-misleading-indentation -fno-strict-aliasing -I$(build)/dlls/dcomp -I$(wine)/dlls/dcomp -I$(build)/include -I$(wine)/include -I$(wine)/include/msvcrt -D_UCRT -D__WINE_PE_BUILD -D__WINESRC__ -static base/tests/wincomp.c $(addprefix $(obj)/,device.o render.o scene.o surface.o visual.o effect.o) -o "$(out)/$(arch)/winrt.exe" -lruntimeobject -lole32 -luser32 -lgdi32 -ladvapi32 -ld3d11 -ld2d1 -ldwmapi -lucrt $(build)/dlls/ntdll/$(arch)-windows/libntdll.a
