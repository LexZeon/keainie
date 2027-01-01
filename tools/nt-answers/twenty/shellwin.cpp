// The list of open Explorer windows when there is none: ShellWindows itself, Shell.Application's Windows, the desktop in it.
// SPDX-License-Identifier: LGPL-2.1-or-later
#include <windows.h>
#include <ole2.h>
#include <exdisp.h>
#include <shldisp.h>
#include <shobjidl.h>
#include <shlobj.h>
#include <servprov.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>

static const CLSID windows_class = {0x9ba05972, 0xf6a8, 0x11cf, {0xa4, 0x42, 0x00, 0xa0, 0xc9, 0x0a, 0x8f, 0x39}};
static const CLSID shell_class = {0x13709620, 0xc279, 0x11ce, {0xa4, 0x9e, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00}};
static const GUID top_browser = {0x4c96be40, 0x915c, 0x11cf, {0x99, 0xd3, 0x00, 0xaa, 0x00, 0x4a, 0xe8, 0x37}};

static void class_of(IDispatch *d, WCHAR *out)
{
    ITypeInfo *info = 0; BSTR name = 0;
    lstrcpyW(out, d ? L"?" : L"none");
    if (d && SUCCEEDED(d->GetTypeInfo(0, 0x409, &info)) && info) { if (SUCCEEDED(info->GetDocumentation(-1, &name, 0, 0, 0))) lstrcpynW(out, name, 60); SysFreeString(name); info->Release(); }
}
static void look(const char *what, IShellWindows *w)
{
    long count = -7; VARIANT v; IDispatch *d; HRESULT hr; WCHAR name[60]; IUnknown *u = 0;
    hr = w->get_Count(&count); printf("%s: count %08lx %ld\n", what, (unsigned long)hr, count);
    for (int i = 0; i < 9; i++)
    {
        VariantInit(&v); const char *kind = "";
        switch (i) { case 0: V_VT(&v) = VT_I4; V_I4(&v) = 0; kind = "0"; break; case 1: V_VT(&v) = VT_I4; V_I4(&v) = 5; kind = "5"; break; case 2: V_VT(&v) = VT_I4; V_I4(&v) = -1; kind = "-1"; break;
            case 3: kind = "empty"; break; case 4: V_VT(&v) = VT_ERROR; V_ERROR(&v) = DISP_E_PARAMNOTFOUND; kind = "missing"; break; case 5: V_VT(&v) = VT_BSTR; V_BSTR(&v) = SysAllocString(L"x"); kind = "text"; break;
            case 6: V_VT(&v) = VT_I2; V_I2(&v) = 0; kind = "short 0"; break; case 7: V_VT(&v) = VT_UI4; V_UI4(&v) = 0; kind = "unsigned 0"; break; case 8: V_VT(&v) = VT_I2; V_I2(&v) = 3; kind = "short 3"; break; }
        d = (IDispatch *)0x1; hr = w->Item(v, &d); class_of(d == (IDispatch *)0x1 ? 0 : d, name);
        printf("  item %s: %08lx %s %ls\n", kind, (unsigned long)hr, d == (IDispatch *)0x1 ? "left" : d ? "one" : "null", name); VariantClear(&v);
    }
    hr = w->_NewEnum(&u); printf("  all of them: %08lx %s\n", (unsigned long)hr, u ? "one" : "null");
    if (u)
    {
        IEnumVARIANT *e = 0; ULONG got = 9; hr = u->QueryInterface(IID_IEnumVARIANT, (void **)&e); printf("  as variants: %08lx\n", (unsigned long)hr);
        if (e) { VariantInit(&v); hr = e->Next(1, &v, &got); printf("  next: %08lx %lu type %d\n", (unsigned long)hr, got, V_VT(&v)); hr = e->Reset(); printf("  again: %08lx\n", (unsigned long)hr); hr = e->Skip(1); printf("  skip: %08lx\n", (unsigned long)hr);
            IEnumVARIANT *c = 0; hr = e->Clone(&c); printf("  clone: %08lx %s\n", (unsigned long)hr, c ? "one" : "null"); }
    }
}
static void find(IShellWindows *w, const char *what, VARIANT *where, VARIANT *root, int kind, int options)
{
    long hwnd = -7; IDispatch *d = (IDispatch *)0x1; WCHAR name[60], cls[80] = L"-"; HRESULT hr = w->FindWindowSW(where, root, kind, &hwnd, options, &d);
    if (hwnd && hwnd != -7) GetClassNameW((HWND)(LONG_PTR)hwnd, cls, 80);
    class_of(d == (IDispatch *)0x1 ? 0 : d, name);
    printf("find %s kind %d options %d: %08lx window %s %ls, %s %ls\n", what, kind, options, (unsigned long)hr, hwnd == -7 ? "left" : hwnd ? "some" : "0", cls, d == (IDispatch *)0x1 ? "left" : d ? "one" : "null", name);
}
int main(int argc, char **argv)
{
    const char *what = argc > 1 ? argv[1] : ""; IShellWindows *w = 0; HRESULT hr;
    setvbuf(stdout, 0, _IONBF, 0); OleInitialize(0);
    if (!*what)
        for (DWORD c : {(DWORD)CLSCTX_LOCAL_SERVER, (DWORD)CLSCTX_INPROC_SERVER, (DWORD)CLSCTX_ALL, (DWORD)CLSCTX_SERVER, (DWORD)CLSCTX_REMOTE_SERVER}) { IUnknown *u = 0; hr = CoCreateInstance(windows_class, 0, c, IID_IUnknown, (void **)&u); printf("context %lx: %08lx %s\n", (unsigned long)c, (unsigned long)hr, u ? "one" : "null"); }
    hr = CoCreateInstance(windows_class, 0, CLSCTX_ALL, __uuidof(IShellWindows), (void **)&w);
    if (!w) { printf("no list: %08lx\n", (unsigned long)hr); return 0; }
    if (!*what)
    {
        WCHAR name[60]; class_of(w, name); printf("it is %ls\n", name); look("list", w);
        IShellDispatch *shell = 0; IDispatch *d = 0; hr = CoCreateInstance(shell_class, 0, CLSCTX_INPROC_SERVER, __uuidof(IShellDispatch), (void **)&shell); printf("shell %08lx\n", (unsigned long)hr);
        hr = shell->Windows(&d); class_of(d, name); printf("its windows: %08lx %s %ls\n", (unsigned long)hr, d ? "one" : "null", name);
        if (d) { IShellWindows *x = 0; hr = d->QueryInterface(__uuidof(IShellWindows), (void **)&x); printf("as a list: %08lx\n", (unsigned long)hr); if (x) look("shell's", x); }
        for (auto id : {__uuidof(IDispatch), __uuidof(IConnectionPointContainer), __uuidof(IProvideClassInfo), __uuidof(IServiceProvider), __uuidof(IMarshal), __uuidof(IEnumVARIANT)}) { IUnknown *u = 0; hr = w->QueryInterface(id, (void **)&u); printf("asked for %08lx: %08lx\n", (unsigned long)id.Data1, (unsigned long)hr); if (u) u->Release(); }
    }
    if (!strcmp(what, "find"))
    {
        VARIANT desk, none, path, null; VariantInit(&none); VariantInit(&null); V_VT(&null) = VT_NULL; V_VT(&desk) = VT_I4; V_I4(&desk) = CSIDL_DESKTOP; V_VT(&path) = VT_BSTR; V_BSTR(&path) = SysAllocString(L"C:\\Windows");
        for (int kind : {(int)SWC_EXPLORER, (int)SWC_BROWSER, (int)SWC_3RDPARTY, (int)SWC_CALLBACK, (int)SWC_DESKTOP, 99}) for (int o : {0, (int)SWFO_NEEDDISPATCH}) { find(w, "desktop", &desk, &none, kind, o); }
        for (int kind : {(int)SWC_EXPLORER, (int)SWC_DESKTOP}) for (int o : {0, 1, 2, 4, 5}) { find(w, "path", &path, &none, kind, o); find(w, "empty", &none, &none, kind, o); }
        find(w, "null", &null, &null, SWC_DESKTOP, 1);
    }
    if (!strcmp(what, "chain"))
    {
        VARIANT desk, none; VariantInit(&none); V_VT(&desk) = VT_I4; V_I4(&desk) = CSIDL_DESKTOP; long hwnd = 0; IDispatch *d = 0; WCHAR name[60], cls[80] = L"-"; IServiceProvider *p = 0; IShellBrowser *b = 0; IShellView *view = 0; IDispatch *back = 0; HWND h = 0;
        hr = w->FindWindowSW(&desk, &none, SWC_DESKTOP, &hwnd, SWFO_NEEDDISPATCH, &d); printf("desktop: %08lx\n", (unsigned long)hr); if (!d) return 0;
        for (auto id : {__uuidof(IWebBrowser), __uuidof(IWebBrowserApp), __uuidof(IWebBrowser2), __uuidof(IServiceProvider), __uuidof(IShellBrowser), __uuidof(IOleWindow)}) { IUnknown *u = 0; hr = d->QueryInterface(id, (void **)&u); printf("asked for %08lx: %08lx\n", (unsigned long)id.Data1, (unsigned long)hr); if (u) u->Release(); }
        hr = d->QueryInterface(IID_IServiceProvider, (void **)&p); if (!p) return 0;
        hr = p->QueryService(top_browser, IID_IShellBrowser, (void **)&b); printf("browser: %08lx\n", (unsigned long)hr); if (!b) return 0;
        hr = b->GetWindow(&h); if (h) GetClassNameW(h, cls, 80); printf("its window: %08lx %ls\n", (unsigned long)hr, cls);
        hr = b->QueryActiveShellView(&view); printf("view: %08lx\n", (unsigned long)hr); if (!view) return 0;
        hr = view->GetWindow(&h); lstrcpyW(cls, L"-"); if (h) GetClassNameW(h, cls, 80); printf("view's window: %08lx %ls\n", (unsigned long)hr, cls);
        hr = view->GetItemObject(SVGIO_BACKGROUND, IID_IDispatch, (void **)&back); class_of(back, name); printf("background: %08lx %ls\n", (unsigned long)hr, name); if (!back) return 0;
        IShellFolderViewDual *dual = 0; IDispatch *app = 0; hr = back->QueryInterface(__uuidof(IShellFolderViewDual), (void **)&dual); printf("dual: %08lx\n", (unsigned long)hr); if (!dual) return 0;
        hr = dual->get_Application(&app); class_of(app, name); printf("application: %08lx %ls\n", (unsigned long)hr, name); if (!app) return 0;
        IShellDispatch2 *two = 0; hr = app->QueryInterface(__uuidof(IShellDispatch2), (void **)&two); printf("dispatch 2: %08lx\n", (unsigned long)hr);
        if (two) { BSTR file = SysAllocString(L"cmd.exe"); VARIANT args, zero; VariantInit(&zero); VariantInit(&args); V_VT(&args) = VT_BSTR; V_BSTR(&args) = SysAllocString(L"/c exit 3"); VARIANT hide; V_VT(&hide) = VT_I4; V_I4(&hide) = 0; hr = two->ShellExecute(file, args, zero, zero, hide); printf("run: %08lx\n", (unsigned long)hr); }
    }
    if (!strcmp(what, "register"))
    {
        long cookie = -7; HWND mine = CreateWindowW(L"static", L"x", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, 0, 0, 0, 0); VARIANT path, none; VariantInit(&none); V_VT(&path) = VT_BSTR; V_BSTR(&path) = SysAllocString(L"C:\\Windows"); IDispatch *shell = 0;
        CoCreateInstance(shell_class, 0, CLSCTX_INPROC_SERVER, IID_IDispatch, (void **)&shell);
        hr = w->Register(shell, (long)(LONG_PTR)mine, SWC_3RDPARTY, &cookie); printf("register: %08lx %s\n", (unsigned long)hr, cookie == -7 ? "left" : cookie ? "a number" : "0");
        look("with one", w); find(w, "path", &path, &none, SWC_3RDPARTY, 0);
        hr = w->OnNavigate(cookie, &path); printf("navigated: %08lx\n", (unsigned long)hr); find(w, "path", &path, &none, SWC_3RDPARTY, 0); find(w, "path", &path, &none, SWC_3RDPARTY, 1); find(w, "path", &path, &none, SWC_EXPLORER, 0);
        hr = w->OnActivated(cookie, VARIANT_TRUE); printf("activated: %08lx\n", (unsigned long)hr); hr = w->OnActivated(12345, VARIANT_TRUE); printf("activated a stranger: %08lx\n", (unsigned long)hr);
        hr = w->Revoke(cookie); printf("revoked: %08lx\n", (unsigned long)hr); hr = w->Revoke(cookie); printf("twice: %08lx\n", (unsigned long)hr); long n = -7; hr = w->get_Count(&n); printf("count: %08lx %ld\n", (unsigned long)hr, n);
    }
    TerminateProcess(GetCurrentProcess(), 0);
}
