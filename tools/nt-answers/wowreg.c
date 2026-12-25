// SPDX-License-Identifier: LGPL-2.1-or-later
/* 32 位那一边看到的登记项（注册表）：哪几把键是另一份、哪几把两边是同一把，拿着句柄往下开、直接写 WOW6432Node、两种标志一起给时是哪一份，
 * 32 位程序写的 %ProgramFiles% 改不改。同一份源码编 64 位、32 位各问一遍：答案在 wowreg/ 和 wowreg32/。库：-ladvapi32
 * 依据的文档：「Registry Keys Affected by WOW64」「Registry Redirector」「Accessing an Alternate Registry View」。
 * 每把键下面建一把 KeainieProbe 试，试完删掉。要管理员。每行 Wow/<题名> 答案。 */
#include <windows.h>
#include <winternl.h>
#include <stdarg.h>
#include <stdio.h>
#include <wchar.h>

#define PROBE L"KeainieProbe"
#define W32 KEY_WOW64_32KEY
#define W64 KEY_WOW64_64KEY
static void say(const char *name, const char *form, ...) {
    va_list a; va_start(a, form); printf("Wow/%s\t", name); vprintf(form, a); printf("\n"); fflush(stdout); va_end(a);
}
static const WCHAR *const SHARED[] = {
    L"SOFTWARE", L"SOFTWARE\\Classes", L"SOFTWARE\\Classes\\Appid", L"SOFTWARE\\Classes\\CLSID", L"SOFTWARE\\Classes\\DirectShow",
    L"SOFTWARE\\Classes\\HCP", L"SOFTWARE\\Classes\\Interface", L"SOFTWARE\\Classes\\Media Type", L"SOFTWARE\\Classes\\MediaFoundation",
    L"SOFTWARE\\Classes\\TypeLib", L"SOFTWARE\\Classes\\KeainieProg", L"SOFTWARE\\Classes\\Installer", L"SOFTWARE\\Clients", L"SOFTWARE\\Microsoft",
    L"SOFTWARE\\Microsoft\\COM3", L"SOFTWARE\\Microsoft\\Cryptography\\Calais\\Current", L"SOFTWARE\\Microsoft\\Cryptography\\Calais\\Readers",
    L"SOFTWARE\\Microsoft\\Cryptography\\Services", L"SOFTWARE\\Microsoft\\Cryptography", L"SOFTWARE\\Microsoft\\CTF\\SystemShared",
    L"SOFTWARE\\Microsoft\\CTF\\TIP", L"SOFTWARE\\Microsoft\\DFS", L"SOFTWARE\\Microsoft\\Driver Signing", L"SOFTWARE\\Microsoft\\EnterpriseCertificates",
    L"SOFTWARE\\Microsoft\\EventSystem", L"SOFTWARE\\Microsoft\\MSMQ", L"SOFTWARE\\Microsoft\\Non-Driver Signing",
    L"SOFTWARE\\Microsoft\\Notepad\\DefaultFonts", L"SOFTWARE\\Microsoft\\OLE", L"SOFTWARE\\Microsoft\\RAS", L"SOFTWARE\\Microsoft\\RPC",
    L"SOFTWARE\\Microsoft\\Shared Tools\\MSInfo", L"SOFTWARE\\Microsoft\\SystemCertificates", L"SOFTWARE\\Microsoft\\TermServLicensing",
    L"SOFTWARE\\Microsoft\\TransactionServer", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\SharedDLLs", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Control Panel\\Cursors\\Schemes", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\AutoplayHandlers", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\DriveIcons",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\KindMap", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Group Policy",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PreviewHandlers",
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Setup", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Telephony\\Locations",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Console",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\FontDpi", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\FontLink",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\FontMapper", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\FontSubstitutes", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Gre_Initialize",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Language Pack",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\NetworkCards", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Perflib",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Ports", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Print",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones",
    L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\AeDebug", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Drivers32",
    L"SOFTWARE\\Policies", L"SOFTWARE\\RegisteredApplications", L"SOFTWARE\\Khronos", L"SYSTEM\\CurrentControlSet\\Control",
};
static const WCHAR *const USERS[] = {
    L"Software", L"Software\\Classes", L"Software\\Classes\\Appid", L"Software\\Classes\\CLSID", L"Software\\Classes\\DirectShow",
    L"Software\\Classes\\Interface", L"Software\\Classes\\Media Type", L"Software\\Classes\\MediaFoundation", L"Software\\Classes\\KeainieProg",
};
typedef NTSTATUS(NTAPI *Ask)(HANDLE, int, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *Open)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
static Ask ask; static Open nt_open;
/* 这把键真名叫什么。用户的号换成 * */
static const WCHAR *called(HKEY key) {
    static WCHAR room[4][600]; static int turn; WCHAR *out = room[turn = (turn + 1) % 4], *sid; ULONG size = 0; struct { ULONG length; WCHAR name[590]; } info;
    if (!key || ask(key, 3, &info, sizeof info, &size)) return L"-";
    info.name[info.length / 2] = 0; wcscpy(out, info.name);
    if ((sid = wcsstr(out, L"S-1-5-"))) { WCHAR *end = sid; while (*end && *end != L'\\' && *end != L'_') end++; *sid = L'*'; memmove(sid + 1, end, 2 * wcslen(end) + 2); }
    return out;
}
static HKEY open(HKEY from, const WCHAR *path, DWORD view, LONG *result) {
    HKEY key = NULL; LONG r = RegOpenKeyExW(from, path, 0, KEY_READ | view, &key); if (result) *result = r; return r ? NULL : key;
}
static void where(const char *name, HKEY from, const WCHAR *path, DWORD view) {
    LONG r; HKEY key = open(from, path, view, &r); say(name, "%ld %ls", r, called(key)); if (key) RegCloseKey(key);
}
/* 64 位那边建一把，32 位那边看不看得到；反过来也问 */
static void both(const char *of, HKEY root, const WCHAR *path) {
    WCHAR whole[400]; HKEY key; DWORD made; LONG up, down, seen, back; char name[400];
    swprintf(whole, 400, L"%ls\\" PROBE, path); sprintf(name, "%s/%ls", of, path); for (char *c = name; *c; c++) if (*c == '\\') *c = '.'; else if (*c == ' ') *c = '_';
    up = RegCreateKeyExW(root, whole, 0, NULL, 0, KEY_ALL_ACCESS | W64, NULL, &key, &made); if (!up) RegCloseKey(key);
    if (up) { say(name, "create=%ld", up); return; }
    key = open(root, whole, W32, &seen); if (key) RegCloseKey(key);
    if (!seen) { say(name, "same"); RegDeleteKeyExW(root, whole, W64, 0); return; }
    RegDeleteKeyExW(root, whole, W64, 0);
    down = RegCreateKeyExW(root, whole, 0, NULL, 0, KEY_ALL_ACCESS | W32, NULL, &key, &made);
    if (!down) { const WCHAR *is = called(key); RegCloseKey(key); key = open(root, whole, W64, &back); if (key) RegCloseKey(key); say(name, "apart %ld %ld %ls", seen, back, is); }
    else say(name, "apart %ld create=%ld", seen, down);
    RegDeleteKeyExW(root, whole, W32, 0);
}
static void native(const char *name, const WCHAR *path, DWORD view) {
    UNICODE_STRING text = { (USHORT)(2 * wcslen(path)), (USHORT)(2 * wcslen(path)), (WCHAR *)path }; OBJECT_ATTRIBUTES a; HANDLE key = NULL;
    InitializeObjectAttributes(&a, &text, OBJ_CASE_INSENSITIVE, NULL, NULL); NTSTATUS s = nt_open(&key, KEY_READ | view, &a);
    say(name, "%08lx %ls", s, called((HKEY)key)); if (key) CloseHandle(key);
}
static void listed(const char *name, HKEY root, const WCHAR *path, DWORD view) {
    HKEY key = open(root, path, view, NULL); WCHAR sub[256]; DWORD i, size; int node = 0;
    for (i = 0; key && (size = 256, !RegEnumKeyExW(key, i, sub, &size, 0, 0, 0, 0)); i++) node += !_wcsicmp(sub, L"WOW6432Node");
    say(name, "%d", node); if (key) RegCloseKey(key);
}
static void text(const char *name, HKEY root, const WCHAR *path, const WCHAR *value, DWORD view) {
    WCHAR data[600]; DWORD size = sizeof data - 2, kind = 0; HKEY key = open(root, path, view, NULL); LONG r = key ? RegQueryValueExW(key, value, 0, &kind, (BYTE *)data, &size) : -1;
    data[r ? 0 : size / 2] = 0; say(name, "%ld %lu %ls", r, r ? 0 : kind, data); if (key) RegCloseKey(key);
}
int main(void) {
    HKEY key, low, high; DWORD made, i; LONG r; char name[80]; HKEY const lm = HKEY_LOCAL_MACHINE, cu = HKEY_CURRENT_USER;
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); ask = (Ask)(void *)GetProcAddress(nt, "NtQueryKey"); nt_open = (Open)(void *)GetProcAddress(nt, "NtOpenKey");
    for (i = 0; i < sizeof SHARED / sizeof *SHARED; i++) both("LM", lm, SHARED[i]);
    for (i = 0; i < sizeof USERS / sizeof *USERS; i++) both("CU", cu, USERS[i]);
    /* 什么标志都不给、给一种、两种都给 */
    static const DWORD views[] = { 0, W32, W64, W32 | W64 };
