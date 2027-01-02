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
static void langs(void)
{
    static const WCHAR *const ask[] = { L"en-US", L"EN-us", L"en", L"en-GB", L"xx-XX", L"not a language", L"", 0 }; IEnumString *e = 0; HRESULT hr; BOOL b; int i, at, n; LPWSTR s;
    hr = f->get_SupportedLanguages(&e); n = e ? list(e, L"en-US", &at) : 0; printf("languages %08lx some %d en-US there %d\n", hr, n > 0, at >= 0); if (e) e->Release();
    hr = f->get_SupportedLanguages(0); printf("nowhere %08lx\n", hr);
    for (i = 0; i < 8; i++) { ISpellChecker *k = (ISpellChecker *)0x1; b = 7; hr = f->IsSupported(ask[i], &b); printf("%ls: supported %08lx %d", ask[i] ? ask[i] : L"(null)", hr, b); hr = f->CreateSpellChecker(ask[i], &k); printf(" create %08lx %d\n", hr, k != 0 && k != (void *)0x1); if (!hr) { s = 0; k->get_LanguageTag(&s); printf("  tag %ls\n", s); CoTaskMemFree(s); k->Release(); } }
    s = 0; hr = c->get_LanguageTag(&s); printf("tag %08lx %ls\n", hr, s); s = 0; hr = c->get_Id(&s); printf("id %08lx %d\n", hr, s && *s); s = 0; hr = c->get_LocalizedName(&s); printf("name %08lx %d\n", hr, s && *s);
    ISpellChecker *again = 0; f->CreateSpellChecker(L"en-US", &again); printf("the same one again %d\n", again == c);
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
static void text(void)
{
    static const WCHAR *const t[] = { L"Hello world", L"Hello wrld", L"The qick brown fxo jumps", L"", 0, L"the the cat", L"The cat sat on the The mat", L"helo\r\nwrold\tqwzx", L"See http://www.exmaple.cmo/wrld now", L"Mail user@exmaple.cmo now", L"C:\\Usres\\wrld.txt", L"XQZW QWZX", L"Abc123x 4th 12qz", L"don't wouldnt can't", L"wrld-wide well-knwon", L"a b c x", L"\"wrld\" (wrld) wrld.", L"colour", L"iPhne iPhone", L"Monday monday paris Paris", L"naive na\xefve caf\xe9", L"wrld", L"  wrld  ", L"#wrld @wrld", L"wrld_wide wrldWide" };
    check(t, sizeof(t) / sizeof(t[0]));
}
static void suggest(void)
{
    static const struct { const WCHAR *w, *want; } t[] = { { L"wrld", L"world" }, { L"recieve", L"receive" }, { L"teh", L"the" }, { L"world", L"world" }, { L"qwzxqwzxqwzx", 0 }, { L"", 0 }, { 0, 0 }, { L"hello wrld", 0 }, { L"Wrld", L"World" } };
    for (int i = 0; i < 9; i++) { IEnumString *e = 0; int at = -1, n = 0; HRESULT hr = c->Suggest(t[i].w, &e); if (e) { n = list(e, t[i].want, &at); e->Release(); } printf("%d: %08lx given %d some %d wanted one there %d\n", i, hr, e != 0, n > 0, at >= 0); }
}
static void own(void)
{
    static const WCHAR *const one[] = { L"Hello qwzxa world", L"Hello qwzxb world", L"Hello Qwzxa QWZXA world", L"Hello qwzxc world", L"Hello Qwzxc world" }; HRESULT hr; ISpellChecker2 *c2 = 0; ISpellChecker *d = 0; IEnumSpellingError *e = 0;
    hr = c->Add(L"qwzxa"); printf("add %08lx\n", hr); hr = c->Ignore(L"qwzxb"); printf("ignore %08lx\n", hr); hr = c->AutoCorrect(L"qwzxc", L"quite"); printf("replace %08lx\n", hr); check(one, 5);
    hr = c->Add(0); printf("add nothing %08lx\n", hr); hr = c->Add(L""); printf("add empty %08lx\n", hr); hr = c->Add(L"two words"); printf("add two %08lx\n", hr); hr = c->Ignore(L""); printf("ignore empty %08lx\n", hr); hr = c->Ignore(0); printf("ignore nothing %08lx\n", hr); hr = c->AutoCorrect(L"", L"x"); printf("replace empty %08lx\n", hr); hr = c->AutoCorrect(L"qwzxd", 0); printf("replace with nothing %08lx\n", hr); hr = c->AutoCorrect(L"qwzxd", L""); printf("replace with empty %08lx\n", hr); hr = c->AutoCorrect(L"qwzxd", L"qwzxd"); printf("replace with itself %08lx\n", hr);
    f->CreateSpellChecker(L"en-US", &d); printf("another\n"); if (d) { hr = d->Check(L"qwzxa qwzxb qwzxc", &e); show("check", hr, e); d->Release(); }
    hr = c->QueryInterface(__uuidof(ISpellChecker2), (void **)&c2); printf("second face %08lx\n", hr); if (c2) { hr = c2->Remove(L"qwzxa"); printf("remove %08lx\n", hr); hr = c2->Remove(L"qwzxa"); printf("again %08lx\n", hr); hr = c2->Remove(L"never"); printf("never there %08lx\n", hr); hr = c2->Remove(0); printf("nothing %08lx\n", hr); c2->Release(); }
}
static void option(void)
{
    IEnumString *e = 0; HRESULT hr = c->get_OptionIds(&e); BYTE v = 9; IOptionDescription *o = 0; int n = e ? list(e, 0, 0) : 0; printf("options %08lx some %d\n", hr, n > 0); if (e) e->Release();
    hr = c->GetOptionValue(L"nothing of the kind", &v); printf("value %08lx %d\n", hr, v); hr = c->GetOptionValue(0, &v); printf("no name %08lx\n", hr); hr = c->GetOptionDescription(L"nothing of the kind", &o); printf("about %08lx %d\n", hr, o != 0);
    IUserDictionariesRegistrar *r = 0; hr = f->QueryInterface(__uuidof(IUserDictionariesRegistrar), (void **)&r); printf("dictionaries %08lx\n", hr); if (r) { hr = r->RegisterUserDictionary(L"C:\\not here.dic", L"en-US"); printf("not here %08lx\n", hr); hr = r->UnregisterUserDictionary(L"C:\\not here.dic", L"en-US"); printf("not known %08lx\n", hr); r->Release(); }
    IMarshal *m = 0; IAgileObject *g = 0; hr = c->QueryInterface(IID_IMarshal, (void **)&m); printf("marshal %08lx\n", hr); hr = c->QueryInterface(IID_IAgileObject, (void **)&g); printf("agile %08lx\n", hr);
}
struct Heard { const void *const *table; LONG n, told; };
static HRESULT STDMETHODCALLTYPE heard_face(Heard *h, REFIID r, void **o) { if (!memcmp(&r, &IID_IUnknown, 16) || !memcmp(&r, &__uuidof(ISpellCheckerChangedEventHandler), 16)) { *o = h; h->n++; return S_OK; } *o = 0; return E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE heard_more(Heard *h) { return ++h->n; }
static ULONG STDMETHODCALLTYPE heard_less(Heard *h) { return --h->n; }
static HRESULT STDMETHODCALLTYPE heard_told(Heard *h, ISpellChecker *) { h->told++; return S_OK; }
static const void *const heard_table[] = { (void *)heard_face, (void *)heard_more, (void *)heard_less, (void *)heard_told };
static void wait(DWORD most, LONG *told, LONG until) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < most && *told < until) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); } }
static void heard(void)
{
    static Heard h = { heard_table, 1, 0 }; DWORD k = 0; HRESULT hr; hr = c->add_SpellCheckerChanged((ISpellCheckerChangedEventHandler *)&h, &k); printf("listen %08lx some %d held %d\n", hr, k != 0, h.n > 1); c->Ignore(L"qwzxe"); wait(1500, &h.told, 1); printf("told of a word ignored %d\n", h.told > 0); h.told = 0; c->Add(L"qwzxf"); wait(3000, &h.told, 1); printf("told of a word added %d\n", h.told > 0);
    hr = c->remove_SpellCheckerChanged(k); printf("stop %08lx held %d\n", hr, h.n > 1); hr = c->remove_SpellCheckerChanged(k); printf("again %08lx\n", hr); hr = c->add_SpellCheckerChanged(0, &k); printf("nobody %08lx\n", hr); ISpellChecker2 *c2 = 0; if (!c->QueryInterface(__uuidof(ISpellChecker2), (void **)&c2)) c2->Remove(L"qwzxf");
}
int main(int argc, char **argv)
{
    const char *s = argc > 1 ? argv[1] : "langs"; if (!begin()) { if (!strcmp(s, "langs")) langs(); else if (!strcmp(s, "text")) text(); else if (!strcmp(s, "suggest")) suggest(); else if (!strcmp(s, "own")) own(); else if (!strcmp(s, "option")) option(); else if (!strcmp(s, "heard")) heard(); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
