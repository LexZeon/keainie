// SPDX-License-Identifier: LGPL-2.1-or-later
/* 登记项里的符号链接：跟不跟过去，名字答哪个，指着没有的、指着自己的、绕圈的、一串多长还跟，删的是哪一把，目标怎么写才认。库：-ladvapi32
 * 依据的文档：「ZwCreateKey」的 REG_OPTION_CREATE_LINK、「OBJECT_ATTRIBUTES」的 OBJ_OPENLINK、「Registry Value Types」的 REG_LINK。
 * 只动 HKCU\Software\KeainieLink，问完删掉。每行 Link/<题名> 答案。 */
#include <windows.h>
#include <winternl.h>
#include <stdarg.h>
#include <stdio.h>
#include <wchar.h>
#define OPENLINK 0x100
typedef NTSTATUS(NTAPI *Create)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG, UNICODE_STRING *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *Open)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *Set)(HANDLE, UNICODE_STRING *, ULONG, ULONG, const void *, ULONG);
typedef NTSTATUS(NTAPI *Ask)(HANDLE, int, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *One)(HANDLE);
typedef NTSTATUS(NTAPI *Unset)(HANDLE, UNICODE_STRING *);
static Create nt_create; static Open nt_open; static Set nt_set; static Ask nt_ask; static One nt_delete; static Unset nt_unset; static WCHAR home[400]; static size_t home_size;
static void say(const char *name, const char *form, ...) { va_list a; va_start(a, form); printf("Link/%s\t", name); vprintf(form, a); printf("\n"); fflush(stdout); va_end(a); }
static UNICODE_STRING text(const WCHAR *t) { UNICODE_STRING u = { (USHORT)(2 * wcslen(t)), (USHORT)(2 * wcslen(t)), (WCHAR *)t }; return u; }
/* 从 home 起的名字；以 \ 开头的照原样 */
static NTSTATUS make(const WCHAR *path, ULONG flags, ULONG options, HANDLE *key, ULONG *made) {
    WCHAR whole[600]; swprintf(whole, 600, L"%ls\\%ls", home, path); UNICODE_STRING u = text(whole); OBJECT_ATTRIBUTES a; InitializeObjectAttributes(&a, &u, OBJ_CASE_INSENSITIVE | flags, NULL, NULL); *key = NULL; *made = 9;
    return nt_create(key, KEY_ALL_ACCESS | (options & REG_OPTION_CREATE_LINK ? KEY_CREATE_LINK : 0), &a, 0, NULL, options, made);
}
static NTSTATUS open_at(HANDLE from, const WCHAR *path, ULONG flags, HANDLE *key) {
    WCHAR whole[600]; if (from) wcscpy(whole, path); else swprintf(whole, 600, L"%ls%ls%ls", home, *path ? L"\\" : L"", path);
    UNICODE_STRING u = text(whole); OBJECT_ATTRIBUTES a; InitializeObjectAttributes(&a, &u, OBJ_CASE_INSENSITIVE | flags, from, NULL); *key = NULL; return nt_open(key, KEY_ALL_ACCESS, &a);
}
static const WCHAR *called(HANDLE key) {
    static struct { ULONG length; WCHAR name[590]; } info; ULONG size; if (!key || nt_ask(key, 3, &info, sizeof info, &size)) return L"-";
    info.name[info.length / 2] = 0; return _wcsnicmp(info.name, home, home_size) ? info.name : info.name + home_size;
}
static void where(const char *name, const WCHAR *path, ULONG flags) { HANDLE k; NTSTATUS s = open_at(NULL, path, flags, &k); say(name, "%08lx %ls", s, called(k)); if (k) NtClose(k); }
static NTSTATUS point(const WCHAR *link, const WCHAR *to, ULONG kind, int extra) {
    HANDLE k; ULONG made; NTSTATUS s = make(link, 0, REG_OPTION_CREATE_LINK, &k, &made); UNICODE_STRING v = text(L"SymbolicLinkValue"); WCHAR whole[600];
    if (s) return s; if (*to == L'\\') swprintf(whole, 600, L"%ls%ls", home, to); else wcscpy(whole, to);
    s = nt_set(k, &v, 0, kind, whole, (ULONG)(2 * wcslen(whole) + extra)); NtClose(k); return s;
}
int main(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); HKEY user; HANDLE k, r; ULONG made, i; NTSTATUS s; char name[60]; WCHAR n[60], to[60];
#define GET(f, t, n) f = (t)(void *)GetProcAddress(nt, n)
    GET(nt_create, Create, "NtCreateKey"); GET(nt_open, Open, "NtOpenKey"); GET(nt_set, Set, "NtSetValueKey"); GET(nt_ask, Ask, "NtQueryKey"); GET(nt_delete, One, "NtDeleteKey"); GET(nt_unset, Unset, "NtDeleteValueKey");
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieLink", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &user, NULL); home_size = 0; wcscpy(home, L"?"); wcscpy(home, called(user)); home_size = wcslen(home);
    make(L"real", 0, 0, &k, &made); NtClose(k); make(L"real\\in", 0, 0, &k, &made); NtClose(k);
    say("point", "%08lx", point(L"link", L"\\real", REG_LINK, 0));
    where("follow", L"link", 0); where("itself", L"link", OPENLINK); where("through", L"link\\in", 0); where("through_open_link", L"link\\in", OPENLINK);
    s = make(L"link\\new", 0, 0, &k, &made); say("make_through", "%08lx %lu %ls", s, made, called(k)); if (k) NtClose(k);
    s = make(L"link", 0, 0, &k, &made); say("make_again", "%08lx %lu %ls", s, made, called(k)); if (k) NtClose(k);
    s = make(L"link", 0, REG_OPTION_CREATE_LINK, &k, &made); say("make_link_again", "%08lx %lu %ls", s, made, called(k)); if (k) NtClose(k);
    /* 拿着链接自己往下开 */
    open_at(NULL, L"link", OPENLINK, &k); s = open_at(k, L"in", 0, &r); say("under_itself", "%08lx %ls", s, called(r)); if (r) NtClose(r);
    s = open_at(k, L"", 0, &r); say("empty_from_itself", "%08lx %ls", s, called(r)); if (r) NtClose(r);
    { HKEY sub; LONG e = RegCreateKeyExW((HKEY)k, L"child", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL); say("child_of_itself", "%ld", e); if (!e) RegCloseKey(sub); } NtClose(k);
    /* 指着没有的、自己、绕圈的 */
    point(L"missing", L"\\nowhere", REG_LINK, 0); where("missing", L"missing", 0); s = make(L"missing", 0, 0, &k, &made); say("make_missing", "%08lx %lu %ls", s, made, called(k)); if (k) NtClose(k);
    point(L"far", L"\\no\\where", REG_LINK, 0); s = make(L"far", 0, 0, &k, &made); say("make_far", "%08lx %lu %ls", s, made, called(k)); if (k) NtClose(k);
    point(L"self", L"\\self", REG_LINK, 0); where("self", L"self", 0); point(L"one", L"\\two", REG_LINK, 0); point(L"two", L"\\one", REG_LINK, 0); where("circle", L"one", 0);
    for (i = 0; i < 70; i++) { swprintf(n, 60, L"chain%lu", i); if (i) swprintf(to, 60, L"\\chain%lu", i - 1); else wcscpy(to, L"\\real"); point(n, to, REG_LINK, 0); }
    for (i = 0; i < 70; i++) { swprintf(n, 60, L"chain%lu", i); s = open_at(NULL, n, 0, &k); if (k) NtClose(k); if (s) break; } say("chain", "%lu %08lx", i, s);
    /* 目标怎么写 */
    say("kind_sz", "%08lx", point(L"sz", L"\\real", REG_SZ, 0)); where("kind_sz_open", L"sz", 0); say("with_nul", "%08lx", point(L"nul", L"\\real", REG_LINK, 2)); where("with_nul_open", L"nul", 0);
    say("relative", "%08lx", point(L"rel", L"real", REG_LINK, 0)); where("relative_open", L"rel", 0); say("odd", "%08lx", point(L"odd", L"\\real", REG_LINK, -1)); where("odd_open", L"odd", 0);
    point(L"slash", L"\\real\\", REG_LINK, 0); where("slash_open", L"slash", 0); point(L"machine", L"\\Registry\\Machine\\Software", REG_LINK, 0); where("double_path", L"machine", 0);
    { UNICODE_STRING v = text(L"other"); open_at(NULL, L"link", OPENLINK, &k); s = nt_set(k, &v, 0, REG_DWORD, &i, 4); say("other_value", "%08lx", s); v = text(L"other"); s = nt_set(k, &v, 0, REG_LINK, L"\\real", 10); say("other_link", "%08lx", s); v = text(L"SymbolicLinkValue"); s = nt_set(k, &v, 0, REG_DWORD, &i, 4); say("wrong_kind_again", "%08lx", s); NtClose(k); where("after_wrong", L"link", 0); }
    { UNICODE_STRING v = text(L"SymbolicLinkValue"); make(L"plain", 0, 0, &k, &made); WCHAR t[600]; swprintf(t, 600, L"%ls\\real", home); s = nt_set(k, &v, 0, REG_LINK, t, (ULONG)(2 * wcslen(t))); say("on_plain", "%08lx", s); NtClose(k); where("on_plain_open", L"plain", 0); }
    /* 列上一层看得到链接；删 */
    { WCHAR sub[100]; DWORD size, found = 0; for (i = 0; size = 100, !RegEnumKeyExW(user, i, sub, &size, 0, 0, 0, 0); i++) found += !wcscmp(sub, L"link"); say("listed", "%lu", found); }
    { HKEY sub; LONG e = RegOpenKeyExW(user, L"link", 0, KEY_READ, &sub); say("win32_open", "%ld %ls", e, e ? L"-" : called(sub)); if (!e) RegCloseKey(sub); e = RegOpenKeyExW(user, L"link", REG_OPTION_OPEN_LINK, KEY_READ, &sub); say("win32_itself", "%ld %ls", e, e ? L"-" : called(sub)); if (!e) RegCloseKey(sub); }
    make(L"victim", 0, 0, &k, &made); NtClose(k); point(L"to_victim", L"\\victim", REG_LINK, 0); say("win32_delete", "%ld", RegDeleteKeyW(user, L"to_victim")); where("deleted_target", L"victim", 0); where("deleted_link", L"to_victim", OPENLINK);
    open_at(NULL, L"to_victim", OPENLINK, &k); if (k) { say("delete_itself", "%08lx", nt_delete(k)); NtClose(k); } where("gone_link", L"to_victim", OPENLINK);
    { UNICODE_STRING v = text(L"SymbolicLinkValue"); open_at(NULL, L"link", OPENLINK, &k); say("unset", "%08lx", nt_unset(k, &v)); NtClose(k); where("unset_open", L"link", 0); where("unset_itself", L"link", OPENLINK); }
    /* 收拾：链接要拿自己的句柄删 */
    { static const WCHAR *const links[] = { L"link", L"missing", L"far", L"self", L"one", L"two", L"sz", L"nul", L"rel", L"odd", L"slash", L"machine", L"to_victim" }; for (i = 0; i < 13; i++) { if (!open_at(NULL, links[i], OPENLINK, &k)) { nt_delete(k); NtClose(k); } } }
    for (i = 0; i < 70; i++) { swprintf(n, 60, L"chain%lu", i); if (!open_at(NULL, n, OPENLINK, &k)) { nt_delete(k); NtClose(k); } } (void)name;
    say("cleanup", "%ld", RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\KeainieLink")); say("END", "ok"); return 0;
}
