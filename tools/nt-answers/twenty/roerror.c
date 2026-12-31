/* SPDX-License-Identifier: MIT
 * WinRT 的错误信息：RoOriginateError 这一族留下什么、怎么取回来、和老的 GetErrorInfo 怎么通。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

typedef struct RI RI; struct RI { const struct { HRESULT (WINAPI *qi)(RI *, REFIID, void **); ULONG (WINAPI *add)(RI *), (WINAPI *rel)(RI *); HRESULT (WINAPI *details)(RI *, BSTR *, HRESULT *, BSTR *, BSTR *), (WINAPI *reference)(RI *, BSTR *); } *v; };
typedef struct LE LE; struct LE { const struct { HRESULT (WINAPI *qi)(LE *, REFIID, void **); ULONG (WINAPI *add)(LE *), (WINAPI *rel)(LE *); HRESULT (WINAPI *exception)(LE *, IUnknown **), (WINAPI *previous)(LE *, LE **), (WINAPI *capture)(LE *, IUnknown *), (WINAPI *head)(LE *, LE **); } *v; };
static const struct { const char *name; GUID id; } known[] = {
    { "IUnknown", { 0, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } }, { "IErrorInfo", { 0x1cf2b120, 0x547d, 0x101b, { 0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19 } } }, { "ICreateErrorInfo", { 0x22f03340, 0x547d, 0x101b, { 0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19 } } },
    { "IRestrictedErrorInfo", { 0x82ba7092, 0x4c88, 0x427d, { 0xa7, 0xbc, 0x16, 0xdd, 0x93, 0xfe, 0xb6, 0x7e } } }, { "ILanguageExceptionErrorInfo", { 0x04a2dbf3, 0xdf83, 0x116c, { 0x09, 0x46, 0x08, 0x12, 0xab, 0xf6, 0xe0, 0x7d } } },
    { "ILanguageExceptionErrorInfo2", { 0x5746e5c4, 0x5b97, 0x424c, { 0xb6, 0x20, 0x28, 0x22, 0x91, 0x57, 0x34, 0xdd } } }, { "ISupportErrorInfo", { 0xdf0b3d60, 0x548f, 0x101b, { 0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19 } } },
    { "IAgileObject", { 0x94ea2b94, 0xe9cc, 0x49e0, { 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90 } } }, { "IMarshal", { 3, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } }, { "IInspectable", { 0xaf86e2e0, 0xb12d, 0x4c6a, { 0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90 } } },
};
static BOOL (WINAPI *originate)(HRESULT, HSTRING), (WINAPI *originateW)(HRESULT, UINT, const WCHAR *), (WINAPI *language)(HRESULT, HSTRING, IUnknown *), (WINAPI *transform)(HRESULT, HRESULT, HSTRING), (WINAPI *transformW)(HRESULT, HRESULT, UINT, const WCHAR *);
static HRESULT (WINAPI *get)(RI **), (WINAPI *set)(RI *), (WINAPI *capture)(HRESULT), (WINAPI *matching)(HRESULT, RI **), (WINAPI *setflags)(UINT32), (WINAPI *getflags)(UINT32 *);
static IUnknown *thing; static int raised; static DWORD raised_code, raised_params;
static LONG CALLBACK watch(EXCEPTION_POINTERS *e) { if ((e->ExceptionRecord->ExceptionCode & 0xffff0000) != 0x40080000) return EXCEPTION_CONTINUE_SEARCH; raised++; raised_code = e->ExceptionRecord->ExceptionCode; raised_params = e->ExceptionRecord->NumberParameters; return EXCEPTION_CONTINUE_EXECUTION; }
/* 系统对这个号怎么说，各家用字不同：只看是不是那一句 */
static HRESULT asked;
static BOOL systems(BSTR s) { WCHAR w[1024]; DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, asked, 0, w, 1024, NULL); return n ? !wcscmp(w, s) : asked == (HRESULT)0x8abcdef0 && wcslen(s) > 2; }
static const char *T(BSTR s) { static char out[4][64]; static int n; char *o = out[n++ & 3]; int i, len = s ? (int)SysStringLen(s) : 0; if (!s) return "null"; if (systems(s)) return "(the system's words)"; if (len > 40) { sprintf(o, "%.10ls... length %d", s, len); return o; } for (i = 0; i <= len; i++) o[i] = s[i] == '\r' ? '~' : s[i] == '\n' ? '/' : (char)s[i]; return o; }
static void show(const char *what, RI *r)
{
    BSTR d = NULL, rd = NULL, sid = NULL, ref = NULL; HRESULT e = 0, a, b; LE *l = NULL; IUnknown *u = NULL;
    if (!r) { printf("%s: nothing\n", what); return; }
    a = r->v->details(r, &d, &e, &rd, &sid); b = r->v->reference(r, &ref); asked = e; printf("%s: %08lx error %08lx \"%s\" \"%s\" sid %s, reference %08lx %s\n", what, (long)a, (long)e, T(d), T(rd), T(sid), (long)b, !ref ? "null" : ref[0] ? "some" : "empty");
    if (!r->v->qi(r, &known[4].id, (void **)&l)) { a = l->v->exception(l, &u); printf("  language exception %08lx %s\n", (long)a, !u ? "null" : u == thing ? "ours" : "another"); if (u) IUnknown_Release(u); l->v->rel(l); }
}
static void old(const char *what)
{
    IErrorInfo *i = NULL; BSTR d = NULL, s = NULL, h = NULL; GUID g = { 1 }; DWORD c = 7; HRESULT a, b, x, y, z, hr = GetErrorInfo(0, &i); asked = E_FAIL; if (!i) { printf("%s: old way %08lx, nothing\n", what, (long)hr); return; }
    a = IErrorInfo_GetDescription(i, &d); b = IErrorInfo_GetSource(i, &s); x = IErrorInfo_GetGUID(i, &g); y = IErrorInfo_GetHelpFile(i, &h); z = IErrorInfo_GetHelpContext(i, &c);
    printf("%s: old way %08lx, %08lx \"%s\", source %08lx \"%s\", guid %08lx %lx, help %08lx \"%s\" %08lx %lx\n", what, (long)hr, (long)a, T(d), (long)b, T(s), (long)x, g.Data1, (long)y, T(h), (long)z, c); IErrorInfo_Release(i);
}
static RI *take(const char *what) { RI *r = NULL; HRESULT hr = get(&r); printf("%s: get %08lx %d\n", what, (long)hr, r != NULL); show("  it", r); return r; }
static void drop(RI *r) { if (r) r->v->rel(r); }
static HSTRING H(const WCHAR *s) { HSTRING h = NULL; if (s) WindowsCreateString(s, wcslen(s), &h); return h; }
static DWORD WINAPI elsewhere(void *p) { RI *r; (void)p; r = take("other thread"); drop(r); return 0; }
#define DO(call) do { raised = 0; b = call; printf(#call " = %lx, raised %d", (long)b, raised); if (raised) printf(" %lx with %ld", raised_code, raised_params); printf("\n"); } while (0)

