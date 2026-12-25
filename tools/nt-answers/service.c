// SPDX-License-Identifier: LGPL-2.1-or-later
// 服务管理器（文档「Service Control Manager」）：安装程序、更新程序、游戏平台都要装一个自己的服务。自己既是装服务的，也是那个服务：
// 建、问、开、暂停、发自己定的号、停、改、删，每一步答什么、登记项里写成什么样；服务那一头拿到什么参数、按什么次序收到什么；
// 不是服务的程序当服务开、程序不在。只用公开文档里有的调用。
// 编：gcc -O1 service.c -ladvapi32（32 位的 i686-w64-mingw32-gcc）
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winsvc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NAME L"KeainieProbe"
#define NOTES "Software\\KeainieProbe"
#define KEY "SYSTEM\\CurrentControlSet\\Services\\KeainieProbe"

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Service/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

// ---------- 服务那一头：看见什么都接在登记项的一个字符串后面 ----------
static SERVICE_STATUS_HANDLE handle;
static SERVICE_STATUS status;
static HANDLE stopping;

static void note(const char *format, ...)
{
    char all[4096] = "", one[256];
    DWORD size = sizeof(all) - 1;
    va_list args;
    HKEY key;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (RegCreateKeyExA(HKEY_LOCAL_MACHINE, NOTES, 0, NULL, 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, NULL, &key, NULL)) return;
    RegQueryValueExA(key, "Seen", NULL, NULL, (BYTE *)all, &size);
    if (strlen(all) + strlen(one) + 2 < sizeof(all)) { strcat(all, one); strcat(all, ";"); }
    RegSetValueExA(key, "Seen", 0, REG_SZ, (BYTE *)all, strlen(all) + 1);
    RegCloseKey(key);
}
static void tell(DWORD state, DWORD accepted)
{
    status.dwServiceType = SERVICE_WIN32_OWN_PROCESS;
    status.dwCurrentState = state;
    status.dwControlsAccepted = accepted;
    if (!SetServiceStatus(handle, &status)) note("status %lu failed %lu", state, GetLastError());
}
static DWORD WINAPI control(DWORD code, DWORD type, void *data, void *context)
{
    (void)data;
    note("control %lu type %lu context %d", code, type, context == (void *)0x1234);
    switch (code)
    {
    case SERVICE_CONTROL_STOP:
        status.dwWin32ExitCode = ERROR_SERVICE_SPECIFIC_ERROR;
        status.dwServiceSpecificExitCode = 77;
        tell(SERVICE_STOP_PENDING, 0);
        SetEvent(stopping);
        return NO_ERROR;
    case SERVICE_CONTROL_PAUSE: tell(SERVICE_PAUSED, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PAUSE_CONTINUE); return NO_ERROR;
    case SERVICE_CONTROL_CONTINUE: tell(SERVICE_RUNNING, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PAUSE_CONTINUE); return NO_ERROR;
    case SERVICE_CONTROL_INTERROGATE: return NO_ERROR;
    case 200: return 4321;
    }
    return ERROR_CALL_NOT_IMPLEMENTED;
}
static void WINAPI service_main(DWORD count, LPWSTR *words)
{
    WCHAR folder[MAX_PATH], user[64] = L"", station[64] = L"";
    DWORD session = 99, size = 64;
    note("main %lu", count);
    for (DWORD i = 0; i < count; i++) note("arg %ls", words[i]);
    GetCurrentDirectoryW(MAX_PATH, folder);
    note("folder %ls", _wcslwr(folder));
    ProcessIdToSessionId(GetCurrentProcessId(), &session);
    GetUserNameW(user, &size);
    GetUserObjectInformationW(GetProcessWindowStation(), UOI_NAME, station, sizeof(station), &size);
    note("session %lu", session);
    note("user %ls", user);
    note("station %d", wcsncmp(station, L"Service-0x0-3e7$", 16) == 0);
    stopping = CreateEventW(NULL, TRUE, FALSE, NULL);
    handle = RegisterServiceCtrlHandlerExW(NAME, control, (void *)0x1234);
    if (!handle) note("handler failed %lu", GetLastError());
    status.dwCheckPoint = 1; status.dwWaitHint = 5000;
    tell(SERVICE_START_PENDING, 0);
    Sleep(300);
    status.dwCheckPoint = 0; status.dwWaitHint = 0;
    tell(SERVICE_RUNNING, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PAUSE_CONTINUE);
    WaitForSingleObject(stopping, 60000);
    Sleep(300);
    note("stopped");
    tell(SERVICE_STOPPED, 0);
}
static int serve(void)
{
    SERVICE_TABLE_ENTRYW table[] = {{(WCHAR *)L"", service_main}, {NULL, NULL}};
    BOOL ok = StartServiceCtrlDispatcherW(table);
    note("dispatcher %d", ok); if (!ok) note("why %lu", GetLastError());
    return 0;
}

