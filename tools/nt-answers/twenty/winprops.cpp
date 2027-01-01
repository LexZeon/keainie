/* SPDX-License-Identifier: MIT
 * SHGetPropertyStoreForWindow（文档同名页、「Application User Model IDs」「System.AppUserModel」）：窗口自己的那几样属性。
 * 哪些窗口给、认哪些接口、存进去什么时候看得见、别的进程看不看得见、窗口没了以后怎么答。一行一题。
 * 编译：x86_64-w64-mingw32-g++ -O1 -static winprops.cpp -lshell32 -lole32 -loleaut32 -lpropsys -luuid -luser32 */
#define INITGUID
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <propsys.h>
#include <propvarutil.h>
#include <propkey.h>
#include <stdio.h>
#include <string.h>

static const PROPERTYKEY app[] = {
    {{0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 5},  /* ID */
    {{0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 2},  /* RelaunchCommand */
    {{0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 3},  /* RelaunchIconResource */
    {{0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 4},  /* RelaunchDisplayNameResource */
    {{0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 9},  /* PreventPinning */
    {{0xF29F85E0, 0x4FF9, 0x1068, {0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9}}, 2},  /* Title，和窗口不相干 */
    {{0x11111111, 0x2222, 0x3333, {0x44, 0x44, 0x55, 0x55, 0x66, 0x66, 0x77, 0x77}}, 7}}; /* 谁都没登记过的 */
static HWND window(DWORD style = WS_OVERLAPPEDWINDOW, HWND parent = NULL) { return CreateWindowExW(0, L"static", L"w", style, 0, 0, 200, 100, parent, NULL, NULL, NULL); }
static IPropertyStore *store(HWND w, HRESULT *r = NULL) { IPropertyStore *s = (IPropertyStore *)1; HRESULT hr = SHGetPropertyStoreForWindow(w, IID_IPropertyStore, (void **)&s); if (r) *r = hr; return hr ? NULL : s; }
static void value(const char *name, IPropertyStore *s, const PROPERTYKEY &k)
{
    PROPVARIANT v; memset(&v, 0xcc, sizeof v); HRESULT r = s->GetValue(k, &v); printf("%s\t%08lx", name, r);
    if (r == S_OK || r == S_FALSE) { printf(" type %u", v.vt); if (v.vt == VT_LPWSTR) printf(" '%ls'", v.pwszVal); else if (v.vt == VT_BSTR) printf(" '%ls'", v.bstrVal); else if (v.vt == VT_BOOL) printf(" %d", v.boolVal); else if (v.vt == VT_UI4 || v.vt == VT_I4) printf(" %lu", v.ulVal); PropVariantClear(&v); }
    printf("\n");
}
static void count(const char *name, IPropertyStore *s) { DWORD n = 99; HRESULT r = s->GetCount(&n); printf("%s\t%08lx %lu", name, r, n); for (DWORD i = 0; !r && i <= n && i < 9; i++) { PROPERTYKEY k; memset(&k, 0, sizeof k); HRESULT e = s->GetAt(i, &k); printf(" [%08lx %08lx %lu]", e, k.fmtid.Data1, k.pid); } printf("\n"); }
static HRESULT text(IPropertyStore *s, const PROPERTYKEY &k, const WCHAR *t) { PROPVARIANT v; PropVariantInit(&v); v.vt = VT_LPWSTR; v.pwszVal = (WCHAR *)t; return s->SetValue(k, v); }

static void opens()
{
    HRESULT r; IPropertyStore *s; HWND w = window(), child = window(WS_CHILD, w), only = CreateWindowExW(0, L"static", L"m", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL), owned = window(WS_POPUP, w);
    struct { const char *n; HWND w; } all[] = {{"null", NULL}, {"bad", (HWND)0x7ffe}, {"top", w}, {"child", child}, {"message", only}, {"owned", owned}, {"desktop", GetDesktopWindow()}, {"broadcast", HWND_BROADCAST}};
    for (auto &a : all) { s = store(a.w, &r); printf("%s\t%08lx\n", a.n, r); if (s) { count("  count", s); s->Release(); } }
    void *p = (void *)1; r = SHGetPropertyStoreForWindow(w, IID_IDispatch, &p); printf("idispatch\t%08lx %d\n", r, p != NULL);
    p = (void *)1; r = SHGetPropertyStoreForWindow(NULL, IID_IPropertyStore, &p); printf("null out\t%08lx %d\n", r, p != NULL);
    struct { const char *n; IID i; } kinds[] = {{"IUnknown", IID_IUnknown}, {"IPropertyStore", IID_IPropertyStore}, {"IPropertyStoreCache", IID_IPropertyStoreCache}, {"INamedPropertyStore", IID_INamedPropertyStore}, {"IPropertyStoreCapabilities", IID_IPropertyStoreCapabilities}, {"IPersistSerializedPropStorage", IID_IPersistSerializedPropStorage}, {"IPropertySetStorage", IID_IPropertySetStorage}, {"IPropertyBag", IID_IPropertyBag}, {"IPersistStream", IID_IPersistStream}, {"IMarshal", IID_IMarshal}, {"IAgileObject", IID_IAgileObject}, {"IObjectWithSite", IID_IObjectWithSite}, {"IClassFactory", IID_IClassFactory}};
    for (auto &k : kinds) { IUnknown *u = NULL, *v = NULL; r = SHGetPropertyStoreForWindow(w, k.i, (void **)&u); printf("%s\t%08lx", k.n, r); if (!r) u->Release(); s = store(w); r = s->QueryInterface(k.i, (void **)&v); printf(" %08lx\n", r); if (!r) v->Release(); s->Release(); }
    IPropertyStore *a = store(w), *b = store(w); printf("same\t%d\n", a == b); printf("refs\t%lu", a->AddRef()); printf(" %lu", a->Release()); printf(" %lu\n", a->Release()); b->Release();
}
static void values()
{
    HWND w = window(); IPropertyStore *a = store(w), *b = store(w), *c; static const char *const names[] = {"ID", "RelaunchCommand", "RelaunchIcon", "RelaunchName", "PreventPinning", "Title", "unknown"};
    for (int i = 0; i < 7; i++) value(names[i], a, app[i]);
    printf("set ID\t%08lx\n", text(a, app[0], L"Maker.Thing")); value("same store", a, app[0]); value("older store", b, app[0]); c = store(w); value("newer store", c, app[0]); c->Release();
    count("count", a); count("count older", b); printf("commit\t%08lx\n", a->Commit()); value("older after commit", b, app[0]); c = store(w); value("newer after commit", c, app[0]); c->Release();
    for (int i = 1; i < 7; i++) { printf("set %s\t%08lx\n", names[i], text(a, app[i], L"text")); value(names[i], a, app[i]); } count("count", a);
    printf("longer ID\t%08lx\n", text(a, app[0], L"Maker.Thing.Product.Sub.Version.More")); value("ID", b, app[0]);
    { WCHAR big[3000]; for (int i = 0; i < 2999; i++) big[i] = L'a' + i % 26; big[2999] = 0; static const int sizes[] = {1, 200, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259, 260, 2999}; for (int n : sizes) { WCHAR x = big[n]; big[n] = 0; PROPVARIANT v; PropVariantInit(&v); HRESULT r = text(a, app[1], big), g = b->GetValue(app[1], &v); printf("command %d\t%08lx %08lx %d %d\n", n, r, g, v.vt, v.vt == VT_LPWSTR ? lstrlenW(v.pwszVal) : -1); PropVariantClear(&v); r = text(a, app[0], big); g = b->GetValue(app[0], &v); printf("id %d\t%08lx %08lx %d %d\n", n, r, g, v.vt, v.vt == VT_LPWSTR ? lstrlenW(v.pwszVal) : -1); PropVariantClear(&v); big[n] = x; } }
    printf("empty text\t%08lx\n", text(a, app[0], L"")); value("ID", b, app[0]); printf("spaces\t%08lx\n", text(a, app[0], L"a b c")); value("ID", b, app[0]);
    a->Release(); value("after release", b, app[0]); b->Release(); c = store(w); value("all released", c, app[0]); count("count", c); c->Release();
    HWND other = window(); c = store(other); value("other window", c, app[0]); count("other count", c); c->Release();
}
static void types()
{
    HWND w = window(); IPropertyStore *s = store(w); PROPVARIANT v; static const int keys[] = {0, 1, 4, 5, 6};
    for (int k : keys) {
        char n[40]; printf("key %d\n", k); text(s, app[k], L"first");
        PropVariantInit(&v); v.vt = VT_BOOL; v.boolVal = VARIANT_TRUE; printf("bool\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.boolVal = VARIANT_FALSE; printf("false\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        v.vt = VT_UI4; v.ulVal = 7; printf("ui4\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.vt = VT_I4; printf("i4\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        v.vt = VT_BSTR; v.bstrVal = SysAllocString(L"bstr"); printf("bstr\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); SysFreeString(v.bstrVal);
        v.vt = VT_LPSTR; v.pszVal = (char *)"ansi"; printf("lpstr\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        v.vt = VT_LPWSTR; v.pwszVal = (WCHAR *)L""; printf("empty text\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        GUID g = {0x12345678, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}}; v.vt = VT_CLSID; v.puuid = &g; printf("guid\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        v.vt = VT_FILETIME; v.filetime.dwLowDateTime = 0; v.filetime.dwHighDateTime = 0x01dc7ab1; printf("time\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.vt = VT_R8; v.dblVal = 1.5; printf("r8\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.vt = VT_UI8; v.uhVal.QuadPart = 12345678901234ull; printf("ui8\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        WCHAR *two[] = {(WCHAR *)L"one", (WCHAR *)L"two; three"}; v.vt = VT_VECTOR | VT_LPWSTR; v.calpwstr.cElems = 2; v.calpwstr.pElems = two; printf("list\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.vt = VT_UNKNOWN; v.punkVal = NULL; printf("unknown\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        text(s, app[k], L"again"); PropVariantInit(&v); printf("empty\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]); v.vt = VT_NULL; text(s, app[k], L"again"); printf("vt null\t%08lx\n", s->SetValue(app[k], v)); value("  now", s, app[k]);
        sprintf(n, "count %d", k); count(n, s);
    }
    s->Release();
}
static void words()
{
    HWND w = window(), o = window(); IPropertyStore *s = store(w), *q = store(o); static const WCHAR *const all[] = {L"Maker.Case", L"MAKER.CASE", L"#5", L"#49151", L"#49152", L"#0", L"#x", L"  lead", L"trail  ", L"\x4e2d\x6587", L"1", L"a\nb"};
    for (const WCHAR *x : all) { PROPVARIANT v; HRESULT r = text(s, app[0], x), e = text(q, app[1], x); printf("%08lx %08lx", r, e); for (int i = 0; i < 2; i++) { PropVariantInit(&v); r = (i ? q : s)->GetValue(app[i], &v); printf(" %08lx %u '", r, v.vt); if (v.vt == VT_LPWSTR) for (WCHAR *c = v.pwszVal; *c; c++) printf(*c < 32 || *c > 126 ? "<%x>" : "%c", *c); printf("'"); PropVariantClear(&v); } printf("\n"); }
    PROPVARIANT v; PropVariantInit(&v); printf("delete\t%08lx", s->SetValue(app[0], v)); printf(" again %08lx\n", s->SetValue(app[0], v)); count("none left", s); PROPERTYKEY k = app[6]; printf("at\t%08lx", s->GetAt(0, &k)); printf(" %08lx %lu\n", k.fmtid.Data1, k.pid);
    printf("pid max\t%08lx\n", (k = app[6], k.pid = 0xffffffff, text(s, k, L"far"))); value("  now", s, k); k.pid = 0; printf("pid 0\t%08lx\n", text(s, k, L"zero")); value("  now", s, k); count("count", s);
    SetPropW(w, L"Something", (HANDLE)5); count("with a prop of its own", s); s->Release(); q->Release();
}
static void life()
{
    HWND w = window(); IPropertyStore *s = store(w); printf("set\t%08lx\n", text(s, app[0], L"Maker.Thing"));
    DestroyWindow(w); value("destroyed", s, app[0]); count("destroyed count", s); printf("destroyed set\t%08lx\n", text(s, app[0], L"Other")); value("destroyed after set", s, app[0]); printf("destroyed commit\t%08lx\n", s->Commit()); s->Release(); HRESULT r; store(w, &r); printf("destroyed store\t%08lx\n", r);
    w = window(WS_OVERLAPPEDWINDOW | WS_VISIBLE); s = store(w); text(s, app[0], L"Maker.Seen"); value("visible", s, app[0]); ShowWindow(w, SW_HIDE); value("hidden", s, app[0]); ShowWindow(w, SW_SHOW); value("shown", s, app[0]); HWND p = window(); SetWindowLongPtrW(w, GWL_STYLE, WS_CHILD); SetParent(w, p); value("child now", s, app[0]); s->Release();
    printf("process id\t%08lx\n", SetCurrentProcessExplicitAppUserModelID(L"Maker.Process")); w = window(); s = store(w); value("window of it", s, app[0]); count("count", s); s->Release();
}
static DWORD WINAPI elsewhere(void *p) { IPropertyStore *s; HRESULT r; CoInitializeEx(NULL, COINIT_MULTITHREADED); s = store((HWND)p, &r); printf("other thread\t%08lx\n", r); if (s) { value("  ID", s, app[0]); printf("  set\t%08lx\n", text(s, app[0], L"From.Thread")); s->Release(); } CoUninitialize(); return 0; }
static DWORD WINAPI bare(void *p) { IPropertyStore *s; HRESULT r; s = store((HWND)p, &r); printf("no com\t%08lx\n", r); if (s) { value("  ID", s, app[0]); s->Release(); } return 0; }
static void others(const char *self)
{
    HWND w = window(); IPropertyStore *s = store(w); text(s, app[0], L"Maker.Thing"); text(s, app[1], L"run me"); HANDLE t = CreateThread(NULL, 0, elsewhere, w, 0, NULL); while (MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_ALLINPUT) == 1) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); } value("after thread", s, app[0]);
    t = CreateThread(NULL, 0, bare, w, 0, NULL); while (MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_ALLINPUT) == 1) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
    char line[600]; STARTUPINFOA si = {}; PROCESS_INFORMATION pi; si.cb = sizeof si; sprintf(line, "\"%s\" child %lu", self, (ULONG)(ULONG_PTR)w); fflush(stdout);
    if (CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 20000, QS_ALLINPUT) == 1) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); } }
    value("after process", s, app[0]); value("command", s, app[1]); value("name", s, app[3]); count("count", s);
}
static void child(HWND w) { HRESULT r; IPropertyStore *s = store(w, &r); printf("other process\t%08lx\n", r); if (!s) return; value("  ID", s, app[0]); value("  command", s, app[1]); count("  count", s); printf("  set\t%08lx\n", text(s, app[0], L"From.Process")); printf("  name\t%08lx\n", text(s, app[3], L"A name")); printf("  commit\t%08lx\n", s->Commit()); value("  ID", s, app[0]); s->Release(); }
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "opens"; setvbuf(stdout, NULL, _IONBF, 0); CoInitialize(NULL);
    if (!strcmp(p, "opens")) opens(); else if (!strcmp(p, "values")) values(); else if (!strcmp(p, "types")) types(); else if (!strcmp(p, "words")) words(); else if (!strcmp(p, "life")) life(); else if (!strcmp(p, "others")) others(argv[0]); else if (!strcmp(p, "child")) child((HWND)(ULONG_PTR)strtoul(argv[2], NULL, 10));
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
