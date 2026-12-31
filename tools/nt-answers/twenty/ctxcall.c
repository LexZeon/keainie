/* SPDX-License-Identifier: MIT
 * ctxcall.c：回到某条线程的「上下文」里去干活（IContextCallback）。
 * C++/WinRT 的程序在后台线程等完一件事、要回到界面线程接着干，走的就是它；.NET 等 WinRT 的结果也是。
 * 问：在哪条线程上跑、答案怎么传、两条线程的记号一不一样、那条线程没了怎么答、消息过滤器看得到什么、能不能套着叫。
 * 编：x86_64-w64-mingw32-gcc -O1 -o ctxcall.exe ctxcall.c -lole32 -luuid */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <objbase.h>
#include <ctxtcall.h>
#include <stdio.h>
#include <string.h>

DEFINE_GUID(IID_mine, 0x12345678, 0x1111, 0x2222, 0x33, 0x33, 0x44, 0x44, 0x55, 0x55, 0x66, 0x66);
DEFINE_GUID(IID_callback, 0x000001da, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(IID_threading, 0x000001ce, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(IID_objcontext, 0x000001c6, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(IID_agile, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);
DEFINE_GUID(IID_noreenter, 0x0a299774, 0x3e4e, 0xfc42, 0x1d, 0x9d, 0x72, 0xce, 0xe1, 0x05, 0xca, 0x57);

typedef HRESULT (WINAPI *callfn)(ComCallData *);
static DWORD ui; static IContextCallback *ui_ctx, *mta_ctx; static ULONG_PTR ui_token, mta_token; static HANDLE go, done;

static void say(const char *what, HRESULT hr) { printf("  %s %08lx\n", what, (unsigned long)hr); fflush(stdout); }
static const char *apartment(void)
{
    APTTYPE t = -1; APTTYPEQUALIFIER q = -1; static char text[40]; HRESULT hr = CoGetApartmentType(&t, &q);
    if (FAILED(hr)) sprintf(text, "none %08lx", (unsigned long)hr); else sprintf(text, "type %d.%d", t, q);
    return text;
}
static ULONG_PTR token(void) { ULONG_PTR t = 0; HRESULT hr = CoGetContextToken(&t); return FAILED(hr) ? 0 : t; }
static IContextCallback *context(void) { IContextCallback *c = NULL; HRESULT hr = CoGetObjectContext(&IID_callback, (void **)&c); if (FAILED(hr)) say("no context", hr); return c; }

struct work { HRESULT answer; DWORD from; const char *name; ComCallData *data; int depth; };
static HRESULT WINAPI run(ComCallData *d)
{
    struct work *w = d->pUserDefined; DWORD me = GetCurrentThreadId();
    printf("   ran %s: %s, %s, token %s, same data %d, dispid %lx reserved %lx, sent %d\n", w->name, me == ui ? "ui thread" : me == w->from ? "caller" : "another thread",
        apartment(), token() == ui_token ? "ui" : token() == mta_token ? "mta" : token() ? "other" : "none", d == w->data, d->dwDispid, d->dwReserved, InSendMessage()); fflush(stdout);
    return w->answer;
}
static HRESULT call(IContextCallback *c, const char *name, HRESULT answer, REFIID iid, int method)
{
    ComCallData d = {0x1234, 0x5678, NULL}; struct work w = {answer, GetCurrentThreadId(), name, &d}; HRESULT hr;
    d.pUserDefined = &w; hr = IContextCallback_ContextCallback(c, (PFNCONTEXTCALL)run, &d, iid, method, NULL); say(name, hr); return hr;
}
static HRESULT WINAPI back(ComCallData *d) /* 在界面线程上，再叫去多线程那边；那边再叫回来 */
{
    struct work *w = d->pUserDefined; HRESULT hr; ComCallData e = {1, 2, NULL}; struct work n = {S_OK, GetCurrentThreadId(), "", &e, w->depth - 1};
    printf("   depth %d on %s, %s\n", w->depth, GetCurrentThreadId() == ui ? "ui thread" : "another thread", apartment()); fflush(stdout);
    if (!w->depth) return 0x10;
    e.pUserDefined = &n; hr = IContextCallback_ContextCallback(w->depth & 1 ? ui_ctx : mta_ctx, (PFNCONTEXTCALL)back, &e, &IID_mine, 5, NULL); return hr + 1;
}
static HRESULT WINAPI fault(ComCallData *d) { RaiseException(0xe0001234, 0, 0, NULL); return S_OK; }

/* 消息过滤器 */
static HRESULT WINAPI mf_qi(IMessageFilter *f, REFIID iid, void **out) { *out = f; return S_OK; }
static ULONG WINAPI mf_ref(IMessageFilter *f) { return 2; }
static DWORD WINAPI mf_in(IMessageFilter *f, DWORD type, HTASK task, DWORD tick, LPINTERFACEINFO info)
{
    printf("   filter: type %lu, task is caller %d, iid %s, method %d, object %d\n", type, (DWORD)(ULONG_PTR)task != ui, !info ? "-" : IsEqualGUID(&info->iid, &IID_mine) ? "mine" : IsEqualGUID(&info->iid, &IID_callback) ? "callback" : "other",
        info ? info->wMethod : -1, info ? !!info->pUnk : -1); fflush(stdout); return SERVERCALL_ISHANDLED;
}
static DWORD WINAPI mf_retry(IMessageFilter *f, HTASK t, DWORD tick, DWORD why) { printf("   retry %lu\n", why); return -1; }
static DWORD WINAPI mf_pending(IMessageFilter *f, HTASK t, DWORD tick, DWORD type) { return PENDINGMSG_WAITDEFPROCESS; }
static IMessageFilterVtbl mf_vtbl = {mf_qi, mf_ref, mf_ref, mf_in, mf_retry, mf_pending}; static IMessageFilter filter = {&mf_vtbl};

static void pump(HANDLE until) { MSG m; while (MsgWaitForMultipleObjects(1, &until, FALSE, 15000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) { if (m.message == WM_APP && !m.hwnd) { printf("   posted message\n"); fflush(stdout); } DispatchMessageA(&m); } }

static void asks(IContextCallback *c, const char *name)
{
    static const GUID *const ids[] = {&IID_IUnknown, &IID_callback, &IID_threading, &IID_objcontext, &IID_IMarshal, &IID_agile, &IID_mine}; static const char *const names[] = {"unknown", "callback", "threading", "objcontext", "marshal", "agile", "mine"};
    int i; IUnknown *u; printf("  %s:", name); for (i = 0; i < 7; ++i) { HRESULT hr = IContextCallback_QueryInterface(c, ids[i], (void **)&u); printf(" %s %08lx", names[i], (unsigned long)hr); if (SUCCEEDED(hr)) IUnknown_Release(u); } printf("\n");
}

static DWORD WINAPI from_mta(void *arg)
{
    HRESULT hr; IContextCallback *mine; ULONG_PTR t; ComCallData d = {1, 2, NULL}; struct work w = {S_OK, GetCurrentThreadId(), "", &d, 4};
    say("mta init", CoInitializeEx(NULL, COINIT_MULTITHREADED)); mine = context(); mta_token = token(); mta_ctx = mine; asks(mine, "mta asks");
    hr = CoGetContextToken(&t); printf("  token is the object %d, not the ui's %d, %08lx\n", t == (ULONG_PTR)mine, t != ui_token, (unsigned long)hr);
    call(ui_ctx, "mta to ui", S_OK, &IID_mine, 5); call(ui_ctx, "answers false", S_FALSE, &IID_mine, 5); call(ui_ctx, "answers fail", E_FAIL, &IID_mine, 5); call(ui_ctx, "answers odd", 0x12345678, &IID_mine, 5); call(ui_ctx, "answers disconnected", 0x80010108, &IID_mine, 5);
    call(ui_ctx, "method 0", S_OK, &IID_mine, 0); call(ui_ctx, "method 2", S_OK, &IID_mine, 2); call(ui_ctx, "method 3", S_OK, &IID_mine, 3); call(ui_ctx, "method -1", S_OK, &IID_mine, -1); call(ui_ctx, "method 1000", S_OK, &IID_mine, 1000);
    call(ui_ctx, "as callback", S_OK, &IID_callback, 5); call(ui_ctx, "as unknown", S_OK, &IID_IUnknown, 2); call(ui_ctx, "no reentrancy", S_OK, &IID_noreenter, 5);
    say("no function", IContextCallback_ContextCallback(ui_ctx, NULL, &d, &IID_mine, 5, NULL)); 
    PostThreadMessageA(ui, WM_APP, 0, 0); call(ui_ctx, "after a posted one", S_OK, &IID_mine, 5);
    call(mine, "mta to mta", S_OK, &IID_mine, 5);
    d.pUserDefined = &w; say("back and forth", IContextCallback_ContextCallback(mta_ctx, (PFNCONTEXTCALL)back, &d, &IID_mine, 5, NULL));
    SetEvent(go); WaitForSingleObject(done, 20000); return 0;
}
static DWORD WINAPI second_mta(void *arg)
{
    ULONG_PTR t; IContextCallback *c; CoInitializeEx(NULL, COINIT_MULTITHREADED); CoGetContextToken(&t); c = context(); printf("  second mta: same token %d, same object %d\n", t == mta_token, c == mta_ctx);
    call(mta_ctx, "second mta to mta", S_OK, &IID_mine, 5); if (c) IContextCallback_Release(c); CoUninitialize(); SetEvent(arg); return 0;
}
static DWORD WINAPI no_init(void *arg)
{
    ULONG_PTR t; IContextCallback *c = NULL; printf("  bare thread is %s\n", apartment()); say("bare token", CoGetContextToken(&t)); say("bare context", CoGetObjectContext(&IID_callback, (void **)&c)); if (c) { printf("  bare is mta %d\n", c == mta_ctx); IContextCallback_Release(c); }
    call(ui_ctx, "bare to ui", S_OK, &IID_mine, 5); SetEvent(arg); return 0;
}
static IContextCallback *gone; static ULONG_PTR gone_token;
static DWORD WINAPI short_sta(void *arg)
{
    say("sta init", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED)); gone = context(); gone_token = token(); printf("  other sta: not the ui's %d\n", gone_token != ui_token);
    call(ui_ctx, "sta to sta", S_OK, &IID_mine, 5); if (!arg) CoUninitialize(); SetEvent(go); if (arg) pump(arg); return 0;
}
static DWORD WINAPI after(void *arg)
{
    CoInitializeEx(NULL, COINIT_MULTITHREADED); call(gone, "to one uninitialized", S_OK, &IID_mine, 5); asks(gone, "gone asks"); call(gone, "again", S_OK, &IID_mine, 5); SetEvent(arg); return 0;
}
static DWORD WINAPI faulter(void *arg)
{
    ComCallData d = {1, 2, NULL}; HRESULT hr; CoInitializeEx(NULL, COINIT_MULTITHREADED); hr = IContextCallback_ContextCallback(ui_ctx, (PFNCONTEXTCALL)fault, &d, &IID_mine, 5, NULL); say("function crashed", hr); SetEvent(arg); return 0;
}
/* 那条线程不收消息，叫它的人在等，它走了 */
static DWORD WINAPI busy_sta(void *arg)
{
    int way = (int)(INT_PTR)arg; MSG m; CoInitializeEx(NULL, COINIT_APARTMENTTHREADED); gone = context(); SetEvent(go); Sleep(700);
    if (way == 0) CoUninitialize(); if (way == 2) { PeekMessageA(&m, 0, 0, 0, PM_NOREMOVE); CoUninitialize(); } if (way == 3) { DWORD i; HANDLE h = CreateEventA(0, 0, 0, 0); say("com wait", CoWaitForMultipleHandles(0, 300, 1, &h, &i)); CoUninitialize(); }
    if (way == 4) { HANDLE h = CreateEventA(0, 0, 0, 0); WaitForSingleObject(h, 300); SendMessageA(GetDesktopWindow(), WM_NULL, 0, 0); CoUninitialize(); }
    return 0;
}
static DWORD WINAPI waits(void *arg) { CoInitializeEx(NULL, COINIT_MULTITHREADED); call(gone, "waiting while it leaves", S_OK, &IID_mine, 5); SetEvent(arg); return 0; }
static DWORD WINAPI second_kind(void *arg)
{
    IContextCallback *c; int type; HRESULT hr; CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    for (type = -1; type < 6; ++type) { c = NULL; hr = CoGetDefaultContext(type, &IID_callback, (void **)&c); printf("  second sta: default %d %08lx ui %d mta %d mine %d\n", type, (unsigned long)hr, c && c == ui_ctx, c && c == mta_ctx, c && (ULONG_PTR)c != 0 && token() && c == context()); if (c) IContextCallback_Release(c); }
    SetEvent(arg); return 0;
}
static LONG WINAPI last(EXCEPTION_POINTERS *p) { printf("  not caught %08lx on %s\n", p->ExceptionRecord->ExceptionCode, GetCurrentThreadId() == ui ? "ui thread" : "another thread"); fflush(stdout); ExitProcess(0); }

int main(int argc, char **argv)
{
    ULONG_PTR t = 0; IContextCallback *c = NULL; HANDLE h, e = CreateEventA(0, FALSE, FALSE, 0); IUnknown *u; IComThreadingInfo *info; APTTYPE type; THDTYPE thread; IMessageFilter *old; HRESULT hr;
    int which = argc > 1 && argv[1][0] ? atoi(argv[1]) : 1;
    go = CreateEventA(0, FALSE, FALSE, 0); done = CreateEventA(0, TRUE, FALSE, 0); ui = GetCurrentThreadId();
    if (which == 1)
    {
        say("token before init", CoGetContextToken(&t)); say("context before init", CoGetObjectContext(&IID_callback, (void **)&c)); say("no out", CoGetContextToken(NULL));
    }
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED); ui_ctx = context(); ui_token = token(); asks(ui_ctx, "ui asks");
    if (which == 1)
    {
        c = context(); printf("  twice the same %d, token the same %d\n", c == ui_ctx, token() == ui_token); IContextCallback_Release(c);
        IContextCallback_QueryInterface(ui_ctx, &IID_IUnknown, (void **)&u); printf("  token is its unknown %d\n", (ULONG_PTR)u == ui_token); IUnknown_Release(u);
        call(ui_ctx, "ui to itself", S_OK, &IID_mine, 5); call(ui_ctx, "itself false", S_FALSE, &IID_mine, 5); call(ui_ctx, "itself fails", E_ACCESSDENIED, &IID_mine, 5);
        IContextCallback_QueryInterface(ui_ctx, &IID_threading, (void **)&info); type = -1; thread = -1; hr = IComThreadingInfo_GetCurrentApartmentType(info, &type); printf("  its type %08lx %d", (unsigned long)hr, type); hr = IComThreadingInfo_GetCurrentThreadType(info, &thread); printf(", thread %08lx %d\n", (unsigned long)hr, thread); IComThreadingInfo_Release(info);
        CoRegisterMessageFilter(&filter, &old);
        CreateThread(0, 0, from_mta, 0, 0, 0); pump(go); CoRegisterMessageFilter(NULL, NULL);
        call(mta_ctx, "ui to mta", S_OK, &IID_mine, 5); call(mta_ctx, "ui to mta fails", E_FAIL, &IID_mine, 5);
        CreateThread(0, 0, second_mta, e, 0, 0); pump(e); CreateThread(0, 0, no_init, e, 0, 0); pump(e);
        CreateThread(0, 0, short_sta, 0, 0, 0); pump(go); CreateThread(0, 0, after, e, 0, 0); pump(e);
        SetEvent(done);
    }
    if (which == 2) { h = CreateThread(0, 0, no_init, e, 0, 0); pump(e); }   /* 一个多线程的都没有 */
    if (which == 3) { CreateThread(0, 0, short_sta, done, 0, 0); pump(go); call(gone, "ui to other sta", S_OK, &IID_mine, 5); CoUninitialize(); say("after uninit", CoGetContextToken(&t)); call(ui_ctx, "its own old one", S_OK, &IID_mine, 5); call(gone, "other sta from here", S_OK, &IID_mine, 5); SetEvent(done); }
    if (which == 4) { SetUnhandledExceptionFilter(last); CreateThread(0, 0, faulter, e, 0, 0); pump(e); }
    if (which == 5) for (type = 0; type < 5; ++type) { printf(" way %d\n", type); fflush(stdout); CreateThread(0, 0, busy_sta, (void *)(INT_PTR)type, 0, 0); WaitForSingleObject(go, 5000); CreateThread(0, 0, waits, e, 0, 0); if (WaitForSingleObject(e, 5000)) say("never answered", 0); }
    if (which == 6 || which == 7) /* 按种类要：当前的、单线程的、多线程的、中立的、主单线程的 */
    {
        if (which == 7) { CreateThread(0, 0, from_mta, 0, 0, 0); pump(go); }
        for (type = -1; type < 6; ++type) { c = NULL; hr = CoGetDefaultContext(type, &IID_callback, (void **)&c); printf("  default %d %08lx ui %d mta %d\n", type, (unsigned long)hr, c && c == ui_ctx, c && c == mta_ctx); if (c) { if (which == 7) call(c, "into it", S_OK, &IID_mine, 5); IContextCallback_Release(c); } }
        say("as mine", CoGetDefaultContext(APTTYPE_CURRENT, &IID_mine, (void **)&c)); CreateThread(0, 0, second_kind, e, 0, 0); pump(e); SetEvent(done);
    }
    fflush(stdout); return 0;
}