// ---------- 装服务的那一头 ----------
static SC_HANDLE manager, service;

static DWORD error_of(BOOL ok) { return ok ? 0 : GetLastError(); }
// 开出来的句柄：有没有、错误码；不留着
static void got(const char *name, SC_HANDLE made)
{
    DWORD error = GetLastError();
    say(name, "%d %lu", made != NULL, made ? 0 : error);
    if (made) CloseServiceHandle(made);
}
static void did(const char *name, BOOL ok)
{
    DWORD error = GetLastError();
    say(name, "%d %lu", ok, ok ? 0 : error);
}
static void status_now(const char *name)
{
    SERVICE_STATUS_PROCESS s;
    DWORD need;
    memset(&s, 0xcc, sizeof(s));
    BOOL ok = QueryServiceStatusEx(service, SC_STATUS_PROCESS_INFO, (BYTE *)&s, sizeof(s), &need);
    say(name, "%d type=%lx state=%lu accepts=%lx exit=%lu,%lu check=%lu hint=%lu pid=%d flags=%lx", ok, s.dwServiceType, s.dwCurrentState,
        s.dwControlsAccepted, s.dwWin32ExitCode, s.dwServiceSpecificExitCode, s.dwCheckPoint, s.dwWaitHint, s.dwProcessId != 0, s.dwServiceFlags);
}
static DWORD wait_for(DWORD state)
{
    SERVICE_STATUS s = {0};
    for (int i = 0; i < 1500; i++)
    {
        if (!QueryServiceStatus(service, &s) || s.dwCurrentState == state) break;
        Sleep(20);
    }
    return s.dwCurrentState;
}
static void order(const char *name, DWORD code)
{
    SERVICE_STATUS s;
    memset(&s, 0xcc, sizeof(s));
    SetLastError(0);
    BOOL ok = ControlService(service, code, &s);
    DWORD error = error_of(ok);
    say(name, "%d %lu state=%lx accepts=%lx", ok, error, s.dwCurrentState, s.dwControlsAccepted);
}
static void config(const char *name)
{
    union { QUERY_SERVICE_CONFIGW c; BYTE room[8192]; } u;
    DWORD need = 0;
    BOOL ok = QueryServiceConfigW(service, &u.c, sizeof(u), &need);
    if (!ok) { say(name, "0 %lu", GetLastError()); return; }
    // 程序在哪、叫什么跟着编的人走：换成 <me>
    WCHAR me[MAX_PATH];
    GetModuleFileNameW(NULL, me, MAX_PATH);
    WCHAR *file = u.c.lpBinaryPathName + (u.c.lpBinaryPathName[0] == '"');
    BOOL mine = !wcsncmp(file, me, wcslen(me));
    if (mine) file += wcslen(me);
    say(name, "type=%lx start=%lu error=%lu path=%d,%s%ls group=[%ls] tag=%lu depends=%d user=%ls shown=%ls", u.c.dwServiceType, u.c.dwStartType,
        u.c.dwErrorControl, u.c.lpBinaryPathName[0] == '"', mine ? "<me>" : "", file, u.c.lpLoadOrderGroup, u.c.dwTagId,
        u.c.lpDependencies ? u.c.lpDependencies[0] : -1, u.c.lpServiceStartName, u.c.lpDisplayName);
}
static void registry(const char *name, REGSAM view)
{
    static const char *const values[] = {"Type", "Start", "ErrorControl", "ImagePath", "DisplayName", "ObjectName", "Description", "DependOnService", "WOW64", "DeleteFlag"};
    HKEY key;
    LONG error = RegOpenKeyExA(HKEY_LOCAL_MACHINE, KEY, 0, KEY_READ | view, &key);
    printf("Service/%s\t%ld", name, error);
    for (int i = 0; !error && i < 10; i++)
    {
        char data[1024] = "";
        DWORD type = 0, size = sizeof(data);
        if (RegQueryValueExA(key, values[i], NULL, &type, (BYTE *)data, &size)) { printf(" %s=-", values[i]); continue; }
        if (type == REG_DWORD) printf(" %s=%lx", values[i], *(DWORD *)data);
        else printf(" %s=%lu:%s", values[i], type, strcmp(values[i], "ImagePath") ? data : data[0] == '"' ? "quoted" : "bare");
    }
    printf("\n");
    if (!error) RegCloseKey(key);
}

