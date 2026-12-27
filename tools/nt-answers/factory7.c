// SPDX-License-Identifier: MIT
// 文档「IDXGIFactory7」：取第七版，向同一个事件登记两次，分别撤销。
// x86_64-w64-mingw32-gcc -O1 -static factory7.c -o factory7.exe -ldxgi -ldxguid
#define COBJMACROS
#include <windows.h>
#include <dxgi1_6.h>
#include <stdio.h>

int main(void) {
    IDXGIFactory7 *f = NULL;
    HRESULT hr = CreateDXGIFactory2(0, &IID_IDXGIFactory7, (void **)&f);
    printf("答 Factory7/建立\t%08lx\n", hr);
    if (f) {
        DWORD a = 0, b = 0;
        HANDLE e = CreateEventW(NULL, TRUE, FALSE, NULL);
        HRESULT first = IDXGIFactory7_RegisterAdaptersChangedEvent(f, e, &a);
        HRESULT second = IDXGIFactory7_RegisterAdaptersChangedEvent(f, e, &b);
        printf("答 Factory7/登记\t%08lx %08lx %d\n", first, second, a != b);
        printf("答 Factory7/等\t%lu\n", WaitForSingleObject(e, 0));
        if (SUCCEEDED(first)) {
            printf("答 Factory7/撤销\t%08lx\n", IDXGIFactory7_UnregisterAdaptersChangedEvent(f, a));
            printf("答 Factory7/再撤销\t%08lx\n", IDXGIFactory7_UnregisterAdaptersChangedEvent(f, a));
        }
        if (SUCCEEDED(second)) printf("答 Factory7/另一个\t%08lx\n", IDXGIFactory7_UnregisterAdaptersChangedEvent(f, b));
        IDXGIFactory7_Release(f);
        CloseHandle(e);
    }
    puts("END");
}
