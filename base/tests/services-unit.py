# SPDX-License-Identifier: LGPL-2.1-or-later
"""从打过补丁的 Wine 工作树取同一份函数，在一个进程里测，不启动服务。"""
from pathlib import Path

root = Path("wine/src")
manager = (root / "programs/services/services.c").read_text()
rpc = (root / "programs/services/rpc.c").read_text()
client = (root / "dlls/sechost/service.c").read_text()


def function(source, name):
    start = source.index(name)
    print(source[start:source.index("\n}", start) + 2])


print(r'''
#include <windows.h>
#include <stdio.h>
#include "programs/services/services.h"
#define CHECK(test) do { if (!(test)) { printf("line %d: %s\n", __LINE__, #test); return 1; } } while (0)
struct sc_service_handle { struct {DWORD access;} hdr; struct service_entry *service_entry; };
static HANDLE job_completion_port;
#define ARRAY_SIZE(a) ARRAYSIZE(a)
''')
print(manager[manager.index("struct start_frame\n"):manager.index("DWORD service_order(")])
for signature in ["struct service_entry *scmdatabase_find_service(",
                  "struct service_entry *grab_service(", "DWORD service_order("]:
    function(manager, signature)
print(manager[manager.index("struct pending_recovery\n"):manager.index("static DWORD next_recovery(")])
for signature in ["static DWORD set_recovery(", "static BOOL service_accepts_control(",
                  "static WCHAR *pack_dependencies(", "static void fill_status_process("]:
    function(rpc, signature)
