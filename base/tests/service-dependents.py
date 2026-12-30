# SPDX-License-Identifier: LGPL-2.1-or-later
"""和 services-unit.py 一样从打过补丁的 Wine 取函数。只把 RPC 传输换成同进程调用。"""
from pathlib import Path

root = Path("wine/src")
manager = (root / "programs/services/services.c").read_text()
rpc = (root / "programs/services/rpc.c").read_text()
wide = (root / "dlls/sechost/service.c").read_text()
ansi = (root / "dlls/advapi32/service.c").read_text()
idl = (root / "include/wine/svcctl.idl").read_text()


def section(source, first, after):
    start = source.index(first)
    print(source[start:source.index(after, start)])


def function(source, signature):
    start = source.index(signature)
    print(source[start:source.index("\n}", start) + 2])


print(r'''
#include <windows.h>
#include <stdio.h>
#include "programs/services/services.h"
#define CHECK(test) do { if (!(test)) { printf("line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define WINE_ERR(...)
typedef void *SC_RPC_HANDLE;
''')
section(idl, "struct enum_service_status\n", "struct enum_service_status_process")
section(rpc, "typedef enum\n{\n    SC_HTYPE_DONT_CARE", "struct sc_manager_handle")
section(rpc, "struct sc_service_handle ", "static void sc_notify_retain")
for name in ["void service_lock(", "void service_unlock("]:
    function(manager, name)
for name in ["static DWORD validate_context_handle(", "static DWORD validate_service_handle(",
             "static BOOL map_state(", "static BOOL depends_on("]:
    function(rpc, name)
