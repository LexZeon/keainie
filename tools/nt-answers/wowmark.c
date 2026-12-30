// SPDX-License-Identifier: LGPL-2.1-or-later
/* 登记项两边的事，wowreg.c 没问到的：两边名字一样的键带 KEY_WOW64_64KEY 打开以后，不带标志往下开的在哪一边、写进去的字改不改（句柄上有没有记号：
 * NtQueryKey 第 7 类，文档「KEY_INFORMATION_CLASS」的 KeyHandleTagsInformation）；换 system32 的只有哪几处下面；路径开头多一个、中间多一个、
 * 结尾多一个「\\」；两边共用的键在不在（SOFTWARE\Khronos 不问：装了显卡驱动才有，看机器）。同一份源码编 64 位、32 位各问一遍：答案在 wowmark/ 和 wowmark32/。库：-ladvapi32 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#define W32 KEY_WOW64_32KEY
#define W64 KEY_WOW64_64KEY
#define PROBE L"KeainieProbe"
typedef NTSTATUS (NTAPI *Ask)(HANDLE, int, void *, ULONG, ULONG *);
static Ask ask;
static void say(const char *name, const char *form, ...) {
    char room[2000]; va_list list; va_start(list, form); vsnprintf(room, sizeof room, form, list); va_end(list); printf("Mark/%s\t%s\n", name, room); fflush(stdout); }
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
    L"SOFTWARE\\Policies", L"SOFTWARE\\RegisteredApplications", L"SYSTEM\\CurrentControlSet\\Control",
};
/* 名字里用户的 SID 写成 * */
static const WCHAR *called(HKEY key) {
    static WCHAR room[4][600]; static int turn; WCHAR *out = room[turn = (turn + 1) % 4], *sid; ULONG size = 0; struct { ULONG length; WCHAR name[590]; } info;
    if (!key || ask(key, 3, &info, sizeof info, &size)) return L"-";
    info.name[info.length / 2] = 0; wcscpy(out, info.name);
    if ((sid = wcsstr(out, L"\\S-1-5-"))) { WCHAR *end = sid + 1; while (*end && *end != L'\\' && *end != L'_') end++; sid[1] = L'*'; memmove(sid + 2, end, 2 * wcslen(end) + 2); }
    return out; }
static DWORD tags(HKEY key) { DWORD room = 0x5a5a5a5a; ULONG size = 0; return ask(key, 7, &room, 4, &size) ? 0xffffffff : room; }
static void mark(const char *of, HKEY key) { char name[260]; sprintf(name, "tags_%s", of); say(name, "%lx", tags(key)); }
static HKEY open(HKEY from, const WCHAR *path, DWORD view, LONG *result) { HKEY key = NULL; LONG r = RegOpenKeyExW(from, path, 0, KEY_ALL_ACCESS | view, &key); if (r == 5) r = RegOpenKeyExW(from, path, 0, KEY_READ | view, &key); *result = r; return r ? NULL : key; }
static void where(const char *name, HKEY from, const WCHAR *path, DWORD view) { LONG r; HKEY key = open(from, path, view, &r); if (r) say(name, "%ld", r); else { say(name, "0 %ls", called(key)); mark(name, key); RegCloseKey(key); } }
static const WCHAR *const WORDS[] = { L"%ProgramFiles%\\a", L"C:\\Windows\\System32\\a", L"%SystemRoot%\\system32\\a" };
static void words(const char *name, HKEY key) {
    char all[600] = ""; for (int i = 0; i < 3; i++) { WCHAR back[100] = L"?"; DWORD size = sizeof back; RegSetValueExW(key, L"v", 0, REG_SZ, (const BYTE *)WORDS[i], 2 * wcslen(WORDS[i]) + 2);
        LONG r = RegQueryValueExW(key, L"v", 0, NULL, (BYTE *)back, &size); sprintf(all + strlen(all), " %ld:%ls", r, back); }
    RegDeleteValueW(key, L"v"); say(name, "%s", all + 1); }
