// SPDX-License-Identifier: MIT
/* 登记项（注册表）几个进程一起用：一个写、别的读，一个拿着句柄、别的删，监看别的进程的改动，几个进程同时写。
 * 依据的文档：「RegCreateKeyExW」「RegSetValueExW」「RegDeleteKeyExW」「RegNotifyChangeKeyValue」「RegEnumValueW」「RegQueryInfoKeyW」
 * 「RegRenameKey」「RegFlushKey」。只动 HKCU\Software\KeainieShare，问完删掉。每行 Reg/<题名> 答案。 */
#include <windows.h>
#include <sddl.h>
#include <stdio.h>
#include <wchar.h>
#define ROOT L"Software\\KeainieShare"
static WCHAR self[MAX_PATH];
static void say(const char *name, const char *how, ...)
{
    va_list v; va_start(v, how); printf("Reg/%s\t", name); vprintf(how, v); printf("\n"); fflush(stdout); va_end(v);
}
static HKEY key(const WCHAR *path, DWORD options, DWORD *made, LONG *status)
{
    HKEY k = NULL; DWORD d = 0; LONG r = RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, options, KEY_ALL_ACCESS, NULL, &k, &d);
    if (made) *made = d;
    if (status) *status = r;
    return k;
}
static LONG put(HKEY k, const WCHAR *name, DWORD v) { return RegSetValueExW(k, name, 0, REG_DWORD, (BYTE *)&v, 4); }
static LONG get(HKEY k, const WCHAR *name, DWORD *v) { DWORD n = 4, t; *v = 0xEEEE; return RegQueryValueExW(k, name, NULL, &t, (BYTE *)v, &n); }
static HANDLE start(const WCHAR *what)
{
    WCHAR line[600]; STARTUPINFOW si = { sizeof si }; PROCESS_INFORMATION pi;
    swprintf(line, 600, L"\"%ls\" --do %ls", self, what); fflush(stdout);
    if (!CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread); return pi.hProcess;
}
static DWORD run(const WCHAR *what)
{
    HANDLE p = start(what); DWORD code = 0xBAD;
    if (!p) return 0xBAD;
    if (WaitForSingleObject(p, 20000)) return 0xBAE;
    GetExitCodeProcess(p, &code); CloseHandle(p); return code;
}
static int child(const WCHAR *what)
{
    HKEY k; DWORD v = 0, made; LONG r;
    if (!wcscmp(what, L"read")) { k = key(ROOT, 0, NULL, NULL); r = get(k, L"one", &v); return r ? 1000 + r : (int)v; }
    if (!wcscmp(what, L"write")) { k = key(ROOT, 0, NULL, NULL); return put(k, L"two", 22); }
    if (!wcscmp(what, L"again")) { k = key(ROOT, 0, NULL, NULL); return put(k, L"two", 22); }
    if (!wcscmp(what, L"leaf")) { k = key(ROOT L"\\leaf", 0, &made, NULL); put(k, L"inside", 5); return made; }
    if (!wcscmp(what, L"deep")) { k = key(ROOT L"\\leaf", 0, NULL, NULL); get(k, L"inside", &v); return put(k, L"inside", v + 1); }
    if (!wcscmp(what, L"unleaf")) return RegDeleteKeyW(HKEY_CURRENT_USER, ROOT L"\\leaf");
    if (!wcscmp(what, L"unvalue")) { k = key(ROOT, 0, NULL, NULL); return RegDeleteValueW(k, L"two"); }
    if (!wcscmp(what, L"dies")) { k = key(ROOT, 0, NULL, NULL); put(k, L"last", 66); TerminateProcess(GetCurrentProcess(), 3); }
    if (!wcscmp(what, L"guards")) {
        PSECURITY_DESCRIPTOR sd; k = key(ROOT L"\\guarded", 0, NULL, NULL);
        ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:P(A;CI;KA;;;SY)(A;CI;KA;;;WD)", 1, &sd, NULL);
        return RegSetKeySecurity(k, DACL_SECURITY_INFORMATION, sd);
    }
    if (!wcscmp(what, L"tree")) return RegDeleteTreeW(HKEY_CURRENT_USER, ROOT L"\\branch");
    if (!wcscmp(what, L"parent")) return RegDeleteKeyW(HKEY_CURRENT_USER, ROOT L"\\branch");
    if (!wcscmp(what, L"passing")) { key(ROOT L"\\passing", REG_OPTION_VOLATILE, &made, NULL); return made; }
    if (!wcscmp(what, L"rename")) return RegRenameKey(HKEY_CURRENT_USER, ROOT L"\\old", L"new");
    if (!wcsncmp(what, L"race", 4)) { /* 几个一起：建同一个键、各写 200 个值 */
        HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, L"KeainieRegGo"); int me = _wtoi(what + 4), i, bad = 0; WCHAR n[32];
        WaitForSingleObject(go, 10000);
        k = key(ROOT L"\\race", 0, &made, &r);
        for (i = 0; i < 200; i++) { swprintf(n, 32, L"v%d_%d", me, i); if (put(k, n, me * 1000 + i)) bad++; }
        for (i = 0; i < 20; i++) { HKEY s; DWORD m; WCHAR p[80]; swprintf(p, 80, ROOT L"\\race\\s%d", i); s = key(p, 0, &m, NULL); if (m == REG_CREATED_NEW_KEY) bad += 0x100; RegCloseKey(s); }
        return (made == REG_CREATED_NEW_KEY ? 0x10000 : 0) + bad;
    }
    return 77;
}
static HANDLE bell;
static LONG hear(HKEY k, BOOL deep) { ResetEvent(bell); return RegNotifyChangeKeyValue(k, deep, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, bell, TRUE); }
static int rang(void) { return WaitForSingleObject(bell, 700) == WAIT_OBJECT_0; }
static void listing(const char *name, HKEY k)
{
    char line[500] = ""; WCHAR n[64]; DWORD i, c; LONG r;
    for (i = 0;; i++) { c = 64; r = RegEnumValueW(k, i, n, &c, NULL, NULL, NULL, NULL); if (r) break; sprintf(line + strlen(line), "%ls,", n); }
    sprintf(line + strlen(line), " %ld |", r);
    for (i = 0;; i++) { c = 64; r = RegEnumKeyExW(k, i, n, &c, NULL, NULL, NULL, NULL); if (r) break; sprintf(line + strlen(line), "%ls,", n); }
    say(name, "%s %ld", line, r);
}
int wmain(int argc, WCHAR **argv)
{
    HKEY k, leaf, b, twig; DWORD v, made, code, i, values = 0, keys = 0; LONG r; FILETIME t0, t1; HANDLE p[6], go;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    if (argc > 2 && !wcscmp(argv[1], L"--do")) ExitProcess(child(argv[2]));
    RegDeleteTreeW(HKEY_CURRENT_USER, ROOT); RegDeleteKeyW(HKEY_CURRENT_USER, ROOT);
    bell = CreateEventW(NULL, TRUE, FALSE, NULL);
    k = key(ROOT, 0, &made, &r); say("made", "%ld %lu", r, made);
    put(k, L"one", 11); say("child_reads", "%lu", run(L"read"));
    RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &t0); Sleep(30);
    code = run(L"write"); r = get(k, L"two", &v); say("child_writes", "%lu %ld %lu", code, r, v);
    RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &t1); say("child_writes_time", "%d", CompareFileTime(&t0, &t1));
    /* 监看别的进程的改动 */
    r = hear(k, FALSE); say("listen", "%ld %d", r, rang());
    hear(k, FALSE); run(L"again"); say("hears_same_value", "%d", rang());
    hear(k, FALSE); code = run(L"leaf"); say("hears_leaf", "%lu %d", code, rang());
    hear(k, FALSE); run(L"deep"); say("hears_deep_flat", "%d", rang());
    hear(k, TRUE); run(L"deep"); say("hears_deep_tree", "%d", rang());
    hear(k, FALSE); run(L"unvalue"); say("hears_unvalue", "%d %ld", rang(), get(k, L"two", &v));
    /* 拿着句柄，别的进程把键删了 */
    leaf = key(ROOT L"\\leaf", 0, &made, NULL); hear(leaf, FALSE); code = run(L"unleaf"); say("gone", "%lu made=%lu rang=%d", code, made, rang());
    say("gone_read", "%ld", get(leaf, L"inside", &v)); say("gone_write", "%ld", put(leaf, L"inside", 7)); say("gone_listen", "%ld", hear(leaf, FALSE));
    r = RegCreateKeyExW(leaf, L"under", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &twig, &made); say("gone_create", "%ld", r);
    v = 0; r = RegQueryInfoKeyW(leaf, 0, 0, 0, &v, 0, 0, 0, 0, 0, 0, 0); say("gone_info", "%ld", r);
    r = RegEnumKeyExW(leaf, 0, self + 200, &(DWORD){ 9 }, 0, 0, 0, 0); say("gone_enum", "%ld", r);
    { static BYTE room[4096]; DWORD size = sizeof room; PSECURITY_DESCRIPTOR sd = NULL; r = RegGetKeySecurity(leaf, DACL_SECURITY_INFORMATION, room, &size); say("gone_guard_read", "%ld", r);
      ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;KA;;;WD)", 1, &sd, NULL); r = RegSetKeySecurity(leaf, DACL_SECURITY_INFORMATION, sd);
      say("gone_guard", "%ld back=%ld", r, RegOpenKeyExW(k, L"leaf", 0, KEY_READ, &twig)); }
    code = run(L"leaf"); say("back", "%lu old=%ld", code, get(leaf, L"inside", &v));
    { HKEY fresh = key(ROOT L"\\leaf", 0, &made, NULL); r = get(fresh, L"inside", &v); say("back_new", "%lu %ld %lu", made, r, v); RegCloseKey(fresh); }
    say("gone_close", "%ld", RegCloseKey(leaf));
    /* 有子键的删不掉；整棵删时子键还有人拿着 */
    b = key(ROOT L"\\branch", 0, NULL, NULL); twig = key(ROOT L"\\branch\\twig", 0, NULL, NULL);
    say("parent", "%lu", run(L"parent")); say("tree", "%lu", run(L"tree")); say("tree_after", "%ld %ld", put(twig, L"x", 1), put(b, L"x", 1));
    /* 只活到关机的 */
    code = run(L"passing"); twig = key(ROOT L"\\passing", 0, &made, &r); say("passing", "%lu %ld %lu", code, r, made);
    r = RegCreateKeyExW(twig, L"stay", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &leaf, &made); say("passing_stay", "%ld", r);
    r = RegCreateKeyExW(twig, L"pass", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &leaf, &made); say("passing_pass", "%ld %lu", r, made);
    /* 改名：拿着的句柄跟着走 */
    leaf = key(ROOT L"\\old", 0, NULL, NULL); put(leaf, L"kept", 9); code = run(L"rename"); r = get(leaf, L"kept", &v); say("rename", "%lu %ld %lu", code, r, v);
    r = RegOpenKeyExW(k, L"old", 0, KEY_READ, &twig); say("rename_old", "%ld", r); r = RegOpenKeyExW(k, L"new", 0, KEY_READ, &twig); say("rename_new", "%ld", r);
    /* 列的次序：值照写进去的先后，键照名字 */
    b = key(ROOT L"\\order", 0, NULL, NULL); put(b, L"b", 1); put(b, L"a", 1); put(b, L"C", 1); put(b, L"b", 2);
    key(ROOT L"\\order\\z", 0, NULL, NULL); key(ROOT L"\\order\\B", 0, NULL, NULL); key(ROOT L"\\order\\a", 0, NULL, NULL); key(ROOT L"\\order\\_", 0, NULL, NULL); listing("order", b);
    RegDeleteValueW(b, L"b"); put(b, L"b", 3); listing("order_again", b);
    /* 换一种大小写再写：名字跟着换吗 */
    b = key(ROOT L"\\spell", 0, NULL, NULL); put(b, L"Model", 1); put(b, L"after", 1); put(b, L"MODEL", 1); listing("spell_same", b); put(b, L"MODEL", 2); listing("spell_other", b);
    RegDeleteValueW(b, L"MODEL"); put(b, L"model", 2); listing("spell_again", b);
    say("flush", "%ld", RegFlushKey(k));
    /* 听着的键自己没了：等的是什么都响吗，自己删的呢 */
    for (i = 0; i < 6; i++) {
        static const DWORD what[] = { REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, REG_NOTIFY_CHANGE_SECURITY };
        leaf = key(ROOT L"\\leaf", 0, NULL, NULL); ResetEvent(bell); RegNotifyChangeKeyValue(leaf, FALSE, what[i % 3], bell, TRUE);
        code = i < 3 ? RegDeleteKeyW(HKEY_CURRENT_USER, ROOT L"\\leaf") : run(L"unleaf");
        say("gone_filter", "%lu %lu %d", i, code, rang()); RegCloseKey(leaf);
    }
    /* 写完就被结束的，写的还在；安全描述符别的进程也看得到 */
    code = run(L"dies"); r = get(k, L"last", &v); say("died", "%lu %ld %lu", code, r, v);
    b = key(ROOT L"\\guarded", 0, NULL, NULL); code = run(L"guards");
    { static BYTE room[4096]; DWORD size = sizeof room; WCHAR *text = NULL; r = RegGetKeySecurity(b, DACL_SECURITY_INFORMATION, room, &size);
      ConvertSecurityDescriptorToStringSecurityDescriptorW(room, 1, DACL_SECURITY_INFORMATION, &text, NULL); say("guarded", "%lu %ld %ls", code, r, text ? text : L"-"); }
    /* 六个进程同时：只有一个说是新建的，二十个子键一共新建二十回，值一个不少 */
    go = CreateEventW(NULL, TRUE, FALSE, L"KeainieRegGo");
    for (i = 0; i < 6; i++) { WCHAR n[16]; swprintf(n, 16, L"race%lu", i); p[i] = start(n); }
    Sleep(500); SetEvent(go); made = 0; v = 0;
    for (i = 0; i < 6; i++) { WaitForSingleObject(p[i], 30000); GetExitCodeProcess(p[i], &code); made += code >> 16; v += code & 0xffff; }
    b = key(ROOT L"\\race", 0, NULL, NULL); RegQueryInfoKeyW(b, 0, 0, 0, &keys, 0, 0, &values, 0, 0, 0, 0);
    say("race", "first=%lu subkeys_new=%lu failed=%lu values=%lu keys=%lu", made, v >> 8, v & 0xff, values, keys);
    r = RegDeleteTreeW(HKEY_CURRENT_USER, ROOT); say("cleanup", "%ld %ld", r, RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, 0, KEY_READ, &twig));
    say("END", "ok");
    return 0;
}
