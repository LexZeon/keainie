// SPDX-License-Identifier: MIT
// 微软 EnumDependentServicesA/W、CreateServiceW。仅在允许创建服务的隔离机器跑。
// 四项均禁用，不启动。B 依赖 A，C 只依赖 B，D 同时依赖 A 和 B。只删除本题建成的项。
#include <windows.h>
#include <stdio.h>

static WCHAR names[4][64];

static DWORD ask(SC_HANDLE h, const char *tag, BOOL ansi, DWORD state, DWORD size)
{
    union { BYTE b[4096]; ENUM_SERVICE_STATUSW w[16]; ENUM_SERVICE_STATUSA a[16]; } buf;
    DWORD need = 0xcccccccc, count = 0xcccccccc, error;
    BOOL ok;
    memset(&buf, 0x5a, sizeof(buf));
    SetLastError(0xdead);
    ok = ansi ? EnumDependentServicesA(h, state, size ? buf.a : NULL, size, &need, &count)
              : EnumDependentServicesW(h, state, size ? buf.w : NULL, size, &need, &count);
    error = GetLastError();
    printf("Enum/%s/%c/%lu/%lu ok=%d e=%lu need=%lu n=%lu touched=%d",
           tag, ansi ? 'A' : 'W', state, size, ok, error, need, count, buf.b[0] != 0x5a);
    if (ok && count <= 4)
    {
        for (DWORD i = 0; i < count; i++)
        {
            WCHAR name[64] = {0};
            int j;
            if (ansi && buf.a[i].lpServiceName)
                MultiByteToWideChar(CP_ACP, 0, buf.a[i].lpServiceName, -1, name, 64);
            if (!ansi && buf.w[i].lpServiceName) lstrcpynW(name, buf.w[i].lpServiceName, 64);
            for (j = 0; j < 4 && wcscmp(name, names[j]); j++) {}
            printf(" %c:%lu:%d", "ABCD?"[j],
                   ansi ? buf.a[i].ServiceStatus.dwCurrentState : buf.w[i].ServiceStatus.dwCurrentState,
                   ansi ? (buf.a[i].lpDisplayName ? (int)strlen(buf.a[i].lpDisplayName) : -1)
                        : (buf.w[i].lpDisplayName ? (int)wcslen(buf.w[i].lpDisplayName) : -1));
        }
    }
    puts("");
    return !ok && error == ERROR_MORE_DATA ? need : 0;
}

int main(void)
{
    SC_HANDLE scm, h[4] = {0}, limited = NULL;
    WCHAR path[MAX_PATH], cmd[MAX_PATH+4], both[130] = {0}, shown[80];
    DWORD len = GetModuleFileNameW(NULL, path, MAX_PATH);
    int bad = 1;
    if (!len || len >= MAX_PATH) return 2;
    swprintf(cmd, MAX_PATH+4, L"\"%ls\"", path);
    for (int i = 0; i < 4; i++)
        swprintf(names[i], 63, L"EnumProbe%08lx%c", GetCurrentProcessId(), 'A'+i);
    wcscpy(both, names[0]);
    wcscpy(both + wcslen(both) + 1, names[1]);
    swprintf(shown, 80, L"%ls-显示", names[3]);
    scm = OpenSCManagerW(NULL, NULL, SC_MANAGER_CREATE_SERVICE | SC_MANAGER_CONNECT);
    if (!scm) { printf("Enum/scm %lu\n", GetLastError()); return 3; }
    for (int i = 0; i < 4; i++)
    {
        const WCHAR *deps[] = {NULL, names[0], names[1], both};
        h[i] = CreateServiceW(scm, names[i], i == 3 ? shown : NULL, SERVICE_ALL_ACCESS,
                              SERVICE_WIN32_OWN_PROCESS, SERVICE_DISABLED, SERVICE_ERROR_NORMAL,
                              cmd, NULL, NULL, deps[i], NULL, NULL);
        if (!h[i]) { printf("Enum/create%d %lu\n", i, GetLastError()); goto done; }
    }
    limited = OpenServiceW(scm, names[0], SERVICE_QUERY_STATUS);
    if (!limited) { printf("Enum/open %lu\n", GetLastError()); goto done; }
    for (int a = 0; a <= 1; a++)
    {
        DWORD need = ask(h[0], "root", a, SERVICE_STATE_ALL, 0);
        if (need > 1 && need <= 4096)
        {
            ask(h[0], "root", a, SERVICE_STATE_ALL, need - 1);
            ask(h[0], "root", a, SERVICE_STATE_ALL, need);
        }
        ask(h[0], "root", a, SERVICE_STATE_ALL, 4096);
        ask(h[0], "root", a, SERVICE_ACTIVE, 0);
        ask(h[0], "root", a, SERVICE_INACTIVE, 4096);
        ask(h[0], "root", a, 0, 4096);
        ask(h[1], "middle", a, SERVICE_STATE_ALL, 4096);
        ask(h[2], "leaf", a, SERVICE_STATE_ALL, 0);
        ask(limited, "limited", a, SERVICE_STATE_ALL, 4096);
    }
    bad = 0;
done:
    if (limited) CloseServiceHandle(limited);
    for (int i = 3; i >= 0; i--) if (h[i])
    {
        if (!DeleteService(h[i])) { printf("Enum/delete%d %lu\n", i, GetLastError()); bad = 1; }
        CloseServiceHandle(h[i]);
    }
    CloseServiceHandle(scm);
    return bad;
}
