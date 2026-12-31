/* SPDX-License-Identifier: MIT
 * 没打包的桌面程序拿 Windows.ApplicationModel.Core.CoreApplication：每个接口、每样东西各答什么，
 * 「没人处理的错」（RoReportUnhandledError）怎么送到它的事件上、送完程序还在不在。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <windows.applicationmodel.core.h>
#include <stdio.h>
#include <string.h>

/* 头文件里没有的三个，从 combase 里取 */
static BOOL (WINAPI *originate)(HRESULT, HSTRING); static HRESULT (WINAPI *get_info)(IUnknown **), (WINAPI *unhandled)(IUnknown *);
#define C(x) __x_ABI_CWindows_CApplicationModel_CCore_C##x
static const struct { const char *name; GUID id; } known[] = {
    { "IUnknown", { 0, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } }, { "IInspectable", { 0xaf86e2e0, 0xb12d, 0x4c6a, { 0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90 } } },
    { "IAgileObject", { 0x94ea2b94, 0xe9cc, 0x49e0, { 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90 } } }, { "IActivationFactory", { 0x35, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IMarshal", { 3, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } }, { "IWeakReferenceSource", { 0x38, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "ICoreApplication", { 0x0aacf7a4, 0x5e1d, 0x49df, { 0x80, 0x34, 0xfb, 0x6a, 0x68, 0xbc, 0x5e, 0xd1 } } }, { "ICoreApplication2", { 0x998681fb, 0x1ab6, 0x4b7f, { 0xbe, 0x4a, 0x9a, 0x06, 0x45, 0x22, 0x4c, 0x04 } } },
    { "ICoreApplication3", { 0xfeec0d39, 0x598b, 0x4507, { 0x8a, 0x67, 0x77, 0x26, 0x32, 0x58, 0x0a, 0x57 } } }, { "ICoreApplicationExit", { 0xcf86461d, 0x261e, 0x4b72, { 0x9a, 0xcd, 0x44, 0xed, 0x2a, 0xce, 0x6a, 0x29 } } },
    { "ICoreApplicationUnhandledError", { 0xf0e24ab0, 0xdd09, 0x42e1, { 0xb0, 0xbc, 0xe0, 0xe1, 0x31, 0xf7, 0x8d, 0x7e } } }, { "ICoreApplicationUseCount", { 0x518dc408, 0xc077, 0x475b, { 0x80, 0x9e, 0x0b, 0xc0, 0xc5, 0x7e, 0x4b, 0x74 } } },
    { "ICoreImmersiveApplication", { 0x1ada0e3e, 0xe4a2, 0x4123, { 0xb4, 0x51, 0xdc, 0x96, 0xbf, 0x80, 0x04, 0x19 } } }, { "ICoreImmersiveApplication2", { 0x828e1e36, 0xe9e3, 0x4cfc, { 0x9b, 0x66, 0x48, 0xb7, 0x8e, 0xa9, 0xbb, 0x2c } } },
    { "ICoreImmersiveApplication3", { 0x34a05b2f, 0xee0d, 0x41e5, { 0x83, 0x14, 0xcf, 0x10, 0xc9, 0x1b, 0xf0, 0xaf } } },
    { "IUnhandledErrorDetectedEventArgs", { 0x679ab78b, 0xb336, 0x4822, { 0xac, 0x40, 0x0d, 0x75, 0x0f, 0x0b, 0x7a, 0x2b } } }, { "IUnhandledError", { 0x9459b726, 0x53b5, 0x4686, { 0x9e, 0xaf, 0xfa, 0x81, 0x62, 0xdc, 0x39, 0x80 } } },
};
enum { APP = 6, APP2, APP3, EXIT, ERR, USE, IMM, IMM2, IMM3 };
static const WCHAR *S(HSTRING h) { return h ? WindowsGetStringRawBuffer(h, NULL) : L"(none)"; }
static void about(const char *what, void *p)
{
    IInspectable *o = p; HSTRING n = NULL; TrustLevel t = 9; IID *ids = NULL; ULONG c = 0, i, k; HRESULT a, b, d;
    if (!o) { printf("%s: nothing\n", what); return; }
    a = IInspectable_GetRuntimeClassName(o, &n); b = IInspectable_GetTrustLevel(o, &t); d = IInspectable_GetIids(o, &c, &ids); printf("%s: %08lx %ls, trust %08lx %d, ids %08lx %lu\n", what, (long)a, S(n), (long)b, t, (long)d, c);
    for (i = 0; i < c; i++) { for (k = 0; k < sizeof known / sizeof *known; k++) if (IsEqualGUID(&known[k].id, &ids[i])) break; if (k < sizeof known / sizeof *known) printf("  id %s\n", known[k].name); else printf("  id %08lx-...\n", ids[i].Data1); }
    for (k = 0; k < sizeof known / sizeof *known; k++) { IUnknown *u = NULL; HRESULT hr = IInspectable_QueryInterface(o, &known[k].id, (void **)&u); if (!hr) { printf("  has %s\n", known[k].name); IUnknown_Release(u); } }
    CoTaskMemFree(ids); WindowsDeleteString(n);
}

/* 一个处理函数，够所有事件用 */
struct handler { void **vt; LONG ref; const char *name; int propagate; };
static DWORD home;
static HRESULT WINAPI h_qi(struct handler *h, REFIID id, void **out) { if (IsEqualGUID(id, &known[0].id) || IsEqualGUID(id, &known[2].id) || IsEqualGUID(id, &IID___FIEventHandler_1_Windows__CApplicationModel__CCore__CUnhandledErrorDetectedEventArgs) || IsEqualGUID(id, &IID___FIEventHandler_1_IInspectable)) { *out = h; h->ref++; return S_OK; } *out = NULL; return E_NOINTERFACE; }
static ULONG WINAPI h_add(struct handler *h) { return InterlockedIncrement(&h->ref); }
static ULONG WINAPI h_rel(struct handler *h) { return InterlockedDecrement(&h->ref); }
static HRESULT WINAPI h_invoke(struct handler *h, IInspectable *sender, IInspectable *args)
{
    C(IUnhandledErrorDetectedEventArgs) *e = NULL; C(IUnhandledError) *u = NULL, *again = NULL; boolean was = 9; HRESULT hr;
    printf("    %s called, sender %d, same thread %d\n", h->name, sender != NULL, GetCurrentThreadId() == home); if (sender) about("    sender", sender);
    if (args && !IInspectable_QueryInterface(args, &known[15].id, (void **)&e)) {
        about("    args", args); hr = e->lpVtbl->get_UnhandledError(e, &u); printf("    error %08lx\n", (long)hr); about("    error", u); e->lpVtbl->get_UnhandledError(e, &again); printf("    same error %d\n", u == again);
        hr = u->lpVtbl->get_Handled(u, &was); printf("    handled %08lx %d\n", (long)hr, was);
        if (h->propagate) { IUnknown *i = NULL; hr = u->lpVtbl->Propagate(u); printf("    propagate %08lx\n", (long)hr); get_info(&i); printf("    info after %d\n", i != NULL); if (i) IUnknown_Release(i); hr = u->lpVtbl->get_Handled(u, &was); printf("    handled %08lx %d\n", (long)hr, was); if (h->propagate > 1) { hr = u->lpVtbl->Propagate(u); printf("    propagate %08lx\n", (long)hr); } }
    }
    return S_OK;
}
static void *h_vt[] = { h_qi, h_add, h_rel, h_invoke };
static void *factory(int which) { HSTRING n; void *p = NULL; HRESULT hr; WindowsCreateString(L"Windows.ApplicationModel.Core.CoreApplication", 45, &n); hr = RoGetActivationFactory(n, &known[which].id, &p); if (hr) printf("factory %s %08lx\n", known[which].name, (long)hr); WindowsDeleteString(n); return p; }
static void report(HRESULT with)
{
    IUnknown *i = NULL; HRESULT hr; BOOL b; HSTRING m; WindowsCreateString(L"boom", 4, &m); b = originate(with, m); hr = get_info(&i); printf("  originate %d, info %08lx %d\n", b, (long)hr, i != NULL);
    hr = unhandled(i); printf("  report %08lx\n", (long)hr); if (i) IUnknown_Release(i);
}
static void child(int how)
{
    struct handler one = { h_vt, 1, "first", how == 2 }, two = { h_vt, 1, "second", how == 3 ? 2 : 0 }; EventRegistrationToken t = { 0 }, t2 = { 0 }; HRESULT hr; C(ICoreApplicationUnhandledError) *e; C(ICoreApplicationExit) *x;
    if (how < 6) {
        e = factory(ERR); if (!e) return;
        if (how) { hr = e->lpVtbl->add_UnhandledErrorDetected(e, (void *)&one, &t); printf("  add %08lx token %d refs %ld\n", (long)hr, t.value != 0, one.ref); }
        if (how == 3 || how == 4) { hr = e->lpVtbl->add_UnhandledErrorDetected(e, (void *)&two, &t2); printf("  add %08lx token differs %d\n", (long)hr, t.value != t2.value); }
        if (how == 4) { hr = e->lpVtbl->remove_UnhandledErrorDetected(e, t); printf("  remove %08lx refs %ld\n", (long)hr, one.ref); hr = e->lpVtbl->remove_UnhandledErrorDetected(e, t); printf("  remove again %08lx\n", (long)hr); }
        if (how == 5) { hr = unhandled(NULL); printf("  report nothing %08lx\n", (long)hr); return; }
        report(how == 1 ? E_INVALIDARG : E_FAIL); printf("  still here\n");
    } else {
        x = factory(EXIT); if (!x) return; one.name = "exiting"; hr = x->lpVtbl->add_Exiting(x, (void *)&one, &t); printf("  add %08lx token %d\n", (long)hr, t.value != 0); hr = x->lpVtbl->Exit(x); printf("  exit %08lx\n", (long)hr); Sleep(300);
    }
}

int main(int argc, char **argv)
{
    C(ICoreApplication) *a; C(ICoreApplication2) *a2; C(ICoreApplication3) *a3; C(ICoreApplicationUseCount) *n; C(ICoreImmersiveApplication) *m; C(ICoreImmersiveApplication2) *m2; C(ICoreApplicationUnhandledError) *e; C(ICoreApplicationExit) *x;
    HSTRING id = NULL; HRESULT hr; void *p, *q; EventRegistrationToken t; struct handler h = { h_vt, 1, "event", 0 }; int i; IActivationFactory *f; char name[MAX_PATH], cmd[MAX_PATH + 16];
    HMODULE com = LoadLibraryA("combase.dll"); originate = (void *)GetProcAddress(com, "RoOriginateError"); get_info = (void *)GetProcAddress(com, "GetRestrictedErrorInfo"); unhandled = (void *)GetProcAddress(com, "RoReportUnhandledError");
    setvbuf(stdout, NULL, _IONBF, 0); home = GetCurrentThreadId(); SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX); hr = RoInitialize(argc > 1 && atoi(argv[1]) >= 10 ? RO_INIT_SINGLETHREADED : RO_INIT_MULTITHREADED);
    if (argc > 1 && argv[1][0]) { child(atoi(argv[1]) % 10); return 5; }
    a = factory(APP); if (!a) return 1; about("factory", a); f = factory(3); if (f) { p = NULL; hr = IActivationFactory_ActivateInstance(f, (IInspectable **)&p); printf("activate %08lx\n", (long)hr); }
    hr = a->lpVtbl->get_Id(a, &id); printf("id %08lx \"%ls\"\n", (long)hr, S(id)); p = q = NULL; hr = a->lpVtbl->get_Properties(a, (void *)&p); printf("properties %08lx\n", (long)hr); about("properties", p); a->lpVtbl->get_Properties(a, (void *)&q); printf("same properties %d\n", p == q);
    p = NULL; hr = a->lpVtbl->GetCurrentView(a, (void *)&p); printf("current view %08lx %d\n", (long)hr, p != NULL);
#define EVENT(o, name) do { t.value = 0; hr = o->lpVtbl->add_##name(o, (void *)&h, &t); printf("add " #name " %08lx token %d refs %ld\n", (long)hr, t.value != 0, h.ref); hr = o->lpVtbl->remove_##name(o, t); printf("  remove %08lx refs %ld\n", (long)hr, h.ref); t.value = 0x1234; hr = o->lpVtbl->remove_##name(o, t); printf("  remove a stranger %08lx\n", (long)hr); t.value = 77; hr = o->lpVtbl->add_##name(o, NULL, &t); printf("  add nothing %08lx token %d\n", (long)hr, t.value == 77 ? -1 : t.value != 0); h.ref = 1; } while (0)
    EVENT(a, Suspending); EVENT(a, Resuming);
    a2 = factory(APP2); if (a2) { EVENT(a2, BackgroundActivated); EVENT(a2, LeavingBackground); EVENT(a2, EnteredBackground); hr = a2->lpVtbl->EnablePrelaunch(a2, TRUE); printf("prelaunch %08lx\n", (long)hr); }
    a3 = factory(APP3); if (a3) { p = NULL; hr = a3->lpVtbl->RequestRestartAsync(a3, NULL, (void *)&p); printf("restart %08lx %d\n", (long)hr, p != NULL); }
    x = factory(EXIT); if (x) EVENT(x, Exiting); e = factory(ERR); if (e) EVENT(e, UnhandledErrorDetected);
    n = factory(USE); if (n) { hr = n->lpVtbl->DecrementApplicationUseCount(n); printf("one less %08lx\n", (long)hr); hr = n->lpVtbl->IncrementApplicationUseCount(n); printf("one more %08lx\n", (long)hr); hr = n->lpVtbl->DecrementApplicationUseCount(n); printf("one less %08lx\n", (long)hr); }
    m = factory(IMM); if (m) { p = NULL; hr = m->lpVtbl->get_Views(m, (void *)&p); printf("views %08lx %d\n", (long)hr, p != NULL); if (!hr && p) { UINT32 c = 99; hr = ((__FIVectorView_1_Windows__CApplicationModel__CCore__CCoreApplicationView *)p)->lpVtbl->get_Size(p, &c); printf("  count %08lx %u\n", (long)hr, c); } p = NULL; hr = m->lpVtbl->get_MainView(m, (void *)&p); printf("main view %08lx %d\n", (long)hr, p != NULL); hr = m->lpVtbl->CreateNewView(m, NULL, NULL, (void *)&p); printf("new view %08lx\n", (long)hr); }
    m2 = factory(IMM2); if (m2) { p = NULL; hr = m2->lpVtbl->CreateNewViewFromMainView(m2, (void *)&p); printf("new view from main %08lx\n", (long)hr); } factory(IMM3);
    hr = a->lpVtbl->Run(a, NULL); printf("run nothing %08lx\n", (long)hr); if (a2) EVENT(a2, EnteredBackground); if (m) { hr = m->lpVtbl->get_Views(m, (void *)&p); printf("views %08lx\n", (long)hr); }
    GetModuleFileNameA(NULL, name, sizeof name);
    for (i = 0; i < 9; i++) {
        static const int hows[] = { 0, 1, 2, 3, 4, 5, 6, 11, 16 }; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DWORD code = 0;
        printf("child %d\n", hows[i]); sprintf(cmd, "\"%s\" %d", name, hows[i]); if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) continue;
        if (WaitForSingleObject(pi.hProcess, 6000)) { TerminateProcess(pi.hProcess, 99); printf("  hung\n"); } GetExitCodeProcess(pi.hProcess, &code); printf("  code %lx\n", code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
    return 0;
}
