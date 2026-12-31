// SPDX-License-Identifier: MIT
// 合成设备上没有公开文档、WinUI 3 要用的两格（{28d6ad3d-…}）：第 46 格是到现在有几次提交已经显示出来，第 45 格是下一次是第几次。它照这两个数决定还能不能再画一帧。
// 号码、第几格、参数的样子是 tools/why 看程序怎么叫看到的，这里只看答案：从几数起、空的提交算不算、什么时候加、几个设备各数各的。
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dcomp.h>
#include <stdio.h>
#ifdef _MSC_VER
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "ole32.lib")
#endif
#ifdef __CRT_UUID_DECL
__CRT_UUID_DECL(IDCompositionTarget, 0xeacdd04c, 0x117e, 0x4e17, 0x88, 0xf4, 0xd1, 0xb1, 0x2b, 0x0e, 0x3d, 0x89)
#endif
typedef HRESULT(WINAPI *Create)(IUnknown *, REFIID, void **);
typedef HRESULT(__stdcall *Count)(void *, DWORD *);
static const GUID ids[] = {{0xd14b6158, 0xc3fa, 0x4bce, {0x9c, 0x1f, 0xb6, 0x1d, 0x86, 0x65, 0xea, 0xb0}}, {0x28d6ad3d, 0xee2a, 0x4bcd, {0x94, 0x19, 0x7d, 0x54, 0x80, 0x04, 0x35, 0xb1}}, {0x6b556968, 0x2d25, 0x11e2, {0x99, 0xf6, 0x8b, 0xc3, 0x60, 0x88, 0x70, 0x9b}}, {0xca67b562, 0x1c32, 0x4017, {0x9d, 0xd9, 0x3d, 0x4b, 0x7e, 0x25, 0x10, 0xaa}}};
static Create make2, make3;
static DWORD shown(IUnknown *d) { IUnknown *u = 0; DWORD n = 0xcccccccc; if (FAILED(d->QueryInterface(ids[1], (void **)&u))) return n; ((Count)(*(void ***)u)[46])(u, &n); u->Release(); return n; }
static HRESULT sent(IUnknown *d, DWORD *n) { IUnknown *u = 0; HRESULT hr = d->QueryInterface(ids[1], (void **)&u); if (FAILED(hr)) return hr; hr = ((Count)(*(void ***)u)[45])(u, n); u->Release(); return hr; }
static void told(const char *when, IUnknown *d) { DWORD n = 0xcccccccc; HRESULT hr = sent(d, &n); printf("  the next one, %s: %lu %08lx\n", when, n, hr); }
static void settle(IDCompositionDesktopDevice *d) { d->WaitForCommitCompletion(); Sleep(80); }
static void run(const char *name, Create make, IUnknown *gpu)
{
    IDCompositionDesktopDevice *d = 0; IDCompositionTarget *t = 0; IDCompositionVisual2 *v = 0; float at = 0; HRESULT hr = make(gpu, __uuidof(IDCompositionDesktopDevice), (void **)&d); printf("%s: %08lx\n", name, hr); if (FAILED(hr)) return;
    told("new", d); printf("  new %lu", shown(d)); d->Commit(); settle(d); printf(", empty commit %lu", shown(d)); d->Commit(); d->Commit(); settle(d); printf(", two more %lu\n", shown(d));
    told("three commits", d); d->Commit(); told("straight after one more", d); settle(d); told("and later", d);
    HWND w = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, L"static", L"dccount", WS_POPUP | WS_VISIBLE, 200, 100, 100, 100, 0, 0, 0, 0); d->CreateTargetForHwnd(w, TRUE, &t); d->CreateVisual(&v); t->SetRoot(v); settle(d); printf("  built, not committed %lu", shown(d)); d->Commit(); settle(d); printf(", committed %lu", shown(d)); d->Commit(); settle(d); printf(", nothing new %lu", shown(d));
    v->SetOffsetX(at += 1.0f); d->Commit(); settle(d); printf(", moved %lu", shown(d)); for (int i = 0; i < 5; i++) { v->SetOffsetX(at += 1.0f); d->Commit(); } settle(d); /* 五次 */ printf(", moved five times %lu", shown(d)); Sleep(200); printf(", later %lu\n", shown(d));
    told("in the end", d);
    IDCompositionDesktopDevice *o = 0; make(gpu, __uuidof(IDCompositionDesktopDevice), (void **)&o); printf("  another device %lu", shown(o)); o->Commit(); settle(o); printf(", committed %lu, the first %lu\n", shown(o), shown(d));
    DestroyWindow(w); v->SetOffsetX(at += 1.0f); d->Commit(); settle(d); printf("  the window is gone %lu\n", shown(d)); IUnknown *u; d->QueryInterface(ids[1], (void **)&u); printf("  nowhere %08lx\n", ((Count)(*(void ***)u)[46])(u, 0)); u->Release(); hr = sent(d, 0); printf("  the next one, nowhere %08lx\n", hr);
}
int main()
{
    ID3D11Device *gpu = 0; setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, 0))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, 0);
    HMODULE m = LoadLibraryW(L"dcomp.dll"); make2 = (Create)GetProcAddress(m, "DCompositionCreateDevice2"); make3 = (Create)GetProcAddress(m, "DCompositionCreateDevice3");
    run("without a gpu", make2, 0); run("with a gpu", make3, gpu); printf("done\n"); return 0;
}
