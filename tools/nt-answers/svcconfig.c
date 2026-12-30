/* 微软 ChangeServiceConfig2、QueryServiceConfig2、ControlService、StartService。
 * 只在独立测试环境里跑。两项按需服务都用本程序，退出前停止并删除。 */
#include <windows.h>
#include <stdio.h>

static SERVICE_STATUS_HANDLE handle;
static SERVICE_STATUS status;
static HANDLE stop;
static DWORD WINAPI control(DWORD code, DWORD type, void *data, void *context)
{
    /* SERVICE_FAILURE_ACTIONS：只让本题自己的服务进程退出，故意不报 STOPPED。 */
    if (code == 201) SetEvent((HANDLE)context);
    if (code == SERVICE_CONTROL_STOP)
    {
        status.dwCurrentState = SERVICE_STOP_PENDING;
        status.dwControlsAccepted = 0;
        SetServiceStatus(handle, &status);
        SetEvent(stop);
    }
    return 0;
}

static void WINAPI serve(DWORD n, WCHAR **args)
{
    HANDLE events[2];
    events[0] = stop = CreateEventW(NULL, TRUE, FALSE, NULL);
    events[1] = CreateEventW(NULL, TRUE, FALSE, NULL);
    handle = RegisterServiceCtrlHandlerExW(args[0], control, events[1]);
    if (!handle) return;
    status.dwServiceType = SERVICE_WIN32_OWN_PROCESS;
    status.dwCurrentState = SERVICE_START_PENDING;
    status.dwWaitHint = 3000;
    status.dwCheckPoint = 1;
    SetServiceStatus(handle, &status);
    Sleep(150);
    status.dwWaitHint = status.dwCheckPoint = 0;
    status.dwCurrentState = SERVICE_RUNNING;
    status.dwControlsAccepted = SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PARAMCHANGE;
    SetServiceStatus(handle, &status);
    if (WaitForMultipleObjects(2, events, FALSE, 20000) == WAIT_OBJECT_0 + 1)
    {
        Sleep(100);
        ExitProcess(3);
    }
    CloseHandle(events[1]);
    status.dwCurrentState = SERVICE_STOPPED;
    status.dwControlsAccepted = 0;
    SetServiceStatus(handle, &status);
    CloseHandle(stop);
}

static DWORD wait_state(SC_HANDLE service, DWORD state)
{
    SERVICE_STATUS_PROCESS s;
    DWORD need;
    for (int i = 0; i < 100; i++) {
        if (!QueryServiceStatusEx(service, SC_STATUS_PROCESS_INFO, (BYTE *)&s, sizeof(s), &need)) break;
        if (s.dwCurrentState == state) return s.dwProcessId;
        Sleep(50);
    }
    return MAXDWORD;
}

/* 微软 EnumDependentServicesA/W。先问大小，再用答复的长度取状态。
 * 仅有一项直接依赖，分别在启动前、运行中、停止后核对。 */
static BOOL dependent(SC_HANDLE lower, const WCHAR *upper, DWORD state)
{
    union { BYTE b[1024]; ENUM_SERVICE_STATUSW w; ENUM_SERVICE_STATUSA a; } buf;
    DWORD mask = state == SERVICE_STOPPED ? SERVICE_INACTIVE : SERVICE_ACTIVE;
    DWORD wide, ansi, n, need;
    char name[80];
    if (!WideCharToMultiByte(CP_ACP, 0, upper, -1, name, sizeof(name), NULL, NULL)) return FALSE;
    if (EnumDependentServicesW(lower, mask, NULL, 0, &wide, &n) || GetLastError() != ERROR_MORE_DATA ||
        !wide || wide > sizeof(buf) || !EnumDependentServicesW(lower, mask, &buf.w, wide, &need, &n) ||
        n != 1 || !buf.w.lpServiceName || wcscmp(upper, buf.w.lpServiceName) ||
        buf.w.ServiceStatus.dwCurrentState != state) return FALSE;
    if (EnumDependentServicesA(lower, mask, NULL, 0, &ansi, &n) || GetLastError() != ERROR_MORE_DATA ||
        !ansi || ansi > sizeof(buf) || !EnumDependentServicesA(lower, mask, &buf.a, ansi, &need, &n) ||
        n != 1 || !buf.a.lpServiceName || strcmp(name, buf.a.lpServiceName) ||
        buf.a.ServiceStatus.dwCurrentState != state) return FALSE;
    if (!EnumDependentServicesW(lower, SERVICE_STATE_ALL ^ mask, &buf.w, sizeof(buf), &need, &n) || n)
        return FALSE;
    printf("Svc/enum\tstate=%lu wide=%lu ansi=%lu\n", state, wide, ansi);
    return TRUE;
}