#define EACH(NAME, CALL) for (i = 0; i < 4; i++) { DWORD view = views[i]; sprintf(name, NAME "_%lu", i); CALL; }
    EACH("software", where(name, lm, L"SOFTWARE\\Microsoft", view)); EACH("node", where(name, lm, L"SOFTWARE\\WOW6432Node\\Microsoft", view));
    EACH("node_lower", where(name, lm, L"Software\\wow6432node", view)); EACH("classes", where(name, lm, L"SOFTWARE\\Classes\\CLSID", view));
    EACH("classes_node", where(name, lm, L"SOFTWARE\\Classes\\WOW6432Node\\CLSID", view)); EACH("node_classes", where(name, lm, L"SOFTWARE\\WOW6432Node\\Classes\\CLSID", view));
    EACH("node_classes_prog", where(name, lm, L"SOFTWARE\\WOW6432Node\\Classes\\.txt", view)); EACH("root_clsid", where(name, HKEY_CLASSES_ROOT, L"CLSID", view));
    EACH("root_txt", where(name, HKEY_CLASSES_ROOT, L".txt", view)); EACH("root_node", where(name, HKEY_CLASSES_ROOT, L"WOW6432Node\\CLSID", view));
    EACH("user", where(name, cu, L"Software\\Microsoft", view)); EACH("node_fonts", where(name, lm, L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", view));
    EACH("list_software", listed(name, lm, L"SOFTWARE", view)); EACH("list_classes", listed(name, lm, L"SOFTWARE\\Classes", view));
    EACH("native", native(name, L"\\Registry\\Machine\\Software\\Microsoft", view)); EACH("native_node", native(name, L"\\Registry\\Machine\\Software\\WOW6432Node\\Microsoft", view));
    EACH("native_software", native(name, L"\\Registry\\Machine\\Software", view)); EACH("native_user", native(name, L"\\Registry\\User\\.DEFAULT\\Software", view));
    /* 拿着一边的句柄往下开：照句柄，还是照这回给的标志 */
    low = open(lm, L"SOFTWARE", W32, &r); high = open(lm, L"SOFTWARE", W64, &r);
    EACH("from_low", where(name, low, L"Microsoft", view)); EACH("from_high", where(name, high, L"Microsoft", view));
    EACH("from_low_classes", where(name, low, L"Classes\\CLSID", view)); EACH("from_high_node", where(name, high, L"WOW6432Node\\Microsoft", view));
    RegCloseKey(low); RegCloseKey(high); low = open(lm, L"SOFTWARE\\Microsoft", W32, &r); high = open(lm, L"SOFTWARE\\Microsoft", W64, &r);
    EACH("from_low_deep", where(name, low, L"Windows\\CurrentVersion", view)); EACH("from_high_deep", where(name, high, L"Windows\\CurrentVersion", view));
    EACH("from_low_same", where(name, low, L"Windows NT\\CurrentVersion\\Fonts", view)); EACH("from_low_self", where(name, low, L"", view)); EACH("from_high_self", where(name, high, L"", view));
    RegCloseKey(low); RegCloseKey(high);
    /* 写进去的字改不改：各写一遍，两边都读回来 */
    static const WCHAR *const words[] = { L"%ProgramFiles%\\a", L"%CommonProgramFiles%\\a", L"%commonprogramfiles%\\a", L"%programfiles%\\a", L" %ProgramFiles%\\a", L"C:\\Program Files\\a", L"%SystemRoot%\\system32\\a", L"C:\\Windows\\System32\\a", L"%windir%\\system32\\a", L"%ProgramFiles%" };
    static const struct { const char *of; const WCHAR *path; int user; } places[] = { { "machine", L"SOFTWARE\\" PROBE, 0 }, { "user", L"Software\\" PROBE, 1 }, { "clsid", L"SOFTWARE\\Classes\\CLSID\\" PROBE, 0 }, { "prog", L"SOFTWARE\\Classes\\" PROBE, 0 } };
    for (DWORD p = 0; p < 4; p++) for (DWORD v = 0; v < 3; v++) {
        HKEY root = places[p].user ? cu : lm; r = RegCreateKeyExW(root, places[p].path, 0, NULL, 0, KEY_ALL_ACCESS | views[v], NULL, &key, &made);
        for (i = 0; !r && i < 10; i++) for (DWORD kind = 1; kind < 3; kind++) {
            WCHAR n[8], back[100] = L"?"; DWORD size = sizeof back; swprintf(n, 8, L"v%lu", i); RegSetValueExW(key, n, 0, kind, (const BYTE *)words[i], 2 * wcslen(words[i]) + 2);
            LONG q = RegQueryValueExW(key, n, 0, NULL, (BYTE *)back, &size); sprintf(name, "write_%s_%lu_%lu_%lu", places[p].of, v, i, kind); if (q || wcscmp(back, words[i])) say(name, "%ld %ls", q, back);
        }
        sprintf(name, "wrote_%s_%lu", places[p].of, v); say(name, "%ld %ls", r, called(key)); RegCloseKey(key); RegDeleteKeyExW(root, places[p].path, views[v] ? views[v] : 0, 0);
    }
    /* 不带标志的删：删的是哪一份 */
    RegCreateKeyExW(lm, L"SOFTWARE\\" PROBE, 0, NULL, 0, KEY_ALL_ACCESS | W32, NULL, &key, &made); RegCloseKey(key); RegCreateKeyExW(lm, L"SOFTWARE\\" PROBE, 0, NULL, 0, KEY_ALL_ACCESS | W64, NULL, &key, &made); RegCloseKey(key);
    r = RegDeleteKeyW(lm, L"SOFTWARE\\" PROBE); where("deleted_low", lm, L"SOFTWARE\\" PROBE, W32); where("deleted_high", lm, L"SOFTWARE\\" PROBE, W64);
    say("deleted", "%ld %ld %ld", r, RegDeleteKeyExW(lm, L"SOFTWARE\\" PROBE, W32, 0), RegDeleteKeyExW(lm, L"SOFTWARE\\" PROBE, W64, 0));
    r = RegCreateKeyExW(lm, L"SOFTWARE\\" PROBE, 0, NULL, 0, KEY_ALL_ACCESS | W32 | W64, NULL, &key, &made); say("create_both", "%ld %ls", r, called(r ? NULL : key)); RegDeleteKeyExW(lm, L"SOFTWARE\\" PROBE, W32, 0); RegDeleteKeyExW(lm, L"SOFTWARE\\" PROBE, W64, 0);
    /* 几个文件夹、几个环境变量 */
    static const WCHAR *const dirs[] = { L"ProgramFilesDir", L"ProgramFilesDir (x86)", L"ProgramW6432Dir", L"ProgramFilesPath", L"CommonFilesDir", L"CommonFilesDir (x86)", L"CommonW6432Dir" };
    for (i = 0; i < 7; i++) { sprintf(name, "dir_%lu_low", i); text(name, lm, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", dirs[i], W32); sprintf(name, "dir_%lu_high", i); text(name, lm, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", dirs[i], W64); }
    text("root_low", lm, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", L"SystemRoot", W32); text("link_low", lm, L"SOFTWARE\\Classes\\CLSID\\{00021401-0000-0000-C000-000000000046}\\InProcServer32", NULL, W32);
    text("link_high", lm, L"SOFTWARE\\Classes\\CLSID\\{00021401-0000-0000-C000-000000000046}\\InProcServer32", NULL, W64);
    static const WCHAR *const vars[] = { L"ProgramFiles", L"ProgramFiles(x86)", L"ProgramW6432", L"CommonProgramFiles", L"CommonProgramFiles(x86)", L"CommonProgramW6432", L"PROCESSOR_ARCHITECTURE", L"PROCESSOR_ARCHITEW6432" };
    for (i = 0; i < 8; i++) { WCHAR v[200] = L"-"; GetEnvironmentVariableW(vars[i], v, 200); sprintf(name, "env_%ls", vars[i]); say(name, "%ls", v); }
    say("END", "ok");
    return 0;
}
