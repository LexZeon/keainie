// SPDX-License-Identifier: MIT
// B146，文档 IDWriteFactory::GetSystemFontCollection。-ldwrite。
// 不给参数量只载入 DLL。给一个参数只建一次集合，给两个参数再建一个独立工厂。
// 在父进程用 wait4 读峰值常驻字节，单独编只含 return 0 的 main 量不用字体的启动。
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>

int main(int argc, char **argv)
{
    (void)argv;
    for (int i = 0; i < 2 && i + 1 < argc; ++i) {
        IDWriteFactory *factory;
        IDWriteFontCollection *all;
        LARGE_INTEGER before, after, freq;
        if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory)))
            return 1;
        QueryPerformanceFrequency(&freq);
        QueryPerformanceCounter(&before);
        if (FAILED(IDWriteFactory_GetSystemFontCollection(factory, &all, FALSE))) {
            IDWriteFactory_Release(factory);
            return 2;
        }
        QueryPerformanceCounter(&after);
        fprintf(stderr, "%d %u %.4f\n", i, IDWriteFontCollection_GetFontFamilyCount(all),
                1000.0 * (after.QuadPart - before.QuadPart) / freq.QuadPart);
        IDWriteFontCollection_Release(all);
        IDWriteFactory_Release(factory);
    }
    return 0;
}
