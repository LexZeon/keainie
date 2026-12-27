// SPDX-License-Identifier: MIT
// 文档「RegisterDragDrop」「CoGetPSClsid」：先试拖放登记，再查 IDropTarget 的代理类。
// x86_64-w64-mingw32-gcc -O1 -static droptarget.c -o droptarget.exe -lole32 -luuid
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <stdio.h>

static LONG refs = 1;
static ULONG WINAPI add(IDropTarget *self) { return InterlockedIncrement(&refs); }
static ULONG WINAPI release(IDropTarget *self) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI query(IDropTarget *self, REFIID iid, void **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IDropTarget)) return E_NOINTERFACE;
    *out = self;
    add(self);
    return S_OK;
}
static HRESULT WINAPI over(IDropTarget *self, DWORD keys, POINTL pt, DWORD *effect) {
    *effect = DROPEFFECT_NONE;
    return S_OK;
}
static HRESULT WINAPI enter(IDropTarget *self, IDataObject *obj, DWORD keys, POINTL pt, DWORD *effect) {
    return over(self, keys, pt, effect);
}
static HRESULT WINAPI leave(IDropTarget *self) { return S_OK; }
static IDropTargetVtbl methods = {query, add, release, enter, over, leave, enter};
static IDropTarget target = {&methods};

static void attempt(HWND w, const char *name) {
    HRESULT hr = RegisterDragDrop(w, &target);
    printf("Drop/%s\t%08lx\n", name, hr);
    if (SUCCEEDED(hr)) printf("Drop/撤销%s\t%08lx\n", name, RevokeDragDrop(w));
}
int main(void) {
    HRESULT hr = OleInitialize(NULL);
    printf("Drop/OLE\t%08lx\n", hr);
    if (FAILED(hr)) { puts("END"); return 0; }
    HWND w = CreateWindowW(L"STATIC", L"", WS_OVERLAPPED, 0,0,20,20,NULL,NULL,NULL,NULL);
    CLSID cls = {0};
    printf("Drop/窗口\t%d\n", !!w);
    if (w) attempt(w, "登记");
    hr = CoGetPSClsid(&IID_IDropTarget, &cls);
    printf("Drop/代理\t%08lx %08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x\n", hr,
           cls.Data1, cls.Data2, cls.Data3, cls.Data4[0],cls.Data4[1],cls.Data4[2],cls.Data4[3],
           cls.Data4[4],cls.Data4[5],cls.Data4[6],cls.Data4[7]);
    // 文档「CoMarshalInterface」：单独试把同一个接口交到本机另一个进程，分开看窗口和代理。
    IStream *stream = NULL;
    hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
    if (SUCCEEDED(hr)) {
        hr = CoMarshalInterface(stream, &IID_IDropTarget, (IUnknown *)&target, MSHCTX_LOCAL,
                                NULL, MSHLFLAGS_TABLESTRONG);
        printf("Drop/封送\t%08lx\n", hr);
        if (SUCCEEDED(hr)) {
            LARGE_INTEGER start = {0};
            if (SUCCEEDED(IStream_Seek(stream, start, STREAM_SEEK_SET, NULL)))
                CoReleaseMarshalData(stream);
        }
        IStream_Release(stream);
    }
    if (w) DestroyWindow(w);
    OleUninitialize();
    puts("END");
}
