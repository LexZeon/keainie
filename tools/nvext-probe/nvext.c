/* SPDX-License-Identifier: MIT
 * B98（ADR 0190）：DXMT 的「报成 NVIDIA、DLSS 转 MetalFX」开关（DXMT_ENABLE_NVEXT）开没开，程序看到的有什么不同。
 * 只问公开的东西：dxgi 报的显卡厂商号（文档「DXGI_ADAPTER_DESC1」）、nvapi64.dll 装不装得上、NvAPI_Initialize 答什么
 * （接口号 0x0150E828 和返回值的意思见 NVIDIA 公开的 nvapi 头文件，MIT）、nvngx.dll 装不装得上、NVIDIA 那几个注册表键里有几个值。
 * 编：x86_64-w64-mingw32-gcc -O1 -o nvext.exe nvext.c -ldxgi -ladvapi32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <dxgi.h>
#include <stdio.h>

static DWORD values_in(const char *key)
{
    HKEY k; DWORD n = 0;
    if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, key, 0, KEY_READ, &k)) return 0xffffffff; /* 没有这个键 */
    RegQueryInfoKeyA(k, NULL, NULL, NULL, NULL, NULL, NULL, &n, NULL, NULL, NULL, NULL);
    RegCloseKey(k);
    return n;
}

int main(void)
{
    IDXGIFactory1 *factory = NULL; IDXGIAdapter1 *adapter = NULL; DXGI_ADAPTER_DESC1 desc = { 0 };
    HMODULE nvapi, nvngx; void *(__cdecl *query)(unsigned) = NULL; int (__cdecl *initialize)(void) = NULL;

    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory)) || FAILED(IDXGIFactory1_EnumAdapters1(factory, 0, &adapter))) {
        printf("dxgi\tfailed\n");
        return 1;
    }
    IDXGIAdapter1_GetDesc1(adapter, &desc);
    printf("dxgi\tvendor=%04x\n", desc.VendorId);
    nvapi = LoadLibraryA("nvapi64.dll");
    if (nvapi) query = (void *(__cdecl *)(unsigned))(void *)GetProcAddress(nvapi, "nvapi_QueryInterface");
    if (query) initialize = (int (__cdecl *)(void))query(0x0150E828);
    printf("nvapi\tloaded=%d query=%d initialize=%d\n", nvapi != NULL, query != NULL, initialize ? initialize() : 999);
    nvngx = LoadLibraryA("nvngx.dll");
    printf("nvngx\tloaded=%d\n", nvngx != NULL);
    printf("registry\tglobal=%ld ngxcore=%ld nvlddmkm=%ld\n", (long)values_in("SOFTWARE\\NVIDIA Corporation\\Global"),
           (long)values_in("SOFTWARE\\NVIDIA Corporation\\Global\\NGXCore"), (long)values_in("SYSTEM\\ControlSet001\\Services\\nvlddmkm"));
    IDXGIAdapter1_Release(adapter); IDXGIFactory1_Release(factory);
    return 0;
}
