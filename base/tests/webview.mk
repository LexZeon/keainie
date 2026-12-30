# SPDX-License-Identifier: LGPL-2.1-or-later
# 由 webview.py 在临时目录编。替身是测试专用的开关，包里的 DLL 不带。
flags = -O2 -std=c11 -Wall -Wextra -Werror -static -Wl,--no-insert-timestamp
libs = -lole32 -loleaut32 -luuid -lgdi32 -ladvapi32
all: start.exe probe64.exe probe32.exe fake64.dll fake32.dll real64.dll real32.dll
start.exe: $(root)/tools/base-bench/bench.c
	x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Wno-cast-function-type -o $@ $< -ladvapi32
%64.exe %64.dll: arch=x86_64
%32.exe %32.dll: arch=i686
fake%.dll: fake=-DWEBVIEW_FIXTURE
headers = $(wildcard $(root)/base/dlls/webview/*.h)
probe%.exe: $(root)/base/tests/webview.c $(headers)
	$(arch)-w64-mingw32-gcc $(flags) -Wno-unused-const-variable $< -o $@ $(libs)
%.dll: $(root)/base/dlls/webview2loader.c $(headers)
	$(arch)-w64-mingw32-gcc $(flags) -shared -Wl,--kill-at -Wl,--disable-auto-image-base $(fake) $< -o $@ $(libs)
	python3 -I $(root)/base/d3d12/mark_builtin.py $@

# 在临时目录用 nice make -j 3 -f …/webview.mk root=… state 运行，不需要 Windows 运行时。
.PHONY: state
state: webview-state
	./webview-state
cocoa = $(root)/base/crates/host/src/cocoa
webview-state: $(root)/base/tests/webview-state.m $(cocoa)/webview_net.m $(cocoa)/webview.m $(cocoa)/webview_net.h $(root)/base/dlls/webview/wire.h
	clang -fobjc-arc -fblocks -Wall -Werror -framework WebKit -framework AppKit -framework Foundation \
		-framework Network -framework Security -framework UniformTypeIdentifiers $< $(cocoa)/webview_net.m -o $@
