// SPDX-License-Identifier: LGPL-2.1-or-later
/* HKEY_CLASSES_ROOT：HKCU\Software\Classes 盖在 HKLM\Software\Classes 上。两边都有的键读哪边、列出来什么次序、写到哪边、建在哪边、
 * 删的是哪边，拿着句柄往下开、监看、问真名，RegOpenUserClassesRoot、RegOverridePredefKey，和 WOW6432Node 叠在一起，COM 和文件关联用不用得到。
 * 同一份源码编 64 位、32 位各问一遍：答案在 hkcr/ 和 hkcr32/。库：-municode -ladvapi32 -lole32 -lshlwapi -luuid
 * 依据的文档：「HKEY_CLASSES_ROOT Key」「Merged View of HKEY_CLASSES_ROOT」「RegOpenUserClassesRoot」「RegOverridePredefKey」。
 * 只动名字里有 KeainieHkcr 的键，问完删掉。每行 Hkcr/<题名> 答案；LM:、CU: 是两边的 Classes。跟着机器走的放 info_。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <winsafer.h>
#include <objbase.h>
#include <shlwapi.h>
#include <stdarg.h>
#include <stdio.h>
#include <wchar.h>

#define W32 KEY_WOW64_32KEY
#define W64 KEY_WOW64_64KEY
#define ALL KEY_ALL_ACCESS
#define HKCR HKEY_CLASSES_ROOT
#define P L"KeainieHkcr"
#define G1 L"{4B656169-6E69-6548-6B63-720000000001}"
#define G2 L"{4B656169-6E69-6548-6B63-720000000002}"
#define G3 L"{4B656169-6E69-6548-6B63-720000000003}"
#define G4 L"{4B656169-6E69-6548-6B63-720000000004}"
static const WCHAR *prefix = L"Hkcr/";
static void say(const char *name, const char *form, ...) {
    va_list a; va_start(a, form); printf("%ls%s\t", prefix, name); vprintf(form, a); printf("\n"); fflush(stdout); va_end(a);
}
typedef NTSTATUS(NTAPI *Ask)(HANDLE, int, void *, ULONG, ULONG *);
static Ask ask;
static HKEY lm, cu; /* 两边的 Classes */
static WCHAR sid[200];

/* 这把键真名叫什么，前面写上句柄低两位的记号 */
static const char *called(HKEY key) {
    static char room[6][900]; static int turn; char *out = room[turn = (turn + 1) % 6]; ULONG size = 0; struct { ULONG length; WCHAR name[590]; } info; WCHAR own[300];
    if (!key) return "-";
    if ((INT_PTR)key < 0 || (ULONG_PTR)key >= 0x80000000u) { sprintf(out, "root%lx", (ULONG)(ULONG_PTR)key & 0xff); return out; }
    if (ask(key, 3, &info, sizeof info - 4, &size)) return "?";
    info.name[info.length / 2] = 0;
    static const WCHAR machine[] = L"\\REGISTRY\\MACHINE\\SOFTWARE\\Classes"; const WCHAR *rest = info.name; const char *side = "";
    swprintf(own, 300, L"\\REGISTRY\\USER\\%ls_Classes", sid);
    if (!_wcsnicmp(rest, machine, wcslen(machine))) { side = "LM:"; rest += wcslen(machine); }
    else if (!_wcsnicmp(rest, own, wcslen(own))) { side = "CU:"; rest += wcslen(own); }
    else if (!_wcsnicmp(rest, own, wcslen(own) - 8)) { side = "USER:"; rest += wcslen(own) - 8; }
    sprintf(out, "%d %s%ls", (int)((ULONG_PTR)key & 3), side, rest); return out;
}
/* 不是 ASCII 的写成 <十六进制> */
static const char *plainly(const WCHAR *text) {
    static char room[4][600]; static int turn; char *out = room[turn = (turn + 1) % 4]; size_t at = 0; for (; *text && at < 580; text++) at += sprintf(out + at, *text < 128 ? "%c" : "<%x>", *text); out[at] = 0; return out;
}
static HKEY make(HKEY from, const WCHAR *path, DWORD view) { HKEY k = NULL; return RegCreateKeyExW(from, path, 0, NULL, 0, ALL | view, NULL, &k, NULL) ? NULL : k; }
static void put(HKEY from, const WCHAR *path, const WCHAR *name, const WCHAR *data, DWORD view) {
    HKEY k = make(from, path, view); if (k) { RegSetValueExW(k, name, 0, REG_SZ, (const BYTE *)data, 2 * wcslen(data) + 2); RegCloseKey(k); }
}
static HKEY open(HKEY from, const WCHAR *path, DWORD access) { HKEY k = NULL; return RegOpenKeyExW(from, path, 0, access, &k) ? NULL : k; }
static const char *get(HKEY key, const WCHAR *name) {
    static char room[8][300]; static int turn; char *out = room[turn = (turn + 1) % 8]; WCHAR data[200] = L""; DWORD size = sizeof data - 2;
    LONG r = RegQueryValueExW(key, name, 0, NULL, (BYTE *)data, &size); if (r) sprintf(out, "%ld", r); else sprintf(out, "%ls", data); return out;
}
/* 值照列出来的次序：名字=内容 */
static const char *values(HKEY key) {
    static char room[4][3000]; static int turn; char *out = room[turn = (turn + 1) % 4]; size_t at = 0; *out = 0; LONG r;
    for (DWORD i = 0; i < 40; i++) {
        WCHAR n[200], d[200] = L""; DWORD ns = 200, ds = sizeof d - 2, kind; r = RegEnumValueW(key, i, n, &ns, 0, &kind, (BYTE *)d, &ds);
        if (r) { if (r != 259) at += sprintf(out + at, " !%ld", r); break; }
        at += sprintf(out + at, "%s%s=%ls", i ? " " : "", *n ? plainly(n) : "@", d);
    }
    return out;
}
/* 子键照列出来的次序；only 给了就只写名字里有它的 */
static const char *keys(HKEY key, const WCHAR *only) {
    static char room[4][6000]; static int turn; char *out = room[turn = (turn + 1) % 4]; size_t at = 0; *out = 0; LONG r;
    for (DWORD i = 0; i < 60000; i++) {
        WCHAR n[300]; DWORD ns = 300; r = RegEnumKeyExW(key, i, n, &ns, 0, 0, 0, 0);
        if (r) { if (r != 259) at += sprintf(out + at, " !%ld", r); break; }
        if (at < 5000 && (!only || StrStrIW(n, only))) at += sprintf(out + at, "%s%s", at ? " " : "", plainly(n));
    }
    return out;
}
static const char *counts(HKEY key) {
    static char room[4][200]; static int turn; char *out = room[turn = (turn + 1) % 4]; WCHAR c[50] = L""; DWORD cs = 50, a = 0, b = 0, d = 0, e = 0, f = 0, g = 0; FILETIME t;
    LONG r = RegQueryInfoKeyW(key, c, &cs, 0, &a, &b, &d, &e, &f, &g, NULL, &t); sprintf(out, "%ld keys=%lu/%lu/%lu values=%lu/%lu/%lu class=%ls", r, a, b, d, e, f, g, c); return out;
}
/* 两边各自有什么 */
static const char *sides(const WCHAR *path, const WCHAR *value) {
    static char room[4][400]; static int turn; char *out = room[turn = (turn + 1) % 4]; char part[2][100];
    for (int i = 0; i < 2; i++) { HKEY k = open(i ? cu : lm, path, KEY_READ | W64); strcpy(part[i], !k ? "none" : value ? get(k, value) : "key"); if (k) RegCloseKey(k); }
    sprintf(out, "LM=%s CU=%s", part[0], part[1]); return out;
}
static LONG set(HKEY key, const WCHAR *name, const WCHAR *data) { return RegSetValueExW(key, name, 0, REG_SZ, (const BYTE *)data, 2 * wcslen(data) + 2); }
static void where(const char *name, HKEY from, const WCHAR *path, DWORD access) {
    HKEY k = NULL; LONG r = RegOpenKeyExW(from, path, 0, access, &k); say(name, "%ld %s", r, called(r ? NULL : k)); if (!r) RegCloseKey(k);
}
static void made(const char *name, HKEY from, const WCHAR *path, DWORD access) {
    HKEY k = NULL; DWORD d = 9; LONG r = RegCreateKeyExW(from, path, 0, NULL, 0, access, NULL, &k, &d); say(name, "%ld %lu %s", r, r ? 0 : d, called(r ? NULL : k)); if (!r) RegCloseKey(k);
}
static void wipe(void) {
    static const WCHAR *const names[] = { P, P L".Both", P L".Lm", P L".Cu", P L".New", P L".New2", P L".Order", P L".Prog", P L".Gone", P L".Late", P L".Tree", P L".Copy", P L".Watch", P L".Case", L"." P, L"." P L"2", P L".Doc", P L".Deep",
        L"CLSID\\" G1, L"CLSID\\" G2, L"CLSID\\" G3, L"CLSID\\" G4, L"WOW6432Node\\CLSID\\" G1, L"WOW6432Node\\CLSID\\" G2, L"WOW6432Node\\CLSID\\" G3, L"WOW6432Node\\CLSID\\" G4 };
    for (int i = 0; i < 2; i++) { for (size_t n = 0; n < sizeof names / sizeof *names; n++) RegDeleteTreeW(i ? cu : lm, names[n]); RegDeleteValueW(i ? cu : lm, P); }
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\" P);
}
static int heard(HANDLE event) { return WaitForSingleObject(event, 300) == WAIT_OBJECT_0; }