int main(void)
{
    HMODULE m = LoadLibraryA("combase.dll"); long b; RI *r, *s; UINT32 f = 99; HRESULT hr; int i, k; IErrorInfo *e; ICreateErrorInfo *c; WCHAR big[1200]; HANDLE t; HSTRING cls; IUnknown *u;
#define GET(v, n) v = (void *)GetProcAddress(m, n); if (!v) printf("no " n "\n")
    setvbuf(stdout, NULL, _IONBF, 0); GET(originate, "RoOriginateError"); GET(originateW, "RoOriginateErrorW"); GET(language, "RoOriginateLanguageException"); GET(transform, "RoTransformError"); GET(transformW, "RoTransformErrorW"); GET(get, "GetRestrictedErrorInfo"); GET(set, "SetRestrictedErrorInfo"); GET(capture, "RoCaptureErrorContext"); GET(matching, "RoGetMatchingRestrictedErrorInfo"); GET(setflags, "RoSetErrorReportingFlags"); GET(getflags, "RoGetErrorReportingFlags");
    AddVectoredExceptionHandler(1, watch);
    hr = getflags(&f); printf("flags before anything %08lx %x\n", (long)hr, f); drop(take("before RoInitialize")); DO(originate(E_FAIL, H(L"early"))); drop(take("early"));
    RoInitialize(RO_INIT_MULTITHREADED); cls = H(L"Windows.Foundation.PropertyValue"); RoGetActivationFactory(cls, &known[0].id, (void **)&thing);
    hr = getflags(&f); printf("flags %08lx %x\n", (long)hr, f);
    drop(take("empty")); old("empty"); DO(originate(E_FAIL, H(L"boom"))); r = take("boom"); for (k = 0; k < 10; k++) { u = NULL; if (r && !r->v->qi(r, &known[k].id, (void **)&u)) { printf("  has %s\n", known[k].name); IUnknown_Release(u); } }
    s = take("again"); drop(s); hr = set(r); printf("set %08lx\n", (long)hr); s = take("put back"); printf("same %d\n", r == s); drop(s); set(r); old("put back"); drop(take("after the old way")); drop(r); set(NULL);
    DO(originate(E_FAIL, H(L"boom"))); old("boom"); DO(originate(E_FAIL, H(L"one"))); DO(originate(E_INVALIDARG, H(L"two"))); drop(take("two in a row"));
    DO(originate(S_OK, H(L"fine"))); drop(take("fine")); DO(originate(S_FALSE, H(L"fine"))); DO(originate(E_FAIL, NULL)); drop(take("no message")); DO(originate(0x80040154, NULL)); drop(take("no message")); DO(originate(0x8abcdef0, NULL)); drop(take("unknown code, no message"));
    DO(originateW(E_FAIL, 0, L"text")); drop(take("W 0")); DO(originateW(E_FAIL, 2, L"text")); drop(take("W 2")); DO(originateW(E_FAIL, 9, L"text")); drop(take("W 9")); DO(originateW(E_FAIL, 0, NULL)); drop(take("W null")); DO(originateW(E_FAIL, 5, NULL)); drop(take("W 5 null"));
    for (i = 0; i < 1000; i++) { big[i] = 'a' + i % 26; } big[1000] = 0; DO(originateW(E_FAIL, 0, big)); drop(take("W long")); DO(originate(E_FAIL, H(big))); drop(take("long")); DO(originateW(E_FAIL, 1000, big)); drop(take("W 1000"));
    DO(language(E_FAIL, H(L"spoken"), thing)); drop(take("language")); DO(language(E_FAIL, NULL, thing)); drop(take("language, no message")); DO(language(S_OK, H(L"x"), thing)); DO(language(E_FAIL, H(L"x"), NULL)); drop(take("language, no exception"));
    if (transform) { DO(originate(E_FAIL, H(L"first"))); DO(transform(E_FAIL, E_INVALIDARG, H(L"second"))); drop(take("transformed")); DO(transform(E_FAIL, E_FAIL, H(L"same"))); drop(take("same")); DO(transform(S_OK, E_FAIL, H(L"from ok"))); drop(take("from ok")); DO(transform(E_FAIL, S_OK, H(L"to ok"))); drop(take("to ok")); DO(transform(S_OK, S_FALSE, H(L"both ok"))); DO(transform(E_FAIL, E_INVALIDARG, NULL)); drop(take("transform, no message")); DO(transformW(E_FAIL, E_INVALIDARG, 0, L"wide")); drop(take("transformed W")); }
    if (capture) { set(NULL); DO(capture(E_FAIL)); drop(take("captured")); DO(originate(E_FAIL, H(L"was"))); DO(capture(E_FAIL)); drop(take("captured the same")); DO(originate(E_FAIL, H(L"was"))); DO(capture(E_INVALIDARG)); drop(take("captured another")); DO(capture(S_OK)); drop(take("captured fine")); }
    if (matching) { RI *q = NULL; set(NULL); DO(matching(E_FAIL, &q)); show("matching nothing", q); drop(q); q = NULL; drop(take("after")); DO(originate(E_FAIL, H(L"was"))); DO(matching(E_FAIL, &q)); show("matching the same", q); drop(q); q = NULL; drop(take("after")); DO(originate(E_FAIL, H(L"was"))); DO(matching(E_INVALIDARG, &q)); show("matching another", q); drop(q); q = NULL; drop(take("after")); DO(matching(S_OK, &q)); show("matching fine", q); }
    /* 老的那一种放进去的，新的取不取得到 */
    CreateErrorInfo(&c); ICreateErrorInfo_SetDescription(c, (LPOLESTR)L"plain"); ICreateErrorInfo_QueryInterface(c, &known[1].id, (void **)&e); SetErrorInfo(0, e); drop(take("plain")); old("after plain"); SetErrorInfo(0, e); DO(originate(E_FAIL, H(L"over plain"))); drop(take("over plain")); if (matching) { RI *q = NULL; SetErrorInfo(0, e); DO(matching(E_FAIL, &q)); show("matching plain", q); drop(q); }
    if (capture) { SetErrorInfo(0, e); DO(capture(E_FAIL)); drop(take("captured plain")); } SetErrorInfo(0, NULL);
    DO(originate(E_FAIL, H(L"mine"))); t = CreateThread(NULL, 0, elsewhere, NULL, 0, NULL); WaitForSingleObject(t, 3000); drop(take("this thread"));
    for (i = 0; i < 9; i++) { static const UINT32 fl[] = { 0, 1, 2, 4, 8, 16, 3, 5, 9 }; hr = setflags(fl[i]); f = 99; getflags(&f); printf("flags %x: %08lx now %x\n", fl[i], (long)hr, f); DO(originate(E_FAIL, H(L"flagged"))); drop(take("flagged")); old("flagged"); }
    setflags(1); hr = getflags(NULL); printf("no room for flags %08lx\n", (long)hr);
    return 0;
}
