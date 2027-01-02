/* 列卷：FindFirstVolume 一家、\\?\Volume{…} 当路径用、挂载点设备的回答 */
#include <windows.h>
#include <winioctl.h>
#include <winternl.h>
#define volume_facts(h,io,b,n,c) ((NTSTATUS(WINAPI*)(HANDLE,PIO_STATUS_BLOCK,PVOID,ULONG,ULONG))GetProcAddress(GetModuleHandleA("ntdll.dll"),"NtQueryVolumeInformationFile"))(h,io,b,n,c)
#include <stdio.h>
#include <string.h>
static long e(void){ return (long)GetLastError(); }
static BOOL r;
static long f(void){ return r?0:(long)GetLastError(); } /* 成了的不看留下的错误号 */
static int shape(const WCHAR *v)
{
    static const char want[]="\\\\?\\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}\\"; int i;
    for(i=0;want[i];i++) if(want[i]=='x'?!((v[i]>='0'&&v[i]<='9')||(v[i]>='a'&&v[i]<='f')):v[i]!=want[i]) return 0;
    return v[i]==0;
}
static void names(void)
{
    WCHAR v[64],c[64],p[300],one[64]; HANDLE h; DWORD n; int all=0,good=0,found=0,more=1;
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"C:\\",c,64); printf("name C:\\ %d %ld shape %d\n",r,f(),shape(c));
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"C:",one,64); printf("name C: %d %ld\n",r,f());
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"C:\\",one,49); printf("name short 49 %d %ld\n",r,f());
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"C:\\",one,50); printf("name fits 50 %d %ld\n",r,f());
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"Q:\\",one,64); printf("name Q:\\ %d %ld\n",r,f());
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(L"C:\\Windows\\",one,64); printf("name folder %d %ld\n",r,f());
    SetLastError(0); r=GetVolumeNameForVolumeMountPointW(c,one,64); printf("name of itself %d %ld same %d\n",r,f(),r&&!lstrcmpiW(one,c));
    h=FindFirstVolumeW(v,64); printf("first %d\n",h!=INVALID_HANDLE_VALUE);
    while(h!=INVALID_HANDLE_VALUE&&more){ all++; good+=shape(v); found+=!lstrcmpiW(v,c); SetLastError(0); more=FindNextVolumeW(h,v,64); }
    printf("end %ld some %d all good %d C once %d\n",e(),all>0,all==good,found); printf("close %d\n",FindVolumeClose(h));
    SetLastError(0); h=FindFirstVolumeW(v,49); printf("first short %d %ld\n",h!=INVALID_HANDLE_VALUE,e()); if(h!=INVALID_HANDLE_VALUE)FindVolumeClose(h);
    n=0x777; SetLastError(0); memset(p,0x55,sizeof p); r=GetVolumePathNamesForVolumeNameW(c,p,300,&n); printf("paths %d %ld n %lu [%ls] then %x\n",r,f(),n,p,p[4]);
    n=0x777; SetLastError(0); r=GetVolumePathNamesForVolumeNameW(c,p,4,&n); printf("paths short %d %ld n %lu\n",r,f(),n);
    { WCHAR odd[6][80]; int i; lstrcpyW(odd[0],L"C:\\"); odd[1][0]=0; lstrcpyW(odd[2],c); odd[2][48]=0; lstrcpyW(odd[3],c); lstrcatW(odd[3],L"x"); lstrcpyW(odd[4],c); odd[4][20]='z'; lstrcpyW(odd[5],L"\\\\?\\C:\\");
      for(i=0;i<6;i++){ n=0x777; SetLastError(0); r=GetVolumePathNamesForVolumeNameW(odd[i],p,300,&n); printf("paths odd %d: %d %ld\n",i,r,f()); SetLastError(0); r=GetVolumeNameForVolumeMountPointW(odd[i],one,64); printf("name odd %d: %d %ld\n",i,r,f()); SetLastError(0); h=FindFirstVolumeMountPointW(odd[i],p,200); printf("points odd %d: %d %ld\n",i,h!=INVALID_HANDLE_VALUE,e()); } }
    SetLastError(0); h=FindFirstVolumeMountPointW(L"Q:\\",p,200); printf("points Q %d %ld\n",h!=INVALID_HANDLE_VALUE,e());
    n=0x777; SetLastError(0); r=GetVolumePathNamesForVolumeNameW(L"\\\\?\\Volume{00000000-1111-2222-3333-444444444444}\\",p,300,&n); printf("paths of none %d %ld\n",r,f());
}
static void paths(void)
{
    WCHAR c[64],p[200],q[200]; DWORD serial=0,s2=0,len,fl,a,b,d,f; ULARGE_INTEGER x,y,z,w; HANDLE h; WIN32_FIND_DATAW fd;
    if(!GetVolumeNameForVolumeMountPointW(L"C:\\",c,64)){ printf("no name\n"); return; }
    SetLastError(0); printf("type %u %ld\n",GetDriveTypeW(c),e());
    r=GetVolumeInformationW(c,0,0,&serial,&len,&fl,q,200); GetVolumeInformationW(L"C:\\",0,0,&s2,&len,&fl,p,200); printf("info %d serial same %d fs %ls\n",r,serial==s2,q);
    r=GetDiskFreeSpaceExW(c,&x,&y,&z); GetDiskFreeSpaceExW(L"C:\\",&x,&w,&z); printf("space %d same %d\n",r,y.QuadPart==w.QuadPart);
    r=GetDiskFreeSpaceW(c,&a,&b,&d,&f); printf("clusters %d %lu %lu\n",r,a,b);
    lstrcpyW(p,c); lstrcatW(p,L"Windows"); printf("attr %lx\n",GetFileAttributesW(p)&0x10); lstrcatW(p,L"\\win.ini"); printf("attr file %d\n",GetFileAttributesW(p)!=INVALID_FILE_ATTRIBUTES);
    h=CreateFileW(p,GENERIC_READ,7,0,OPEN_EXISTING,0,0); printf("open %d\n",h!=INVALID_HANDLE_VALUE);
    if(h!=INVALID_HANDLE_VALUE){ WCHAR t[300]; int i; for(i=0;i<5;i++){ static const DWORD k[]={0,1,2,4,8}; SetLastError(0); len=GetFinalPathNameByHandleW(h,t,300,k[i]); t[len<300?len:0]=0; _wcslwr(t+1); printf("final %lx %ld",k[i],len?0:e()); if(k[i]==1) printf(" guid form %d\n",!_wcsnicmp(t,c,49)); else if(k[i]==2) printf(" device form %d\n",!_wcsnicmp(t,L"\\Device\\HarddiskVolume",22)); else printf(" %ls\n",t); } CloseHandle(h); }
    lstrcpyW(p,c); lstrcatW(p,L"Windows\\win.in*"); h=FindFirstFileW(p,&fd); printf("find %d\n",h!=INVALID_HANDLE_VALUE); if(h!=INVALID_HANDLE_VALUE)FindClose(h);
    lstrcpyW(p,c); p[48]=0; h=CreateFileW(p,0,3,0,OPEN_EXISTING,0,0); { DWORD num[3]={0},n; r=DeviceIoControl(h,0x2d1080,0,0,num,12,&n,0); printf("device %d ioctl %d type %lu\n",h!=INVALID_HANDLE_VALUE,r,num[0]); } CloseHandle(h);
    r=GetVolumePathNameW(L"C:\\Windows\\win.ini",q,200); printf("mount of file %d %ls\n",r,q);
    lstrcpyW(p,c); lstrcatW(p,L"Windows\\win.ini"); r=GetVolumePathNameW(p,q,200); printf("mount of guid file %d same %d\n",r,!lstrcmpiW(q,c));
    lstrcpyW(p,c+4); p[44]=0; r=QueryDosDeviceW(p,q,200); printf("dos device %d form %d\n",r!=0,!wcsncmp(q,L"\\Device\\HarddiskVolume",22)); QueryDosDeviceW(L"C:",p,200); printf("same device %d\n",!lstrcmpW(p,q));
    r=QueryDosDeviceW(L"PhysicalDrive0",q,200); printf("physical %d %ls\n",r!=0,r?q:L"");
    SetLastError(0); h=FindFirstVolumeMountPointW(c,q,200); printf("folder points %d %ld\n",h!=INVALID_HANDLE_VALUE,e()); if(h!=INVALID_HANDLE_VALUE)FindVolumeMountPointClose(h);
}
#pragma pack(push,4)
struct point{ ULONG so; USHORT sl; ULONG uo; USHORT ul; ULONG d; USHORT dl; };
#pragma pack(pop)
static void manager(void)
{
    HANDLE h=CreateFileW(L"\\\\.\\MountPointManager",0,3,0,OPEN_EXISTING,0,0); static __attribute__((aligned(16))) BYTE b[16384]; BYTE in[200]; DWORD n,i; WCHAR c[64]; const WCHAR *dos=L"\\DosDevices\\C:"; struct point *p; ULONG *u=(ULONG*)b;
    printf("open %d type %lu point %u\n",h!=INVALID_HANDLE_VALUE,GetFileType(h),(unsigned)sizeof(struct point));
    { IO_STATUS_BLOCK io; ULONG d[2]={0}; long st=volume_facts(h,&io,d,8,4); printf("device type %lx %lx %lx\n",st,d[0],d[1]); }
    memset(in,0,200); n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p),b,sizeof b,&n,0); printf("all %d %ld size is n %d some %d\n",r,e(),u[0]==n,u[1]>0);
    n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p),b,8,&n,0); printf("8 %d %ld n %lu size %d\n",r,e(),n,u[0]>8);
    { static const DWORD k[]={31,32,33,40}; for(i=0;i<4;i++){ n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p),b,k[i],&n,0); printf("%lu %d %ld n %lu\n",k[i],r,e(),n); } }
    n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p),b,7,&n,0); printf("7 %d %ld n %lu\n",r,e(),n);
    n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)-1,b,sizeof b,&n,0); printf("in short %d %ld n %lu\n",r,e(),n);
    n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,0,0,b,sizeof b,&n,0); printf("in none %d %ld n %lu\n",r,e(),n);
    p=(struct point*)in; p->so=sizeof(*p); p->sl=lstrlenW(dos)*2; memcpy(in+sizeof(*p),dos,p->sl); n=0x777; SetLastError(0); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)+p->sl,b,sizeof b,&n,0); printf("C: %d %ld count %lu\n",r,e(),r?u[1]:0);
    p=(struct point*)(b+8); for(i=0;r&&i<u[1];i++) printf("  link %.*ls id %u device form %d\n",p[i].sl/2,(WCHAR*)(b+p[i].so),p[i].ul,!memcmp(b+p[i].d,L"\\Device\\HarddiskVolume",44));
    if(r){ USHORT dl=p[0].dl; memmove(in+sizeof(*p),b+p[0].d,dl); p=(struct point*)in; memset(p,0,sizeof(*p)); p->d=sizeof(*p); p->dl=dl; n=0; r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)+dl,b,sizeof b,&n,0); printf("by device %d %ld count %lu\n",r,e(),r?u[1]:0); p=(struct point*)(b+8); for(i=0;r&&i<u[1];i++) printf("  %.*ls\n",p[i].sl/2>11?11:p[i].sl/2,(WCHAR*)(b+p[i].so)); }
    GetVolumeNameForVolumeMountPointW(L"C:\\",c,64); c[48]=0; c[1]='?'; p=(struct point*)in; memset(p,0,sizeof(*p)); p->so=sizeof(*p); p->sl=96; memcpy(in+sizeof(*p),c,96); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)+96,b,sizeof b,&n,0); printf("by guid %d %ld count %lu\n",r,r?0:e(),r?u[1]:0);
    p->sl=4; memcpy(in+sizeof(*p),L"zz",4); r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)+4,b,sizeof b,&n,0); printf("by nonsense %d %ld count %lu\n",r,r?0:e(),r?u[1]:0);
    p->so=5000; r=DeviceIoControl(h,0x6d0008,in,sizeof(*p)+4,b,sizeof b,&n,0); printf("outside %d %ld\n",r,r?0:e());
    SetLastError(0); r=DeviceIoControl(h,0x6d0ffc,0,0,b,sizeof b,&n,0); printf("unknown %d %ld\n",r,e()); CloseHandle(h);
}
int main(int c,char **v)
{
    if(c<2)return 1; if(!strcmp(v[1],"names"))names(); if(!strcmp(v[1],"paths"))paths(); if(!strcmp(v[1],"manager"))manager();
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
