/* SPDX-License-Identifier: MIT
 * 真登记一个服务再开，看依赖随 Windows 自带的服务时起不起得来，依赖不存在的答什么。
 * 据微软 CreateServiceW、Service Dependencies、StartServiceW。每行一问，照样能问真机（要管理员）。
 * MinGW-w64 -std=c11 -O1 -static -ladvapi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define NAME L"KeainieRough"
static SERVICE_STATUS_HANDLE handle;
static HANDLE stop;

static DWORD WINAPI control(DWORD what,DWORD type,void *data,void *context)
{
    if (what==SERVICE_CONTROL_STOP) SetEvent(stop);
    return NO_ERROR;
}
static void tell(DWORD state)
{
    SERVICE_STATUS s={SERVICE_WIN32_OWN_PROCESS,state,SERVICE_ACCEPT_STOP};
    SetServiceStatus(handle,&s);
}
static void WINAPI work(DWORD argc,WCHAR **argv)
{
    handle=RegisterServiceCtrlHandlerExW(NAME,control,NULL);
    stop=CreateEventW(NULL,TRUE,FALSE,NULL);
    tell(SERVICE_RUNNING);
    WaitForSingleObject(stop,30000);
    tell(SERVICE_STOPPED);
}

static void ask(SC_HANDLE manager,const char *name,const WCHAR *depends)
{
    WCHAR path[MAX_PATH],line[MAX_PATH+16];
    SERVICE_STATUS s={0};
    SC_HANDLE service;
    DWORD err=0;
    int i;
    GetModuleFileNameW(NULL,path,MAX_PATH);
    swprintf(line,ARRAYSIZE(line),L"\"%ls\" --serve",path);
    service=CreateServiceW(manager,NAME,NAME,SERVICE_ALL_ACCESS,SERVICE_WIN32_OWN_PROCESS,
        SERVICE_DEMAND_START,SERVICE_ERROR_NORMAL,line,NULL,NULL,depends,NULL,NULL);
    if (!service) { printf("Service/%s\tcreate=%lu\n",name,GetLastError()); return; }
    if (!StartServiceW(service,0,NULL)) err=GetLastError();
    for (i=0; i<100 && !err; ++i)
    {
        QueryServiceStatus(service,&s);
        if (s.dwCurrentState!=SERVICE_START_PENDING) break;
        Sleep(50);
    }
    printf("Service/%s\tstart=%lu running=%d\n",name,err,s.dwCurrentState==SERVICE_RUNNING);
    ControlService(service,SERVICE_CONTROL_STOP,&s);
    for (i=0; i<100 && s.dwCurrentState!=SERVICE_STOPPED; ++i) { Sleep(50); QueryServiceStatus(service,&s); }
    DeleteService(service);
    CloseServiceHandle(service);
}

int main(int argc,char **argv)
{
    SERVICE_TABLE_ENTRYW table[]={{(WCHAR *)NAME,work},{NULL,NULL}};
    SC_HANDLE manager;
    if (argc>1 && !strcmp(argv[1],"--serve")) return !StartServiceCtrlDispatcherW(table);
    if (!(manager=OpenSCManagerW(NULL,NULL,SC_MANAGER_ALL_ACCESS))) return 1;
    ask(manager,"none",NULL);
    ask(manager,"rpcss",L"RpcSs\0");
    ask(manager,"tcpip_afd",L"Tcpip\0Afd\0");
    ask(manager,"network",L"Dhcp\0Dnscache\0LanmanWorkstation\0NetBT\0nsi\0");
    ask(manager,"sound",L"AudioSrv\0");
    ask(manager,"missing",L"KeainieNoSuchService\0");
    CloseServiceHandle(manager);
    printf("END\n");
    return 0;
}