function(client, "static DWORD unpack_recovery(")
function(client, "static inline DWORD multisz_size(")
print(r'''
/* 用一份固定的宽配置测 QueryServiceConfigA 的短缓冲和双零。 */
static BOOL fake_config(SC_HANDLE handle, QUERY_SERVICE_CONFIGW *w, DWORD size, DWORD *need)
{
    w->dwServiceType = SERVICE_WIN32_OWN_PROCESS;
    w->dwStartType = SERVICE_DEMAND_START;
    w->dwTagId = w->dwErrorControl = 0;
    w->lpBinaryPathName = L"program";
    w->lpLoadOrderGroup = L"";
    w->lpDependencies = L"B\0C\0+grp\0";
    w->lpServiceStartName = L"user";
    w->lpDisplayName = L"shown";
    return TRUE;
}

static BOOL set_error(DWORD err)
{
    if (err) SetLastError(err);
    return !err;
}

#define ARRAY_SIZE(a) ARRAYSIZE(a)
#define QueryServiceConfigW fake_config
#define QueryServiceConfigA narrow_config
#define DECLSPEC_HOTPATCH
''')
function(client, "BOOL WINAPI DECLSPEC_HOTPATCH QueryServiceConfigA(")
print(r'''
int main(void)
{
    struct scmdatabase db = {0};
    struct service_entry entries[4] = {0}, **order, *a = entries;
    struct process_entry proc = {0};
    struct sc_service_handle handle = {{SERVICE_CHANGE_CONFIG}, a};
    struct pending_recovery *job;
    WCHAR *names[] = {L"A", L"B", L"C", L"D"}, *packed;
    SC_ACTION actions[] = {{SC_ACTION_RESTART, 750}, {SC_ACTION_RUN_COMMAND, 50}, {SC_ACTION_NONE, 0}};
    SERVICE_FAILURE_ACTIONSW in = {600, L"test", L"example", 3, actions};
    union { BYTE bytes[1024]; SERVICE_FAILURE_ACTIONSW w; SERVICE_FAILURE_ACTIONSA a; } buf;
    SERVICE_STATUS_PROCESS status;
    DWORD n, i, bytes;
    HKEY key;
    QUERY_SERVICE_CONFIGA *config = (QUERY_SERVICE_CONFIGA *)buf.bytes;
    CHECK(!narrow_config(NULL, NULL, 0, &n) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    CHECK(n < sizeof(buf));
    memset(&buf, 0x5a, sizeof(buf));
    for (i = 1; i < n; i++)
    {
        CHECK(!narrow_config(NULL, config, i, &bytes) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
        CHECK(bytes == n && buf.bytes[0] == 0x5a);
    }
    CHECK(narrow_config(NULL, config, n, &bytes));
    CHECK(!memcmp(config->lpDependencies, "B\0C\0+grp\0", 10) && buf.bytes[n] == 0x5a);
    printf("Config/ansi=%lu short=%lu\n", n, i);
    list_init(&db.services);
    for (i = 0; i < 4; i++)
    {
        entries[i].db = &db;
        entries[i].name = names[i];
        entries[i].status.dwCurrentState = SERVICE_STOPPED;
        list_add_tail(&db.services, &entries[i].entry);
    }
    a->dependOnServices = L"B\0c\0";
    entries[1].dependOnServices = entries[2].dependOnServices = L"D\0";
    CHECK(!service_order(a, &order, &n, FALSE));
    CHECK(n == 3 && order[0] == entries + 3 && order[1] == entries + 1 && order[2] == entries + 2);
    free(order);
    entries[3].dependOnServices = L"a\0";
    CHECK(service_order(a, NULL, NULL, TRUE) == ERROR_CIRCULAR_DEPENDENCY);
    entries[3].dependOnServices = L"missing\0";
    CHECK(service_order(a, &order, &n, FALSE) == ERROR_SERVICE_DEPENDENCY_DELETED);
    /* 随 Windows 自带、底座没登记的当已经在运行；程序自己登记了同名的照登记走 */
    entries[3].dependOnServices = L"Tcpip\0AFD\0Dhcp\0Dnscache\0LanmanWorkstation\0NetBT\0";
    CHECK(!service_order(a, &order, &n, FALSE) && n == 3 && order[0] == entries + 3);
    free(order);
    entries[3].dependOnServices = L"Tcpip\0";
    entries[2].name = L"Afd";
    a->dependOnServices = L"Tcpip\0AFD\0";
    CHECK(!service_order(a, &order, &n, FALSE) && n == 2 && order[1] == entries + 2);
    free(order);
    entries[2].name = names[2];
    a->dependOnServices = L"B\0c\0";
    entries[3].dependOnServices = L"Tcpip\0missing\0";
    CHECK(service_order(a, &order, &n, FALSE) == ERROR_SERVICE_DEPENDENCY_DELETED);
    a->dependOnGroups = L"grp\0";
    packed = pack_dependencies(a);
    CHECK(packed && !wcscmp(packed, L"\1B\1c\4+grp"));
    free(packed);
    puts("Order/diamond=DBCA cycle=1059 missing=1075 windows=ok");
    proc.process_id = 23;
    a->process = &proc;
    fill_status_process(&status, a);
    CHECK(!status.dwProcessId);
    a->status.dwCurrentState = SERVICE_PAUSED;
    fill_status_process(&status, a);
    CHECK(status.dwProcessId == 23);
    a->status.dwControlsAccepted = SERVICE_ACCEPT_HARDWAREPROFILECHANGE;
    CHECK(!service_accepts_control(a, SERVICE_CONTROL_NETBINDADD));
    CHECK(service_accepts_control(a, SERVICE_CONTROL_INTERROGATE));
    for (i = 128; i <= 255; i++) CHECK(service_accepts_control(a, i));
    CHECK(!service_accepts_control(a, 256));
    puts("Status/stopped=0 paused=23 user=128");
    CHECK(!RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\Keainie\\ServiceUnit", &db.root_key));
    CHECK(!RegCreateKeyW(db.root_key, a->name, &key));
    RegCloseKey(key);
    CHECK(set_recovery(&handle, &in) == ERROR_ACCESS_DENIED);
    handle.hdr.access |= SERVICE_START;
    CHECK(!set_recovery(&handle, &in));
    CHECK(recovery_valid(a->recovery, a->recovery_size));
    for (i = 0; i < a->recovery_size; i++) CHECK(!recovery_valid(a->recovery, i));
    CHECK(unpack_recovery(a->recovery, a->recovery_size, FALSE, NULL, 0, &bytes) == ERROR_INSUFFICIENT_BUFFER);
    CHECK(bytes <= sizeof(buf));
    CHECK(!unpack_recovery(a->recovery, a->recovery_size, FALSE, buf.bytes, bytes, &bytes));
    CHECK(buf.w.cActions == 3 && buf.w.dwResetPeriod == 600 && buf.w.lpsaActions[0].Delay == 750);
    CHECK(!wcscmp(buf.w.lpCommand, L"example") && !wcscmp(buf.w.lpRebootMsg, L"test"));
    CHECK(!unpack_recovery(a->recovery, a->recovery_size, TRUE, buf.bytes, sizeof(buf), &n));
    CHECK(buf.a.cActions == 3 && !strcmp(buf.a.lpCommand, "example") && !strcmp(buf.a.lpRebootMsg, "test"));
    printf("Recovery/wide=%lu ansi=%lu rejected=%lu\n", bytes, n, a->recovery_size);
    job_completion_port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    CHECK(job_completion_port);
    a->status.dwWin32ExitCode = 2;
    service_failed(a, TRUE);
    CHECK(!recoveries);
    a->active_failure_flag = TRUE;
    service_failed(a, TRUE);
    CHECK(recoveries && !recoveries->command);
    service_failed(a, FALSE);
    CHECK(recoveries->command && !wcscmp(recoveries->command, L"example"));
    service_failed(a, FALSE);
    service_failed(a, FALSE);
    CHECK(recoveries->next && !recoveries->next->next);
    while ((job = recoveries))
    {
        recoveries = job->next;
        free(job->name);
        free(job->command);
        free(job);
    }
    CloseHandle(job_completion_port);
    in.lpRebootMsg = L"";
    in.lpCommand = NULL;
    in.lpsaActions = NULL;
    CHECK(!set_recovery(&handle, &in));
    CHECK(!a->recovery->message && a->recovery->count == 3 && a->recovery->command);
    in.lpsaActions = actions;
    in.cActions = 0;
    CHECK(!set_recovery(&handle, &in));
    CHECK(!a->recovery->count && !a->recovery->reset);
    free(a->recovery);
    RegDeleteKeyW(db.root_key, a->name);
    RegCloseKey(db.root_key);
    puts("Recovery/flag=1 queue=2 clear=1");
    return 0;
}
''')
