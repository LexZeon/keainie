/* 真 Windows 上 WinUI 3 要的三样没有公开文档的东西：CoreUICreate、InputSite、ActivationConfigurationInputObject。
 * 每一段单独一个进程；会崩的地方挂着异常处理，打出崩在第几步。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <inspectable.h>
#include <winstring.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
typedef void *P;
typedef HRESULT (WINAPI *F)(P, P, P, P, P, P, P);
#define CALL(o, s, a, b, c) call((P)(o), s, (P)(a), (P)(b), (P)(c))
DEFINE_GUID(I_ONE,0x4b2edab9,0x129b,0x4733,0xbe,0x15,0x35,0x68,0x53,0xd5,0x5a,0xce);
DEFINE_GUID(I_TWO,0xfcd9d50d,0x0902,0x4a2d,0xac,0x94,0xb9,0x5c,0x33,0x16,0xf6,0xa0);
DEFINE_GUID(I_THREE,0x37a94c05,0x1aa6,0x4cea,0x90,0x49,0x08,0x3b,0xba,0x05,0x5c,0xec);
DEFINE_GUID(I_SITES,0x73f80911,0x7a51,0x5b0f,0x90,0x6b,0xf6,0x40,0x2e,0xa6,0xc3,0xcb);
DEFINE_GUID(I_SITE,0xf77d91d0,0x46ca,0x4464,0x99,0xc1,0x89,0x02,0xae,0xd1,0x76,0x80);
DEFINE_GUID(I_CONFS,0x4c8421ca,0x3863,0x5236,0xb0,0x9a,0x75,0x7c,0xf6,0x8c,0x5f,0xa5);
DEFINE_GUID(I_WEAK,0x00000038,0,0,0xc0,0,0,0,0,0,0,0x46);
DEFINE_GUID(I_FACTORY,0x00000035,0,0,0xc0,0,0,0,0,0,0,0x46);
static const char *at = "start"; static int want32, called;
static LONG CALLBACK fell(EXCEPTION_POINTERS *e)
{
    DWORD c = e->ExceptionRecord->ExceptionCode;
    if (c == 0xc0000005 || c == 0xc000001d || c == 0xc0000409 || c == 0x80000003) { printf("%s: falls %08lx\n", at, c); fflush(stdout); ExitProcess(1); }
    return 0;
}
/* 32 位上顺便量它吃掉几个参数 */
static P fourth, fifth, sixth;
static HRESULT call(P o, int s, P a, P b, P c)
{
    P fn = (*(P **)o)[s];
#ifdef __i386__
    DWORD v[8] = {(DWORD)o, (DWORD)a, (DWORD)b, (DWORD)c, (DWORD)fourth, (DWORD)fifth, (DWORD)sixth, 0}, hr; int left;
    __asm__ volatile("movl %%esp,%%ebx\n\tmovl $8,%%ecx\n1:\tpushl -4(%%esi,%%ecx,4)\n\tdecl %%ecx\n\tjnz 1b\n\tcall *%%edi\n\tmovl %%ebx,%%ecx\n\tsubl %%esp,%%ecx\n\tmovl %%ebx,%%esp"
        : "=a"(hr), "=c"(left) : "S"(v), "D"(fn) : "ebx", "edx", "memory", "cc");
    if (want32) printf("  slot %d takes %d\n", s, 8 - left / 4 - 1);
    return hr;
#else
    if (want32) printf("  slot %d\n", s);
    return ((F)fn)(o, a, b, c, fourth, fifth, sixth);
#endif
}
static ULONG refs(P o) { if (!o) return 0; IUnknown_AddRef((IUnknown *)o); return IUnknown_Release((IUnknown *)o); }
static const char *name(const GUID *g)
{
    static char x[80]; static const struct { const GUID *g; const char *n; } k[] = {{&IID_IUnknown, "IUnknown"}, {&IID_IInspectable, "IInspectable"}, {&IID_IAgileObject, "IAgileObject"}, {&IID_IMarshal, "IMarshal"},
        {&I_WEAK, "IWeakReferenceSource"}, {&IID_INoMarshal, "INoMarshal"}, {&I_ONE, "one"}, {&I_TWO, "two"}, {&I_THREE, "three"}, {&I_SITES, "sites"}, {&I_SITE, "site"}, {&I_CONFS, "confs"}, {&I_FACTORY, "IActivationFactory"}};
    for (unsigned i = 0; i < sizeof k / sizeof *k; i++) if (IsEqualGUID(g, k[i].g)) return k[i].n;
    sprintf(x, "{%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x}", g->Data1, g->Data2, g->Data3, g->Data4[0], g->Data4[1], g->Data4[2], g->Data4[3], g->Data4[4], g->Data4[5], g->Data4[6], g->Data4[7]);
    return x;
}
static void faces(const char *n, P o)
{
    static const GUID *g[] = {&IID_IUnknown, &IID_IInspectable, &IID_IAgileObject, &IID_IMarshal, &IID_INoMarshal, &I_WEAK, &I_FACTORY, &I_ONE, &I_TWO, &I_THREE, &I_SITES, &I_SITE, &I_CONFS};
    for (unsigned i = 0; i < sizeof g / sizeof *g; i++) { IUnknown *u = 0; HRESULT hr = IUnknown_QueryInterface((IUnknown *)o, g[i], (P *)&u); printf("%s as %s: %08lx%s%s\n", n, name(g[i]), hr, u ? "" : " none", u == o ? " the same" : ""); if (u) IUnknown_Release(u); }
}
static void inspect(const char *n, P o)
{
    ULONG c = 0; IID *l = 0; HSTRING s = 0; TrustLevel t = 9; IInspectable *i = 0;
    if (FAILED(IUnknown_QueryInterface((IUnknown *)o, &IID_IInspectable, (P *)&i))) { printf("%s: not inspectable\n", n); return; }
    HRESULT hr = IInspectable_GetIids(i, &c, &l); printf("%s iids %08lx %lu:", n, hr, c); for (ULONG k = 0; k < c; k++) printf(" %s", name(l + k)); printf("\n");
    hr = IInspectable_GetRuntimeClassName(i, &s); printf("%s name %08lx %ls\n", n, hr, s ? WindowsGetStringRawBuffer(s, 0) : L"-"); hr = IInspectable_GetTrustLevel(i, &t); printf("%s trust %08lx %d\n", n, hr, t); IInspectable_Release(i);
}
/* 递进去的对象：被要什么都记下来，只认 IUnknown（和说好的） */
struct mine { P *vt; LONG refs; int yes; };
EXTERN_C const GUID I_ASKED;
static HRESULT WINAPI m_qi(struct mine *m, const GUID *g, P *out)
{
    printf("  mine asked for %s\n", name(g)); if (!out) return E_POINTER; *out = 0;
    if (IsEqualGUID(g, &IID_IUnknown) || (m->yes && (IsEqualGUID(g, &I_ASKED) || IsEqualGUID(g, &IID_IInspectable) || IsEqualGUID(g, &IID_IAgileObject)))) { *out = m; m->refs++; return S_OK; }
    return E_NOINTERFACE;
}
DEFINE_GUID(I_ASKED,0x2cc67fbf,0xf13c,0x42fd,0xa8,0x9c,0x48,0xab,0x22,0x6b,0x12,0xb8);
static ULONG WINAPI m_add(struct mine *m) { return ++m->refs; }
static ULONG WINAPI m_rel(struct mine *m) { return --m->refs; }
#define SLOT(n) static HRESULT WINAPI m_##n(struct mine *m, P a, P b, P c) { printf("  mine slot " #n " is called\n"); return E_NOTIMPL; }
SLOT(3) SLOT(4) SLOT(5) SLOT(6) SLOT(7) SLOT(8) SLOT(9) SLOT(10) SLOT(11)
static P m_vt[] = {m_qi, m_add, m_rel, m_3, m_4, m_5, m_6, m_7, m_8, m_9, m_10, m_11, m_3, m_3, m_3, m_3};
static HRESULT CALLBACK told(P a, P b, P c, P d) { called++; printf("  told\n"); return S_OK; }
static HRESULT (WINAPI *make)(P *);
static void pump(int ms) { DWORD t = GetTickCount(); MSG m; while (GetTickCount() - t < (DWORD)ms) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(5); } }
static P one(void) { P p = 0; HRESULT hr = make(&p); if (FAILED(hr)) printf("make %08lx\n", hr); return p; }
static PSECURITY_DESCRIPTOR label(const char *s) { PSECURITY_DESCRIPTOR d = 0; ConvertStringSecurityDescriptorToSecurityDescriptorA(s, 1, &d, 0); return d; }
static int slot_end; /* 登记回叫那一格：Windows 10 是 12，2022 起是 13，真程序也是看版本换的 */
static P o1, o3; static UINT64 y1; static HANDLE ev[4];
static HRESULT enter(P o, P f, P w, P h, UINT64 *out) { HRESULT hr; fourth = out; hr = call(o, slot_end, f, w, h); fourth = 0; return hr; }
static HRESULT named(P o, const WCHAR *n, UINT64 id, int f)
{
    HRESULT hr;
#ifdef __i386__
    fourth = (P)f; hr = call(o, 5, (P)n, (P)(DWORD)id, (P)(DWORD)(id >> 32)); fourth = 0;
#else
    hr = call(o, 5, (P)n, (P)id, (P)(UINT64)f);
#endif
    return hr;
}
static DWORD WINAPI other(void *arg)
{
    P a = 0, c = 0, x = 0, e = 0; UINT64 y = 0; HRESULT hr; CoInitializeEx(0, 0); hr = make(&a); printf("there: made %08lx %s\n", hr, a == o1 ? "the same" : "another"); hr = call(a, 3, &c, 0, 0); printf("there: 3 %08lx %s\n", hr, c == o3 ? "the same" : "another");
    call(a, 8, 0, &x, 0); hr = enter(a, told, 0, x, &y); printf("there: in %08lx\n", hr); printf("there: the name %08lx\n", named(c, L"KeainieAsks1", y, 2)); printf("there: the other's id %08lx\n", named(c, L"KeainieAsks4", y1, 2)); printf("there: with the other's three %08lx\n", named(o3, L"KeainieAsks5", y, 2)); printf("there: another name %08lx\n", named(c, L"KeainieAsks6", y, 2));
    SetEvent(ev[0]); WaitForSingleObject(ev[1], 5000); printf("there: the name, the other gone %08lx\n", named(c, L"KeainieAsks1", y, 2)); e = 0; hr = make(&e); printf("there: again %08lx %s refs %lu\n", hr, e == a ? "the same" : "another", refs(a)); return 0;
}
int main(int argc, char **argv)
{
    const char *part = argc > 1 ? argv[1] : "made"; HMODULE lib; P a = 0, b = 0, c = 0; HRESULT hr; ULONG n;
    { RTL_OSVERSIONINFOW v = {sizeof v}; ((LONG (WINAPI *)(RTL_OSVERSIONINFOW *))GetProcAddress(GetModuleHandleA("ntdll"), "RtlGetVersion"))(&v); slot_end = v.dwBuildNumber < 20000 ? 12 : 13; } setvbuf(stdout, 0, _IONBF, 0); AddVectoredExceptionHandler(1, fell); lib = LoadLibraryA("coremessaging.dll"); make = (P)GetProcAddress(lib, "CoreUICreate"); if (!strcmp(part, "nocom")) printf("no com\n"); else CoInitializeEx(0, strcmp(part, "many") ? 2 : 0);
    if (!strncmp(part, "take", 4)) want32 = 1;
    if (!strcmp(part, "made") || !strcmp(part, "nocom") || !strcmp(part, "many")) {
        hr = make(&a); printf("made %08lx %s refs %lu\n", hr, a ? "one" : "none", refs(a)); hr = make(&b); printf("again %08lx %s refs %lu %lu\n", hr, a == b ? "the same" : "another", refs(a), refs(b)); if (!a) return 0;
        faces("one", a); n = IUnknown_Release((IUnknown *)b); printf("goes %lu\n", n); if (b != a || n) { n = IUnknown_Release((IUnknown *)a); printf("goes %lu\n", n); }
        at = "made nowhere"; hr = make(0); printf("made nowhere %08lx\n", hr);
    } else if (!strcmp(part, "take8") || !strcmp(part, "eight")) {
        a = one(); b = (P)1; hr = CALL(a, 8, label("S:(ML;;NW;;;LW)"), &b, 0); printf("8 %08lx %s refs %lu, one %lu\n", hr, b && b != (P)1 ? "some" : "none", b && b != (P)1 ? refs(b) : 0, refs(a)); if (!b || b == (P)1) return 0; faces("two", b);
        c = 0; hr = CALL(a, 8, label("S:(ML;;NW;;;LW)"), &c, 0); printf("8 again %08lx %s\n", hr, c == b ? "the same" : c ? "another" : "none"); c = 0; hr = CALL(a, 8, label("D:(A;;GA;;;WD)"), &c, 0); printf("8 a list %08lx %s\n", hr, c ? "some" : "none"); 
        printf("two goes %lu\n", IUnknown_Release((IUnknown *)b)); c = (P)1; at = "8 no label"; hr = CALL(a, 8, 0, &c, 0); printf("8 no label %08lx %s\n", hr, c == (P)1 ? "left" : c ? "some" : "none"); at = "8 nowhere"; hr = CALL(a, 8, label("S:(ML;;NW;;;LW)"), 0, 0); printf("8 nowhere %08lx\n", hr);
    } else if (!strcmp(part, "eightbad")) { DWORD x[16]; memset(x, 0x55, sizeof x); a = one(); c = (P)1; at = "8 rubbish"; hr = CALL(a, 8, x, &c, 0); printf("8 rubbish %08lx %s\n", hr, c == (P)1 ? "left" : c ? "some" : "none");
    } else if (!strcmp(part, "take12") || !strcmp(part, "twelve")) {
        a = one(); hr = CALL(a, 12, told, 0x1234, 0); printf("12 %08lx refs %lu\n", hr, refs(a)); hr = CALL(a, 12, told, 0x1234, 0); printf("12 again %08lx\n", hr); hr = CALL(a, 12, told, 0x5678, 0); printf("12 another %08lx\n", hr); pump(300); hr = CALL(a, 12, 0, 0, 0); printf("12 none %08lx\n", hr); pump(100);
        hr = CALL(a, 12, 0, 0x1234, 0); printf("12 no function %08lx\n", hr); printf("goes %lu, told %d\n", IUnknown_Release((IUnknown *)a), called);
    } else if (!strcmp(part, "take3") || !strcmp(part, "three")) {
        a = one(); b = (P)1; hr = CALL(a, 3, &b, 0, 0); printf("3 %08lx %s refs %lu, one %lu\n", hr, b && b != (P)1 ? "some" : "none", b && b != (P)1 ? refs(b) : 0, refs(a)); if (!b || b == (P)1) return 0; faces("three", b); c = 0; hr = CALL(a, 3, &c, 0, 0); printf("3 again %08lx %s\n", hr, c == b ? "the same" : c ? "another" : "none");
        printf("one goes %lu\n", IUnknown_Release((IUnknown *)a)); printf("three goes %lu\n", IUnknown_Release((IUnknown *)b)); at = "3 nowhere"; hr = CALL(one(), 3, 0, 0, 0); printf("3 nowhere %08lx\n", hr);
    } else if (!strcmp(part, "take5") || !strcmp(part, "five")) {
        a = one(); CALL(a, 3, &b, 0, 0); if (!b) return 0; hr = CALL(b, 5, L"KeainieAsks1", 0, 2); printf("5 %08lx\n", hr); hr = CALL(b, 5, L"KeainieAsks1", 0, 2); printf("5 again %08lx\n", hr); hr = CALL(b, 5, L"KeainieAsks2", 0, 2); printf("5 another %08lx\n", hr);
        for (int i = 0; i < 9; i++) { WCHAR x[40]; swprintf(x, 40, L"KeainieNumber%d", i); hr = CALL(b, 5, x, 0, i); printf("5 with %d %08lx\n", i, hr); } hr = CALL(b, 5, L"", 0, 2); printf("5 empty %08lx\n", hr); at = "5 no name"; hr = CALL(b, 5, 0, 0, 2); printf("5 no name %08lx\n", hr);
    } else if (!strcmp(part, "fivetwo")) {
        a = one(); CALL(a, 8, label("S:(ML;;NW;;;LW)"), &c, 0); CALL(a, 12, told, 0x1234, 0); CALL(a, 3, &b, 0, 0); if (!b) return 0; hr = CALL(b, 5, L"KeainieWithTwo", c, 2); printf("5 with two %08lx refs %lu\n", hr, refs(c)); { P d = one(), e = 0; CALL(d, 3, &e, 0, 0); if (e) { hr = CALL(e, 5, L"KeainieWithTwo", 0, 2); printf("5 the name from another %08lx\n", hr); } }
    } else if (!strcmp(part, "whole")) {
        P x = 0; a = one(); printf("8 %08lx\n", CALL(a, 8, label("S:(ML;;NW;;;LW)"), &x, 0)); hr = IUnknown_QueryInterface((IUnknown *)x, &I_TWO, (P *)&b); printf("two %08lx\n", hr); printf("12 %08lx\n", CALL(a, 12, told, 0x1234, 0)); x = 0; printf("3 %08lx\n", CALL(a, 3, &x, 0, 0)); hr = IUnknown_QueryInterface((IUnknown *)x, &I_THREE, (P *)&c); printf("three %08lx\n", hr);
        printf("5 %08lx\n", CALL(c, 5, L"WinUIVisualDiagConnection1", 0, 2)); pump(700); printf("refs %lu %lu %lu told %d\n", refs(a), refs(b), refs(c), called); printf("goes %lu", IUnknown_Release((IUnknown *)c)); printf(" %lu", IUnknown_Release((IUnknown *)b)); printf(" %lu\n", IUnknown_Release((IUnknown *)a)); pump(200); printf("told %d\n", called);
    } else if (!strncmp(part, "dozen", 5)) { /* 第 12 格四个参数：回叫、它的话、第 8 格来的、放哪儿 */
        P x = 0, y = (P)1, z = 0; int k = atoi(part + 5); a = one(); CALL(a, 8, label("S:(ML;;NW;;;LW)"), &x, 0); CALL(a, 3, &c, 0, 0);
        if (k == 0) { fourth = &y; hr = CALL(a, 12, told, 0x1234, x); printf("12 %08lx %s refs one %lu two %lu\n", hr, y == (P)1 ? "left" : y ? "some" : "none", refs(a), refs(x)); if (!y || y == (P)1) return 0; printf("four refs %lu\n", refs(y)); faces("four", y);
            fourth = &z; hr = CALL(a, 12, told, 0x1234, x); printf("12 again %08lx %s\n", hr, z == y ? "the same" : z ? "another" : "none"); fourth = 0; hr = CALL(c, 5, L"KeainieAsks1", 0, 2); printf("5 %08lx\n", hr); hr = CALL(c, 5, L"KeainieAsks1", 0, 2); printf("5 again %08lx\n", hr); pump(300);
            printf("refs %lu %lu %lu %lu told %d\n", refs(a), refs(x), refs(c), refs(y), called); printf("goes %lu", IUnknown_Release((IUnknown *)y)); printf(" %lu", IUnknown_Release((IUnknown *)c)); printf(" %lu", IUnknown_Release((IUnknown *)x)); printf(" %lu told %d\n", IUnknown_Release((IUnknown *)a), called); }
        else if (k == 1) { fourth = &y; at = "12 no host"; hr = CALL(a, 12, told, 0x1234, 0); printf("12 no host %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 2) { fourth = &y; at = "12 no function"; hr = CALL(a, 12, 0, 0x1234, x); printf("12 no function %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 3) { at = "12 nowhere"; hr = CALL(a, 12, told, 0x1234, x); printf("12 nowhere %08lx\n", hr); }
        else if (k == 4) { fifth = &y; at = "12 the fifth"; hr = CALL(a, 12, told, 0x1234, x); printf("12 the fifth %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 5) { fifth = &y; at = "12 wide"; hr = CALL(a, 12, told, 0x1234, 0); fourth = x; hr = CALL(a, 12, told, 0x1234, 0); printf("12 wide %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 6) { fifth = &y; fourth = x; at = "12 wide first"; hr = CALL(a, 12, told, 0, 0x1234); printf("12 wide first %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 7) { P d = 0; fourth = &d; hr = CALL(a, 12, told, 0x1234, x); fourth = 0; printf("12 %08lx\n", hr); for (int i = 0; i < 12; i++) { WCHAR w[40]; swprintf(w, 40, L"KeainieNumber%d", i); hr = CALL(c, 5, w, 0, i); printf("5 with %d %08lx\n", i, hr); } hr = CALL(c, 5, L"KeainieWithTwo", x, 2); printf("5 with two %08lx\n", hr); }
    } else if (!strncmp(part, "told", 4)) { /* 2022 起排在第 13 格（以前是 12）：回叫、它的话、第 8 格来的、放哪儿 */
        P x = 0, y = (P)1, z = 0; int k = atoi(part + 4); a = one(); CALL(a, 8, label("S:(ML;;NW;;;LW)"), &x, 0); CALL(a, 3, &c, 0, 0);
        if (k == 0) { fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); fourth = 0; printf("13 %08lx %s refs one %lu two %lu three %lu\n", hr, y == (P)1 ? "left" : y ? "some" : "none", refs(a), refs(x), refs(c)); if (!y || y == (P)1) return 0; printf("four refs %lu\n", refs(y)); faces("four", y); printf("four is %s\n", y == a ? "one" : y == x ? "two" : y == c ? "three" : "its own"); pump(200);
            hr = CALL(c, 5, L"KeainieAsks1", 0, 2); printf("5 %08lx\n", hr); hr = CALL(c, 5, L"KeainieAsks1", 0, 2); printf("5 again %08lx\n", hr); pump(200); for (int i = 0; i < 12; i++) { WCHAR w[40]; swprintf(w, 40, L"KeainieNumber%d", i); hr = CALL(c, 5, w, 0, i); printf("5 with %d %08lx\n", i, hr); } hr = CALL(c, 5, L"", 0, 2); printf("5 empty %08lx\n", hr);
            hr = CALL(c, 5, L"KeainieWithTwo", x, 2); printf("5 with two %08lx\n", hr); printf("refs %lu %lu %lu %lu told %d\n", refs(a), refs(x), refs(c), refs(y), called); printf("goes %lu", IUnknown_Release((IUnknown *)y)); printf(" %lu", IUnknown_Release((IUnknown *)c)); printf(" %lu", IUnknown_Release((IUnknown *)x)); printf(" %lu told %d\n", IUnknown_Release((IUnknown *)a), called); pump(200); printf("told %d\n", called); }
        else if (k == 1) { fourth = &y; at = "13 no host"; hr = CALL(a, slot_end, told, 0x1234, 0); printf("13 no host %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 2) { fourth = &y; at = "13 no function"; hr = CALL(a, slot_end, 0, 0x1234, x); printf("13 no function %08lx %s\n", hr, y == (P)1 ? "left" : y ? "some" : "none"); }
        else if (k == 3) { at = "13 nowhere"; hr = CALL(a, slot_end, told, 0x1234, x); printf("13 nowhere %08lx\n", hr); }
        else if (k == 4) { P w = 0; fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); printf("13 %08lx\n", hr); fourth = &z; hr = CALL(a, slot_end, told, 0x1234, x); printf("13 again %08lx %s\n", hr, z == y ? "the same" : z ? "another" : "none"); CALL(a, 8, label("S:(ML;;NW;;;LW)"), &w, 0); z = 0; hr = CALL(a, slot_end, told, 0x5678, w); printf("13 another host %08lx %s\n", hr, z == y ? "the same" : z ? "another" : "none"); pump(200); printf("told %d\n", called); }
        else if (k == 5) { P d = 0; fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); fourth = 0; printf("5 %08lx\n", CALL(c, 5, L"KeainieAsks1", 0, 2)); printf("goes %lu\n", IUnknown_Release((IUnknown *)y)); printf("5 after %08lx\n", CALL(c, 5, L"KeainieAsks2", 0, 2)); at = "13 after"; z = 0; fourth = &z; hr = CALL(a, slot_end, told, 0x1234, x); printf("13 after %08lx %s\n", hr, z ? "some" : "none"); fourth = 0; printf("5 then %08lx\n", CALL(c, 5, L"KeainieAsks1", 0, 2)); }
        else if (k == 6) { P e = 0; fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); fourth = 0; printf("13 %08lx, three %08lx %s\n", hr, CALL(a, 3, &e, 0, 0), e == c ? "the same" : "another"); { P t[14]; memcpy(t, *(P **)a, sizeof t); for (int i = 0; i < 14; i++) for (int j = 0; j < i; j++) if (t[i] == t[j]) printf("%d is %d\n", i, j); } }
        else if (k == 7) { want32 = 1; fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); fourth = 0; hr = CALL(c, 5, L"KeainieAsks1", 0, 2); }
    } else if (!strncmp(part, "end", 3)) { /* 拿到的是一个 8 字节的号，登记名字时带上 */
        P x = 0; UINT64 y = 0x5555555555555555ull, z = 0; int k = atoi(part + 3); a = one(); CALL(a, 8, label("S:(ML;;NW;;;LW)"), &x, 0); CALL(a, 3, &c, 0, 0);
#ifdef __i386__
#define NAME(o, n, id, f) (fourth = (P)(f), hr = call(o, 5, (P)(n), (P)(DWORD)(id), (P)(DWORD)((id) >> 32)), fourth = 0, hr)
#else
#define NAME(o, n, id, f) call(o, 5, (P)(n), (P)(UINT64)(id), (P)(f))
#endif
        fourth = &y; hr = CALL(a, slot_end, told, 0x1234, x); fourth = &z; printf("13 %08lx %s high %x\n", hr, y == 0x5555555555555555ull ? "left" : y ? "some" : "none", (UINT)(y >> 44)); hr = CALL(a, slot_end, told, 0x1234, x); fourth = 0; printf("13 again %08lx %s\n", hr, z == y ? "the same" : z ? "another" : "none");
        if (k == 0) { printf("5 %08lx\n", NAME(c, L"KeainieAsks1", y, 2)); printf("5 again %08lx\n", NAME(c, L"KeainieAsks1", y, 2)); printf("5 another name %08lx\n", NAME(c, L"KeainieAsks2", y, 2)); printf("5 the name, another id %08lx\n", NAME(c, L"KeainieAsks1", z, 2)); printf("5 a wrong id %08lx\n", NAME(c, L"KeainieAsks3", y + 0x1000, 2)); printf("5 id 1 %08lx\n", NAME(c, L"KeainieAsks3", 1ull, 2)); printf("5 empty %08lx\n", NAME(c, L"", y, 2)); pump(300); printf("refs %lu %lu %lu told %d\n", refs(a), refs(x), refs(c), called);
            { P e = 0; CALL(a, 3, &e, 0, 0); printf("5 from another three %08lx\n", NAME(e, L"KeainieAsks1", z, 2)); printf("goes %lu\n", IUnknown_Release((IUnknown *)e)); } printf("goes %lu", IUnknown_Release((IUnknown *)c)); c = 0; CALL(a, 3, &c, 0, 0); printf("; 5 the name after %08lx\n", NAME(c, L"KeainieAsks1", z, 2)); printf("goes %lu", IUnknown_Release((IUnknown *)c)); printf(" %lu", IUnknown_Release((IUnknown *)x)); printf(" %lu told %d\n", IUnknown_Release((IUnknown *)a), called); pump(200); printf("told %d\n", called); }
        else if (k == 1) for (int i = 0; i < 12; i++) { WCHAR w[40]; swprintf(w, 40, L"KeainieNumber%d", i); fourth = &y; CALL(a, slot_end, told, 0x1234, x); fourth = 0; printf("5 with %d %08lx\n", i, NAME(c, w, y, i)); }
        else if (k == 2) { at = "5 no name"; printf("5 no name %08lx\n", NAME(c, (WCHAR *)0, y, 2)); }
        else if (k == 3) { fourth = &y; hr = CALL(a, slot_end, told, 0x1234, 0); fourth = 0; printf("13 no host %08lx\n", hr); printf("5 %08lx\n", NAME(c, L"KeainieAsks1", y, 2)); }
        else if (k == 4) { IUnknown_Release((IUnknown *)x); printf("5 with the host gone %08lx\n", NAME(c, L"KeainieAsks1", y, 2)); IUnknown_Release((IUnknown *)a); printf("5 with one gone %08lx\n", NAME(c, L"KeainieAsks2", y, 2)); pump(200); printf("told %d\n", called); }
    } else if (!strcmp(part, "apart")) { /* 另一条线程上的是不是同一个，名字是不是共用 */
        P x = 0; ev[0] = CreateEventA(0, 0, 0, 0); ev[1] = CreateEventA(0, 0, 0, 0); hr = make(&o1); call(o1, 3, &o3, 0, 0); call(o1, 8, 0, &x, 0); hr = enter(o1, told, 0, x, &y1); printf("in %08lx\n", hr); printf("the name %08lx\n", named(o3, L"KeainieAsks1", y1, 2)); { HANDLE t = CreateThread(0, 0, other, 0, 0, 0); pump(10); WaitForSingleObject(ev[0], 5000);
        printf("goes %lu\n", IUnknown_Release((IUnknown *)o1)); printf("5 without it %08lx\n", named(o3, L"KeainieAsks7", y1, 2)); at = "after"; a = 0; hr = make(&a); printf("made after %08lx refs %lu\n", hr, refs(a)); b = 0; hr = call(a, 3, &b, 0, 0); printf("3 after %08lx %s\n", hr, b == o3 ? "the same" : "another"); printf("the old three %08lx\n", named(o3, L"KeainieAsks7", y1, 2)); SetEvent(ev[1]); WaitForSingleObject(t, 5000); }
    } else if (!strcmp(part, "order")) { /* 几样都不对时先说哪一样 */
        UINT64 y = 0; P x = 0; hr = make(&a); call(a, 3, &c, 0, 0); enter(a, told, 0, 0, &y); printf("empty, bad flags %08lx\n", named(c, L"", 0, 9)); printf("bad flags, no id %08lx\n", named(c, L"KeainieAsks1", 0, 9)); printf("bad flags, no host %08lx\n", named(c, L"KeainieAsks1", y, 9)); call(a, 8, 0, &x, 0); enter(a, told, 0, x, &y); named(c, L"KeainieAsks1", y, 0); printf("taken, no id %08lx\n", named(c, L"KeainieAsks1", 0, 0)); enter(a, told, 0, 0, &y); printf("taken, no host %08lx\n", named(c, L"KeainieAsks1", y, 0)); printf("case %08lx\n", named(c, L"KEAINIEASKS1", y, 0)); enter(a, told, 0, x, &y); printf("case, a host %08lx\n", named(c, L"KEAINIEASKS1", y, 0));
        { WCHAR w[600]; for (int i = 0; i < 600; i++) w[i] = 'a'; for (int i = 32; i < 600; i = i * 2 - (i == 256)) { w[i] = 0; printf("%d long %08lx\n", i, named(c, w, y, 0)); w[i] = 'a'; } } IUnknown_Release((IUnknown *)a); printf("gone, empty %08lx\n", named(c, L"", y, 0)); printf("gone, bad flags %08lx\n", named(c, L"KeainieAsks9", y, 9));
    } else if (!strncmp(part, "slot", 4)) { /* slot<对象><格>：空参数叫一下，只为 32 位的参数个数 */
        int w = part[4] - '0', s = atoi(part + 5); want32 = 1; a = one(); if (w == 2) CALL(a, 8, label("S:(ML;;NW;;;LW)"), &b, 0); else if (w == 3) CALL(a, 3, &b, 0, 0); else b = a; printf("of %d\n", w); at = part; hr = CALL(b, s, 0, 0, 0); printf("%d.%d %08lx\n", w, s, hr);
    } else {
        HRESULT (WINAPI *get)(HSTRING, REFIID, P *) = (P)GetProcAddress(LoadLibraryA("combase.dll"), "RoGetActivationFactory"); HRESULT (WINAPI *str)(LPCWSTR, UINT32, HSTRING *) = (P)GetProcAddress(LoadLibraryA("combase.dll"), "WindowsCreateString");
        const WCHAR *k = !strncmp(part, "site", 4) ? L"Windows.UI.Internal.Input.InputSite" : L"Windows.UI.Internal.Input.ActivationConfigurationInputObject"; const GUID *g = !strncmp(part, "site", 4) ? &I_SITES : &I_CONFS; HSTRING s; struct mine m = {m_vt, 1, 0}; P f = 0;
        str(k, wcslen(k), &s); if (strstr(part, "list")) { hr = get(s, &IID_IInspectable, &f); printf("factory %08lx refs %lu\n", hr, refs(f)); if (f) { faces("factory", f); inspect("factory", f); } printf("done\n"); return 0; } hr = get(s, g, &f); printf("factory %08lx refs %lu\n", hr, refs(f)); if (!f) return 0; if (strstr(part, "take")) want32 = 1; if (strstr(part, "yes")) m.yes = 1;
        if (!strcmp(part, "site") || !strcmp(part, "conf")) { P t = 0; faces("factory", f); inspect("factory", f); hr = get(s, &I_FACTORY, &t); printf("plain %08lx\n", hr); if (t) { P o = 0; hr = CALL(t, 6, &o, 0, 0); printf("activate %08lx %s\n", hr, o ? "some" : "none"); } return 0; }
        if (strstr(part, "null")) { a = (P)1; at = "6 null"; hr = CALL(f, 6, 0, &a, 0); printf("6 null %08lx %s\n", hr, a == (P)1 ? "left" : a ? "some" : "none"); if (a && a != (P)1) { faces("made", a); inspect("made", a); } at = "6 nowhere"; hr = CALL(f, 6, &m, 0, 0); printf("6 nowhere %08lx mine %ld\n", hr, m.refs); return 0; }
        a = 0; at = "6 mine"; hr = CALL(f, 6, &m, &a, 0); printf("6 mine %08lx %s mine %ld\n", hr, a ? "some" : "none", m.refs); if (!a) return 0; faces("made", a); inspect("made", a); b = 0; hr = CALL(f, 6, &m, &b, 0); printf("6 again %08lx %s mine %ld\n", hr, a == b ? "the same" : b ? "another" : "none", m.refs);
        if (!strncmp(part, "conf", 4)) for (int i = 6; i < 10; i++) { BYTE x[8]; memset(x, 0xcc, 8); at = "conf"; if (i & 1) { hr = CALL(a, i, 1, 0, 0); printf("%d put 1 %08lx\n", i, hr); hr = CALL(a, i - 1, x, 0, 0); printf("%d get %08lx %02x%02x%02x%02x\n", i - 1, hr, x[0], x[1], x[2], x[3]); hr = CALL(a, i, 2, 0, 0); hr = CALL(a, i - 1, x, 0, 0); printf("%d put 2 get %02x%02x%02x%02x\n", i, x[0], x[1], x[2], x[3]); } else { hr = CALL(a, i, x, 0, 0); printf("%d get %08lx %02x%02x%02x%02x\n", i, hr, x[0], x[1], x[2], x[3]); } }
        printf("goes %lu mine %ld\n", IUnknown_Release((IUnknown *)a), m.refs);
    }
    printf("done\n"); return 0;
}
