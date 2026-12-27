// SPDX-License-Identifier: MIT
// 文档「IDirectManipulationViewport::AddEventHandler」「RemoveEventHandler」：登记两次，撤一个，放掉视口。
// x86_64-w64-mingw32-gcc -O1 -static viewhandler.c -o viewhandler.exe -lole32 -luuid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <directmanipulation.h>
#include <stdio.h>

typedef IDirectManipulationViewportEventHandler Handler;
static LONG refs = 1;
static ULONG WINAPI add(Handler *h) { return InterlockedIncrement(&refs); }
static ULONG WINAPI release(Handler *h) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI query(Handler *h, REFIID id, void **out) {
    *out = NULL;
    if (!IsEqualIID(id, &IID_IUnknown) && !IsEqualIID(id, &IID_IDirectManipulationViewportEventHandler))
        return E_NOINTERFACE;
    *out = h;
    add(h);
    return S_OK;
}
static HRESULT WINAPI status(Handler *h, IDirectManipulationViewport *v, DIRECTMANIPULATION_STATUS a,
                             DIRECTMANIPULATION_STATUS b) { return S_OK; }
static HRESULT WINAPI update(Handler *h, IDirectManipulationViewport *v) { return S_OK; }
static HRESULT WINAPI content(Handler *h, IDirectManipulationViewport *v, IDirectManipulationContent *c) { return S_OK; }
static IDirectManipulationViewportEventHandlerVtbl methods = {query, add, release, status, update, content};
static Handler handler = {&methods};

int main(void) {
    CoInitialize(NULL);
    HWND w = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 200, 200, 0, 0, 0, 0);
    IDirectManipulationManager *m = NULL;
    IDirectManipulationViewport *v = NULL;
    HRESULT hr = CoCreateInstance(&CLSID_DirectManipulationManager, NULL, CLSCTX_INPROC_SERVER,
                                  &IID_IDirectManipulationManager, (void **)&m);
    if (m) hr = IDirectManipulationManager_CreateViewport(m, NULL, w, &IID_IDirectManipulationViewport, (void **)&v);
    printf("答 View/视口\t%08lx\n", hr);
    if (v) {
        DWORD a = 0, b = 0;
        hr = IDirectManipulationViewport_AddEventHandler(v, w, &handler, &a);
        printf("答 View/登记\t%08lx %d\n", hr, refs > 1);
        if (SUCCEEDED(hr)) {
            hr = IDirectManipulationViewport_AddEventHandler(v, w, &handler, &b);
            printf("答 View/再登记\t%08lx %d\n", hr, a != b);
            printf("答 View/撤销\t%08lx\n", IDirectManipulationViewport_RemoveEventHandler(v, a));
            printf("答 View/再撤销\t%08lx\n", IDirectManipulationViewport_RemoveEventHandler(v, a));
        }
        IDirectManipulationViewport_Release(v);
    }
    if (m) IDirectManipulationManager_Release(m);
    DestroyWindow(w);
    CoUninitialize();
    printf("答 View/放掉\t%ld\nEND\n", refs);
}
