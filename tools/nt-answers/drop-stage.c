// SPDX-License-Identifier: MIT
// 文档「IDropTarget」「WM_DROPFILES」。配 drop-stage.py，窗口和子窗口都有偏移。
// x86_64-w64-mingw32-gcc -O1 -static drop-stage.c -o drop-stage.exe -lole32 -luuid -lshell32
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shellapi.h>
#include <stdio.h>

static void files(HDROP h) {
    UINT count = DragQueryFileW(h, ~0u, NULL, 0);
    printf(" files=%u", count);
    for (UINT i = 0; i < count; i++) {
        WCHAR path[1024] = {0};
        char utf8[4096] = {0};
        DragQueryFileW(h, i, path, 1024);
        WideCharToMultiByte(CP_UTF8, 0, path, -1, utf8, sizeof(utf8), NULL, NULL);
        HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        printf(" [%s] open=%d", utf8, file != INVALID_HANDLE_VALUE);
        if (file != INVALID_HANDLE_VALUE) CloseHandle(file);
    }
}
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
static HRESULT record(const char *what, IDataObject *obj, DWORD keys, POINTL pt, DWORD *effect) {
    DWORD offered = *effect;
    // 文档「IDropTarget::DragOver」：目标能沿途改效果。右半段改成链接，最右边拒收。
    *effect &= pt.x >= 550 ? DROPEFFECT_NONE : pt.x >= 510 ? DROPEFFECT_LINK : DROPEFFECT_COPY;
    printf("%s %ld %ld keys=%lx effect=%lx->%lx", what, pt.x, pt.y, keys, offered, *effect);
    if (obj) {
        FORMATETC fmt = {CF_HDROP, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
        STGMEDIUM medium = {0};
        if (IDataObject_QueryGetData(obj, &fmt) == S_OK && IDataObject_GetData(obj, &fmt, &medium) == S_OK) {
            files((HDROP)medium.hGlobal);
            ReleaseStgMedium(&medium);
        } else printf(" no HDROP");
    }
    puts("");
    return S_OK;
}
static HRESULT WINAPI over(IDropTarget *self, DWORD keys, POINTL pt, DWORD *effect) {
    return record("over", NULL, keys, pt, effect);
}
static HRESULT WINAPI enter(IDropTarget *self, IDataObject *obj, DWORD keys, POINTL pt, DWORD *effect) {
    return record("enter", obj, keys, pt, effect);
}
static HRESULT WINAPI leave(IDropTarget *self) { puts("leave"); return S_OK; }
static HRESULT WINAPI drop(IDropTarget *self, IDataObject *obj, DWORD keys, POINTL pt, DWORD *effect) {
    return record("drop", obj, keys, pt, effect);
}
static IDropTargetVtbl methods = {query, add, release, enter, over, leave, drop};
static IDropTarget target = {&methods};

static HWND legacy;
static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_DROPFILES) {
        POINT p = {0};
        BOOL client = DragQueryPoint((HDROP)wp, &p);
        printf("wm legacy=%d %ld %ld client=%d", w == legacy, p.x, p.y, client);
        files((HDROP)wp);
        DragFinish((HDROP)wp);
        puts("");
        return 0;
    }
    if (msg == WM_CLOSE || msg == WM_TIMER) { PostQuitMessage(0); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}
int main(void) {
    setbuf(stdout, NULL);
    if (FAILED(OleInitialize(NULL))) return 1;
    WNDCLASSW wc = {.lpfnWndProc=proc, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"DropStage"};
    if (!RegisterClassW(&wc)) return 2;
    HWND top = CreateWindowW(wc.lpszClassName, L"Drop", WS_POPUP|WS_VISIBLE, 100,80,600,300,NULL,NULL,wc.hInstance,NULL);
    DWORD style = WS_CHILD|WS_VISIBLE;
    legacy = CreateWindowW(wc.lpszClassName, L"WM", style, 20,30,150,120,top,NULL,wc.hInstance,NULL);
    HWND both = CreateWindowW(wc.lpszClassName, L"Both", style, 200,30,160,120,top,NULL,wc.hInstance,NULL);
    HWND inner = CreateWindowW(wc.lpszClassName, L"Inner", style, 10,10,120,80,both,NULL,wc.hInstance,NULL);
    HWND only = CreateWindowW(wc.lpszClassName, L"OLE", style, 380,30,150,120,top,NULL,wc.hInstance,NULL);
    if (!top || !legacy || !both || !inner || !only) return 3;
    DragAcceptFiles(legacy, TRUE);
    DragAcceptFiles(both, TRUE);
    DragAcceptFiles(inner, TRUE);
    if (RegisterDragDrop(both, &target) != S_OK || RegisterDragDrop(only, &target) != S_OK) return 4;
    if (!SetTimer(top, 1, 15000, NULL)) return 5;
    puts("ready");
    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    RevokeDragDrop(only);
    RevokeDragDrop(both);
    DestroyWindow(top);
    OleUninitialize();
    return 0;
}