int main(int argc, char **argv)
{
    WCHAR me[MAX_PATH], path[MAX_PATH + 32], word[] = L"one", other[] = L"two words";
    LPCWSTR words[] = {word, other};
    SERVICE_STATUS s;
    DWORD need, count, resume = 0;
    HKEY key;
    if (argc > 1 && !strcmp(argv[1], "serve")) return serve();
    if (argc > 1) return 5;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(path, MAX_PATH + 32, L"\"%ls\" serve", me);
    RegDeleteKeyExA(HKEY_LOCAL_MACHINE, NOTES, KEY_WOW64_64KEY, 0);

    SERVICE_TABLE_ENTRYW table[] = {{(WCHAR *)NAME, service_main}, {NULL, NULL}};
    say("not_a_service", "%lu", error_of(StartServiceCtrlDispatcherW(table)));
    did("handler_outside", RegisterServiceCtrlHandlerExW(NAME, control, NULL) != NULL);
    got("database", OpenSCManagerW(NULL, L"NoSuchDatabase", SC_MANAGER_CONNECT));
    got("failed_database", OpenSCManagerW(NULL, SERVICES_FAILED_DATABASEW, SC_MANAGER_CONNECT));
    manager = OpenSCManagerW(NULL, SERVICES_ACTIVE_DATABASEW, SC_MANAGER_ALL_ACCESS);
    say("manager", "%d", manager != NULL);
    if (!manager) return 1;
    SC_HANDLE narrow = OpenSCManagerW(NULL, NULL, SC_MANAGER_CONNECT);
    got("narrow_create", CreateServiceW(narrow, NAME, NULL, SERVICE_ALL_ACCESS, 16, 3, 1, path, NULL, NULL, NULL, NULL, NULL));
    CloseServiceHandle(narrow);
    service = OpenServiceW(manager, NAME, SERVICE_ALL_ACCESS);
    if (service) { ControlService(service, SERVICE_CONTROL_STOP, &s); wait_for(SERVICE_STOPPED); DeleteService(service); CloseServiceHandle(service); Sleep(500); }
    got("open_none", OpenServiceW(manager, NAME, SERVICE_ALL_ACCESS));
    got("open_bad_name", OpenServiceW(manager, L"a/b", SERVICE_ALL_ACCESS));
    got("create_bad_name", CreateServiceW(manager, L"a/b", NULL, SERVICE_ALL_ACCESS, 16, 3, 1, path, NULL, NULL, NULL, NULL, NULL));
    got("create_bad_start", CreateServiceW(manager, NAME, NULL, SERVICE_ALL_ACCESS, 16, 9, 1, path, NULL, NULL, NULL, NULL, NULL));
    service = CreateServiceW(manager, NAME, L"Keainie Probe", SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, path, NULL, NULL, NULL, NULL, NULL);
    say("create", "%d %lu", service != NULL, service ? 0 : GetLastError());
    if (!service) return 1;
    got("create_again", CreateServiceW(manager, L"KEAINIEPROBE", NULL, SERVICE_ALL_ACCESS, 16, 3, 1, path, NULL, NULL, NULL, NULL, NULL));
    // 显示的名字能重（文档「CreateService」说不能，1078）
    SC_HANDLE same = CreateServiceW(manager, L"KeainieProbe2", L"Keainie Probe", SERVICE_ALL_ACCESS, 16, 3, 1, path, NULL, NULL, NULL, NULL, NULL);
    did("same_shown", same != NULL);
    if (same) { DeleteService(same); CloseServiceHandle(same); }
    config("config");
    registry("registry", KEY_WOW64_64KEY);
    registry("registry_32", KEY_WOW64_32KEY);
    status_now("never_started");
    order("stop_never_started", SERVICE_CONTROL_STOP);

    SERVICE_DESCRIPTIONW text = {(WCHAR *)L"About it"};
    say("describe", "%lu", error_of(ChangeServiceConfig2W(service, SERVICE_CONFIG_DESCRIPTION, &text)));
    union { SERVICE_DESCRIPTIONW d; SERVICE_FAILURE_ACTIONSW f; BYTE room[1024]; } u;
    SetLastError(0);
    BOOL ok = QueryServiceConfig2W(service, SERVICE_CONFIG_DESCRIPTION, NULL, 0, &need);
    say("description_size", "%d %lu %d", ok, GetLastError(), need >= sizeof(SERVICE_DESCRIPTIONW) + 18);
    ok = QueryServiceConfig2W(service, SERVICE_CONFIG_DESCRIPTION, u.room, sizeof(u), &need);
    say("description", "%d %ls", ok, ok && u.d.lpDescription ? u.d.lpDescription : L"-");
    SC_ACTION act = {SC_ACTION_RESTART, 1000};
    SERVICE_FAILURE_ACTIONSW fail = {600, NULL, NULL, 1, &act};
    say("failure_set", "%lu", error_of(ChangeServiceConfig2W(service, SERVICE_CONFIG_FAILURE_ACTIONS, &fail)));
    ok = QueryServiceConfig2W(service, SERVICE_CONFIG_FAILURE_ACTIONS, u.room, sizeof(u), &need);
    say("failure", "%d reset=%lu n=%lu type=%d delay=%lu", ok, ok ? u.f.dwResetPeriod : 0, ok ? u.f.cActions : 0, ok && u.f.cActions ? (int)u.f.lpsaActions[0].Type : -1,
        ok && u.f.cActions ? u.f.lpsaActions[0].Delay : 0);
    fail.cActions = 0;
    ChangeServiceConfig2W(service, SERVICE_CONFIG_FAILURE_ACTIONS, &fail);

    WCHAR shown[64];
    DWORD room = 64;
    say("shown_name", "%d %ls", GetServiceDisplayNameW(manager, NAME, shown, &room), shown);
    room = 64;
    say("key_name", "%d %ls", GetServiceKeyNameW(manager, L"Keainie Probe", shown, &room), shown);
    BYTE sd[1024];
    ok = QueryServiceObjectSecurity(service, DACL_SECURITY_INFORMATION, (SECURITY_DESCRIPTOR *)sd, sizeof(sd), &need);
    say("security", "%d %lu", ok, error_of(ok));

    say("start", "%lu", error_of(StartServiceW(service, 2, words)));
    say("running", "%lu", wait_for(SERVICE_RUNNING));
    status_now("status_running");
    say("start_again", "%lu", error_of(StartServiceW(service, 0, NULL)));
    BYTE list[65536];
    ok = EnumServicesStatusExW(manager, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, list, sizeof(list), &need, &count, &resume, NULL);
    int seen = 0;
    for (DWORD i = 0; i < count; i++)
    {
        ENUM_SERVICE_STATUS_PROCESSW *one = (ENUM_SERVICE_STATUS_PROCESSW *)list + i;
        if (!wcscmp(one->lpServiceName, NAME)) seen = 1 + (one->ServiceStatusProcess.dwCurrentState == SERVICE_RUNNING);
    }
    say("listed_active", "%d", (ok || GetLastError() == ERROR_MORE_DATA) ? seen : -1);
    order("interrogate", SERVICE_CONTROL_INTERROGATE);
    order("own_code", 200);
    order("own_code_unknown", 201);
    order("code_out_of_range", 100);
    order("shutdown_by_hand", SERVICE_CONTROL_SHUTDOWN);
    order("param_change_not_taken", SERVICE_CONTROL_PARAMCHANGE);
    order("pause", SERVICE_CONTROL_PAUSE);
    status_now("status_paused");
    order("continue", SERVICE_CONTROL_CONTINUE);
    say("continued", "%lu", wait_for(SERVICE_RUNNING));
    order("stop", SERVICE_CONTROL_STOP);
    order("stop_while_stopping", SERVICE_CONTROL_STOP);
    say("stopped", "%lu", wait_for(SERVICE_STOPPED));
    status_now("status_stopped");
    order("stop_stopped", SERVICE_CONTROL_STOP);
    Sleep(500);

    char seen_text[4096] = "";
    need = sizeof(seen_text) - 1;
    if (!RegOpenKeyExA(HKEY_LOCAL_MACHINE, NOTES, 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, &key))
    {
        RegQueryValueExA(key, "Seen", NULL, NULL, (BYTE *)seen_text, &need);
        RegCloseKey(key);
    }
    int n = 0;
    for (char *line = strtok(seen_text, ";"); line; line = strtok(NULL, ";"))
    {
        char name[32];
        sprintf(name, "%sseen_%02d", !strncmp(line, "user", 4) || !strncmp(line, "session", 7) || !strncmp(line, "station", 7) ? "info_" : "", n++);
        say(name, "%s", line);
    }
    RegDeleteKeyExA(HKEY_LOCAL_MACHINE, NOTES, KEY_WOW64_64KEY, 0);

    // 改：没说的不动；改成停用的开不了；程序不在；不是服务的程序
    say("change", "%lu", error_of(ChangeServiceConfigW(service, SERVICE_NO_CHANGE, SERVICE_DISABLED, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL, NULL, NULL, L"Renamed")));
    config("config_changed");
    say("start_disabled", "%lu", error_of(StartServiceW(service, 0, NULL)));
    ChangeServiceConfigW(service, SERVICE_NO_CHANGE, SERVICE_DEMAND_START, SERVICE_NO_CHANGE, L"C:\\no\\such\\file.exe", NULL, NULL, NULL, NULL, NULL, NULL);
    say("start_no_file", "%lu", error_of(StartServiceW(service, 0, NULL)));
    status_now("status_no_file");
    swprintf(path, MAX_PATH + 32, L"\"%ls\" quit", me);
    ChangeServiceConfigW(service, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, path, NULL, NULL, NULL, NULL, NULL, NULL);
    DWORD before = GetTickCount();
    say("start_not_a_service", "%lu", error_of(StartServiceW(service, 0, NULL)));
    say("info_start_not_a_service", "%lu ms", GetTickCount() - before);

    // 删：还有句柄开着时只是记下要删
    SC_HANDLE second = OpenServiceW(manager, NAME, SERVICE_ALL_ACCESS);
    say("delete", "%lu", error_of(DeleteService(service)));
    say("delete_again", "%lu", error_of(DeleteService(second)));
    registry("registry_deleted", KEY_WOW64_64KEY);
    SC_HANDLE third = OpenServiceW(manager, NAME, SERVICE_QUERY_STATUS);
    say("open_deleted", "%d %lu", third != NULL, third ? 0 : GetLastError());
    if (third) CloseServiceHandle(third);
    got("create_deleted", CreateServiceW(manager, NAME, NULL, SERVICE_ALL_ACCESS, 16, 3, 1, path, NULL, NULL, NULL, NULL, NULL));
    say("start_deleted", "%lu", error_of(StartServiceW(second, 0, NULL)));
    CloseServiceHandle(service);
    say("query_other_handle", "%lu", error_of(QueryServiceStatus(second, &s)));
    CloseServiceHandle(second);
    got("open_gone", OpenServiceW(manager, NAME, SERVICE_QUERY_STATUS));
    registry("registry_gone", KEY_WOW64_64KEY);
    say("close", "%d", CloseServiceHandle(manager));
    did("query_nothing", QueryServiceStatus(NULL, &s));
    return 0;
}