/* 在 from 下面照 path、view 建一把，看它在哪、写进去的字改不改，再删掉 */
static void made(const char *name, HKEY from, const WCHAR *path, DWORD view) {
    HKEY key = NULL; DWORD how = 0; char sub[240]; LONG r = RegCreateKeyExW(from, path, 0, NULL, 0, KEY_ALL_ACCESS | view, NULL, &key, &how); sprintf(sub, "made_%s", name);
    if (r) { say(sub, "%ld", r); return; }
    say(sub, "0 how=%lu %ls", how, called(key)); mark(sub, key); sprintf(sub, "words_%s", name); words(sub, key); RegCloseKey(key); RegDeleteKeyExW(from, path, view, 0); }
int main(void) {
    HKEY const lm = HKEY_LOCAL_MACHINE, cu = HKEY_CURRENT_USER; LONG r; char name[200]; static const DWORD views[] = { 0, W32, W64 }; static const char *const said[] = { "none", "low", "high" };
    ask = (Ask)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    static const struct { const char *of; const WCHAR *path, *below; int user; } froms[] = {
        { "classes", L"SOFTWARE\\Classes", L"CLSID", 0 }, { "own_classes", L"Software\\Classes", L"CLSID", 1 }, { "microsoft", L"SOFTWARE\\Microsoft", L"Windows\\CurrentVersion", 0 },
        { "root", L"", L"SOFTWARE\\Microsoft", 0 }, { "system", L"SYSTEM", L"CurrentControlSet", 0 }, { "fonts", L"SOFTWARE\\Microsoft\\Windows NT", L"CurrentVersion\\Fonts", 0 } };
    RegCreateKeyW(cu, L"Software\\Classes\\CLSID", &(HKEY){0});
    for (int f = 0; f < 6; f++) for (int v = 0; v < 3; v++) {
        HKEY from = open(froms[f].user ? cu : lm, froms[f].path, views[v], &r); sprintf(name, "%s_%s", froms[f].of, said[v]); if (r) { say(name, "%ld", r); continue; }
        say(name, "0 %ls", called(from)); mark(name, from);
        for (int w = 0; w < 3; w++) { sprintf(name, "%s_%s_%s", froms[f].of, said[v], said[w]); where(name, from, froms[f].below, views[w]); }
        /* 不带标志打开的那把，再往下、写字 */
        HKEY next = open(from, froms[f].below, 0, &r); if (!r) { sprintf(name, "%s_%s_next", froms[f].of, said[v]); made(name, next, PROBE, 0); RegCloseKey(next); }
        RegCloseKey(from); }
    HKEY high = open(lm, L"SOFTWARE\\Classes", W64, &r); made("prog_from_high", high, PROBE, 0); made("clsid_from_high", high, L"CLSID\\" PROBE, 0); RegCloseKey(high);
    /* 字在哪几处下面换 */
    static const struct { const char *of; const WCHAR *path; int user; } places[] = {
        { "user_mid_classes", L"Software\\" PROBE L"\\Classes\\Item", 1 }, { "machine_mid_classes", L"SOFTWARE\\" PROBE L"\\Classes\\Item", 0 }, { "tail_classes", L"SOFTWARE\\" PROBE L"_Classes", 0 },
        { "own_classes_prog", L"Software\\Classes\\" PROBE, 1 }, { "own_classes_clsid", L"Software\\Classes\\CLSID\\" PROBE, 1 }, { "machine_classes_prog", L"SOFTWARE\\Classes\\" PROBE, 0 },
        { "machine_node_classes", L"SOFTWARE\\Classes\\" PROBE L"\\Classes", 0 }, { "system", L"SYSTEM\\" PROBE, 0 }, { "fonts", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts\\" PROBE, 0 } };
    for (int p = 0; p < 9; p++) made(places[p].of, places[p].user ? cu : lm, places[p].path, 0);
    RegDeleteTreeW(cu, L"Software\\" PROBE); RegDeleteTreeW(lm, L"SOFTWARE\\" PROBE); RegDeleteTreeW(lm, L"SOFTWARE\\Classes\\" PROBE);
    HKEY users = NULL; RegOpenKeyExW(HKEY_USERS, L".DEFAULT\\Software", 0, KEY_ALL_ACCESS, &users); made("default_classes", users, L"Classes\\" PROBE, 0);
    /* 多出来的「\\」 */
    static const struct { const char *of; const WCHAR *path; } slashes[] = { { "lead", L"\\SOFTWARE\\Microsoft" }, { "twice", L"SOFTWARE\\\\Microsoft" }, { "end", L"SOFTWARE\\Microsoft\\" }, { "end_twice", L"SOFTWARE\\Microsoft\\\\" },
        { "lead_system", L"\\SYSTEM\\CurrentControlSet" }, { "twice_system", L"SYSTEM\\\\CurrentControlSet" }, { "end_system", L"SYSTEM\\CurrentControlSet\\" }, { "only", L"\\" } };
    for (int s = 0; s < 8; s++) for (int v = 0; v < 3; v++) { sprintf(name, "slash_%s_%s", slashes[s].of, said[v]); where(name, lm, slashes[s].path, views[v]); }
    /* 同样的直接问内核：中间、结尾多一个的是 kernelbase 收拾的还是内核收下的 */
    typedef NTSTATUS (NTAPI *Open)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *); Open nt_open = (Open)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtOpenKey"); HKEY real = open(lm, L"", W64, &r);
    for (int s = 0; s < 8; s++) for (int whole = 0; whole < 2; whole++) { WCHAR path[200]; HANDLE key = NULL; swprintf(path, 200, L"%ls%ls", whole ? L"\\Registry\\Machine\\" : L"", slashes[s].path); UNICODE_STRING u = { (USHORT)(2 * wcslen(path)), (USHORT)(2 * wcslen(path)), path };
        OBJECT_ATTRIBUTES a; InitializeObjectAttributes(&a, &u, OBJ_CASE_INSENSITIVE, whole ? NULL : (HANDLE)real, NULL); NTSTATUS got = nt_open(&key, KEY_READ, &a); sprintf(name, "native_%s_%s", slashes[s].of, whole ? "whole" : "root"); say(name, "%08lx %ls", got, called((HKEY)key)); if (key) CloseHandle(key); }
    /* 结尾带「\\」、上一层还没有的：说新建还是说已经有，类名记不记得上 */
    static const struct { const char *of; const WCHAR *path; } news[] = { { "plain", L"Software\\" PROBE L"\\A\\B" }, { "slash", L"Software\\" PROBE L"\\C\\D\\" }, { "one", L"Software\\" PROBE L"\\E\\" }, { "lead", L"\\Software\\" PROBE L"\\F" }, { "twice", L"Software\\" PROBE L"\\G\\\\H" } };
    for (int n = 0; n < 5; n++) { HKEY key = NULL; DWORD how = 0, size = 40; WCHAR kind[40] = L"-"; r = RegCreateKeyExW(cu, news[n].path, 0, (WCHAR *)L"Kind", 0, KEY_ALL_ACCESS, NULL, &key, &how);
        if (!r) RegQueryInfoKeyW(key, kind, &size, 0, 0, 0, 0, 0, 0, 0, 0, 0); sprintf(name, "new_%s", news[n].of); say(name, "%ld how=%lu %ls class=%ls", r, how, called(key), kind); if (key) RegCloseKey(key); }
    HKEY parent = NULL; WCHAR kind[40] = L"-"; DWORD size = 40; if (!RegOpenKeyExW(cu, L"Software\\" PROBE L"\\A", 0, KEY_READ, &parent)) { RegQueryInfoKeyW(parent, kind, &size, 0, 0, 0, 0, 0, 0, 0, 0, 0); RegCloseKey(parent); } say("new_parent_class", "%ls", kind);
    RegDeleteTreeW(cu, L"Software\\" PROBE);
    for (unsigned s = 0; s < sizeof SHARED / sizeof *SHARED; s++) { char plain[200]; int at = 0; for (const WCHAR *c = SHARED[s]; *c; c++) plain[at++] = *c == L'\\' ? '.' : *c == L' ' ? '_' : (char)*c; plain[at] = 0;
        LONG low, wide; HKEY a = open(lm, SHARED[s], W32, &low), b = open(lm, SHARED[s], W64, &wide); sprintf(name, "there_%s", plain); say(name, "%ld %ld", low, wide); if (a) RegCloseKey(a); if (b) RegCloseKey(b); }
    say("END", "ok"); return 0; }
