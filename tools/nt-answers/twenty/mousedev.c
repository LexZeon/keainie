/* 鼠标当指针给的时候，来源设备那个句柄能拿去问什么：设备管多大一块、性质、光标 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
static HANDLE source;
static void rects(const char *who, HANDLE h)
{
    RECT d = {-7, -7, -7, -7}, s = {-7, -7, -7, -7}; BOOL r;
    SetLastError(0xbeef); r = GetPointerDeviceRects(h, &d, &s);
    printf("%s rects %d error %lu device %ld,%ld,%ld,%ld", who, r, r ? 0 : GetLastError(), d.left, d.top, d.right, d.bottom);
    printf(" display %ld,%ld,%ld,%ld\n", s.left, s.top, s.right, s.bottom);
}
static void rest(const char *who, HANDLE h)
{
    static POINTER_DEVICE_INFO info; static POINTER_DEVICE_PROPERTY props[64]; static POINTER_DEVICE_CURSOR_INFO cursors[8]; UINT32 n; BOOL r;
    memset(&info, 0, sizeof(info)); SetLastError(0xbeef); r = GetPointerDevice(h, &info);
    printf("%s device %d error %lu", who, r, r ? 0 : GetLastError());
    if (r) printf(" orientation %lu type %d same %d cursor %lu contacts %u name %d", info.displayOrientation, info.pointerDeviceType, info.device == h, info.startingCursorId, info.maxActiveContacts, info.productString[0] != 0);
    printf("\n");
    n = 0; SetLastError(0xbeef); r = GetPointerDeviceProperties(h, &n, 0); printf("%s properties %d error %lu count %u\n", who, r, r ? 0 : GetLastError(), n);
    if (r && n && n <= 64 && GetPointerDeviceProperties(h, &n, props)) for (UINT32 i = 0; i < n; ++i) printf("%s property %u: %ld..%ld physical %ld..%ld unit %lx exp %lx usage %x/%x\n", who, i, props[i].logicalMin, props[i].logicalMax, props[i].physicalMin, props[i].physicalMax, props[i].unit, props[i].unitExponent, props[i].usagePageId, props[i].usageId);
    n = 0; SetLastError(0xbeef); r = GetPointerDeviceCursors(h, &n, 0); printf("%s cursors %d error %lu count %u\n", who, r, r ? 0 : GetLastError(), n);
    if (r && n && n <= 8 && GetPointerDeviceCursors(h, &n, cursors)) for (UINT32 i = 0; i < n; ++i) printf("%s cursor %u: %u %d\n", who, i, cursors[i].cursorId, cursors[i].cursor);
}
static LRESULT WINAPI proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_POINTERUPDATE && !source)
    {
        POINTER_INFO p; UINT32 id = 0; LONG raw[4] = {-7, -7, -7, -7}; POINTER_DEVICE_PROPERTY one = {0}; BOOL r;
        if (GetPointerInfo(GET_POINTERID_WPARAM(w), &p)) source = p.sourceDevice;
        SetLastError(0xbeef); r = GetPointerCursorId(GET_POINTERID_WPARAM(w), &id); printf("cursor id %d error %lu %u\n", r, r ? 0 : GetLastError(), id);
        SetLastError(0xbeef); r = GetRawPointerDeviceData(GET_POINTERID_WPARAM(w), 1, 1, &one, raw); printf("raw %d error %lu %ld\n", r, r ? 0 : GetLastError(), raw[0]);
        printf("himetric %ld,%ld raw %ld,%ld of pixel %ld,%ld raw %ld,%ld\n", p.ptHimetricLocation.x, p.ptHimetricLocation.y, p.ptHimetricLocationRaw.x, p.ptHimetricLocationRaw.y, p.ptPixelLocation.x, p.ptPixelLocation.y, p.ptPixelLocationRaw.x, p.ptPixelLocationRaw.y);
    }
    return DefWindowProcW(h, m, w, l);
}
static void run(int ms) { DWORD end = GetTickCount() + ms; MSG m; do { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while ((int)(end - GetTickCount()) > 0); }
int main(void)
{
    WNDCLASSW c = {0}; HWND w; INPUT in = {0}; int i; RAWINPUTDEVICELIST list[32]; UINT n = 32, k; HMONITOR mon; MONITORINFO mi = {sizeof(mi)};
    setvbuf(stdout, 0, _IONBF, 0); printf("enable %d\n", EnableMouseInPointer(TRUE));
    c.lpfnWndProc = proc; c.lpszClassName = L"md"; RegisterClassW(&c);
    w = CreateWindowExW(WS_EX_TOPMOST, L"md", L"m", WS_POPUP | WS_VISIBLE, 100, 100, 300, 200, 0, 0, 0, 0); SetForegroundWindow(w); run(300);
    for (i = 0; i < 10 && !source; ++i) { SetCursorPos(150 + i * 7, 160); in.type = INPUT_MOUSE; in.mi.dwFlags = MOUSEEVENTF_MOVE; in.mi.dx = 1; SendInput(1, &in, sizeof(in)); run(100); }
    printf("source %d\n", source != 0);
    mon = MonitorFromWindow(w, MONITOR_DEFAULTTOPRIMARY); GetMonitorInfoW(mon, &mi); printf("monitor %ld,%ld,%ld,%ld virtual %d,%d\n", mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom, GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    n = GetRawInputDeviceList(list, &n, sizeof(list[0])); for (k = 0; k < n && k < 32; ++k) if (list[k].hDevice == source) printf("source is raw device type %lu\n", list[k].dwType);
    rects("source", source); rest("source", source);
    for (k = 0; k < n && k < 32; ++k) if (list[k].dwType == RIM_TYPEMOUSE) { rects("raw mouse", list[k].hDevice); break; }
    for (k = 0; k < n && k < 32; ++k) if (list[k].dwType == RIM_TYPEKEYBOARD) { rects("raw keyboard", list[k].hDevice); break; }
    rects("none", 0); rest("none", 0); rects("junk", (HANDLE)0x1234); rest("junk", (HANDLE)0x1234);
    SetLastError(0xbeef); i = GetPointerDeviceRects(source, 0, 0); printf("nowhere %d error %lu\n", i, i ? 0 : GetLastError());
    n = 0; SetLastError(0xbeef); i = GetPointerDevices(&n, 0); printf("devices %d count %u\n", i, n);
    return 0;
}
