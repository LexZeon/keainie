/* SPDX-License-Identifier: MIT */
/* WQL 里的反斜杠怎么写、盘和分区和盘符怎么连 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <wbemcli.h>
#include <stdio.h>
#include <wchar.h>
static IWbemServices *sv;
static void row(IWbemClassObject *o)
{
    static const WCHAR *p[]={L"DeviceID",L"Name",L"Antecedent",L"Dependent",L"StartingAddress",L"__CLASS",L"__RELPATH",L"__PROPERTY_COUNT",L"Extension",L"FileSize",L"Path",L"Drive",L"FileName",L"Description",L"Partitions",L"DiskIndex",L"Index"}; int i; VARIANT v;
    for(i=0;i<17;i++){ HRESULT hr; VariantInit(&v); hr=IWbemClassObject_Get(o,p[i],0,&v,0,0); if(hr)continue; if(v.vt==VT_BSTR){ WCHAR *w=v.bstrVal; if(i==2||i==3){ w=wcschr(w,':'); w=w?w+1:v.bstrVal; } printf(" %ls[%ls]",p[i],i==9?L"n":w);} else printf(" %ls:%x:%ld",p[i],v.vt,v.vt==VT_I4?v.lVal:0); VariantClear(&v);} printf("\n");
}
static void ask(const WCHAR *q)
{
    IEnumWbemClassObject *e=0; IWbemClassObject *o=0; ULONG n=0,k=0; HRESULT hr=IWbemServices_ExecQuery(sv,SysAllocString(L"WQL"),SysAllocString(q),WBEM_FLAG_FORWARD_ONLY|WBEM_FLAG_RETURN_IMMEDIATELY,0,&e); printf("q %ls: %lx\n",q,hr); if(hr)return;
    CoSetProxyBlanket((IUnknown*)e,RPC_C_AUTHN_WINNT,RPC_C_AUTHZ_NONE,0,RPC_C_AUTHN_LEVEL_CALL,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE);
    while(k<6){ hr=IEnumWbemClassObject_Next(e,30000,1,&o,&n); if(hr||!n)break; k++; printf("  "); row(o); IWbemClassObject_Release(o);} printf("  end %lx rows %lu\n",hr,k); IEnumWbemClassObject_Release(e); fflush(stdout);
}
static void get(const WCHAR *p){ IWbemClassObject *o=0; HRESULT hr=IWbemServices_GetObject(sv,SysAllocString(p),0,0,&o,0); printf("get %ls: %lx",p,hr); if(!hr)row(o); else printf("\n"); fflush(stdout); }
int main(int c,char **v)
{
    IWbemLocator *l; HRESULT hr; CoInitializeEx(0,COINIT_MULTITHREADED); CoInitializeSecurity(0,-1,0,0,RPC_C_AUTHN_LEVEL_DEFAULT,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE,0); CoCreateInstance(&CLSID_WbemLocator,0,CLSCTX_INPROC_SERVER,&IID_IWbemLocator,(void**)&l); hr=IWbemLocator_ConnectServer(l,SysAllocString(L"ROOT\\CIMV2"),0,0,0,0,0,0,&sv); if(hr)return 1; CoSetProxyBlanket((IUnknown*)sv,RPC_C_AUTHN_WINNT,RPC_C_AUTHZ_NONE,0,RPC_C_AUTHN_LEVEL_CALL,RPC_C_IMP_LEVEL_IMPERSONATE,0,EOAC_NONE);
    if(c>1&&!strcmp(v[1],"where")){
        ask(L"SELECT * FROM Win32_DiskDrive WHERE DeviceID='\\\\.\\PHYSICALDRIVE0'"); ask(L"SELECT * FROM Win32_DiskDrive WHERE DeviceID='\\\\\\\\.\\\\PHYSICALDRIVE0'"); ask(L"SELECT * FROM Win32_DiskDrive WHERE DeviceID LIKE '%PHYSICALDRIVE0'"); ask(L"SELECT * FROM Win32_DiskDrive WHERE Index=0");
        ask(L"SELECT * FROM CIM_DataFile WHERE Name='C:\\\\Windows\\\\notepad.exe'"); ask(L"SELECT * FROM CIM_DataFile WHERE Name='C:\\Windows\\notepad.exe'"); ask(L"SELECT * FROM Win32_Directory WHERE Name='C:\\\\Windows'"); ask(L"SELECT Name FROM Win32_Service WHERE Name='Event\\Log'"); ask(L"SELECT Name FROM Win32_Service WHERE Name=\"EventLog\""); ask(L"SELECT Name FROM Win32_Service WHERE Name='It\\'s'");
    }
    if(c>1&&!strcmp(v[1],"link")){
        ask(L"ASSOCIATORS OF {Win32_DiskDrive.DeviceID='\\\\.\\PHYSICALDRIVE0'} WHERE AssocClass = Win32_DiskDriveToDiskPartition"); ask(L"ASSOCIATORS OF {Win32_DiskDrive.DeviceID='\\\\\\\\.\\\\PHYSICALDRIVE0'} WHERE AssocClass = Win32_DiskDriveToDiskPartition"); ask(L"ASSOCIATORS OF {Win32_DiskDrive.DeviceID=\"\\\\\\\\.\\\\PHYSICALDRIVE0\"} WHERE AssocClass=Win32_DiskDriveToDiskPartition");
        ask(L"ASSOCIATORS OF {Win32_LogicalDisk.DeviceID='C:'} WHERE AssocClass=Win32_LogicalDiskToPartition"); ask(L"ASSOCIATORS OF {Win32_LogicalDisk.DeviceID='C:'} WHERE ResultClass=Win32_DiskPartition"); ask(L"ASSOCIATORS OF {Win32_DiskPartition.DeviceID='Disk #0, Partition #0'} WHERE AssocClass = Win32_LogicalDiskToPartition"); ask(L"ASSOCIATORS OF {Win32_DiskPartition.DeviceID='Disk #0, Partition #0'} WHERE ResultClass=Win32_DiskDrive"); ask(L"ASSOCIATORS OF {Win32_LogicalDisk.DeviceID='Q:'} WHERE AssocClass=Win32_LogicalDiskToPartition");
        ask(L"SELECT * FROM Win32_DiskDriveToDiskPartition"); ask(L"SELECT * FROM Win32_LogicalDiskToPartition"); ask(L"SELECT * FROM Win32_DiskPartition");
    }
    if(c>1&&!strcmp(v[1],"get")){
        get(L"Win32_DiskDrive.DeviceID=\"\\\\\\\\.\\\\PHYSICALDRIVE0\""); get(L"Win32_DiskDrive.DeviceID='\\\\.\\PHYSICALDRIVE0'"); get(L"Win32_LogicalDisk.DeviceID='C:'"); get(L"Win32_LogicalDisk='C:'"); get(L"Win32_LogicalDisk.DeviceID=\"Q:\""); get(L"Win32_Process.Handle=\"4\""); get(L"Win32_Process.Handle='999999'"); get(L"Win32_Service.Name='EventLog'"); get(L"Win32_Service.Nope='EventLog'"); get(L"Win32_OperatingSystem=@"); get(L"Win32_Nope='a'"); get(L"CIM_DataFile.Name='C:\\\\Windows\\\\notepad.exe'"); get(L"\\\\.\\root\\cimv2:Win32_LogicalDisk.DeviceID='C:'"); get(L"win32_logicaldisk.deviceid=\"c:\""); get(L"Win32_LogicalDisk");
    }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
