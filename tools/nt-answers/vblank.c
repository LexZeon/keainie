/* 等显示器的下一次垂直同步（文档「IDXGIOutput::WaitForVBlank」）：一直等到下一次刷新才回来。Qt 6.10 起的画面更新靠一条线程等它，
   等不满 1 毫秒就回来的不算数、不通知窗口重画（qtbase 的 src/gui/rhi/qdxgivsyncservice.cpp） */
#define COBJMACROS
#include <windows.h>
#include <dxgi1_2.h>
#include <stdio.h>
int main(void)
{
    static const GUID factory1 = {0x770aae78, 0xf26f, 0x4dba, {0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87}};
    IDXGIFactory1 *f; IDXGIAdapter1 *a; IDXGIOutput *o = NULL; LARGE_INTEGER q, s, e; UINT i, j; int k, tries, early = 0, late = 0; HRESULT h; double all; DEVMODEA m; DWORD hz = 60;
    QueryPerformanceFrequency(&q);
    if (CreateDXGIFactory1(&factory1, (void **)&f)) return 1;
    for (i = 0; !o && IDXGIFactory1_EnumAdapters1(f, i, &a) == S_OK; i++) for (j = 0; !o && IDXGIAdapter1_EnumOutputs(a, j, &o) == S_OK; j++) ;
    if (!o) { printf("no output\n"); return 0; }
    memset(&m, 0, sizeof m); m.dmSize = sizeof m;
    if (EnumDisplaySettingsA(NULL, ENUM_CURRENT_SETTINGS, &m) && m.dmDisplayFrequency > 1) hz = m.dmDisplayFrequency;
    for (tries = 0; tries < 5; tries++) {
        early = late = 0; h = IDXGIOutput_WaitForVBlank(o);
        QueryPerformanceCounter(&s); all = s.QuadPart;
        for (k = 0; k < 60; k++) { h = IDXGIOutput_WaitForVBlank(o); QueryPerformanceCounter(&e); double ms = (e.QuadPart - s.QuadPart) * 1000.0 / q.QuadPart; if (ms <= 1) early++; if (ms > 3000.0 / hz) late++; s = e; }
        all = (e.QuadPart - all) * 1000.0 / q.QuadPart / 60;
        if (!early && late < 3 && all > 900.0 / hz && all < 1150.0 / hz) break;
    }
    printf("answer %08lx\nearly %d\npaced %d\n", (unsigned long)h, early, all > 900.0 / hz && all < 1150.0 / hz);
    fprintf(stderr, "%.2f ms, %lu Hz, late %d, tries %d\n", all, (unsigned long)hz, late, tries);
    return 0;
}
