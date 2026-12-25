/* SPDX-License-Identifier: MIT
 * 应用容器（文档「AppContainer Isolation」「DeriveAppContainerSidFromAppContainerName」「CreateAppContainerProfile」
 * 「SECURITY_CAPABILITIES」「UpdateProcThreadAttribute」）：名字变成 SID、建和删个人文件夹、造应用容器的令牌、开一个在里面的子进程。
 * kernelbase 导出的 AppContainer… 几个文档没写，接口照 Chromium 公开的源码（sandbox/win/src/app_container_base.cc）。
 * 用户的 SID 换成 U，用户文件夹换成 ~。每行一个答案：AC/<题>\t<答案>。库：-ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <sddl.h>
#include <aclapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HRESULT (WINAPI *Derive)(PCWSTR, PSID *), (WINAPI *Create)(PCWSTR, PCWSTR, PCWSTR, PSID_AND_ATTRIBUTES, DWORD, PSID *), (WINAPI *Delete)(PCWSTR), (WINAPI *Folder)(PCWSTR, PWSTR *);
static HRESULT (WINAPI *Moniker)(PCWSTR, PSID *), (WINAPI *Register)(PSID, PCWSTR, PCWSTR), (WINAPI *Unregister)(PSID), (WINAPI *Lookup)(PSID, PWSTR *);
static void (WINAPI *Free_)(void *);
static BOOL (WINAPI *Token)(HANDLE, SECURITY_CAPABILITIES *, HANDLE *);
static BOOL (WINAPI *ObjectPath)(HANDLE, PSID, ULONG, PWSTR, ULONG *);
static BOOL (WINAPI *Caps)(PCWSTR, PSID **, DWORD *, PSID **, DWORD *);
static LONG (WINAPI *Query)(HANDLE, ULONG, void *, ULONG, ULONG *), (WINAPI *LowBox)(HANDLE *, HANDLE, ACCESS_MASK, void *, PSID, ULONG, SID_AND_ATTRIBUTES *, ULONG, HANDLE *);

static char user[200], home[MAX_PATH];
static const char *sid(PSID s)
{
    static char b[8][260]; static int n; char *o = b[n = (n + 1) & 7], *t = NULL;
    if (!s) return "null";
    if (!ConvertSidToStringSidA(s, &t)) return "bad";
    strcpy(o, !strcmp(t, user) ? "U" : !strncmp(t, "S-1-5-5-", 8) ? "L" : t); LocalFree(t);
    return o;
}
static const char *path(const WCHAR *w)
{
    static char b[4][600]; static int n; char *o = b[n = (n + 1) & 3], a[600];
    if (!w) return "null";
    WideCharToMultiByte(CP_UTF8, 0, w, -1, a, 600, 0, 0);
    if (home[0] && !_strnicmp(a, home, strlen(home))) sprintf(o, "~%s", a + strlen(home)); else strcpy(o, a);
    return o;
}
static void *get(HANDLE t, ULONG c, LONG *status, ULONG *size)
{
    static char b[8][8192]; static int n; char *o = b[n = (n + 1) & 7]; ULONG need = 0; LONG s;
    memset(o, 0, 8192); s = Query(t, c, o, 8192, &need); if (status) *status = s; if (size) *size = need;
    return s < 0 ? NULL : o;
}
static int by_text(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }
static const char *groups(HANDLE t, ULONG c)
{
    static char b[4][6000]; static int n; char *o = b[n = (n + 1) & 3], *all[64]; TOKEN_GROUPS *g = get(t, c, 0, 0); DWORD i, k = 0;
    if (!g) return "none";
    for (i = 0; i < g->GroupCount && i < 64; i++) { all[k] = malloc(260); sprintf(all[k++], "%s:%lx", sid(g->Groups[i].Sid), g->Groups[i].Attributes); }
    qsort(all, k, sizeof *all, by_text); sprintf(o, "%lu", g->GroupCount);
    for (i = 0; i < k; i++) { strcat(o, " "); strcat(o, all[i]); free(all[i]); }
    return o;
}
static void about(const char *who, HANDLE t)
{
    LONG s; ULONG n; DWORD *d; TOKEN_APPCONTAINER_INFORMATION *a; TOKEN_MANDATORY_LABEL *l; TOKEN_USER *u; TOKEN_PRIVILEGES *p; TOKEN_STATISTICS *st; int c;
    static const int NUMBERS[] = {15, 21, 29, 32, 40, 46, 8, 9, 18, 26};
    for (c = 0; c < (int)(sizeof NUMBERS / sizeof *NUMBERS); c++) { d = get(t, NUMBERS[c], &s, &n); if (NUMBERS[c] == 32 && d && *d) *d = 1; printf("AC/%s_%d\t%08lx %lu %lx\n", who, NUMBERS[c], s, n, d ? *d : 0); }
    a = get(t, 31, &s, &n); printf("AC/%s_sid\t%08lx %lu %s\n", who, s, a && a->TokenAppContainer ? 0 : n, a ? sid(a->TokenAppContainer) : "");
    printf("AC/%s_caps\t%s\n", who, groups(t, 30));
    l = get(t, 25, &s, &n); printf("AC/%s_label\t%08lx %s %lx\n", who, s, l ? sid(l->Label.Sid) : "", l ? l->Label.Attributes : 0);
    u = get(t, 1, &s, &n); printf("AC/%s_user\t%08lx %s %lx\n", who, s, u ? sid(u->User.Sid) : "", u ? u->User.Attributes : 0);
    p = get(t, 3, &s, &n); printf("AC/%s_privileges\t%08lx %lu", who, s, p ? p->PrivilegeCount : 0); if (p) for (n = 0; n < p->PrivilegeCount && n < 4; n++) printf(" %lu:%lx", p->Privileges[n].Luid.LowPart, p->Privileges[n].Attributes); printf("\n");
    printf("AC/%s_admin\t%s\n", who, strstr(groups(t, 2), "S-1-5-32-544") ? strstr(groups(t, 2), "S-1-5-32-544:") : "none");
    printf("AC/%s_restricting\t%s\n", who, groups(t, 11));
    { TOKEN_DEFAULT_DACL *d = get(t, 6, &s, &n); DWORD i; printf("AC/%s_dacl\t%08lx", who, s); if (d && d->DefaultDacl) for (i = 0; i < d->DefaultDacl->AceCount; i++) { ACCESS_ALLOWED_ACE *e; GetAce(d->DefaultDacl, i, (void **)&e); printf(" %d:%lx:%s", e->Header.AceType, e->Mask, sid((PSID)&e->SidStart)); } printf("\n"); }
    st = get(t, 10, &s, &n); if (st) printf("AC/%s_type\t%d %d\n", who, st->TokenType, st->TokenType == TokenImpersonation ? st->ImpersonationLevel : 0);
}
static int by_name(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }
static void list(const WCHAR *top, char **all, int *k)
{
    WCHAR p[600]; WIN32_FIND_DATAW f; HANDLE h; swprintf(p, 600, L"%s\\*", top); h = FindFirstFileW(p, &f);
    if (h == INVALID_HANDLE_VALUE) return;
    do { if (!wcscmp(f.cFileName, L".") || !wcscmp(f.cFileName, L"..")) continue; swprintf(p, 600, L"%s\\%s", top, f.cFileName); all[(*k)++] = _strdup(path(p)); if (f.dwFileAttributes & 16 && *k < 60) list(p, all, k); } while (*k < 60 && FindNextFileW(h, &f));
    FindClose(h);
}
static void show(const char *name, const WCHAR *top) { char *all[64]; int k = 0, i; list(top, all, &k); qsort(all, k, sizeof *all, by_name); printf("AC/%s\t%d", name, k); for (i = 0; i < k; i++) printf(" %s", all[i]); printf("\n"); }
static void security(const char *name, const WCHAR *at)
{
    PSECURITY_DESCRIPTOR d = 0; char *t = 0, *c; DWORD e = GetNamedSecurityInfoW((WCHAR *)at, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION, 0, 0, 0, 0, &d);
    if (!e) ConvertSecurityDescriptorToStringSecurityDescriptorA(d, SDDL_REVISION_1, DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION, &t, 0);
    c = t ? strstr(t, "S:") : 0; printf("AC/%s\t%lu label=%s container=%d\n", name, e, c ? c : "none", t && strstr(t, "S-1-15-2-") != 0);
}
static void mapping(const char *name, PSID s)
{
    char p[500], *t = 0; HKEY k; DWORD i, e; ConvertSidToStringSidA(s, &t);
    sprintf(p, "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppContainer\\Mappings\\%s", t);
    e = RegOpenKeyExA(HKEY_CURRENT_USER, p, 0, KEY_READ, &k); printf("AC/%s\t%lu", name, e);
    if (!e) { for (i = 0; ; i++) { char v[100]; WCHAR d[300]; DWORD vn = 100, dn = sizeof d - 2, ty; WCHAR vw[100]; memset(d, 0, sizeof d); if (RegEnumValueW(k, i, vw, &vn, 0, &ty, (BYTE *)d, &dn)) break; WideCharToMultiByte(65001, 0, vw, -1, v, 100, 0, 0); printf(" %s:%lu=%s", v, ty, ty == REG_SZ ? path(d) : "?"); } RegCloseKey(k); }
    printf("\n");
}
static void inside(const char *who)
{
    HANDLE t = 0, e; WCHAR p[600], *w = 0; ULONG n = 0; BOOL ok; char v[600];
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t); about(who, t);
    n = GetTempPathW(600, p); printf("AC/%s_temp\t%s\n", who, path(p));
    n = GetEnvironmentVariableW(L"LOCALAPPDATA", p, 600); printf("AC/%s_local\t%s\n", who, n ? path(p) : "none");
    n = GetEnvironmentVariableA("USERPROFILE", v, 600); printf("AC/%s_profile\t%d\n", who, n && !_stricmp(v, home));
    e = OpenEventA(SYNCHRONIZE, FALSE, "Local\\keainie-outside"); printf("AC/%s_outside_event\t%d e%lu\n", who, !!e, e ? 0 : GetLastError());
    e = OpenEventA(SYNCHRONIZE, FALSE, "Local\\keainie-nowhere"); printf("AC/%s_no_such_event\t%d e%lu\n", who, !!e, e ? 0 : GetLastError());
    e = OpenEventA(SYNCHRONIZE, FALSE, "keainie-outside"); printf("AC/%s_outside_bare_name\t%d e%lu\n", who, !!e, e ? 0 : GetLastError());
    SetLastError(0); e = CreateEventA(0, 0, 0, "keainie-outside"); printf("AC/%s_same_name\t%d e%lu\n", who, !!e, GetLastError());
    e = CreateEventA(0, 0, 0, "Local\\keainie-inside"); printf("AC/%s_inside_event\t%d e%lu\n", who, !!e, e ? 0 : GetLastError());
    ok = ObjectPath && ObjectPath(0, 0, 600, p, &n); printf("AC/%s_objects\t%d %s\n", who, ok, ok ? path(p) : "");
    e = CreateFileW(L"C:\\Windows\\win.ini", GENERIC_READ, 1, 0, OPEN_EXISTING, 0, 0); printf("AC/%s_read_windows\t%d e%lu\n", who, e != INVALID_HANDLE_VALUE, e != INVALID_HANDLE_VALUE ? 0 : GetLastError());
    n = GetTempPathW(600, p); wcscat(p, L"keainie-in.txt"); e = CreateFileW(p, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0); printf("AC/%s_write_temp\t%d e%lu\n", who, e != INVALID_HANDLE_VALUE, e != INVALID_HANDLE_VALUE ? 0 : GetLastError());
    { PSID mine = 0; HRESULT hr; TOKEN_APPCONTAINER_INFORMATION *a = get(t, 31, 0, 0); char *s = 0; WCHAR ws[300]; if (a && a->TokenAppContainer && ConvertSidToStringSidA(a->TokenAppContainer, &s)) { MultiByteToWideChar(0, 0, s, -1, ws, 300); hr = Folder ? Folder(ws, &w) : -1; printf("AC/%s_folder\t%08lx %s\n", who, hr, hr ? "" : path(w)); } (void)mine; }
}
static void *block; /* 给子进程的环境块，没有就照抄自己的 */
static void child(const char *who, char *self, SECURITY_CAPABILITIES *sc, DWORD *policy, HANDLE token)
{
    STARTUPINFOEXA s; PROCESS_INFORMATION p = {0}; SIZE_T n = 0; char line[700]; BOOL ok; DWORD c = 0; HANDLE t = 0;
    memset(&s, 0, sizeof s); s.StartupInfo.cb = sizeof s; s.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    s.StartupInfo.hStdOutput = s.StartupInfo.hStdError = GetStdHandle(STD_OUTPUT_HANDLE); s.StartupInfo.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    InitializeProcThreadAttributeList(NULL, 2, 0, &n); s.lpAttributeList = malloc(n); InitializeProcThreadAttributeList(s.lpAttributeList, 2, 0, &n);
    ok = UpdateProcThreadAttribute(s.lpAttributeList, 0, 0x20009, sc, sizeof *sc, NULL, NULL); printf("AC/%s_attribute\t%d e%lu\n", who, ok, ok ? 0 : GetLastError());
    if (policy) { ok = UpdateProcThreadAttribute(s.lpAttributeList, 0, 0x2000F, policy, sizeof *policy, NULL, NULL); printf("AC/%s_policy\t%d e%lu\n", who, ok, ok ? 0 : GetLastError()); }
    sprintf(line, "\"%s\" child %s", self, who); fflush(stdout);
    ok = token ? CreateProcessAsUserA(token, NULL, line, NULL, NULL, TRUE, EXTENDED_STARTUPINFO_PRESENT, block, NULL, &s.StartupInfo, &p) : CreateProcessA(NULL, line, NULL, NULL, TRUE, EXTENDED_STARTUPINFO_PRESENT, block, NULL, &s.StartupInfo, &p);
    printf("AC/%s\t%d e%lu\n", who, ok, ok ? 0 : GetLastError());
    if (ok) { if (WaitForSingleObject(p.hProcess, 8000)) TerminateProcess(p.hProcess, 0x5709); WaitForSingleObject(p.hProcess, 2000); GetExitCodeProcess(p.hProcess, &c); printf("AC/%s_exit\t%lx\n", who, c); if (OpenProcessToken(p.hProcess, TOKEN_QUERY, &t)) { DWORD *d = get(t, 29, 0, 0); printf("AC/%s_from_here\t%lx\n", who, d ? *d : 9); } }
}
static void let_in(char *self)
{
    PSECURITY_DESCRIPTOR d; PACL a; BOOL x, y; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;FA;;;WD)(A;;FA;;;AC)(A;;FA;;;S-1-15-2-2)", 1, &d, 0);
    GetSecurityDescriptorDacl(d, &x, &a, &y); printf("AC/let_in\t%lu\n", SetNamedSecurityInfoA(self, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, 0, 0, a, 0));
}
/* 哪一题卡住了也要把前面的答案交出来 */
static DWORD WINAPI watchdog(void *p) { (void)p; Sleep(45000); printf("AC/stuck\tyes\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 3); return 0; }

static const char *only = "";
int main(int argc, char **argv)
{
    if (argc == 2) only = argv[1]; /* n：不问 NT 那一层；t：不开子进程 */
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (argc < 3) { /* 自己没了，开过的都跟着没（建到一半卡住的子进程会一直拿着输出不放） */
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limit; HANDLE job = CreateJobObjectW(NULL, NULL); memset(&limit, 0, sizeof limit); limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limit, sizeof limit); AssignProcessToJobObject(job, GetCurrentProcess());
    }
    setvbuf(stdout, NULL, _IONBF, 0); CloseHandle(CreateThread(NULL, 0, watchdog, NULL, 0, NULL));
    HMODULE u = LoadLibraryA("userenv.dll"), k = GetModuleHandleA("kernelbase.dll"); HANDLE t = 0; char *text, self[MAX_PATH], ev[MAX_PATH]; TOKEN_USER *me; PSID s = 0, s2, mine = 0; HRESULT hr; WCHAR *w, big[80]; int i; WCHAR packages[600], one[700];
#define G(m, p, x) p = (void *)GetProcAddress(m, x); if (argc < 2) printf("AC/has_%s\t%d\n", x, p != 0)
    setvbuf(stdout, NULL, _IONBF, 0);
    G(u, Derive, "DeriveAppContainerSidFromAppContainerName"); G(u, Create, "CreateAppContainerProfile"); G(u, Delete, "DeleteAppContainerProfile"); G(u, Folder, "GetAppContainerFolderPath");
    G(k, Moniker, "AppContainerDeriveSidFromMoniker"); G(k, Register, "AppContainerRegisterSid"); G(k, Unregister, "AppContainerUnregisterSid"); G(k, Lookup, "AppContainerLookupMoniker"); G(k, Free_, "AppContainerFreeMemory");
    G(k, Token, "CreateAppContainerToken"); G(k, ObjectPath, "GetAppContainerNamedObjectPath"); G(k, Caps, "DeriveCapabilitySidsFromName");
    Query = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryInformationToken");
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t); me = get(t, 1, 0, 0); if (me && ConvertSidToStringSidA(me->User.Sid, &text)) { strcpy(user, text); mine = malloc(100); CopySid(100, mine, me->User.Sid); }
    if (argc > 2) { GetEnvironmentVariableA("KEAINIE_HOME_WAS", home, MAX_PATH); inside(argv[2]); return 0; }
    LowBox = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtCreateLowBoxToken");
    GetEnvironmentVariableA("USERPROFILE", home, MAX_PATH); SetEnvironmentVariableA("KEAINIE_HOME_WAS", home); GetModuleFileNameA(NULL, self, MAX_PATH);
    about("plain", t);

    /* 名字变 SID */
#define D(tag, name) s = (PSID)1; hr = Derive ? Derive(name, &s) : -1; printf("AC/derive_%s\t%08lx %s\n", tag, hr, hr ? (s == (PSID)1 ? "kept" : s ? "?" : "null") : sid(s)); if (!hr) FreeSid(s)
    D("plain", L"keainie.test"); D("case", L"Keainie.TEST"); D("space", L"a b"); D("cjk", L"\x53ef\x7231\x634f"); D("accent", L"\x00c9t\x00e9"); D("one", L"x"); D("empty", L""); D("null", NULL); D("slash", L"a\\b"); D("star", L"a*b");
    for (i = 0; i < 80; i++) big[i] = 'q'; big[64] = 0; D("long64", big); big[64] = 'q'; big[65] = 0; D("long65", big); big[65] = 'q'; big[79] = 0; D("long79", big);
    if (Moniker) { s = 0; hr = Moniker(L"keainie.test", &s); printf("AC/moniker\t%08lx %s\n", hr, hr ? "" : sid(s)); hr = Moniker(NULL, &s); printf("AC/moniker_null\t%08lx\n", hr); hr = Moniker(L"", &s); printf("AC/moniker_empty\t%08lx\n", hr); }

    big[64] = 'q'; big[65] = 0; if (Moniker) { hr = Moniker(big, &s); printf("AC/moniker_long65\t%08lx\n", hr); }
    { WCHAR p[600]; ULONG n = 7; BOOL ok = ObjectPath && ObjectPath(0, 0, 600, p, &n); printf("AC/objects_plain\t%d e%lu %lu %s\n", ok, ok ? 0 : GetLastError(), n, ok ? path(p) : "");
      Derive(L"Keainie.Box", &s); n = 7; ok = ObjectPath && ObjectPath(0, s, 600, p, &n); printf("AC/objects_given\t%d e%lu %lu %s\n", ok, ok ? 0 : GetLastError(), n, ok ? path(p) : "");
      n = 7; ok = ObjectPath && ObjectPath(0, s, 10, p, &n); printf("AC/objects_short\t%d e%lu %lu\n", ok, ok ? 0 : GetLastError(), n); n = 7; ok = ObjectPath && ObjectPath(0, 0, 0, NULL, &n); printf("AC/objects_plain_ask\t%d e%lu %lu\n", ok, ok ? 0 : GetLastError(), n);
      ok = ObjectPath && ObjectPath(0, mine, 600, p, &n); printf("AC/objects_user\t%d e%lu %lu\n", ok, ok ? 0 : GetLastError(), n); }

    /* 登记 */
    if (Register && Derive && !Derive(L"Keainie.Reg", &s)) {
        w = (WCHAR *)1; hr = Lookup(s, &w); printf("AC/lookup_before\t%08lx %s\n", hr, w == (WCHAR *)1 ? "kept" : "set");
        hr = Unregister(s); printf("AC/unregister_before\t%08lx\n", hr);
        hr = Register(s, L"Keainie.Reg", L"Shown name"); printf("AC/register\t%08lx\n", hr); mapping("mapping", s);
        hr = Register(s, L"Keainie.Reg", L"Other"); printf("AC/register_again\t%08lx\n", hr);
        w = 0; hr = Lookup(s, &w); printf("AC/lookup\t%08lx %s\n", hr, path(w)); if (!hr) Free_(w);
        hr = Unregister(s); printf("AC/unregister\t%08lx\n", hr); mapping("mapping_gone", s);
        hr = Lookup(s, &w); printf("AC/lookup_after\t%08lx\n", hr); hr = Unregister(s); printf("AC/unregister_again\t%08lx\n", hr);
        hr = Register(s, L"Not.The.Same", L"d"); printf("AC/register_other_name\t%08lx\n", hr); if (!hr) { hr = Lookup(s, &w); printf("AC/lookup_other_name\t%08lx %s\n", hr, hr ? "" : path(w)); Unregister(s); }
        hr = Register(s, L"Keainie.Reg", NULL); printf("AC/register_no_display\t%08lx\n", hr); if (!hr) { mapping("mapping_no_display", s); Unregister(s); }
        hr = Register(s, NULL, L"d"); printf("AC/register_no_name\t%08lx\n", hr); if (!hr) Unregister(s);
        FreeSid(s);
    }
    /* 个人文件夹 */
    ExpandEnvironmentStringsW(L"%LOCALAPPDATA%\\Packages", packages, 600);
    if (Create && Delete) {
        s = 0; hr = Create(L"Keainie.Prof", L"Shown", L"What it is", NULL, 0, &s); printf("AC/profile\t%08lx %s\n", hr, hr ? "" : sid(s));
        if (!hr) { mapping("profile_mapping", s); swprintf(one, 700, L"%s\\Keainie.Prof", packages); show("profile_files", one); swprintf(one, 700, L"%s\\Keainie.Prof\\AC", packages); security("profile_security", one);
            ConvertSidToStringSidA(s, &text); MultiByteToWideChar(0, 0, text, -1, one, 700); w = 0; hr = Folder(one, &w); printf("AC/profile_folder\t%08lx %s\n", hr, hr ? "" : path(w)); FreeSid(s); }
        s2 = (PSID)1; hr = Create(L"Keainie.Prof", L"Shown", L"What it is", NULL, 0, &s2); printf("AC/profile_again\t%08lx %s\n", hr, s2 == (PSID)1 ? "kept" : s2 ? "set" : "null");
        hr = Create(L"keainie.prof", L"Shown", L"What it is", NULL, 0, &s2); printf("AC/profile_again_case\t%08lx\n", hr);
        hr = Delete(L"Keainie.Prof"); printf("AC/profile_delete\t%08lx\n", hr); swprintf(one, 700, L"%s\\Keainie.Prof", packages); printf("AC/profile_gone\t%d\n", GetFileAttributesW(one) == INVALID_FILE_ATTRIBUTES);
        hr = Delete(L"Keainie.Prof"); printf("AC/profile_delete_again\t%08lx\n", hr); hr = Delete(L"Keainie.Never"); printf("AC/profile_delete_never\t%08lx\n", hr);
        hr = Create(L"", L"d", L"d", NULL, 0, &s); printf("AC/profile_empty\t%08lx\n", hr); hr = Create(L"Keainie.NoShown", NULL, L"d", NULL, 0, &s); printf("AC/profile_no_display\t%08lx\n", hr); Delete(L"Keainie.NoShown");
        hr = Create(L"Keainie.NoSays", L"d", NULL, NULL, 0, &s); printf("AC/profile_no_description\t%08lx\n", hr); Delete(L"Keainie.NoSays"); hr = Create(L"bad\\name", L"d", L"d", NULL, 0, &s); printf("AC/profile_slash\t%08lx\n", hr); if (!hr) Delete(L"bad\\name");
        hr = Create(L"Keainie.Blank", L"", L"", NULL, 0, &s); printf("AC/profile_blank_words\t%08lx\n", hr); Delete(L"Keainie.Blank"); hr = Folder(L"S-1-15-2-1-2-3-4-5-6-7", &w); printf("AC/folder_unknown\t%08lx\n", hr); hr = Folder(L"junk", &w); printf("AC/folder_junk\t%08lx\n", hr);
        hr = Delete(NULL); printf("AC/profile_delete_null\t%08lx\n", hr); hr = Delete(L""); printf("AC/profile_delete_empty\t%08lx\n", hr);
    }
    /* 令牌和里面的子进程 */
    if (Derive && Caps && !Derive(L"Keainie.Box", &s)) {
        SECURITY_CAPABILITIES sc = {0}; SID_AND_ATTRIBUTES all[3]; PSID *g = 0, *c = 0; DWORD gn = 0, cn = 0, one_ = 1, zero = 0; HANDLE box = 0, primary = 0, low = 0; BOOL ok;
        memset(all, 0, sizeof all); ConvertStringSidToSidA("S-1-15-3-1", &all[0].Sid); all[0].Attributes = SE_GROUP_ENABLED; Caps(L"lpacCom", &g, &gn, &c, &cn); all[1].Sid = cn ? c[0] : 0; all[1].Attributes = SE_GROUP_ENABLED;
        printf("AC/capability\t%s %s\n", gn ? sid(g[0]) : "none", cn ? sid(c[0]) : "none");
        sc.AppContainerSid = s; sc.Capabilities = all; sc.CapabilityCount = 2;
        if (Token) { ok = Token(NULL, &sc, &box); printf("AC/token\t%d e%lu\n", ok, ok ? 0 : GetLastError()); if (ok) about("box", box);
            sc.CapabilityCount = 0; sc.Capabilities = NULL; ok = Token(t, &sc, &low); printf("AC/token_no_caps\t%d e%lu\n", ok, ok ? 0 : GetLastError()); if (ok) { printf("AC/token_no_caps_caps\t%s\n", groups(low, 30)); ok = Token(low, &sc, &primary); printf("AC/token_twice\t%d e%lu\n", ok, ok ? 0 : GetLastError()); }
            sc.AppContainerSid = mine; ok = Token(NULL, &sc, &low); printf("AC/token_user_sid\t%d e%lu\n", ok, ok ? 0 : GetLastError()); sc.AppContainerSid = NULL; ok = Token(NULL, &sc, &low); printf("AC/token_no_sid\t%d e%lu\n", ok, ok ? 0 : GetLastError()); }
        if (LowBox && !strchr(only, 'n')) { /* 权限、对象属性、SID、能力；句柄 */
            LONG r; HANDLE q = 0, narrow = 0, copy = 0; DWORD i; static const ACCESS_MASK RIGHTS[] = {TOKEN_QUERY, TOKEN_DUPLICATE, TOKEN_DUPLICATE | TOKEN_QUERY, TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY};
#define L(tag, from, access, who, count, list) q = (HANDLE)5; r = LowBox(&q, from, access, NULL, who, count, list, 0, NULL); printf("AC/lowbox_%s\t%08lx %s\n", tag, r, q == (HANDLE)5 ? "kept" : q ? "set" : "null"); if (r >= 0) CloseHandle(q)
            L("plain", t, TOKEN_ALL_ACCESS, s, 2, all); L("user_sid", t, TOKEN_ALL_ACCESS, mine, 0, NULL); L("null_sid", t, TOKEN_ALL_ACCESS, NULL, 0, NULL); L("no_access", t, 0, s, 0, NULL);
            L("null_token", NULL, TOKEN_ALL_ACCESS, s, 0, NULL); L("pseudo_token", (HANDLE)-4, TOKEN_ALL_ACCESS, s, 0, NULL); L("process", GetCurrentProcess(), TOKEN_ALL_ACCESS, s, 0, NULL); L("capability_as_sid", t, TOKEN_ALL_ACCESS, all[0].Sid, 0, NULL);
            for (i = 0; i < 4; i++) { char tag[40]; sprintf(tag, "from_%lx", RIGHTS[i]); DuplicateHandle(GetCurrentProcess(), t, GetCurrentProcess(), &narrow, RIGHTS[i], FALSE, 0); L(tag, narrow, TOKEN_ALL_ACCESS, s, 0, NULL); CloseHandle(narrow); }
            DuplicateTokenEx(t, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &copy); q = 0; r = LowBox(&q, copy, TOKEN_ALL_ACCESS, NULL, s, 2, all, 0, NULL); printf("AC/lowbox_impersonation\t%08lx\n", r); if (r >= 0) { HANDLE d = 0; about("worn", q); DuplicateTokenEx(q, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenPrimary, &d); if (d) about("copied", d); }
        }
        { char room[400]; SIZE_T n = sizeof room; BOOL ok2; LPPROC_THREAD_ATTRIBUTE_LIST l = (void *)room; InitializeProcThreadAttributeList(l, 4, 0, &n);
          ok2 = UpdateProcThreadAttribute(l, 0, 0x20009, &sc, 8, NULL, NULL); printf("AC/attribute_short\t%d e%lu\n", ok2, ok2 ? 0 : GetLastError()); ok2 = UpdateProcThreadAttribute(l, 0, 0x2000F, &one_, 8, NULL, NULL); printf("AC/policy_long\t%d e%lu\n", ok2, ok2 ? 0 : GetLastError());
          { DWORD seven = 7; ok2 = UpdateProcThreadAttribute(l, 0, 0x2000F, &seven, 4, NULL, NULL); printf("AC/policy_seven\t%d e%lu\n", ok2, ok2 ? 0 : GetLastError()); } }
        if (strchr(only, 't')) return 0;
        sc.AppContainerSid = s; sc.Capabilities = all; sc.CapabilityCount = 2; let_in(self); CreateEventA(0, 1, 0, "Local\\keainie-outside");
        child("bare", self, &sc, NULL, NULL); /* 没建过个人文件夹 */
        { PSID made = 0; hr = Create(L"Keainie.Box", L"Box", L"Box", NULL, 0, &made); printf("AC/box_profile\t%08lx\n", hr); }
        child("inside", self, &sc, NULL, NULL); child("less", self, &sc, &one_, NULL); child("more", self, &sc, &zero, NULL); child("as_user", self, &sc, &one_, t);
        { static char own[4000]; char *at = own, root[MAX_PATH]; GetEnvironmentVariableA("SystemRoot", root, MAX_PATH); /* 自己给的环境块：里头有的换掉，没有的加上吗 */
#define E(...) at += sprintf(at, __VA_ARGS__) + 1
          E("KEAINIE_HOME_WAS=%s", home); E("LOCALAPPDATA=C:\\mine"); E("SystemRoot=%s", root); E("TEMP=C:\\mine\\temp"); E("USERPROFILE=%s", home); *at = 0; block = own; child("own_block", self, &sc, NULL, NULL); block = NULL; }
        sc.AppContainerSid = mine; child("wrong", self, &sc, NULL, NULL);
        Delete(L"Keainie.Box");
    }
    (void)ev;
    return 0;
}