section(rpc, "struct dependent\n", "DWORD __cdecl svcctl_QueryServiceLockStatusW(")
function(wide, "static BOOL set_error(")
function(wide, "static DWORD unpack_dependents(")
print(r'''
#define query_dependents svcctl_EnumDependentServicesW
#define EnumDependentServicesW test_wide
#define EnumDependentServicesA test_ansi
''')
function(wide, "BOOL WINAPI EnumDependentServicesW(")
function(ansi, "BOOL WINAPI EnumDependentServicesA(")
print(r'''
/* 微软 EnumDependentServices、ENUM_SERVICE_STATUS。故意先登记前置项，
 * 再登记同时依赖它和根的服务。两者都要列，后者必须在前。 */
static int sizes(SC_HANDLE h, BOOL ansi)
{
    union { BYTE b[1024]; ENUM_SERVICE_STATUSW w[2]; ENUM_SERVICE_STATUSA a[2]; } out;
    char display[64];
    int len = WideCharToMultiByte(CP_ACP, 0, L"显示", -1, display, sizeof(display), NULL, NULL);
    DWORD i, n, needed, bytes = ansi ? 2 * sizeof(out.a[0]) + 6 + len : 2 * sizeof(out.w[0]) + 18;
    CHECK(len > 0 && bytes < sizeof(out));
    memset(&out, 0x5a, sizeof(out));
    for (i = 0; i <= bytes; i++)
    {
        memset(&out, 0x5a, sizeof(out));
        BOOL ok = ansi ? test_ansi(h, SERVICE_STATE_ALL, i ? out.a : NULL, i, &needed, &n)
                       : test_wide(h, SERVICE_STATE_ALL, i ? out.w : NULL, i, &needed, &n);
        if (i == bytes) CHECK(ok && n == 2 && out.b[bytes] == 0x5a);
        else
        {
            CHECK(!ok && GetLastError() == ERROR_MORE_DATA && needed == bytes && !n);
            /* 答失败的也先把给的那段清零（svcenum.c 的 touched），紧挨着的下一个字节不碰 */
            CHECK(out.b[i] == 0x5a && (!i || (!out.b[0] && !out.b[i-1])));
        }
    }
    if (ansi)
    {
        CHECK(!strcmp(out.a[0].lpServiceName, "C") && !strcmp(out.a[0].lpDisplayName, display));
        CHECK(!strcmp(out.a[1].lpServiceName, "B") && !strcmp(out.a[1].lpDisplayName, "B"));
        CHECK(out.a[0].ServiceStatus.dwCurrentState == SERVICE_PAUSED && out.a[1].ServiceStatus.dwCheckPoint == 9);
    }
    else
    {
        CHECK(!wcscmp(out.w[0].lpServiceName, L"C") && !wcscmp(out.w[0].lpDisplayName, L"显示"));
        CHECK(!wcscmp(out.w[1].lpServiceName, L"B") && !wcscmp(out.w[1].lpDisplayName, L"B"));
        CHECK(out.w[0].ServiceStatus.dwCurrentState == SERVICE_PAUSED && out.w[1].ServiceStatus.dwCheckPoint == 9);
    }
    printf("Depend/%s order=CB short=%lu\n", ansi ? "ansi" : "wide", bytes);
    return 0;
}

/* 大于首轮 4096 字节。每项直接依赖根，另从第二项起依赖前一项。 */
static int chain(void)
{
    struct scmdatabase db = {0};
    struct service_entry root = {.db = &db, .name = L"Root"};
    struct sc_service_handle handle = {.hdr = {SC_HTYPE_SERVICE, SERVICE_ENUMERATE_DEPENDENTS}, .service_entry = &root};
    struct service_entry entries[128] = {0};
    WCHAR names[128][16], deps[128][32] = {0};
    ENUM_SERVICE_STATUSW *out;
    DWORD i, needed, n, size;
    InitializeCriticalSection(&db.cs);
    list_init(&db.services);
    list_add_tail(&db.services, &root.entry);
    for (i = 0; i < 128; i++)
    {
        swprintf(names[i], 16, L"Svc%03lu", i);
        wcscpy(deps[i], L"Root");
        if (i) wcscpy(deps[i]+5, names[i-1]);
        entries[i].db = &db;
        entries[i].name = names[i];
        entries[i].dependOnServices = deps[i];
        entries[i].status.dwCurrentState = SERVICE_RUNNING;
        list_add_tail(&db.services, &entries[i].entry);
    }
    CHECK(!test_wide((SC_HANDLE)&handle, SERVICE_ACTIVE, NULL, 0, &size, &n));
    CHECK(GetLastError() == ERROR_MORE_DATA && size > 4096 && !n);
    CHECK((out = malloc(size)));
    CHECK(test_wide((SC_HANDLE)&handle, SERVICE_ACTIVE, out, size, &needed, &n) && n == 128);
    for (i = 0; i < n; i++) CHECK(!wcscmp(out[i].lpServiceName, names[127-i]));
    printf("Depend/chain=%lu bytes=%lu\n", n, size);
    free(out);
    DeleteCriticalSection(&db.cs);
    return 0;
}

int main(void)
{
    struct scmdatabase db = {0};
    struct service_entry list[5] = {0};
    struct sc_service_handle handle = {.hdr = {SC_HTYPE_SERVICE, SERVICE_QUERY_STATUS}, .service_entry = list};
    SC_HANDLE h = (SC_HANDLE)&handle;
    WCHAR *names[] = {L"A", L"B", L"C", L"D", L"E"};
    union { BYTE b[512]; ENUM_SERVICE_STATUSW w[4]; struct enum_service_status raw[4]; } out, wire;
    DWORD n, needed, i, len;
    InitializeCriticalSection(&db.cs);
    list_init(&db.services);
    for (i = 0; i < 5; i++)
    {
        list[i].db = &db;
        list[i].name = names[i];
        list[i].status.dwCurrentState = SERVICE_STOPPED;
        list_add_tail(&db.services, &list[i].entry);
    }
    list[1].dependOnServices = L"a\0A\0";
    list[1].status.dwCheckPoint = 9;
    list[2].dependOnServices = L"B\0A\0";
    list[2].config.lpDisplayName = L"显示";
    list[2].status.dwCurrentState = SERVICE_PAUSED;
    list[3].dependOnGroups = L"A\0";
    list[4].dependOnServices = L"AA\0";
    CHECK(!test_wide(h, SERVICE_STATE_ALL, NULL, 0, &needed, &n) && GetLastError() == ERROR_ACCESS_DENIED);
    handle.hdr.access = SERVICE_ENUMERATE_DEPENDENTS;
    CHECK(!test_ansi(h, 0, NULL, 0, &needed, &n) && GetLastError() == ERROR_INVALID_PARAMETER);
    CHECK(!test_wide(h, 4, NULL, 0, &needed, &n) && GetLastError() == ERROR_INVALID_PARAMETER);
    CHECK(!sizes(h, FALSE) && !sizes(h, TRUE));
    CHECK(test_wide(h, SERVICE_INACTIVE, out.w, sizeof(out), &needed, &n) && n == 1);
    CHECK(!wcscmp(out.w[0].lpServiceName, L"B"));
    for (i = SERVICE_START_PENDING; i <= SERVICE_PAUSED; i++)
    {
        list[2].status.dwCurrentState = i;
        CHECK(test_wide(h, SERVICE_ACTIVE, out.w, sizeof(out), &needed, &n) && n == 1);
        CHECK(!wcscmp(out.w[0].lpServiceName, L"C") && out.w[0].ServiceStatus.dwCurrentState == i);
    }
    list[2].status.dwCurrentState = SERVICE_STOPPED;
    CHECK(test_ansi(h, SERVICE_ACTIVE, NULL, 0, &needed, &n) && !n);
    CHECK(test_wide(h, SERVICE_ACTIVE, NULL, 0, &needed, &n) && !n);
    puts("Depend/active=6 inactive=B empty=0 denied=5");
    /* 两端的内部约定。逐字节截断、偏移落在表内、留给名字的空间不够。 */
    CHECK(svcctl_EnumDependentServicesW(h, SERVICE_STATE_ALL, NULL, 0, &len, &n) == ERROR_MORE_DATA);
    CHECK(len < sizeof(wire));
    memset(&wire, 0x5a, sizeof(wire));
    CHECK(!svcctl_EnumDependentServicesW(h, SERVICE_STATE_ALL, wire.b, sizeof(wire), &needed, &n));
    CHECK(n == 2 && !wire.b[len] && !wire.b[sizeof(wire)-1]);
    for (i = 0; i < len; i++)
        CHECK(unpack_dependents(wire.b, i, 2, out.w, sizeof(out), &needed, &n) == ERROR_INVALID_DATA);
    wire.raw[1].display_name = 2;
    CHECK(unpack_dependents(wire.b, len, 2, out.w, sizeof(out), &needed, &n) == ERROR_INVALID_DATA);
    list[1].dependOnServices = L"A\0C\0";
    CHECK(!test_wide(h, SERVICE_STATE_ALL, out.w, sizeof(out), &needed, &n) && GetLastError() == ERROR_CIRCULAR_DEPENDENCY);
    list[1].dependOnServices = NULL;
    list[2].dependOnServices = L"B\0";
    CHECK(test_wide(h, SERVICE_STATE_ALL, NULL, 0, &needed, &n) && !n);
    printf("Depend/truncated=%lu cycle=1059 changed=0\n", len);
    DeleteCriticalSection(&db.cs);
    return chain();
}
''')
