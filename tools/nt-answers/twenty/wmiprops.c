/* SPDX-License-Identifier: MIT */
/* 每个 WMI 类有哪些属性、什么类型、头一个实例里填没填；one：一个实例里每格写的是什么样 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <wbemcli.h>
#include <stdio.h>
#include <wchar.h>
static IWbemServices *sv;
static int connect_to(const WCHAR *ns)
{
    IWbemLocator *l; BSTR b=SysAllocString(ns); HRESULT hr=CoCreateInstance(&CLSID_WbemLocator,0,CLSCTX_INPROC_SERVER,&IID_IWbemLocator,(void**)&l); if(hr){printf("locator %lx\n",hr);return 0;}
    hr=IWbemLocator_ConnectServer(l,b,0,0,0,0,0,0,&sv); if(hr){printf("connect %lx\n",hr);return 0;}
    CoSetProxyBlanket((IUnknown*)sv,RPC_C_AUTHN_WINNT,RPC_C_AUTHZ_NONE,0,RPC_C_AUTHN_LEVEL_CALL,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE); return 1;
}
static IWbemClassObject *first(const WCHAR *q)
{
    IEnumWbemClassObject *e=0; IWbemClassObject *o=0; ULONG n=0; BSTR b=SysAllocString(q),w=SysAllocString(L"WQL");
    HRESULT hr=IWbemServices_ExecQuery(sv,w,b,WBEM_FLAG_FORWARD_ONLY|WBEM_FLAG_RETURN_IMMEDIATELY,0,&e); if(hr){printf("  query %lx\n",hr);return 0;}
    CoSetProxyBlanket((IUnknown*)e,RPC_C_AUTHN_WINNT,RPC_C_AUTHZ_NONE,0,RPC_C_AUTHN_LEVEL_CALL,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE);
    hr=IEnumWbemClassObject_Next(e,20000,1,&o,&n); if(hr||!n){printf("  none %lx\n",hr);o=0;} IEnumWbemClassObject_Release(e); return o;
}
static void props(const WCHAR *cls)
{
    IWbemClassObject *c=0,*o; BSTR b=SysAllocString(cls),name; VARIANT v; CIMTYPE t; LONG f; WCHAR q[200]; HRESULT hr=IWbemServices_GetObject(sv,b,0,0,&c,0); printf("class %ls %lx\n",cls,hr); if(hr)return;
    swprintf(q,200,L"SELECT * FROM %ls",cls); o=first(q);
    hr=IWbemClassObject_BeginEnumeration(c,WBEM_FLAG_NONSYSTEM_ONLY); while(!IWbemClassObject_Next(c,0,&name,0,&t,&f)){ printf("  %ls %lx",name,(long)t); if(o){ VariantInit(&v); hr=IWbemClassObject_Get(o,name,0,&v,0,0); if(hr)printf(" ?%lx",hr); else printf(" %x",v.vt); VariantClear(&v);} printf("\n"); }
    hr=IWbemClassObject_BeginMethodEnumeration(c,0); while(!hr&&!IWbemClassObject_NextMethod(c,0,&name,0,0)) printf("  method %ls\n",name);
}
static void show(const WCHAR *q,int text)
{
    IWbemClassObject *o=first(q); BSTR name; VARIANT v; CIMTYPE t; LONG f; printf("one %ls\n",q); if(!o)return; IWbemClassObject_BeginEnumeration(o,0);
    while(!IWbemClassObject_Next(o,0,&name,&v,&t,&f)){ VARIANT s; if(!wcscmp(name,L"__SERVER")||!wcscmp(name,L"__PATH")||wcsstr(name,L"SystemName")||wcsstr(name,L"CSName")||wcsstr(name,L"SerialNumber")){printf("  %ls %x\n",name,v.vt);continue;} printf("  %ls %x",name,v.vt); VariantInit(&s); if(v.vt==VT_NULL)printf("\n"); else if(v.vt&VT_ARRAY)printf(" array\n"); else if(!VariantChangeType(&s,&v,0,VT_BSTR)){ int n=lstrlenW(s.bstrVal); if(!text&&n>60)printf(" (%d)\n",n); else printf(" [%.80ls]\n",s.bstrVal);} else printf("\n"); }
}
static void counts(void)
{
    static const WCHAR *q[]={L"SELECT KernelModeTime FROM Win32_Process WHERE ProcessId=4",L"SELECT Nope FROM Win32_Process",L"SELECT * FROM Win32_Process WHERE Nope=1",L"SELECT * FROM Win32_Process WHERE Status='OK'",L"SELECT * FROM Win32_Process WHERE Status IS NULL AND ProcessId=4",L"SELECT * FROM Win32_Process WHERE Status<>'OK' AND ProcessId=4",L"SELECT * FROM Win32_Process WHERE Status=NULL AND ProcessId=4",L"SELECT * FROM Win32_Nope",L"SELECT * FROM Win32_Process WHERE NOT Status='OK' AND ProcessId=4",L"SELECT * FROM Win32_Process WHERE InstallDate<>'1' AND ProcessId=4"}; int i;
    for(i=0;i<10;i++){ IWbemClassObject *o; VARIANT v; printf("q %ls\n",q[i]); o=first(q[i]); if(!o)continue; VariantInit(&v); printf("  got"); { static const WCHAR *p[]={L"KernelModeTime",L"Status",L"Name",L"Nope",L"Handle",L"__CLASS",L"__RELPATH",L"__PROPERTY_COUNT"}; int j; for(j=0;j<8;j++){ CIMTYPE t=0x777; LONG f=0x77; HRESULT hr=IWbemClassObject_Get(o,p[j],0,&v,&t,&f); printf(" %ls:%lx:%x:%lx:%lx",p[j],hr,hr?0:v.vt,(long)t,f); if(!hr){ if(v.vt==VT_I4&&j==7)printf("=%ld",v.lVal); VariantClear(&v);} } } printf("\n"); IWbemClassObject_Release(o); }
}
int main(int c,char **v)
{
    int i; WCHAR w[200]; CoInitializeEx(0,COINIT_MULTITHREADED); CoInitializeSecurity(0,-1,0,0,RPC_C_AUTHN_LEVEL_DEFAULT,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE,0);
    if(!connect_to(c>1&&!strcmp(v[1],"storage")?L"ROOT\\Microsoft\\Windows\\Storage":L"ROOT\\CIMV2")) return 1;
    if(c<2) return 1;
    if(!strncmp(v[1],"classes",7)||(c<3&&!strcmp(v[1],"storage"))){ static const char *const lists[]={
        "Win32_Process Win32_Service Win32_OperatingSystem Win32_ComputerSystem Win32_Processor Win32_BIOS Win32_BaseBoard Win32_CacheMemory Win32_CDROMDrive Win32_ComputerSystemProduct",
        "Win32_DesktopMonitor Win32_Directory Win32_DiskDrive Win32_DiskDriveToDiskPartition Win32_DiskPartition Win32_DisplayControllerConfiguration Win32_IP4RouteTable Win32_LocalTime Win32_LogicalDisk Win32_LogicalDiskToPartition Win32_NetworkAdapter Win32_NetworkAdapterConfiguration",
        "Win32_PageFileUsage Win32_PhysicalMedia Win32_PhysicalMemory Win32_PhysicalMemoryArray Win32_PnPEntity Win32_Printer Win32_QuickFixEngineering Win32_SID Win32_SoundDevice Win32_SystemEnclosure Win32_VideoController Win32_Volume Win32_WinSAT CIM_DataFile CIM_LogicalDisk CIM_Processor SoftwareLicensingProduct",
        "MSFT_PhysicalDisk MSFT_Disk MSFT_Partition MSFT_Volume"}; char names[1000],*one; strcpy(names,lists[v[1][0]=='s'?3:v[1][7]-'1']);
        for(one=strtok(names," ");one;one=strtok(0," ")){ MultiByteToWideChar(0,0,one,-1,w,200); props(w); fflush(stdout);} }
    else if(!strcmp(v[1],"props")||!strcmp(v[1],"storage")) for(i=2;i<c;i++){ MultiByteToWideChar(0,0,v[i],-1,w,200); props(w); fflush(stdout);}
    else if(!strcmp(v[1],"counts")) counts();
    else if(!strcmp(v[1],"me")){ swprintf(w,200,L"SELECT * FROM Win32_Process WHERE ProcessId=%lu",GetCurrentProcessId()); show(w,1); show(L"SELECT * FROM Win32_Process WHERE ProcessId=4",0); show(L"SELECT * FROM Win32_Process WHERE ProcessId=0",0); show(L"SELECT * FROM Win32_Service WHERE Name='EventLog'",0); show(L"SELECT * FROM Win32_Service WHERE Name='Spooler'",0); show(L"SELECT * FROM Win32_Service WHERE State='Stopped'",0); }
    else if(!strcmp(v[1],"one")) for(i=2;i<c;i++){ WCHAR q[300]; MultiByteToWideChar(0,0,v[i],-1,w,200); swprintf(q,300,L"SELECT * FROM %ls",w); show(q,0); fflush(stdout);}
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
