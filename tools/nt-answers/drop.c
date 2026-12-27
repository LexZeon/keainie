// SPDX-License-Identifier: MIT
// 文档「DROPFILES」「DragQueryFileW」「DragQueryPoint」「DragAcceptFiles」「RegisterDragDrop」。
// x86_64-w64-mingw32-gcc -O1 -static drop.c -o drop.exe -lshell32 -lole32 -luuid
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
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

static void ask(HDROP h) {
    printf("HDROP/count\t%u %u\n", DragQueryFileW(h, ~0u, NULL, 0), DragQueryFileA(h, ~0u, NULL, 0));
    for (UINT i = 0; i <= 2; i++) {
        UINT n = DragQueryFileW(h, i, NULL, 0);
        printf("HDROP/length%u\t%u %u\n", i, n, DragQueryFileW(h, i, NULL, 12));
        UINT sizes[] = {0, 1, 4, n, n + 1, 40};
        for (int j = 0; j < 6; j++) {
            WCHAR buf[40];
            for (int k = 0; k < 40; k++) buf[k] = 0xeeee;
            UINT size = sizes[j] < 40 ? sizes[j] : 40;
            UINT got = DragQueryFileW(h, i, buf, size);
            printf("HDROP/w%u_%d\t%u %u %04x %04x %04x\n", i, j, size, got,
                   buf[0], buf[size ? size-1 : 0], buf[size < 40 ? size : 39]);
        }
    }
    char a[4] = {0};
    UINT got = DragQueryFileA(h, 0, a, sizeof(a));
    printf("HDROP/a\t%u %u %02x\n", DragQueryFileA(h, 0, NULL, 0), got, (unsigned char)a[3]);
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg != WM_DROPFILES) return DefWindowProcW(w, msg, wp, lp);
    POINT pt = {0};
    BOOL client = DragQueryPoint((HDROP)wp, &pt);
    printf("HDROP/point%ld\t%d %ld %ld\n", pt.x, client, pt.x, pt.y);
    if (pt.x == 17) ask((HDROP)wp);
    DragFinish((HDROP)wp);
    return 0;
}
static void post(HWND w, BOOL nc) {
    static const WCHAR paths[] = L"C:\\one.txt\0D:\\二 2.txt\0";
    HGLOBAL h = GlobalAlloc(GHND, sizeof(DROPFILES) + sizeof(paths));
    DROPFILES *d = GlobalLock(h);
    if (!d) { if (h) GlobalFree(h); return; }
    d->pFiles = sizeof(*d);
    d->pt.x = 17 + nc;
    d->pt.y = -23;
    d->fNC = nc;
    d->fWide = TRUE;
    memcpy(d + 1, paths, sizeof(paths));
    GlobalUnlock(h);
    MSG m;
    if (!PostMessageW(w, WM_DROPFILES, (WPARAM)h, 0)) { GlobalFree(h); return; }
    if (PeekMessageW(&m, w, WM_DROPFILES, WM_DROPFILES, PM_REMOVE)) DispatchMessageW(&m);
}
int main(void) {
    HRESULT init = OleInitialize(NULL);
    WNDCLASSW wc = {.lpfnWndProc=proc, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"DropQuery"};
    RegisterClassW(&wc);
    HWND w = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 0,0,100,100,NULL,NULL,wc.hInstance,NULL);
    printf("HDROP/init\t%08lx %d\n", init, !!w);
    if (w) {
        LONG style = GetWindowLongW(w, GWL_STYLE), ex = GetWindowLongW(w, GWL_EXSTYLE);
        for (int i = 0; i < 3; i++) {
            DragAcceptFiles(w, i != 2);
            printf("HDROP/style%d\t%08lx %08lx\n", i, style ^ GetWindowLongW(w, GWL_STYLE),
                   ex ^ GetWindowLongW(w, GWL_EXSTYLE));
        }
        post(w, FALSE);
        post(w, TRUE);
        if (SUCCEEDED(init)) {
            for (int i = 0; i < 2; i++) printf("HDROP/register%d\t%08lx\n", i, RegisterDragDrop(w, &target));
            for (int i = 0; i < 2; i++) printf("HDROP/revoke%d\t%08lx\n", i, RevokeDragDrop(w));
        }
        DestroyWindow(w);
    }
    if (SUCCEEDED(init)) OleUninitialize();
    puts("END");
    return 0;
}
