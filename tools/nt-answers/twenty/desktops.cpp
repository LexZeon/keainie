/* SPDX-License-Identifier: MIT
 * Which virtual desktop a window is on. */
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <shobjidl.h>
static const GUID manager = {0xaa509086,0x5ca9,0x4c25,{0x8f,0x95,0x58,0x9d,0x3c,0x07,0xb4,0x8a}}, face = {0xa5cd92ff,0x29be,0x454c,{0x8d,0x04,0xd8,0x28,0x79,0xfb,0x3f,0x1b}};
static IVirtualDesktopManager *m; static GUID first;
static void pump(DWORD t) { MSG g; DWORD s = GetTickCount(); while (GetTickCount() - s < t) { while (PeekMessageW(&g, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&g); Sleep(5); } }
static void ask(const char *what, HWND w)
{
    GUID g, none = {0}; BOOL b = 7; HRESULT hr; memset(&g, 0xcc, sizeof(g)); hr = m->IsWindowOnCurrentVirtualDesktop(w, &b); printf("%s: here %08lx %d", what, hr, b); hr = m->GetWindowDesktopId(w, &g); printf(" which %08lx %s", hr, !memcmp(&g, &none, 16) ? "none" : g.Data1 == 0xcccccccc ? "untouched" : !memcmp(&g, &first, 16) ? "the first" : "one"); if (!hr && !memcmp(&first, &none, 16)) first = g; hr = m->MoveWindowToDesktop(w, first); printf(" move %08lx\n", hr);
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); HRESULT hr = CoInitializeEx(0, argc > 1 && argv[1][0] == 'm' ? COINIT_MULTITHREADED : COINIT_APARTMENTTHREADED); hr = CoCreateInstance(manager, 0, CLSCTX_ALL, face, (void **)&m); printf("manager %08lx\n", hr); if (hr) return 0;
    HWND a = CreateWindowExW(0, L"Static", L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, 0, 0, 0, 0), b = CreateWindowExW(0, L"Static", L"b", WS_OVERLAPPEDWINDOW, 50, 50, 300, 200, 0, 0, 0, 0), c = CreateWindowExW(0, L"Static", L"c", WS_CHILD | WS_VISIBLE, 0, 0, 30, 20, a, 0, 0, 0), t = CreateWindowExW(WS_EX_TOOLWINDOW, L"Static", L"t", WS_POPUP | WS_VISIBLE, 90, 90, 30, 20, 0, 0, 0, 0), o = CreateWindowExW(0, L"Static", L"o", WS_POPUP | WS_VISIBLE, 120, 90, 30, 20, a, 0, 0, 0), p = CreateWindowExW(0, L"Static", L"p", WS_POPUP, 0, 0, 1, 1, HWND_MESSAGE, 0, 0, 0);
    pump(1500); ask("shown", a); ask("hidden", b); ask("child", c); ask("tool", t); ask("owned", o); ask("message only", p); ask("desktop", GetDesktopWindow()); ask("nothing", 0); ask("no window", (HWND)0x12345678); ShowWindow(a, SW_MINIMIZE); pump(500); ask("minimized", a); ShowWindow(b, SW_SHOW); pump(1000); ask("shown later", b); DestroyWindow(b); ask("gone", b);
    GUID z = {0}, r = {0x12345678,1,2,{3,4,5,6,7,8,9,10}}; hr = m->MoveWindowToDesktop(a, z); printf("to none %08lx\n", hr); hr = m->MoveWindowToDesktop(a, r); printf("to one there is not %08lx\n", hr);
    printf("first is %s\n", IsEqualGUID(first, z) ? "none" : "one"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
