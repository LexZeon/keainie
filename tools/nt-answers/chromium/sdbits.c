/* SPDX-License-Identifier: MIT
 * 库：-ladvapi32。安全描述符里记着哪几位：D:P、D:AI 设上去、建的时候给，查出来各是什么；说要改、描述符里却没有的；表尾巴空着的那一截
 * 留不留；往下传的条目换不换；进程、线程的「查」「设」连带哪几样。所有者、组是这台机器上的账号就写 user，登录号写 logon。
 * 依据（文档名）：「SECURITY_DESCRIPTOR_CONTROL」「SECURITY_INFORMATION」「ACL」「Process Security and Access Rights」 */
#include <windows.h>
#include <sddl.h>
#include <stdio.h>
typedef LONG(NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef LONG(NTAPI *P)(HANDLE, ULONG, void *);
static Q query;
static P set;
static char me[200];
/* 这个用户写成 user，登录号写成 logon：每台机器不一样（LA 是 GitHub 那台的用户） */
static void put(const char *t)
{
    while (*t) {
        if (!strncmp(t, "S-1-5-5-0-", 10)) { printf("logon"); t += 10; while (*t >= '0' && *t <= '9') t++; }
        else if (me[0] && !strncmp(t, me, strlen(me))) { printf("user"); t += strlen(me); }
        else if (!strncmp(t, ";LA)", 4)) { printf(";user)"); t += 4; }
        else putchar(*t++);
    }
}
static void show(const char *name, HANDLE h, long s)
{
    static DWORD buf[0x400];
    ULONG need = 0;
    char *t = NULL;
    LONG q = query(h, 7, buf, sizeof(buf), &need);
    SECURITY_DESCRIPTOR_RELATIVE *d = (void *)buf;
    ACL *acl = d->Dacl ? (ACL *)((BYTE *)buf + d->Dacl) : NULL;
    if (!q) ConvertSecurityDescriptorToStringSecurityDescriptorA(d, 1, 4, &t, NULL);
    printf("%s set=%08lX query=%08lX control=%x size=%x ", name, s, q, d->Control, acl ? acl->AclSize : 0);
    put(t ? t : "-");
    LocalFree(t);
    t = NULL;
    if (!q && d->Owner) ConvertSidToStringSidA((BYTE *)buf + d->Owner, &t);
    printf(" owner=%s", !t ? "-" : !strncmp(t, "S-1-5-21-", 9) ? "user" : t);
    LocalFree(t);
    t = NULL;
    if (!q && d->Group) ConvertSidToStringSidA((BYTE *)buf + d->Group, &t);
    printf(" group=%s\n", !t ? "-" : !strncmp(t, "S-1-5-21-", 9) ? "user" : t);
    LocalFree(t);
    fflush(stdout);
}
static PSECURITY_DESCRIPTOR sd(const char *text)
{
    PSECURITY_DESCRIPTOR d = NULL;
    ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, &d, NULL);
    return d;
}
static HANDLE fresh(void)
{
    static int n;
    char name[40];
    sprintf(name, "kn_sdbits_%d", n++);
    return CreateEventA(NULL, 0, 0, name);
}
int main(void)
{
    static const struct { const char *name, *text; ULONG what; } sets[] = {
        { "plain", "D:(A;;GA;;;WD)", 4 }, { "protected", "D:P(A;;GA;;;WD)", 4 }, { "inherited", "D:AI(A;;GA;;;WD)", 4 },
        { "request", "D:AR(A;;GA;;;WD)", 4 }, { "request_inherited", "D:ARAI(A;;GA;;;WD)", 4 }, { "all", "D:PARAI(A;;GA;;;WD)", 4 },
        { "say_protected", "D:(A;;GA;;;WD)", 0x80000004 }, { "say_unprotected", "D:P(A;;GA;;;WD)", 0x20000004 },
        { "owner_system", "O:SYD:(A;;GA;;;WD)", 1 }, { "owner_admins", "O:BAD:(A;;GA;;;WD)", 1 }, { "owner_world", "O:WDD:(A;;GA;;;WD)", 1 },
        { "group_system", "G:SYD:(A;;GA;;;WD)", 2 }, { "group_world", "G:WDD:(A;;GA;;;WD)", 2 },
        { "no_dacl", "O:BA", 4 }, { "no_owner", "D:(A;;GA;;;WD)", 1 }, { "no_group", "D:(A;;GA;;;WD)", 2 },
    };
    static const char *const made[] = { "D:P(A;;GA;;;WD)", "D:AI(A;;GA;;;WD)", "D:PARAI(A;;GA;;;WD)", "O:SYD:(A;;GA;;;WD)", "O:WDG:WDD:(A;;GA;;;WD)", "G:SYD:(A;;GA;;;WD)" };
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    query = (Q)(void *)GetProcAddress(nt, "NtQuerySecurityObject");
    set = (P)(void *)GetProcAddress(nt, "NtSetSecurityObject");
    {
        static DWORD user[64];
        HANDLE t;
        DWORD n;
        char *text = NULL;
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
        if (GetTokenInformation(t, TokenUser, user, sizeof(user), &n) && ConvertSidToStringSidA(((TOKEN_USER *)user)->User.Sid, &text)) snprintf(me, sizeof(me), "%s", text);
    }
    for (unsigned i = 0; i < sizeof(sets) / sizeof(*sets); i++) {
        HANDLE h = fresh();
        show(sets[i].name, h, set(h, sets[i].what, sd(sets[i].text)));
        CloseHandle(h);
    }
    { /* 先保护着，再改一次没说保护的；改所有者不动 DACL 的位 */
        HANDLE h = fresh();
        LONG s = set(h, 4, sd("D:P(A;;GA;;;WD)"));
        show("then_owner", h, s | set(h, 1, sd("O:BA")));
        show("then_plain", h, set(h, 4, sd("D:(A;;GA;;;WD)")));
        CloseHandle(h);
    }
    { /* 表比条目大：0x100 个字节，只有一条；默认位开着 */
        static DWORD room[0x40];
        ACL *acl = (ACL *)room;
        SECURITY_DESCRIPTOR a;
        SID_IDENTIFIER_AUTHORITY w = { SECURITY_WORLD_SID_AUTHORITY };
        PSID world;
        AllocateAndInitializeSid(&w, 1, 0, 0, 0, 0, 0, 0, 0, 0, &world);
        InitializeAcl(acl, 0x100, 2);
        AddAccessAllowedAce(acl, 2, GENERIC_ALL, world);
        InitializeSecurityDescriptor(&a, 1);
        SetSecurityDescriptorDacl(&a, TRUE, acl, FALSE);
        HANDLE h = fresh();
        show("roomy", h, set(h, 4, &a));
        SetSecurityDescriptorDacl(&a, TRUE, acl, TRUE);
        show("defaulted", h, set(h, 4, &a));
        CloseHandle(h);
        SECURITY_ATTRIBUTES sa = { sizeof(sa), &a, FALSE };
        h = CreateEventA(&sa, 0, 0, NULL);
        show("roomy_made", h, 0);
        CloseHandle(h);
    }
    for (unsigned i = 0; i < sizeof(made) / sizeof(*made); i++) {
        SECURITY_ATTRIBUTES sa = { sizeof(sa), sd(made[i]), FALSE };
        char id[80];
        HANDLE h;
        SetLastError(0);
        h = CreateEventA(&sa, 0, 0, NULL);
        sprintf(id, "made %s err=%lu", made[i], GetLastError());
        if (h) show(id, h, 0); else printf("%s 没建成\n", id);
        CloseHandle(h);
    }
    { /* 往下传的条目：里面的通用权限换不换（事件、登记项、文件、文件夹）；登记项、文件的「不准改」位留不留 */
        static const char *const lists[] = { "D:P(A;OICI;GA;;;WD)", "D:P(A;OICIIO;GA;;;WD)(A;;0xffffff;;;WD)", "D:P(A;CI;GR;;;WD)", "D:PARAI(A;;GA;;;WD)", "D:NO_ACCESS_CONTROL" };
        char tmp[MAX_PATH], file[MAX_PATH + 20], folder[MAX_PATH + 20];
        HKEY key = NULL;
        GetTempPathA(MAX_PATH, tmp);
        snprintf(file, sizeof(file), "%skn_sdbits.tmp", tmp);
        snprintf(folder, sizeof(folder), "%skn_sdbits.dir", tmp);
        CreateDirectoryA(folder, NULL);
        RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\kn_sdbits", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
        HANDLE each[] = { fresh(), (HANDLE)key,
                          CreateFileA(file, READ_CONTROL | WRITE_DAC | DELETE, 7, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL),
                          CreateFileA(folder, READ_CONTROL | WRITE_DAC, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL) };
        static const char *const names[] = { "event", "key", "file", "folder" };
        for (unsigned i = 0; i < 4; i++) {
            for (unsigned j = 0; j < sizeof(lists) / sizeof(*lists); j++) {
                char id[80];
                sprintf(id, "%s %s", names[i], lists[j]);
                show(id, each[i], set(each[i], 4, sd(lists[j])));
            }
            CloseHandle(each[i]);
        }
        RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\kn_sdbits");
        RemoveDirectoryA(folder);
    }
    { /* 进程的一位位：要一样，得到哪些 */
        static LONG(NTAPI *object)(HANDLE, int, void *, ULONG, ULONG *);
        object = (void *)GetProcAddress(nt, "NtQueryObject");
        for (int i = 9; i <= 13; i++) {
            HANDLE h = OpenProcess(1u << i, FALSE, GetCurrentProcessId());
            ULONG basic[14] = { 0 };
            if (h) object(h, 0, basic, sizeof(basic), NULL);
            printf("open_process %x: %lx\n", 1u << i, basic[1]);
            CloseHandle(h);
            h = OpenThread(1u << i, FALSE, GetCurrentThreadId());
            basic[1] = 0;
            if (h) object(h, 0, basic, sizeof(basic), NULL);
            printf("open_thread %x: %lx\n", 1u << i, basic[1]);
            CloseHandle(h);
        }
        /* 描述符只准「查」，要「有限的查」给不给 */
        STARTUPINFOA si = { sizeof(si) };
        PROCESS_INFORMATION pi;
        SECURITY_ATTRIBUTES sa = { sizeof(sa), sd("D:(A;;0x400;;;WD)"), FALSE };
        char line[] = "cmd /c exit";
        if (CreateProcessA(NULL, line, &sa, NULL, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
            static const DWORD asks[] = { 0x400, 0x1000, 0x1400, 0x200, 0x2000000 };
            for (int i = 0; i < 5; i++) {
                ULONG basic[14] = { 0 };
                HANDLE h = OpenProcess(asks[i], FALSE, pi.dwProcessId);
                DWORD e = h ? 0 : GetLastError();
                if (h) object(h, 0, basic, sizeof(basic), NULL);
                printf("only_query asks %lx: err=%lu %lx\n", asks[i], e, basic[1]);
                CloseHandle(h);
            }
            TerminateProcess(pi.hProcess, 0);
        } else printf("CreateProcess err=%lu\n", GetLastError());
    }
    return 0;
}