static void reading(void) {
    HKEY k, s;
    /* 两边都有：值 @ a 两边都有，l 只在 LM，u 只在 CU；子键 x both 两边都有 */
    static const WCHAR *const lv[] = { L"m", L"b", L"", L"a", L"l" }, *const uv[] = { L"u", L"a", L"", L"n" };
    for (int i = 0; i < 5; i++) put(lm, P L".Both", lv[i], L"lm", 0);
    for (int i = 0; i < 4; i++) put(cu, P L".Both", uv[i], L"cu", 0);
    static const WCHAR *const lk[] = { L"z_l", L"both", L"b_l", L"KIND", L"a_longer_name_l" }, *const uk[] = { L"y_u", L"both", L"c_u", L"kind" };
    WCHAR path[200];
    for (int i = 0; i < 5; i++) { swprintf(path, 200, P L".Both\\%ls", lk[i]); put(lm, path, L"", L"lm", 0); }
    for (int i = 0; i < 4; i++) { swprintf(path, 200, P L".Both\\%ls", uk[i]); put(cu, path, L"", L"cu", 0); }
    put(lm, P L".Both\\both\\deep_l\\end", L"v", L"lm", 0); put(cu, P L".Both\\both\\deep_u\\end", L"v", L"cu", 0); put(lm, P L".Both\\both", L"l", L"lm", 0);
    put(lm, P L".Lm", L"", L"lm", 0); put(lm, P L".Lm\\in", L"", L"lm", 0); put(cu, P L".Cu", L"", L"cu", 0); put(cu, P L".Cu\\in", L"", L"cu", 0);
    k = open(HKCR, P L".Both", KEY_READ);
    say("both_name", "%s", called(k)); say("both_get", "@=%s a=%s l=%s u=%s none=%s", get(k, L""), get(k, L"a"), get(k, L"l"), get(k, L"u"), get(k, L"none"));
    say("both_values", "%s", values(k)); say("both_keys", "%s", keys(k, NULL)); say("both_counts", "%s", counts(k));
    { WCHAR n[100]; DWORD i, ns; char out[600]; size_t at = 0; static const DWORD order[] = { 5, 0, 7, 7, 2, 8, 6, 1, 3, 4 }; for (i = 0; i < 10; i++) { ns = 100; LONG r = RegEnumKeyExW(k, order[i], n, &ns, 0, 0, 0, 0); at += r ? sprintf(out + at, " %ld", r) : sprintf(out + at, " %ls", n); } say("both_keys_mixed", "%s", out); }
    { struct { ULONG a[60]; } raw; ULONG size = 0; NTSTATUS st = ask(k, 2, &raw, sizeof raw, &size); say("both_native_count", "%08lx keys=%lu values=%lu", st, raw.a[5], raw.a[8]); }
    /* 拿着它往下开 */
    where("below_l", k, L"b_l", KEY_READ); where("below_u", k, L"c_u", KEY_READ); where("below_both", k, L"both", KEY_READ); where("below_deep_l", k, L"both\\deep_l\\end", KEY_READ);
    where("below_deep_u", k, L"both\\deep_u\\end", KEY_READ); where("below_none", k, L"none", KEY_READ); where("below_self", k, L"", KEY_READ); where("below_self_null", k, NULL, KEY_READ);
    s = open(k, L"both", KEY_READ); say("below_both_keys", "%s", keys(s, NULL)); say("below_both_values", "%s", values(s)); say("below_both_get", "@=%s l=%s", get(s, L""), get(s, L"l"));
    where("below2_l", s, L"deep_l", KEY_READ); where("below2_u", s, L"deep_u", KEY_READ); RegCloseKey(s);
    s = open(k, L"b_l", KEY_READ); where("below_l_up", s, L"none", KEY_READ); RegCloseKey(s);
    /* 记号去掉、换掉 */
    HKEY bare = (HKEY)((ULONG_PTR)k & ~(ULONG_PTR)3);
    say("bare_keys", "%s", keys(bare, NULL)); say("bare_get", "l=%s", get(bare, L"l")); where("bare_below_l", bare, L"b_l", KEY_READ);
    { HANDLE d = NULL; DuplicateHandle(GetCurrentProcess(), k, GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS); say("dup_name", "%s", called(d)); say("dup_keys", "%s", keys(d, NULL)); CloseHandle(d); }
    say("close", "%ld", RegCloseKey(k)); say("closed", "%ld", RegCloseKey(k));
    k = open(HKCR, P L".Lm", KEY_READ); say("lm_name", "%s", called(k)); say("lm_keys", "%s", keys(k, NULL)); say("lm_counts", "%s", counts(k)); where("lm_below", k, L"in", KEY_READ); RegCloseKey(k);
    k = open(HKCR, P L".Cu", KEY_READ); say("cu_name", "%s", called(k)); say("cu_keys", "%s", keys(k, NULL)); say("cu_counts", "%s", counts(k)); where("cu_below", k, L"in", KEY_READ); RegCloseKey(k);
    /* 直接从两边开的算不算 */
    k = open(HKEY_CURRENT_USER, L"Software\\Classes\\" P L".Both", KEY_READ); say("direct_cu_name", "%s", called(k)); say("direct_cu_keys", "%s", keys(k, NULL)); say("direct_cu_get", "l=%s", get(k, L"l")); where("direct_cu_below_l", k, L"b_l", KEY_READ); RegCloseKey(k);
    k = open(HKEY_LOCAL_MACHINE, L"Software\\Classes\\" P L".Both", KEY_READ); say("direct_lm_name", "%s", called(k)); say("direct_lm_keys", "%s", keys(k, NULL)); say("direct_lm_get", "u=%s @=%s", get(k, L"u"), get(k, L"")); where("direct_lm_below_u", k, L"c_u", KEY_READ); RegCloseKey(k);
    k = open(HKEY_CURRENT_USER, L"Software\\Classes", KEY_READ); say("direct_cu_root_name", "%s", called(k)); where("direct_cu_root_below", k, P L".Lm", KEY_READ); where("direct_cu_root_both", k, P L".Both", KEY_READ); RegCloseKey(k);
    k = open(HKEY_LOCAL_MACHINE, L"Software\\Classes", KEY_READ); say("direct_lm_root_name", "%s", called(k)); where("direct_lm_root_below", k, P L".Cu", KEY_READ); RegCloseKey(k);
    k = open(HKEY_CURRENT_USER, L"Software", KEY_READ); where("direct_cu_software", k, L"Classes\\" P L".Lm", KEY_READ); RegCloseKey(k);
    { WCHAR own[300]; swprintf(own, 300, L"%ls_Classes\\" P L".Both", sid); k = open(HKEY_USERS, own, KEY_READ); say("direct_users_name", "%s", called(k)); say("direct_users_keys", "%s", keys(k, NULL)); RegCloseKey(k); }
    /* 根自己 */
    where("root_open", HKCR, L"", KEY_READ); where("root_open_null", HKCR, NULL, KEY_READ); where("root_open_64", HKCR, NULL, KEY_READ | W64); where("root_open_32", HKCR, NULL, KEY_READ | W32);
    where("root_slash", HKCR, L"\\" P L".Both", KEY_READ); where("root_slashes", HKCR, L"\\\\" P L".Both", KEY_READ); where("root_end_slash", HKCR, P L".Both\\", KEY_READ); where("root_none", HKCR, P L".None", KEY_READ);
    say("root_keys", "%s", keys(HKCR, P)); { DWORD all = 0, l = 0, u = 0; RegQueryInfoKeyW(HKCR, 0, 0, 0, &all, 0, 0, 0, 0, 0, 0, 0); RegQueryInfoKeyW(lm, 0, 0, 0, &l, 0, 0, 0, 0, 0, 0, 0); RegQueryInfoKeyW(cu, 0, 0, 0, &u, 0, 0, 0, 0, 0, 0, 0);
        DWORD twice = 0; WCHAR n[300]; DWORD ns; for (DWORD i = 0; ns = 300, !RegEnumKeyExW(cu, i, n, &ns, 0, 0, 0, 0); i++) { HKEY t = open(lm, n, KEY_READ); if (t) { twice++; RegCloseKey(t); } }
        say("info_root_counts", "all=%lu lm=%lu cu=%lu twice=%lu", all, l, u, twice); DWORD listed = 0; while (ns = 300, !RegEnumKeyExW(HKCR, listed, n, &ns, 0, 0, 0, 0)) listed++; say("root_counts", "union=%d listed=%d", all == l + u - twice, listed == all); }
    /* 一把键一把键地问 */
    { WCHAR d[100]; DWORD ds = sizeof d; LONG r = RegGetValueW(HKCR, P L".Both", L"l", RRF_RT_ANY, 0, d, &ds); say("getvalue_l", "%ld %ls", r, r ? L"" : d); ds = sizeof d; r = RegGetValueW(HKCR, P L".Both", L"u", RRF_RT_ANY, 0, d, &ds); say("getvalue_u", "%ld %ls", r, r ? L"" : d);
      LONG ls = sizeof d; r = RegQueryValueW(HKCR, P L".Both\\b_l", d, &ls); say("queryvalue_l", "%ld %ls", r, r ? L"" : d); ls = sizeof d; r = RegQueryValueW(HKCR, P L".Both", d, &ls); say("queryvalue_both", "%ld %ls", r, r ? L"" : d);
      char a[100]; DWORD as = sizeof a; HKEY ka; r = RegOpenKeyExA(HKCR, "KeainieHkcr.Both", 0, KEY_READ, &ka); say("ansi_open", "%ld %s", r, called(ka)); r = RegEnumKeyExA(ka, 1, a, &as, 0, 0, 0, 0); say("ansi_enum", "%ld %s", r, a); as = sizeof a; r = RegQueryValueExA(ka, "l", 0, 0, (BYTE *)a, &as); say("ansi_get", "%ld %s", r, r ? "" : a);
      as = sizeof a; r = RegEnumValueA(ka, 0, a, &as, 0, 0, 0, 0); say("ansi_enumvalue", "%ld %s", r, a); DWORD n1 = 0, n2 = 0; r = RegQueryInfoKeyA(ka, 0, 0, 0, &n1, 0, 0, &n2, 0, 0, 0, 0); say("ansi_counts", "%ld %lu %lu", r, n1, n2); RegCloseKey(ka); }
    /* 大小写不一样的两边都有：列哪个的写法 */
    put(lm, P L".Case\\ONE", L"", L"lm", 0); put(cu, P L".CASE\\one", L"", L"cu", 0); k = open(HKCR, P L".case", KEY_READ); say("case_name", "%s", called(k)); say("case_keys", "%s", keys(k, NULL)); RegCloseKey(k); say("case_root", "%s", keys(HKCR, P L".case"));
    /* 最后改的时间、类名是哪边的：两边先后各问一次 */
    for (int late = 0; late < 2; late++) { FILETIME l, u, m; char name[40]; put(late ? lm : cu, P L".Both", P, late ? L"1" : L"2", 0); Sleep(40); put(late ? cu : lm, P L".Both", P, late ? L"3" : L"4", 0);
        k = open(cu, P L".Both", KEY_READ); RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &u); RegCloseKey(k); k = open(lm, P L".Both", KEY_READ); RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &l); RegCloseKey(k);
        k = open(HKCR, P L".Both", KEY_READ); RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &m); RegCloseKey(k); sprintf(name, "both_time_%s_later", late ? "cu" : "lm"); say(name, "%s", !CompareFileTime(&m, &l) ? "LM" : !CompareFileTime(&m, &u) ? "CU" : "?"); }
    RegDeleteKeyValueW(lm, P L".Both", P); RegDeleteKeyValueW(cu, P L".Both", P);
}
static void access_open(void) {
    static const DWORD ways[] = { KEY_QUERY_VALUE, KEY_ENUMERATE_SUB_KEYS, KEY_SET_VALUE, KEY_READ, KEY_WRITE, ALL, MAXIMUM_ALLOWED, 0, KEY_NOTIFY, DELETE }; char name[60];
    for (int i = 0; i < 10; i++) { HKEY k = NULL; LONG r = RegOpenKeyExW(HKCR, P L".Both", 0, ways[i], &k); sprintf(name, "access_%d", i); say(name, "%ld %s get=%s count=%.6s set=%ld", r, called(k), get(k, L"a"), counts(k), set(k, L"t", L"x")); if (k) RegCloseKey(k); }
    RegDeleteKeyValueW(lm, P L".Both", L"t"); RegDeleteKeyValueW(cu, P L".Both", L"t");
}
static void writing(void) {
    HKEY k; LONG r;
    k = open(HKCR, P L".Both", ALL); r = set(k, L"w", L"1"); say("write_both", "%ld %s", r, sides(P L".Both", L"w")); r = set(k, L"l", L"2"); say("write_both_l", "%ld %s", r, sides(P L".Both", L"l")); say("write_both_values", "%s", values(k));
    r = RegDeleteValueW(k, L"l"); say("unset_both_l", "%ld %s now=%s", r, sides(P L".Both", L"l"), get(k, L"l")); r = RegDeleteValueW(k, L"l"); say("unset_both_l_again", "%ld %s now=%s", r, sides(P L".Both", L"l"), get(k, L"l"));
    r = RegDeleteValueW(k, L"m"); say("unset_both_m", "%ld %s", r, sides(P L".Both", L"m")); RegCloseKey(k);
    k = open(HKCR, P L".Lm", ALL); r = set(k, L"w", L"1"); say("write_lm", "%ld %s", r, sides(P L".Lm", L"w")); RegCloseKey(k);
    k = open(HKCR, P L".Cu", ALL); r = set(k, L"w", L"1"); say("write_cu", "%ld %s", r, sides(P L".Cu", L"w")); RegCloseKey(k);
    k = open(HKCR, P L".Both", KEY_READ); r = set(k, L"w", L"9"); say("write_read_only", "%ld %s", r, sides(P L".Both", L"w")); RegCloseKey(k);
    k = open(HKCR, P L".Lm", KEY_READ); r = set(k, L"w", L"9"); say("write_read_only_lm", "%ld %s", r, sides(P L".Lm", L"w")); RegCloseKey(k);
    r = RegSetKeyValueW(HKCR, P L".Both", L"sk", REG_SZ, L"1", 4); say("setkeyvalue_both", "%ld %s", r, sides(P L".Both", L"sk")); r = RegSetKeyValueW(HKCR, P L".New2\\in", L"sk", REG_SZ, L"1", 4); say("setkeyvalue_new", "%ld %s", r, sides(P L".New2\\in", L"sk"));
    r = RegSetValueW(HKCR, P L".Both\\b_l", REG_SZ, L"sv", 4); say("setvalue_l", "%ld %s", r, sides(P L".Both\\b_l", L"")); r = RegSetValueW(HKCR, P L".Both", REG_SZ, L"sv", 4); say("setvalue_both", "%ld %s", r, sides(P L".Both", L""));
    r = RegDeleteKeyValueW(HKCR, P L".Both", L"b"); say("deletekeyvalue_l", "%ld %s", r, sides(P L".Both", L"b"));
    r = set(HKCR, P, L"1"); say("write_root", "%ld %s now=%s", r, sides(L"", P), get(HKCR, P)); r = RegDeleteValueW(HKCR, P); say("unset_root", "%ld %s", r, sides(L"", P));
    /* 句柄开着的时候另一边才有、没了 */
    put(lm, P L".Late", L"", L"lm", 0); k = open(HKCR, P L".Late", ALL); put(cu, P L".Late", L"", L"cu", 0); put(cu, P L".Late\\in_u", L"", L"cu", 0);
    say("late_name", "%s", called(k)); say("late_get", "%s", get(k, L"")); say("late_keys", "%s", keys(k, NULL)); r = set(k, L"w", L"1"); say("late_write", "%ld %s", r, sides(P L".Late", L"w")); made("late_create", k, L"made", ALL); say("late_create_at", "%s", sides(P L".Late\\made", NULL)); RegCloseKey(k);
    k = open(HKCR, P L".Late", ALL); say("late_again", "%s %s", called(k), get(k, L"")); RegDeleteTreeW(cu, P L".Late"); say("late_gone_get", "%s", get(k, L"")); say("late_gone_keys", "%s", keys(k, NULL)); say("late_gone_counts", "%s", counts(k)); r = set(k, L"w2", L"1"); say("late_gone_write", "%ld %s", r, sides(P L".Late", L"w2")); where("late_gone_below", k, L"made", KEY_READ); RegCloseKey(k);
}
static void creating(void) {
    HKEY k; LONG r;
    made("create_new", HKCR, P L".New", ALL); say("create_new_at", "%s", sides(P L".New", NULL)); made("create_new_deep", HKCR, P L".New\\a\\b", ALL); say("create_new_deep_at", "%s", sides(P L".New\\a\\b", NULL));
    made("create_in_both", HKCR, P L".Both\\made", ALL); say("create_in_both_at", "%s", sides(P L".Both\\made", NULL)); made("create_in_cu", HKCR, P L".Cu\\made", ALL); say("create_in_cu_at", "%s", sides(P L".Cu\\made", NULL)); say("create_in_cu_parent", "%s", sides(P L".Cu", NULL));
    made("create_in_cu_deep", HKCR, P L".Cu\\made2\\deep", ALL); say("create_in_cu_deep_at", "%s", sides(P L".Cu\\made2\\deep", NULL)); made("create_in_lm", HKCR, P L".Lm\\made", ALL); say("create_in_lm_at", "%s", sides(P L".Lm\\made", NULL));
    made("create_have_both", HKCR, P L".Both", ALL); made("create_have_cu", HKCR, P L".Cu", ALL); made("create_have_lm", HKCR, P L".Lm", ALL); made("create_have_l_in_both", HKCR, P L".Both\\b_l", ALL); made("create_have_u_in_both", HKCR, P L".Both\\c_u", ALL);
    made("create_read", HKCR, P L".New2\\r", KEY_READ); made("create_root", HKCR, L"", ALL); made("create_root_null", HKCR, NULL, ALL); made("create_root_slash", HKCR, L"\\" P L".New2\\s", ALL);
    k = open(HKCR, P L".Both", ALL); made("create_from_both", k, L"made3", ALL); say("create_from_both_at", "%s", sides(P L".Both\\made3", NULL)); made("create_from_both_have_l", k, L"z_l", ALL); made("create_from_both_have_u", k, L"y_u", ALL); made("create_from_both_deep", k, L"c_u\\in", ALL); made("create_from_both_deep_new", k, L"m4\\in", ALL); made("create_from_both_self", k, L"", ALL); RegCloseKey(k);
    k = open(HKCR, P L".Cu", ALL); made("create_from_cu", k, L"made3", ALL); say("create_from_cu_at", "%s", sides(P L".Cu\\made3", NULL)); say("create_from_cu_keys", "%s", keys(k, NULL)); RegCloseKey(k);
    k = open(HKCR, P L".Lm", ALL); made("create_from_lm", k, L"made3", ALL); say("create_from_lm_at", "%s", sides(P L".Lm\\made3", NULL)); RegCloseKey(k);
    k = open(HKCR, P L".Both", KEY_READ); made("create_from_read_only", k, L"made5", ALL); say("create_from_read_only_at", "%s", sides(P L".Both\\made5", NULL)); RegCloseKey(k);
    { DWORD d = 9; r = RegCreateKeyExW(HKCR, P L".New\\vol", 0, L"cls", REG_OPTION_VOLATILE, ALL, NULL, &k, &d); say("create_volatile", "%ld %lu %s", r, d, called(k)); say("create_class", "%s", counts(k)); if (!r) RegCloseKey(k); k = NULL; r = RegCreateKeyW(HKCR, P L".New\\short", &k); say("create_short", "%ld %s", r, called(k)); if (k) RegCloseKey(k); }
}
static void deleting(void) {
    HKEY k; LONG r;
#define TWO(NAME) put(lm, P L".Gone\\" NAME, L"", L"lm", 0); put(cu, P L".Gone\\" NAME, L"", L"cu", 0)
    TWO(L"one"); r = RegDeleteKeyW(HKCR, P L".Gone\\one"); say("delete", "%ld %s", r, sides(P L".Gone\\one", L"")); where("delete_then", HKCR, P L".Gone\\one", KEY_READ); r = RegDeleteKeyW(HKCR, P L".Gone\\one"); say("delete_again", "%ld %s", r, sides(P L".Gone\\one", L"")); r = RegDeleteKeyW(HKCR, P L".Gone\\one"); say("delete_third", "%ld", r);
    TWO(L"two"); r = RegDeleteKeyExW(HKCR, P L".Gone\\two", 0, 0); say("delete_ex", "%ld %s", r, sides(P L".Gone\\two", L"")); TWO(L"three\\in"); r = RegDeleteKeyW(HKCR, P L".Gone\\three"); say("delete_full", "%ld %s", r, sides(P L".Gone\\three", NULL));
    put(lm, P L".Gone\\four\\in", L"", L"lm", 0); put(cu, P L".Gone\\four", L"", L"cu", 0); r = RegDeleteKeyW(HKCR, P L".Gone\\four"); say("delete_full_lm", "%ld %s", r, sides(P L".Gone\\four", NULL)); r = RegDeleteKeyW(HKCR, P L".Gone\\four"); say("delete_full_lm_again", "%ld %s", r, sides(P L".Gone\\four", NULL));
    put(lm, P L".Gone\\five", L"", L"lm", 0); put(cu, P L".Gone\\five\\in", L"", L"cu", 0); r = RegDeleteKeyW(HKCR, P L".Gone\\five"); say("delete_full_cu", "%ld %s", r, sides(P L".Gone\\five", NULL));
    TWO(L"six"); k = open(HKCR, P L".Gone", ALL); r = RegDeleteKeyW(k, L"six"); say("delete_from", "%ld %s", r, sides(P L".Gone\\six", L"")); say("delete_from_keys", "%s", keys(k, NULL)); r = RegDeleteKeyW(k, L"six"); say("delete_from_again", "%ld %s", r, sides(P L".Gone\\six", L"")); RegCloseKey(k);
    k = open(HKCR, P L".Gone\\six", ALL); if (k) RegCloseKey(k); TWO(L"seven"); k = open(HKCR, P L".Gone\\seven", ALL); r = RegDeleteKeyW(k, L""); say("delete_self", "%ld %s", r, sides(P L".Gone\\seven", L"")); say("delete_self_get", "%s", get(k, L"")); say("delete_self_keys", "%s", keys(k, NULL)); RegCloseKey(k);
    TWO(L"tree\\a\\b"); put(lm, P L".Gone\\tree\\only_l", L"", L"lm", 0); put(cu, P L".Gone\\tree\\only_u", L"", L"cu", 0); r = RegDeleteTreeW(HKCR, P L".Gone\\tree"); say("deletetree", "%ld %s", r, sides(P L".Gone\\tree", NULL)); k = open(HKCR, P L".Gone\\tree", KEY_READ); say("deletetree_left", "%s", k ? keys(k, NULL) : "-"); if (k) RegCloseKey(k);
    TWO(L"kids\\a"); put(lm, P L".Gone\\kids\\only_l", L"", L"lm", 0); put(cu, P L".Gone\\kids\\only_u", L"", L"cu", 0); k = open(HKCR, P L".Gone\\kids", ALL); r = RegDeleteTreeW(k, NULL); say("deletetree_null", "%ld %s left=%s", r, sides(P L".Gone\\kids", NULL), keys(k, NULL)); RegCloseKey(k);
    TWO(L"loop\\a"); TWO(L"loop\\b"); put(lm, P L".Gone\\loop\\c", L"", L"lm", 0); k = open(HKCR, P L".Gone\\loop", ALL); { char out[1200] = ""; size_t at = 0; WCHAR n[100]; DWORD ns; for (int i = 0; i < 10; i++) { ns = 100; r = RegEnumKeyExW(k, 0, n, &ns, 0, 0, 0, 0); if (r) { at += sprintf(out + at, " %ld", r); break; } at += sprintf(out + at, " %ls:%ld", n, RegDeleteKeyW(k, n)); } say("delete_loop", "%s", out); } RegCloseKey(k);
    r = RegDeleteKeyW(HKCR, L""); say("delete_root", "%ld", r); r = RegDeleteKeyW(HKCR, P L".None"); say("delete_none", "%ld", r); r = RegDeleteTreeW(HKCR, P L".None"); say("deletetree_none", "%ld", r);
    /* 抄、改名 */
    TWO(L"from\\a"); put(lm, P L".Gone\\from\\only_l", L"v", L"lm", 0); put(lm, P L".Gone\\from", L"l", L"lm", 0); k = make(lm, P L".Copy", 0); r = RegCopyTreeW(HKCR, P L".Gone\\from", k); say("copy", "%ld keys=%s values=%s", r, keys(k, NULL), values(k)); RegCloseKey(k);
    typedef LONG(WINAPI *Rename)(HKEY, const WCHAR *, const WCHAR *); Rename rename_key = (Rename)(void *)GetProcAddress(GetModuleHandleW(L"advapi32.dll"), "RegRenameKey"); TWO(L"named"); r = rename_key ? rename_key(HKCR, P L".Gone\\named", L"renamed") : -1; say("rename", "%ld old %s", r, sides(P L".Gone\\named", L"")); say("rename_new", "%s", sides(P L".Gone\\renamed", L""));
}
static void watching(void) {
    put(lm, P L".Watch", L"", L"lm", 0); put(cu, P L".Watch", L"", L"cu", 0); put(lm, P L".Watch\\l", L"", L"lm", 0); put(cu, P L".Watch\\u", L"", L"cu", 0); put(lm, P L".Deep\\in", L"", L"lm", 0); char name[60];
    HANDLE e = CreateEventW(NULL, FALSE, FALSE, NULL); static const WCHAR *const what[] = { P L".Watch", P L".Deep", NULL }; static const char *const called_[] = { "both", "lm", "root" };
    for (int w = 0; w < 3; w++) for (int side = 0; side < 2; side++) for (int tree = 0; tree < 2; tree++) {
        HKEY k = what[w] ? open(HKCR, what[w], KEY_READ) : HKCR, s = side ? cu : lm; LONG r = RegNotifyChangeKeyValue(k, tree, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); int value = -1, sub = -1; WCHAR in[200];
        if (!r) { swprintf(in, 200, L"%ls", what[w] ? what[w] : L""); HKEY at = open(s, in, ALL); if (at) { set(at, P, L"1"); value = heard(e); RegDeleteValueW(at, P); RegCloseKey(at); } else { at = make(s, in, 0); RegCloseKey(at); value = heard(e) + 10; } }
        if (what[w]) RegCloseKey(k); heard(e); k = what[w] ? open(HKCR, what[w], KEY_READ) : HKCR; if (!RegNotifyChangeKeyValue(k, tree, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, e, TRUE)) { swprintf(in, 200, L"%ls%ls" P L".New\\kid", what[w] ? what[w] : L"", what[w] ? L"\\" : L""); put(s, in, L"", L"1", 0); sub = heard(e); } if (what[w]) RegCloseKey(k); heard(e);
        swprintf(in, 200, L"%ls%ls" P L".New", what[w] ? what[w] : L"", what[w] ? L"\\" : L""); RegDeleteTreeW(s, in); if (w == 1 && side) RegDeleteTreeW(cu, P L".Deep"); sprintf(name, "notify_%s_%s_%s", called_[w], side ? "cu" : "lm", tree ? "tree" : "flat"); say(name, "%ld value=%d sub=%d", r, value, sub);
    }
    CloseHandle(e);
}
static void roots(void) {
    HKEY k = NULL, o, s; LONG r; HANDLE token; OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_IMPERSONATE, &token);
    r = RegOpenUserClassesRoot(token, 0, KEY_READ, &k); say("user_root", "%ld %s", r, called(k)); if (!r) { say("user_root_keys", "%s", keys(k, P)); where("user_root_lm", k, P L".Lm", KEY_READ); where("user_root_cu", k, P L".Cu", KEY_READ); where("user_root_both", k, P L".Both", KEY_READ); where("user_root_self", k, L"", KEY_READ);
        s = open(k, P L".Both", KEY_READ); say("user_root_both_keys", "%s", keys(s, NULL)); RegCloseKey(s); made("user_root_create", k, P L".New\\ur", ALL); RegCloseKey(k); }
    r = RegOpenUserClassesRoot(token, 0, ALL, &k); say("user_root_all", "%ld %s", r, called(k)); if (!r) { made("user_root_all_create", k, P L".New\\ur2", ALL); r = set(k, P, L"1"); say("user_root_set", "%ld %s", r, sides(L"", P)); RegDeleteValueW(k, P); RegCloseKey(k); } r = RegOpenUserClassesRoot(token, 1, KEY_READ, &k); say("user_root_options", "%ld", r); r = RegOpenUserClassesRoot(NULL, 0, KEY_READ, &k); say("user_root_no_token", "%ld", r); CloseHandle(token);
    r = RegOpenCurrentUser(KEY_READ, &k); say("current_user", "%ld %s", r, called(k)); if (!r) { where("current_user_classes", k, L"Software\\Classes\\" P L".Lm", KEY_READ); RegCloseKey(k); }
    /* 换掉 HKCR、HKCU */
    o = make(HKEY_CURRENT_USER, L"Software\\" P L"\\over", 0); put(o, P L".Both\\over", L"", L"over", 0); put(o, L"Software\\Classes\\" P L".Lm", L"", L"over", 0);
    r = RegOverridePredefKey(HKCR, o); say("override", "%ld", r); where("override_both", HKCR, P L".Both", KEY_READ); where("override_lm", HKCR, P L".Lm", KEY_READ); say("override_keys", "%s", keys(HKCR, NULL)); made("override_create", HKCR, P L".New\\o", ALL); s = open(HKCR, P L".Both", KEY_READ); say("override_below", "%s", s ? keys(s, NULL) : "-"); if (s) RegCloseKey(s);
    r = RegOverridePredefKey(HKCR, NULL); say("override_off", "%ld", r); where("override_off_both", HKCR, P L".Both", KEY_READ);
    r = RegOverridePredefKey(HKEY_CURRENT_USER, o); where("override_user_lm", HKCR, P L".Lm", KEY_READ); where("override_user_both", HKCR, P L".Both", KEY_READ); where("override_user_direct", HKEY_CURRENT_USER, L"Software\\Classes\\" P L".Lm", KEY_READ); r = RegOverridePredefKey(HKEY_CURRENT_USER, NULL); 
    r = RegOverridePredefKey(HKEY_LOCAL_MACHINE, o); where("override_machine_lm", HKCR, P L".Lm", KEY_READ); where("override_machine_both", HKCR, P L".Both\\b_l", KEY_READ); RegOverridePredefKey(HKEY_LOCAL_MACHINE, NULL); RegCloseKey(o);
    /* 拿别的合并的键换 HKCR */
    o = open(HKCR, P L".Both", ALL); r = RegOverridePredefKey(HKCR, o); say("override_merged", "%ld", r); say("override_merged_keys", "%s", keys(HKCR, NULL)); where("override_merged_l", HKCR, L"b_l", KEY_READ); RegOverridePredefKey(HKCR, NULL); RegCloseKey(o);
}
static void views(void) {
    /* G1 只有 CU 的 64 位，G2 只有 CU 的 32 位，G3 LM 两边各一份、CU 的 32 位一份，G4 只有 LM 的 32 位 */
    static const DWORD view[] = { 0, W32, W64, W32 | W64 }; static const WCHAR *const guid[] = { G1, G2, G3, G4 }; char name[60]; WCHAR path[200]; HKEY k; LONG r;
    put(cu, L"CLSID\\" G1, L"", L"cu64", W64); put(cu, L"CLSID\\" G2, L"", L"cu32", W32); put(cu, L"CLSID\\" G3, L"", L"cu32", W32); put(lm, L"CLSID\\" G3, L"", L"lm64", W64); put(lm, L"CLSID\\" G3, L"", L"lm32", W32); put(lm, L"CLSID\\" G4, L"", L"lm32", W32);
    for (int v = 0; v < 4; v++) {
        for (int g = 0; g < 4; g++) { swprintf(path, 200, L"CLSID\\%ls", guid[g]); sprintf(name, "clsid_%d_%d", g + 1, v); where(name, HKCR, path, KEY_READ | view[v]); swprintf(path, 200, L"WOW6432Node\\CLSID\\%ls", guid[g]); sprintf(name, "node_%d_%d", g + 1, v); where(name, HKCR, path, KEY_READ | view[v]); }
        sprintf(name, "clsid_root_%d", v); where(name, HKCR, L"CLSID", KEY_READ | view[v]); k = open(HKCR, L"CLSID", KEY_READ | view[v]); if (!k) continue; sprintf(name, "clsid_keys_%d", v); say(name, "%s", keys(k, L"{4B656169-6E69-6548-6B63-"));
        for (int g = 0; g < 4; g++) { sprintf(name, "clsid_from_%d_%d", g + 1, v); where(name, k, guid[g], KEY_READ); sprintf(name, "clsid_from32_%d_%d", g + 1, v); where(name, k, guid[g], KEY_READ | W32); sprintf(name, "clsid_from64_%d_%d", g + 1, v); where(name, k, guid[g], KEY_READ | W64); } RegCloseKey(k);
        swprintf(path, 200, L"CLSID\\" G1 L"\\made%d", v); sprintf(name, "clsid_make_1_%d", v); made(name, HKCR, path, ALL | view[v]); swprintf(path, 200, L"CLSID\\" G2 L"\\made%d", v); sprintf(name, "clsid_make_2_%d", v); made(name, HKCR, path, ALL | view[v]); swprintf(path, 200, L"CLSID\\" G3 L"\\made%d", v); sprintf(name, "clsid_make_3_%d", v); made(name, HKCR, path, ALL | view[v]);
    }
    RegDeleteTreeW(lm, L"CLSID\\" G3); k = open(lm, L"CLSID", ALL | W32); if (k) { RegDeleteTreeW(k, G3); RegCloseKey(k); } put(lm, L"CLSID\\" G3, L"", L"lm64", W64); put(lm, L"CLSID\\" G3, L"", L"lm32", W32); k = open(cu, L"CLSID", ALL | W32); if (k) { RegDeleteTreeW(k, G3); RegCloseKey(k); } put(cu, L"CLSID\\" G3, L"", L"cu32", W32);
    for (int v = 0; v < 3; v++) { r = RegDeleteKeyExW(HKCR, L"CLSID\\" G3, v == 0 ? W32 : v == 1 ? W32 : W64, 0); sprintf(name, "clsid_delete_%d", v); int have = 0; for (int s = 0; s < 4; s++) { HKEY t = open(s & 1 ? cu : lm, L"CLSID\\" G3, KEY_READ | (s & 2 ? W32 : W64)); if (t) { have |= 1 << s; RegCloseKey(t); } } say(name, "%ld left=%d", r, have); }
    { WCHAR n[300]; DWORD ns; int nodes = 0; for (DWORD i = 0; ns = 300, !RegEnumKeyExW(HKCR, i, n, &ns, 0, 0, 0, 0); i++) nodes += !_wcsicmp(n, L"WOW6432Node"); say("root_nodes", "%d", nodes); }
}
static void users(void) {
    WCHAR t[300]; DWORD ts; HRESULT h; CLSID c; IUnknown *u; HKEY k; static const WCHAR dll[] = L"C:\\Windows\\System32\\shell32.dll";
    static const struct { const char *name; const WCHAR *guid; int side; } both[] = { { "cu", G1, 1 }, { "lm", G2, 0 } };
    k = open(lm, L"CLSID", ALL); RegDeleteTreeW(k, G1); RegDeleteTreeW(k, G2); RegCloseKey(k); k = open(cu, L"CLSID", ALL); RegDeleteTreeW(k, G1); RegDeleteTreeW(k, G2); RegCloseKey(k);
    CoInitialize(NULL); char name[60]; TOKEN_ELEVATION up = { 0 }; HANDLE token; OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token); GetTokenInformation(token, TokenElevation, &up, sizeof up, &ts); CloseHandle(token); DWORD lua = 9, ls = 4; RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System", L"EnableLUA", RRF_RT_REG_DWORD, 0, &lua, &ls); say("info_elevated", "%lu lua=%lu", up.TokenIsElevated, lua);
    for (int i = 0; i < 2; i++) { WCHAR path[200]; swprintf(path, 200, L"CLSID\\%ls\\InprocServer32", both[i].guid); put(both[i].side ? cu : lm, path, L"", dll, 0); swprintf(path, 200, L"CLSID\\%ls\\ProgID", both[i].guid); put(both[i].side ? cu : lm, path, L"", i ? P L".Prog.2" : P L".Prog.1", 0);
        swprintf(path, 200, P L".Prog\\%d\\CLSID", i); swprintf(path, 200, P L".Prog%d\\CLSID", i); put(both[i].side ? cu : lm, path, L"", both[i].guid, 0);
        CLSIDFromString(both[i].guid, &c); u = NULL; h = CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); sprintf(name, "com_create_%s", both[i].name); say(name, "%08lx", h);
        LPOLESTR p = NULL; h = ProgIDFromCLSID(&c, &p); sprintf(name, "com_progid_%s", both[i].name); say(name, "%08lx %ls", h, h ? L"" : p); swprintf(path, 200, P L".Prog%d", i); h = CLSIDFromProgID(path, &c); OLECHAR g[50] = L""; if (!h) StringFromGUID2(&c, g, 50); sprintf(name, "com_clsid_%s", both[i].name); say(name, "%08lx %ls", h, g); RegDeleteTreeW(both[i].side ? cu : lm, path); }
    /* 换掉 HKCR 以后 COM 找哪边 */
    { HKEY over = make(HKEY_CURRENT_USER, L"Software\\" P L"\\over", 0); LPOLESTR p = NULL; RegOverridePredefKey(HKCR, over); for (int i = 0; i < 2; i++) { CLSIDFromString(both[i].guid, &c); u = NULL; h = CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); sprintf(name, "com_over_create_%s", both[i].name); say(name, "%08lx", h); h = ProgIDFromCLSID(&c, &p); sprintf(name, "com_over_progid_%s", both[i].name); say(name, "%08lx", h); }
      ts = 300; h = AssocQueryStringW(0, ASSOCSTR_COMMAND, L".txt", NULL, t, &ts); say("assoc_over", "%d", SUCCEEDED(h)); RegOverridePredefKey(HKCR, NULL); RegCloseKey(over); }
    { WCHAR none[] = L"{4B656169-6E69-6548-6B63-72000000000F}"; CLSIDFromString(none, &c); h = CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); say("com_create_none", "%08lx", h); }
    put(cu, L"." P, L"", P L".Doc", 0); put(cu, P L".Doc", L"", L"Keainie document", 0); put(cu, P L".Doc\\shell\\open\\command", L"", L"\"C:\\Windows\\notepad.exe\" \"%1\"", 0); put(lm, L"." P L"2", L"", P L".Doc", 0);
    static const struct { const char *name; ASSOCSTR what; } asked[] = { { "command", ASSOCSTR_COMMAND }, { "exe", ASSOCSTR_EXECUTABLE }, { "doc", ASSOCSTR_FRIENDLYDOCNAME } };
    for (int e = 0; e < 2; e++) for (int i = 0; i < 3; i++) { ts = 300; *t = 0; h = AssocQueryStringW(0, asked[i].what, e ? L"." P L"2" : L"." P, NULL, t, &ts); sprintf(name, "assoc_%d_%s", e, asked[i].name); say(name, "%08lx %ls", h, h ? L"" : t); }
    CoUninitialize();
}
static DWORD WINAPI waiter(void *none) { (void)none; HKEY k = open(HKCR, P L".Watch", KEY_READ); LONG r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, NULL, FALSE); RegCloseKey(k); return r; }
static HKEY classed(HKEY from, const WCHAR *path, const WCHAR *class) { HKEY k = NULL; RegCreateKeyExW(from, path, 0, (WCHAR *)class, 0, ALL, NULL, &k, NULL); return k; }
static void more(void) {
    HKEY k; LONG r; char name[60];
    /* 只有一边有时值的次序，两边都有时怎么排、大小写不同算不算一个 */
    static const WCHAR *const names[] = { L"_a", L"Zb", L"a-b", L"\u00c91", L"aa", L"[x", L"z_", L"\u00e92", L"{g}", L"AB", L"9", L"" }; WCHAR path[200];
    for (int i = 0; i < 12; i++) { put(lm, P L".Order\\one", names[i], L"l", 0); put(cu, P L".Order\\two", names[i], L"u", 0); put(i & 1 ? lm : cu, P L".Order\\both", names[i], i & 1 ? L"l" : L"u", 0); if (!*names[i]) continue;
        swprintf(path, 200, P L".Order\\one\\%ls", names[i]); put(lm, path, L"", L"l", 0); swprintf(path, 200, P L".Order\\both\\%ls", names[i]); put(i & 1 ? lm : cu, path, L"", L"x", 0); }
    put(lm, P L".Order\\both", L"SAME", L"l", 0); put(cu, P L".Order\\both", L"same", L"u", 0);
    static const WCHAR *const of[] = { P L".Order\\one", P L".Order\\two", P L".Order\\both" }; for (int i = 0; i < 3; i++) { k = open(HKCR, of[i], KEY_READ); sprintf(name, "order_values_%d", i); say(name, "%s", values(k)); if (i != 1) { sprintf(name, "order_keys_%d", i); say(name, "%s", keys(k, NULL)); } RegCloseKey(k); }
    /* 类名 */
    RegCloseKey(classed(lm, P L".Tree\\c", L"class_l")); RegCloseKey(classed(cu, P L".Tree\\c", L"cu")); RegCloseKey(classed(lm, P L".Tree\\d", L"longer_class_l")); k = open(HKCR, P L".Tree\\c", KEY_READ); say("class_both", "%s", counts(k)); RegCloseKey(k); k = open(HKCR, P L".Tree", KEY_READ); say("class_parent", "%s", counts(k));
    for (int i = 0; i < 2; i++) { WCHAR n[50], c[50] = L""; DWORD ns = 50, cs = 50; r = RegEnumKeyExW(k, i, n, &ns, 0, c, &cs, 0); sprintf(name, "class_enum_%d", i); say(name, "%ld %ls %ls", r, n, c); } { WCHAR n[50]; DWORD ns = 1; r = RegEnumKeyExW(k, 0, n, &ns, 0, 0, 0, 0); say("enum_small", "%ld %lu", r, ns); } RegCloseKey(k);
    /* 开着 LM 的，另一边才有：权限照谁的 */
    static const DWORD ways[] = { KEY_READ, KEY_SET_VALUE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE }; put(lm, P L".Late\\in_l", L"", L"lm", 0); put(lm, P L".Late", L"", L"lm", 0); put(lm, P L".Late", L"l", L"lm", 0); HKEY h[4]; for (int i = 0; i < 4; i++) h[i] = open(HKCR, P L".Late", ways[i]); put(cu, P L".Late\\in_u", L"", L"cu", 0); put(cu, P L".Late", L"", L"cu", 0);
    for (int i = 0; i < 4; i++) { sprintf(name, "late_way_%d", i); say(name, "get=%s l=%s set=%ld keys=%s counts=%s", get(h[i], L""), get(h[i], L"l"), set(h[i], L"t", L"1"), keys(h[i], NULL), counts(h[i])); sprintf(name, "late_way_delete_%d", i); say(name, "%ld", RegDeleteValueW(h[i], L"t")); RegCloseKey(h[i]); }
    /* 32 位程序写 %ProgramFiles% 换不换 */
    for (int v = 0; v < 3; v++) for (int late = 0; late < 2; late++) { static const DWORD view[] = { 0, W32, W64 }; RegDeleteTreeW(cu, P L".Late"); if (!late) put(cu, P L".Late", L"", L"cu", 0); k = open(HKCR, P L".Late", ALL | view[v]); if (late) put(cu, P L".Late", L"", L"cu", 0); r = set(k, L"p", L"%ProgramFiles%\\a"); sprintf(name, "text_%d_%d", v, late); say(name, "%ld %s back=%s", r, sides(P L".Late", L"p"), get(k, L"p")); RegCloseKey(k); }
    /* 开着 LM 的、没有读的权限，另一边才有：列值 */
    RegDeleteTreeW(cu, P L".Late"); for (int i = 0; i < 4; i++) h[i] = open(HKCR, P L".Late", ways[i]); put(cu, P L".Late", L"", L"cu", 0); for (int i = 0; i < 4; i++) { sprintf(name, "late_way_values_%d", i); say(name, "%s", values(h[i])); RegCloseKey(h[i]); }
    /* 开头的斜杠 */
    where("slash_cu", HKCR, L"\\" P L".Cu", KEY_READ); where("slash_lm", HKCR, L"\\" P L".Lm", KEY_READ); where("slash_only", HKCR, L"\\", KEY_READ); k = open(HKCR, P L".Both", KEY_READ); where("slash_below_l", k, L"\\b_l", KEY_READ); where("slash_below_u", k, L"\\c_u", KEY_READ); RegCloseKey(k); k = open(HKCR, P L".Lm", KEY_READ); where("slash_below_lm", k, L"\\in", KEY_READ); made("slash_create_lm", k, L"\\new", ALL); RegCloseKey(k); k = open(HKCR, P L".Both", KEY_READ); made("slash_create_both", k, L"\\new", ALL); made("slash_create_have", k, L"\\c_u", ALL); RegCloseKey(k); { k = NULL; r = RegOpenKeyExA(HKCR, "\\KeainieHkcr.Both", 0, KEY_READ, &k); say("slash_ansi", "%ld %s", r, called(k)); if (k) RegCloseKey(k); }
    { k = open(HKCR, P L".Both", KEY_READ | W32); say("both_32", "%s %s", called(k), keys(k, NULL)); RegCloseKey(k); k = open(HKCR, P L".Both", KEY_READ | W64); say("both_64", "%s %s", called(k), keys(k, NULL)); RegCloseKey(k); }
    /* 别的根不写名字、写着看哪边 */
    { static const struct { const char *of; HKEY root; } roots_[] = { { "lm", HKEY_LOCAL_MACHINE }, { "cu", HKEY_CURRENT_USER }, { "users", HKEY_USERS }, { "cr", HKCR } }; static const DWORD view[] = { 0, W32, W64, W32 | W64 };
      for (int i = 0; i < 4; i++) { for (int v = 0; v < 4; v++) { k = NULL; r = RegOpenKeyExW(roots_[i].root, L"", 0, KEY_READ | view[v], &k); sprintf(name, "empty_%s_%d", roots_[i].of, v); say(name, "%ld %s", r, called(k)); if (k) RegCloseKey(k); } k = NULL; r = RegCreateKeyExW(roots_[i].root, NULL, 0, NULL, 0, ALL, NULL, &k, NULL); sprintf(name, "create_null_%s", roots_[i].of); say(name, "%ld", r); if (k) RegCloseKey(k); k = NULL; r = RegCreateKeyExA(roots_[i].root, NULL, 0, NULL, 0, ALL, NULL, &k, NULL); sprintf(name, "create_null_ansi_%s", roots_[i].of); say(name, "%ld", r); if (k) RegCloseKey(k); k = NULL; r = RegCreateKeyW(roots_[i].root, NULL, &k); sprintf(name, "create_short_null_%s", roots_[i].of); say(name, "%ld %s", r, called(k)); if (k) RegCloseKey(k); r = RegOpenKeyW(roots_[i].root, NULL, &k); sprintf(name, "open_short_null_%s", roots_[i].of); say(name, "%ld %s", r, called(k)); if (k) RegCloseKey(k); } }
    /* 一次问几个值、抄进合并的键、改名 */
    { VALENTW ask_[3] = { { L"l" }, { L"u" }, { L"" } }; WCHAR room[200]; DWORD size = sizeof room; k = open(HKCR, P L".Both", ALL); r = RegQueryMultipleValuesW(k, ask_, 2, room, &size); say("multiple", "%ld %ls %ls", r, r ? L"" : (WCHAR *)ask_[0].ve_valueptr, r ? L"" : (WCHAR *)ask_[1].ve_valueptr);
      put(HKEY_CURRENT_USER, L"Software\\" P L"\\from\\x", L"", L"v", 0); put(HKEY_CURRENT_USER, L"Software\\" P L"\\from", L"copied", L"v", 0); HKEY f = open(HKEY_CURRENT_USER, L"Software\\" P L"\\from", KEY_READ); r = RegCopyTreeW(f, NULL, k); say("copy_in", "%ld key %s value %s", r, sides(P L".Both\\x", NULL), sides(P L".Both", L"copied")); RegCloseKey(f); RegCloseKey(k); }
    /* 监看：同步的、和这把键不相干的、另一边整把没有的 */
    static const struct { const char *of; const WCHAR *watch; int side; const WCHAR *touch; } cases[] = {
        { "lm_other_cu", P L".Lm", 1, P L".Watch\\zz" }, { "lm_same_cu", P L".Lm", 1, P L".Lm" }, { "lm_same_deep_cu", P L".Lm", 1, P L".Lm\\in\\new" }, { "lmsub_parent_cu", P L".Lm\\in", 1, P L".Lm" }, { "lmsub_same_cu", P L".Lm\\in", 1, P L".Lm\\in" }, { "lmsub_beside_cu", P L".Lm\\in", 1, P L".Lm\\out" },
        { "cu_other_lm", P L".Cu", 0, P L".Watch\\zz" }, { "cu_same_lm", P L".Cu", 0, P L".Cu" }, { "both_beside_cu", P L".Both", 1, P L".Watch\\zz" }, { "both_deep_cu", P L".Both", 1, P L".Both\\c_u\\new" }, { "both_deep_lm", P L".Both", 0, P L".Both\\b_l\\new" }, { "bothsub_beside_cu", P L".Both\\b_l", 1, P L".Both\\c_u\\new" }, { "bothsub_outside_cu", P L".Both\\b_l", 1, P L".Watch\\zz" } };
    HANDLE e = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (int i = 0; i < 13; i++) for (int tree = 0; tree < 2; tree++) { RegDeleteTreeW(cu, P L".Lm"); RegDeleteTreeW(lm, P L".Cu"); RegDeleteTreeW(cu, P L".Watch"); RegDeleteTreeW(lm, P L".Watch"); RegDeleteTreeW(cu, P L".Both\\c_u\\new"); RegDeleteTreeW(lm, P L".Both\\b_l\\new"); k = open(HKCR, cases[i].watch, KEY_READ);
        r = RegNotifyChangeKeyValue(k, tree, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); RegCloseKey(make(cases[i].side ? cu : lm, cases[i].touch, 0)); int rang = heard(e); RegCloseKey(k); int closed = heard(e); sprintf(name, "watch_%s_%s", cases[i].of, tree ? "tree" : "flat"); say(name, "%ld rang=%d closed=%d", r, rang, closed); }
    k = open(HKCR, P L".Both", KEY_READ); r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); for (int i = 0; i < 4; i++) { put(i & 1 ? cu : lm, P L".Both", P, i & 2 ? L"2" : L"1", 0); int rang = heard(e); r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); sprintf(name, "watch_again_%d", i); say(name, "%d %ld at_once=%d", rang, r, heard(e)); }
    put(lm, P L".Both", P, L"3", 0); heard(e); put(cu, P L".Both", P, L"3", 0); say("watch_between_1", "%d", heard(e)); r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); say("watch_between_2", "%ld at_once=%d", r, heard(e)); RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); put(cu, P L".Both", P, L"4", 0); heard(e); put(lm, P L".Both", P, L"4", 0); say("watch_between_3", "%d", heard(e)); r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); say("watch_between_4", "%ld at_once=%d", r, heard(e)); RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    RegDeleteTreeW(cu, P L".Both"); say("watch_cu_deleted", "%d", heard(e)); r = RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE); say("watch_deleted", "%ld", r); RegCloseKey(k); CloseHandle(e);
    k = open(HKCR, P L".Lm", KEY_READ); say("watch_no_event", "%ld", RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, NULL, TRUE)); RegCloseKey(k);
    for (int i = 0; i < 4; i++) { put(cu, P L".Watch", L"", L"u", 0); put(lm, P L".Watch", L"", L"l", 0); if (i > 1) RegDeleteTreeW(cu, P L".Watch"); DWORD id; HANDLE t = CreateThread(NULL, 0, waiter, NULL, 0, &id); Sleep(300); int early = WaitForSingleObject(t, 0) == WAIT_OBJECT_0; put(i & 1 ? cu : lm, P L".Watch", P, L"1", 0); int rang = WaitForSingleObject(t, 1000) == WAIT_OBJECT_0; if (!rang) { put(lm, P L".Watch", P, L"2", 0); WaitForSingleObject(t, 2000); } DWORD code = 99; GetExitCodeThread(t, &code); CloseHandle(t); sprintf(name, "watch_sync_%d", i); say(name, "early=%d rang=%d code=%lu", early, rang, code); RegDeleteTreeW(lm, P L".Watch"); RegDeleteTreeW(cu, P L".Watch"); }
    typedef LONG(WINAPI *Rename)(HKEY, const WCHAR *, const WCHAR *); Rename rename_key = (Rename)(void *)GetProcAddress(GetModuleHandleW(L"advapi32.dll"), "RegRenameKey"); r = rename_key ? rename_key(HKCR, P L".Lm\\in", L"out") : -1; say("rename_lm", "%ld %s", r, sides(P L".Lm\\out", L"")); put(cu, P L".Lm\\taken", L"", L"cu", 0); r = rename_key ? rename_key(HKCR, P L".Lm\\out", L"taken") : -1; say("rename_taken", "%ld %s", r, sides(P L".Lm\\taken", L""));
    typedef LONG(WINAPI *Disable)(void); Disable disable = (Disable)(void *)GetProcAddress(GetModuleHandleW(L"advapi32.dll"), "RegDisablePredefinedCacheEx"); r = disable ? disable() : -1; put(cu, P L".Both", L"", L"cu", 0); say("no_cache", "%ld", r); where("no_cache_both", HKCR, P L".Both", KEY_READ); where("no_cache_lm", HKCR, P L".Order\\one", KEY_READ);
}
/* 拿普通用户的令牌再跑一遍看写不写得进、COM 用不用这个用户的（文档说带着管理员权限又关了 UAC 的不用） */
static void plain(void) {
    made("create_new", HKCR, P L".New", ALL); say("create_new_at", "%s", sides(P L".New", NULL)); made("create_in_cu", HKCR, P L".Cu\\plain", ALL); made("create_in_both", HKCR, P L".Both\\plain", ALL); made("create_have_both", HKCR, P L".Both", ALL); made("create_have_lm", HKCR, P L".Lm", ALL);
    HKEY k = NULL; LONG r = RegOpenKeyExW(HKCR, P L".Lm", 0, ALL, &k); say("open_lm_all", "%ld %s", r, called(k)); r = RegOpenKeyExW(HKCR, P L".Lm", 0, MAXIMUM_ALLOWED, &k); say("open_lm_max", "%ld %s set=%ld", r, called(k), set(k, L"p", L"1")); r = RegOpenKeyExW(HKCR, P L".Both", 0, ALL, &k); say("open_both_all", "%ld %s", r, called(k));
    r = RegDeleteKeyW(HKCR, P L".Lm\\in"); say("delete_lm", "%ld", r); users();
}
static int as_plain(void) {
    SAFER_LEVEL_HANDLE level; HANDLE token; if (!SaferCreateLevel(SAFER_SCOPEID_USER, SAFER_LEVELID_NORMALUSER, SAFER_LEVEL_OPEN, &level, NULL) || !SaferComputeTokenFromLevel(level, NULL, &token, 0, NULL)) return -1;
    struct { SID_AND_ATTRIBUTES label; BYTE room[64]; } il; SID_IDENTIFIER_AUTHORITY mandatory = { { 0, 0, 0, 0, 0, 16 } }; PSID medium; AllocateAndInitializeSid(&mandatory, 1, SECURITY_MANDATORY_MEDIUM_RID, 0, 0, 0, 0, 0, 0, 0, &medium); il.label.Sid = medium; il.label.Attributes = SE_GROUP_INTEGRITY; SetTokenInformation(token, TokenIntegrityLevel, &il, sizeof il.label + GetLengthSid(medium));
    WCHAR me[400], line[500]; GetModuleFileNameW(NULL, me, 400); swprintf(line, 500, L"\"%ls\" plain", me); STARTUPINFOW si = { sizeof si }; PROCESS_INFORMATION pi; DWORD code = 99; si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = GetStdHandle(STD_OUTPUT_HANDLE); SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (!CreateProcessAsUserW(token, me, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return -(int)GetLastError(); WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); return (int)code;
}
int wmain(int c, WCHAR **v) {
    ask = (Ask)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey"); setvbuf(stdout, NULL, _IONBF, 0);
    HKEY user = NULL; RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &user); { struct { ULONG length; WCHAR name[590]; } info; ULONG size; if (!ask(user, 3, &info, sizeof info - 4, &size)) { info.name[info.length / 2] = 0; WCHAR *at = wcsstr(info.name, L"S-1-"), *end = at ? wcschr(at, L'\\') : NULL; if (end) { *end = 0; wcscpy(sid, at); } } RegCloseKey(user); }
    int low = c > 1 && !wcscmp(v[1], L"plain"); if (low) prefix = L"Hkcr/plain_";
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"Software\\Classes", 0, NULL, 0, low ? KEY_READ : ALL, NULL, &lm, NULL); if (!lm) RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software\\Classes", 0, KEY_READ, &lm); RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes", 0, NULL, 0, ALL, NULL, &cu, NULL);
    if (low) { plain(); return 0; }
    wipe(); reading(); access_open(); roots(); writing(); creating(); wipe();
    deleting(); watching(); views(); wipe();
    put(lm, P L".Both", L"", L"lm", 0); put(cu, P L".Both", L"", L"cu", 0); put(lm, P L".Lm\\in", L"", L"lm", 0); put(cu, P L".Cu", L"", L"cu", 0); int code = as_plain(); say("plain", "%d", code); wipe();
    users(); wipe();
    put(lm, P L".Both", L"l", L"lm", 0); put(lm, P L".Both\\b_l", L"", L"lm", 0); put(cu, P L".Both", L"u", L"cu", 0); put(cu, P L".Both\\c_u", L"", L"cu", 0); put(lm, P L".Lm\\in", L"", L"lm", 0); put(cu, P L".Cu", L"", L"cu", 0); more(); wipe(); say("END", "ok"); return 0;
}
