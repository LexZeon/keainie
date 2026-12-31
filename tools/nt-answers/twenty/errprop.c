// SPDX-License-Identifier: MIT
// IsErrorPropagationEnabled、RoSetErrorReportingFlags、RoGetErrorReportingFlags 怎么互相管；带着语言异常的错误信息留不留得住。
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <oleauto.h>
typedef void *RTSTR;
static HMODULE m; static BOOL (WINAPI *on)(void); static HRESULT (WINAPI *setf)(UINT), (WINAPI *getf)(UINT *), (WINAPI *mk)(const WCHAR *, UINT, RTSTR *), (WINAPI *init)(UINT); static BOOL (WINAPI *lang)(HRESULT, RTSTR, IUnknown *), (WINAPI *plain)(HRESULT, RTSTR);
static HRESULT WINAPI qi(IUnknown *u, REFIID r, void **o) { *o = NULL; if (IsEqualGUID(r, &IID_IUnknown)) { *o = u; return S_OK; } return E_NOINTERFACE; }
static ULONG WINAPI ar(IUnknown *u) { return 2; }
static IUnknownVtbl vt = {qi, ar, ar}; static IUnknown thing = {&vt};
static const GUID langinfo = {0x04a2dbf3, 0xdf83, 0x116c, {0x09, 0x46, 0x08, 0x12, 0xab, 0xf6, 0xe0, 0x7d}};
static void say(const char *w) { UINT f = 77; HRESULT hr = getf(&f); printf("%s: on %d, flags %08lx %u\n", w, on(), hr, f); }
static void left(const char *w) { IErrorInfo *e = NULL; HRESULT hr = GetErrorInfo(0, &e); printf("  %s: left %08lx %s", w, hr, e ? "something" : "nothing"); if (e) { IUnknown *l = NULL; hr = IErrorInfo_QueryInterface(e, &langinfo, (void **)&l); printf(", language %08lx", hr); if (l) IUnknown_Release(l); IErrorInfo_Release(e); } printf("\n"); }
int main(void)
{
    void *s = NULL; UINT i; setvbuf(stdout, NULL, _IONBF, 0); m = LoadLibraryW(L"combase.dll");
#define G(f, n) f = (void *)GetProcAddress(m, n)
    G(on, "IsErrorPropagationEnabled"); G(setf, "RoSetErrorReportingFlags"); G(getf, "RoGetErrorReportingFlags"); G(mk, "WindowsCreateString"); G(init, "RoInitialize"); G(lang, "RoOriginateLanguageException"); G(plain, "RoOriginateError");
    if (!on) { printf("not there\n"); return 0; }
    say("before anything"); init(1); say("after RoInitialize"); mk(L"words", 5, &s);
    for (i = 0; i < 10; i++) { char n[32]; HRESULT hr = setf(i); sprintf(n, "set %u %08lx", i, hr); say(n); SetErrorInfo(0, NULL); printf("  plain %d\n", plain(E_FAIL, s)); left("plain"); printf("  language %d\n", lang(E_FAIL, s, &thing)); left("language"); }
    return 0;
}