#define CHECK(x) do { if (!(x)) { printf("Svc/line%d\terr=%lu\n", __LINE__, GetLastError()); goto done; } } while (0)
int main(int argc, char **argv)
{
    WCHAR lower[64] = {0}, upper[64], path[MAX_PATH], cmd[MAX_PATH+20];
    SC_HANDLE scm = NULL, a = NULL, b = NULL;
    SERVICE_TABLE_ENTRYW table[] = {{L"", serve}, {NULL, NULL}};
    SC_ACTION actions[] = {{SC_ACTION_RESTART, 250}, {SC_ACTION_NONE, 0}};
    SERVICE_FAILURE_ACTIONSW set = {3600, NULL, L"sample", 2, actions};
    SERVICE_FAILURE_ACTIONS_FLAG flag = {TRUE};
    SERVICE_DELAYED_AUTO_START_INFO delayed = {TRUE};
    union { BYTE bytes[4096]; QUERY_SERVICE_CONFIGW conf; SERVICE_FAILURE_ACTIONSW fail; SERVICE_FAILURE_ACTIONSA ansi; } buf;
    DWORD need, pid, err;
    int bad = 1;
    if (argc > 1) return !StartServiceCtrlDispatcherW(table);
    swprintf(lower, 63, L"KeainieLower%lu", GetCurrentProcessId());
    swprintf(upper, 64, L"KeainieUpper%lu", GetCurrentProcessId());
    CHECK(GetModuleFileNameW(NULL, path, MAX_PATH));
    swprintf(cmd, MAX_PATH+20, L"\"%ls\" serve", path);
    CHECK((scm = OpenSCManagerW(NULL, NULL, SC_MANAGER_CREATE_SERVICE)));
    CHECK((a = CreateServiceW(scm, lower, NULL, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS,
                              SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, cmd, NULL, NULL, NULL, NULL, NULL)));
    CHECK((b = CreateServiceW(scm, upper, NULL, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS,
                              SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, cmd, NULL, NULL, lower, NULL, NULL)));
    CHECK(ChangeServiceConfig2W(b, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, &delayed));
    delayed.fDelayedAutostart = FALSE;
    CHECK(QueryServiceConfig2W(b, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (BYTE *)&delayed, sizeof(delayed), &need));
    printf("Svc/delayed\t%d\n", delayed.fDelayedAutostart);
    delayed.fDelayedAutostart = FALSE;
    CHECK(ChangeServiceConfig2W(b, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, &delayed));
    CHECK(ChangeServiceConfigW(b, SERVICE_NO_CHANGE, SERVICE_DEMAND_START, SERVICE_NO_CHANGE,
                                NULL, NULL, NULL, NULL, NULL, NULL, NULL));
    CHECK(QueryServiceConfigW(b, &buf.conf, sizeof(buf), &need));
    CHECK(buf.conf.lpDependencies && !wcscmp(buf.conf.lpDependencies, lower));
    CHECK(ChangeServiceConfig2W(b, SERVICE_CONFIG_FAILURE_ACTIONS, &set));
    CHECK(ChangeServiceConfig2W(b, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, &flag));
    flag.fFailureActionsOnNonCrashFailures = FALSE;
    CHECK(QueryServiceConfig2W(b, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, (BYTE *)&flag, sizeof(flag), &need));
    CHECK(flag.fFailureActionsOnNonCrashFailures);
    CHECK(!QueryServiceConfig2W(b, SERVICE_CONFIG_FAILURE_ACTIONS, NULL, 0, &need));
    printf("Svc/size\t%lu %lu\n", GetLastError(), need);
    CHECK(need <= sizeof(buf) && QueryServiceConfig2W(b, SERVICE_CONFIG_FAILURE_ACTIONS, buf.bytes, need, &need));
    CHECK(buf.fail.cActions == 2 && buf.fail.lpsaActions && buf.fail.lpCommand);
    printf("Svc/actions\t%lu %d %lu %d %ls\n", buf.fail.dwResetPeriod, buf.fail.lpsaActions[0].Type,
           buf.fail.lpsaActions[0].Delay, buf.fail.lpsaActions[1].Type, buf.fail.lpCommand);
    CHECK(QueryServiceConfig2A(b, SERVICE_CONFIG_FAILURE_ACTIONS, buf.bytes, sizeof(buf), &need));
    CHECK(buf.ansi.cActions == 2 && buf.ansi.lpCommand && !strcmp(buf.ansi.lpCommand, "sample"));
    CHECK(dependent(a, upper, SERVICE_STOPPED));
    CHECK(StartServiceW(b, 0, NULL));
    CHECK((pid = wait_state(a, SERVICE_RUNNING)) && pid != MAXDWORD);
    CHECK((pid = wait_state(b, SERVICE_RUNNING)) && pid != MAXDWORD);
    CHECK(dependent(a, upper, SERVICE_RUNNING));
    CHECK(!ControlService(a, SERVICE_CONTROL_STOP, &status));
    err = GetLastError();
    printf("Svc/dependent\t%lu\n", err);
    CHECK(err == ERROR_DEPENDENT_SERVICES_RUNNING);
    CHECK(ControlService(b, SERVICE_CONTROL_PARAMCHANGE, &status));
    CHECK(!ControlService(b, SERVICE_CONTROL_NETBINDADD, &status));
    printf("Svc/netbind\t%lu state=%lu\n", GetLastError(), status.dwCurrentState);
    CHECK(ControlService(b, 201, &status));
    {
        SERVICE_STATUS_PROCESS s;
        int changed = 0;
        for (int i = 0; i < 200; i++) {
            CHECK(QueryServiceStatusEx(b, SC_STATUS_PROCESS_INFO, (BYTE *)&s, sizeof(s), &need));
            if (s.dwCurrentState == SERVICE_RUNNING && s.dwProcessId && s.dwProcessId != pid) { changed = 1; break; }
            Sleep(50);
        }
        printf("Svc/restart\t%d\n", changed);
        CHECK(changed);
    }
    CHECK(ControlService(b, SERVICE_CONTROL_STOP, &status));
    CHECK(!wait_state(b, SERVICE_STOPPED));
    CHECK(dependent(a, upper, SERVICE_STOPPED));
    puts("Svc/stopped\tpid=0");
    bad = 0;
done:
    if (b) { ControlService(b, SERVICE_CONTROL_STOP, &status); wait_state(b, SERVICE_STOPPED); DeleteService(b); CloseServiceHandle(b); }
    if (a) { ControlService(a, SERVICE_CONTROL_STOP, &status); wait_state(a, SERVICE_STOPPED); DeleteService(a); CloseServiceHandle(a); }
    if (scm) CloseServiceHandle(scm);
    return bad;
}
