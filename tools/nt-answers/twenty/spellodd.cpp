/* SPDX-License-Identifier: MIT
 * The system's spell checker, as programs ask it: which languages, what is wrong with a text, what is suggested, words of
 * one's own.  Says which place is wrong and what is to be done, not the words the dictionary holds. */
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <spellcheck.h>
static ISpellCheckerFactory *f; static ISpellChecker *c;
static const GUID factory_id = {0x7ab36653,0x1796,0x484b,{0xbd,0xfa,0xe7,0x4f,0x1d,0xb7,0xc1,0xdc}};
/* What an earlier run of this left behind, and nothing else: a file goes only when every line in it is one of these made-up words. */
static void fresh(void)
{
    static const WCHAR *const ext[] = { L"dic", L"exc", L"acl" }; WCHAR p[MAX_PATH], q[MAX_PATH], t[1024]; if (!GetEnvironmentVariableW(L"APPDATA", p, MAX_PATH)) return;
    for (int i = 0; i < 3; i++)
    {
        wsprintfW(q, L"%ls\\Microsoft\\Spelling\\en-US\\default.%ls", p, ext[i]); HANDLE h = CreateFileW(q, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) continue;
        DWORD n = 0; BOOL ours = ReadFile(h, t, sizeof(t) - sizeof(WCHAR), &n, 0); CloseHandle(h); n /= sizeof(WCHAR); t[n] = 0; WCHAR *s = t; if (*s == 0xfeff) s++;
        int made = 0;
        while (ours && *s)
        {
            WCHAR *e = s; while (*e && *e != '\r' && *e != '\n') e++; BOOL more = *e != 0; *e = 0;
            if (!wcsncmp(s, L"zqwv", 4) || !wcsncmp(s, L"qwzx", 4) || !lstrcmpW(s, L"two words")) made++; else ours = !*s || !lstrcmpW(s, L"never");
            s = more ? e + 1 : e;
        }
        if (ours && made) DeleteFileW(q);
    }
}
static HRESULT begin(void)
{
    fresh();
    HRESULT hr = CoInitializeEx(0, COINIT_APARTMENTTHREADED); hr = CoCreateInstance(factory_id, 0, CLSCTX_ALL, __uuidof(ISpellCheckerFactory), (void **)&f);
    printf("factory %08lx\n", hr); if (hr) return hr; hr = f->CreateSpellChecker(L"en-US", &c); printf("checker %08lx\n", hr); return hr;
}
static int list(IEnumString *e, const WCHAR *want, int *found)
{
    LPOLESTR s; ULONG g; int n = 0; if (found) *found = -1; while (e->Next(1, &s, &g) == S_OK) { if (want && !lstrcmpW(s, want) && found && *found < 0) *found = n; n++; CoTaskMemFree(s); } return n;
}
static void show(const char *how, HRESULT hr, IEnumSpellingError *e)
{
    ISpellingError *x; printf("  %s %08lx", how, hr); if (hr) { printf("\n"); return; }
    for (int i = 0; i < 12; i++) { ULONG a = 9, n = 9; CORRECTIVE_ACTION w = (CORRECTIVE_ACTION)9; LPWSTR r = 0; x = 0; HRESULT h = e->Next(&x); if (h || !x) { printf(" end %08lx %d\n", h, x != 0); break; } x->get_StartIndex(&a); x->get_Length(&n); x->get_CorrectiveAction(&w); h = x->get_Replacement(&r); printf(" %lu+%lu do %d with %08lx %ls;", a, n, w, h, r ? r : L"(null)"); CoTaskMemFree(r); x->Release(); }
    e->Release();
}
static void check(const WCHAR *const *t, int n)
{
    for (int i = 0; i < n; i++) { IEnumSpellingError *e = 0; HRESULT hr; printf("%d\n", i); hr = c->Check(t[i], &e); show("check", hr, e); e = 0; hr = c->ComprehensiveCheck(t[i], &e); show("whole", hr, e); }
}
static void odd(void)
{
    static const WCHAR *const t[] = { L"the\r\nthe cat", L"the, the cat", L"the. The cat", L"the - the cat", L"the  the cat", L"had had it", L"the the the cat", L"wrld wrld", L"very very good", L"2 2 x x", L"the\tthe", L"THE the cat", L"bye bye", L"(the the)", L"the \"the\" cat", L"www.exmaple.cmo", L"exmaple.cmo", L"exmaple.txt wrld.txt", L"/usr/lcoal/bni", L"\\\\srver\\shrae\\x", L"~/wrld", L"wrld/helo", L"wrld,helo", L"wrld.helo", L"wrld's", L"cat's dogs' wrlds'", L"wrld\x2019s don\x2019t", L"HTTP NASA wRLD WRld", L"WRLD Wrld", L"Mr. Smth etc. eg. i.e.", L"1st 2nd 22th 3.14 $5wrld", L"\x4f60\x597d wrld \x4e16\x754c", L"\x043f\x0440\x0438\x0432\x0435\x0442 wrld", L"Stra\xdf" L"e sch\xf6n", L"wrld\x00a0helo", L"wr\xadld", L"wrld\xd83d\xde00helo", L"helloworld", L"alot", L"its it's", L"could of", L"english German", L"i am I", L"an cat", L"<wrld> &amp; {helo}", L"wrldhttp://x.y helo", L"ftp:wrld mailto:wrld", L"wrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrldwrld", L"re-wrld co-operate pre-exsting", L"rock'n'roll 'wrld'", L"a1 wrld1 1wrld wr1ld" };
    check(t, sizeof(t) / sizeof(t[0]));
}
static void files(void)
{
    WCHAR p[MAX_PATH], q[MAX_PATH]; static const WCHAR *const ext[] = { L"dic", L"exc", L"acl" }, *const one[] = { L"Hello zqwva zqwvb zqwvc" }; GetEnvironmentVariableW(L"APPDATA", p, MAX_PATH); BYTE b[4096];
    HRESULT hr = c->Add(L"zqwva"); printf("add %08lx\n", hr); hr = c->AutoCorrect(L"zqwvb", L"quite"); printf("pair %08lx\n", hr); ISpellChecker2 *c2 = 0; c->QueryInterface(__uuidof(ISpellChecker2), (void **)&c2); hr = c2->Remove(L"zqwva"); printf("remove %08lx\n", hr); check(one, 1); c->Ignore(L"zqwvc"); Sleep(1500); check(one, 1);
    for (int i = 0; i < 3; i++) { wsprintfW(q, L"%ls\\Microsoft\\Spelling\\en-US\\default.%ls", p, ext[i]); HANDLE h = CreateFileW(q, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); DWORD n = 0; if (h != INVALID_HANDLE_VALUE) ReadFile(h, b, sizeof(b), &n, 0), CloseHandle(h); printf("default.%ls there %d:", ext[i], h != INVALID_HANDLE_VALUE); for (DWORD k = 0; k + 1 < n && k < 200; k += 2) { WCHAR w = *(WCHAR *)(b + k); if (w > 32 && w < 127) printf("%c", w); else printf("<%x>", w); } printf("\n"); }
}
int main(int argc, char **argv)
{
    const char *s = argc > 1 ? argv[1] : "odd"; if (!begin()) { if (!strcmp(s, "odd")) odd(); else files(); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
