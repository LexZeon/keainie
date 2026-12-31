/* SPDX-License-Identifier: MIT */
/* 界面要用哪几种语言：Get/Set Thread/Process/User/System PreferredUILanguages、Get/SetThreadUILanguage
 * （微软文档 MUI Functions）。看一条线程说了、整个进程说了以后，各种问法各答什么。 */
#include <windows.h>
#include <stdio.h>
typedef BOOL (WINAPI *get_fn)(DWORD, ULONG *, WCHAR *, ULONG *);
static void get(const char *what, get_fn f, DWORD flags)
{
    WCHAR b[256]; ULONG n = 77, size = 256, i, e; BOOL ok; memset(b, 0xcc, sizeof(b)); SetLastError(0xdead); ok = f(flags, &n, b, &size); e = GetLastError();
    printf("  %s %lx: %d", what, flags, ok); if (!ok) { printf(" error %lu, count %lu, size %lu\n", e, n, size); return; }
    printf(" left %lx, count %lu, size %lu:", e, n, size); for (i = 0; i < size; i++) if (b[i]) printf("%lc", b[i]); else printf("|"); printf("\n");
}
static void all(const char *what)
{
    static const DWORD t[] = {0, 4, 8, 0x18, 0x28, 0x38, 0x48, 0x58, 0x68, 0x78, 0x34, 0x44}; unsigned i; printf("%s\n", what); for (i = 0; i < 12; i++) get("thread", GetThreadPreferredUILanguages, t[i]); get("process", GetProcessPreferredUILanguages, 8); get("process", GetProcessPreferredUILanguages, 4); printf("  one of the thread %x\n", GetThreadUILanguage());
}
static void set(const char *what, BOOL thread, DWORD flags, const WCHAR *list)
{
    ULONG n = 77, e; BOOL ok; SetLastError(0xdead); ok = thread ? SetThreadPreferredUILanguages(flags, list, &n) : SetProcessPreferredUILanguages(flags, list, &n); e = GetLastError(); printf("set %s, %s, %lx: %d error %lx, count %lu\n", what, thread ? "thread" : "process", flags, ok, e, n);
    get("now", thread ? GetThreadPreferredUILanguages : GetProcessPreferredUILanguages, thread ? 0x48 : 8);
}
static DWORD CALLBACK other(void *p) { all("another thread"); return 0; }
static DWORD CALLBACK one(void *p) { LANGID l; printf("a thread that says one language\n"); l = SetThreadUILanguage(0x407); printf(" said 407: %x\n", l); get("thread", GetThreadPreferredUILanguages, 0x48); get("thread", GetThreadPreferredUILanguages, 0x38); l = SetThreadUILanguage(0x40c); printf(" said 40c: %x, now %x\n", l, GetThreadUILanguage()); get("thread", GetThreadPreferredUILanguages, 0x48); SetLastError(0xdead); l = SetThreadUILanguage(0x1234); printf(" said 1234: %x %lx, now %x\n", l, GetLastError(), GetThreadUILanguage()); get("thread", GetThreadPreferredUILanguages, 0x48); l = SetThreadUILanguage(0); printf(" said 0: %x, now %x\n", l, GetThreadUILanguage()); get("thread", GetThreadPreferredUILanguages, 0x48); return 0; }
int main(void)
{
    WCHAR b[64]; ULONG n, size; BOOL ok; HANDLE h; unsigned i; static const DWORD odd[] = {0xc, 1, 2, 0x80, 0x100, 0x200, 0x400, 0x108, 0x208};
    setvbuf(stdout, NULL, _IONBF, 0); all("nothing said");
    for (i = 0; i < 9; i++) get("odd flags", GetThreadPreferredUILanguages, odd[i]);
    for (i = 0; i < 3; i++) { static const DWORD f[] = {0, 8, 0x38}; get("user", GetUserPreferredUILanguages, f[i]); get("system", GetSystemPreferredUILanguages, f[i]); get("process", GetProcessPreferredUILanguages, f[i]); }
    get("system", GetSystemPreferredUILanguages, 0x408);
    n = 77; size = 0; SetLastError(0xdead); ok = GetThreadPreferredUILanguages(0x38, &n, NULL, &size); printf("size only: %d %lx, %lu, %lu\n", ok, GetLastError(), n, size); n = 77; size = 3; SetLastError(0xdead); b[0] = 'z'; ok = GetThreadPreferredUILanguages(0x38, &n, b, &size); printf("too small: %d %lu, %lu, %lu, %d\n", ok, GetLastError(), n, size, b[0]); n = 77; size = 9; SetLastError(0xdead); ok = GetThreadPreferredUILanguages(0x38, &n, NULL, &size); printf("a size and no room: %d %lu, %lu, %lu\n", ok, GetLastError(), n, size);
    set("two", FALSE, 8, L"fr-FR\0de-DE\0"); all("the process said french and german"); set("japanese", TRUE, 8, L"ja-JP\0"); all("the thread said japanese"); h = CreateThread(NULL, 0, other, NULL, 0, NULL); WaitForSingleObject(h, INFINITE);
    set("by number", TRUE, 4, L"0407\0" L"040c\0"); set("by number, short", TRUE, 4, L"407\0"); set("the same twice", TRUE, 8, L"fr-FR\0FR-fr\0"); set("a parent", TRUE, 8, L"en\0fr\0"); set("unknown", TRUE, 8, L"xx-YY\0"); set("one unknown of two", TRUE, 8, L"xx-YY\0de-DE\0"); set("nonsense", TRUE, 8, L"not a language at all\0"); set("nonsense by number", TRUE, 4, L"zzzz\0"); set("seven", TRUE, 8, L"fr-FR\0de-DE\0ja-JP\0ko-KR\0it-IT\0es-ES\0pt-BR\0"); set("small letters", TRUE, 8, L"zh-hans-cn\0ZH-cn\0"); set("no flags", TRUE, 0, L"de-DE\0"); set("both flags", TRUE, 0xc, L"de-DE\0"); set("other flags", TRUE, 0x18, L"de-DE\0"); set("console", TRUE, 0x100, NULL); set("console and a list", TRUE, 0x108, L"it-IT\0"); set("complex", TRUE, 0x200, NULL); set("filters off", TRUE, 1, NULL); set("empty", TRUE, 8, L"\0"); set("german again", TRUE, 8, L"de-DE\0"); set("nothing", TRUE, 8, NULL); set("german again", TRUE, 8, L"de-DE\0"); set("nothing, no flags", TRUE, 0, NULL);
    set("unknown", FALSE, 8, L"xx-YY\0"); set("empty", FALSE, 8, L"\0"); set("by number", FALSE, 4, L"0411\0"); set("no flags", FALSE, 0, L"de-DE\0"); set("nothing", FALSE, 8, NULL); set("two again", FALSE, 8, L"fr-FR\0de-DE\0"); set("nothing, no flags", FALSE, 0, NULL); ok = SetThreadPreferredUILanguages(8, L"de-DE\0", NULL); printf("no count wanted %d\n", ok);
    { static const WCHAR *const l[] = {L"zh-CN\0", L"zh-TW\0", L"es-MX\0", L"sr-Latn-RS\0", L"pt-PT\0", L"nb-NO\0", L"en-GB\0", L"zh-Hans\0", L"de-DE_phoneb\0", L"en-FR\0"}; for (i = 0; i < 10; i++) { set("parents", TRUE, 8, l[i]); get("thread", GetThreadPreferredUILanguages, 0x38); get("thread", GetThreadPreferredUILanguages, 0x34); printf("  one %x\n", GetThreadUILanguage()); } }
    h = CreateThread(NULL, 0, one, NULL, 0, NULL); WaitForSingleObject(h, INFINITE); printf("done\n"); return 0;
}
