/* SPDX-License-Identifier: MIT */
/* 文字输入的文档管理器（ITfDocumentMgr）收哪几种通知（ITfSource::AdviseSink）。微软的 WinUI 3 会登记一个没文档的，
 * 只从外面看：收不收、向给它的对象要哪几个接口、以后叫不叫。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <msctf.h>
#include <stdio.h>
DEFINE_GUID(IID_unknown_sink, 0xcd91d690, 0xa7e8, 0x4265, 0x9b, 0x38, 0x8b, 0xb3, 0xbb, 0xab, 0xa7, 0xde);
DEFINE_GUID(IID_made_up, 0x11111111, 0x2222, 0x3333, 0x44, 0x44, 0x55, 0x55, 0x66, 0x66, 0x77, 0x77);
static LONG refs = 1; static BOOL loud;
static HRESULT WINAPI qi(void *s, REFIID riid, void **o) { WCHAR g[40]; StringFromGUID2(riid, g, 40); if (loud) printf("  asked for %ls\n", g); refs++; *o = s; return S_OK; }
static ULONG WINAPI add(void *s) { return ++refs; } static ULONG WINAPI rel(void *s) { return --refs; }
#define SLOT(n) static HRESULT WINAPI slot##n(void *s, void *a, void *b, void *c) { printf("  slot " #n " called\n"); return S_OK; }
SLOT(3) SLOT(4) SLOT(5) SLOT(6) SLOT(7) SLOT(8)
static void *const table[] = {qi, add, rel, slot3, slot4, slot5, slot6, slot7, slot8}; static void *const *sink = table;
int main(void)
{
    ITfThreadMgr *tm = NULL; ITfDocumentMgr *dm = NULL, *was = NULL; ITfSource *s = NULL; ITfContext *c = NULL; TfClientId id = 0; TfEditCookie ec; HRESULT hr; DWORD cookie; HWND w; MSG m; unsigned i; static const GUID *const ids[] = {&IID_unknown_sink, &IID_ITfTransitoryExtensionSink, &IID_made_up, &IID_ITfThreadMgrEventSink, &IID_IUnknown};
    setvbuf(stdout, NULL, _IONBF, 0); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED); hr = CoCreateInstance(&CLSID_TF_ThreadMgr, NULL, CLSCTX_INPROC_SERVER, &IID_ITfThreadMgr, (void **)&tm); printf("manager %08lx\n", (unsigned long)hr); if (!tm) return 1;
    hr = ITfThreadMgr_Activate(tm, &id); printf("active %08lx\n", (unsigned long)hr); ITfThreadMgr_CreateDocumentMgr(tm, &dm); hr = ITfDocumentMgr_QueryInterface(dm, &IID_ITfSource, (void **)&s); printf("source %08lx\n", (unsigned long)hr); loud = TRUE;
    for (i = 0; i < 5; i++) { cookie = 77; refs = 1; hr = ITfSource_AdviseSink(s, ids[i], (IUnknown *)&sink, &cookie); printf("sink %u: %08lx, cookie %s, kept %ld\n", i, (unsigned long)hr, cookie == 77 ? "as it was" : cookie == (DWORD)-1 ? "-1" : cookie ? "given" : "0", refs - 1); if (SUCCEEDED(hr) && i) { hr = ITfSource_UnadviseSink(s, cookie); printf("  taken back %08lx, kept %ld\n", (unsigned long)hr, refs - 1); } if (!i && SUCCEEDED(hr)) { DWORD again = 77; hr = ITfSource_AdviseSink(s, ids[0], (IUnknown *)&sink, &again); printf("sink 0 once more: %08lx, cookie %s\n", (unsigned long)hr, again == cookie ? "the same" : again == 77 ? "as it was" : again == (DWORD)-1 ? "-1" : "another"); } }
    w = CreateWindowW(L"EDIT", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, NULL, NULL, NULL, NULL); hr = ITfDocumentMgr_CreateContext(dm, id, 0, NULL, &c, &ec); printf("context %08lx\n", (unsigned long)hr); hr = ITfDocumentMgr_Push(dm, c); printf("pushed %08lx\n", (unsigned long)hr);
    hr = ITfThreadMgr_AssociateFocus(tm, w, dm, &was); printf("associated %08lx\n", (unsigned long)hr); SetFocus(w); hr = ITfThreadMgr_SetFocus(tm, dm); printf("focus %08lx\n", (unsigned long)hr); for (i = 0; i < 20; i++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); }
    hr = ITfThreadMgr_SetFocus(tm, NULL); printf("focus away %08lx\n", (unsigned long)hr); hr = ITfDocumentMgr_Pop(dm, TF_POPF_ALL); printf("popped %08lx\n", (unsigned long)hr); printf("done\n"); return 0;
}
