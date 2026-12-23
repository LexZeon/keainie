// SPDX-License-Identifier: MIT
// 探针在 Mac 上直接跑时，我们 dxgi、d3d12 各自的 .dylib 里多带的一小段：装上时照 Windows 那样叫一次 DllMain，
// 「映像的开头」给的是 Mac 那一半的表（unix/gpu.mm 的 __wine_unix_call_funcs，每个 .dylib 各有自己的一份）。
#include "windows.h"
extern "C" __attribute__((visibility("hidden"))) int (*const __wine_unix_call_funcs[])(void *);
extern "C" BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *);
__attribute__((constructor)) static void attached() { DllMain((HINSTANCE)(void *)__wine_unix_call_funcs, DLL_PROCESS_ATTACH, NULL); }
