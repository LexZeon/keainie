/* 把盘当设备打开：\\.\C:、\\.\PhysicalDrive0；答哪些控制码、答多大。每台机器不一样的（盘多大、盘的号、读写了多少）打成 ~ */
#include <ntstatus.h>
#define WIN32_NO_STATUS
#include <windows.h>
#include <winternl.h>
#include <winioctl.h>
#include <ntddscsi.h>
#include <stdio.h>
#include <string.h>
#define N(a) (sizeof(a)/sizeof((a)[0]))
#ifndef IOCTL_STORAGE_CHECK_VERIFY2
#define IOCTL_STORAGE_CHECK_VERIFY2 0x2d0800
#endif
static const struct { const char *n; DWORD c; } codes[]={
 {"DISK_GET_DRIVE_GEOMETRY",0x70000},{"DISK_GET_DRIVE_GEOMETRY_EX",0x700a0},{"DISK_GET_LENGTH_INFO",0x7405c},{"DISK_GET_PARTITION_INFO",0x74004},{"DISK_GET_PARTITION_INFO_EX",0x70048},{"DISK_GET_DRIVE_LAYOUT",0x7400c},{"DISK_GET_DRIVE_LAYOUT_EX",0x70050},{"DISK_GET_MEDIA_TYPES",0x70c00},{"DISK_IS_WRITABLE",0x70024},{"DISK_PERFORMANCE",0x70020},{"DISK_VERIFY",0x70014},{"DISK_CHECK_VERIFY",0x74800},{"DISK_GET_DISK_ATTRIBUTES",0x700f0},{"DISK_GET_CACHE_INFORMATION",0x740d4},
 {"STORAGE_CHECK_VERIFY",0x2d4800},{"STORAGE_CHECK_VERIFY2",0x2d0800},{"STORAGE_GET_DEVICE_NUMBER",0x2d1080},{"STORAGE_GET_HOTPLUG_INFO",0x2d0c14},{"STORAGE_GET_MEDIA_TYPES_EX",0x2d0c04},{"STORAGE_GET_MEDIA_TYPES",0x2d0c00},{"STORAGE_READ_CAPACITY",0x2d5140},{"STORAGE_PREDICT_FAILURE",0x2d1100},{"STORAGE_GET_MEDIA_SERIAL_NUMBER",0x2d0c10},
 {"VOLUME_GET_VOLUME_DISK_EXTENTS",0x560000},{"VOLUME_IS_CLUSTERED",0x560030},{"VOLUME_GET_GPT_ATTRIBUTES",0x560038},{"MOUNTDEV_QUERY_DEVICE_NAME",0x4d0008},{"MOUNTDEV_QUERY_UNIQUE_ID",0x4d0000},{"SCSI_GET_ADDRESS",0x41018},{"SCSI_GET_CAPABILITIES",0x41010},{"SMART_GET_VERSION",0x74080},
 {"FSCTL_GET_NTFS_VOLUME_DATA",0x90064},{"FSCTL_IS_VOLUME_MOUNTED",0x90028},{"FSCTL_IS_VOLUME_DIRTY",0x90078},{"FSCTL_QUERY_USN_JOURNAL",0x900f4},{"FSCTL_IS_PATHNAME_VALID",0x9002c},{"FSCTL_GET_COMPRESSION",0x9003c},{"FSCTL_ALLOW_EXTENDED_DASD_IO",0x90083},{"CDROM_GET_DRIVE_GEOMETRY",0x2404c},{"NOPE",0x70ffc}};
/* 哪几格每台机器不一样，一位一格 */
static const struct { DWORD c,own; } owns[]={{0x70000,1},{0x700a0,0x3cc1},{0x7405c,3},{0x74004,0xc},{0x70048,0xf030},{0x70050,0xc33e},{0x70020,~0u},{0x2d0c04,4},{0x2d5140,0xf0},{0x560000,0xc0},{0x90064,~0u},{0x900f4,~0u},{1,0xc72}};
static DWORD own(DWORD c){ unsigned i; for(i=0;i<N(owns);i++) if(owns[i].c==c) return owns[i].own; return 0; }
static void head(DWORD c,const unsigned char *b,DWORD n){ DWORD i; for(i=0;i<n&&i<64;i+=4) if(own(c)>>(i/4)&1) printf(" ~"); else printf(" %lx",*(DWORD*)(b+i)); }
/* 一共几个字节：分区有几个、盘叫什么的不说 */
static void size(DWORD c,DWORD n){ if(c==0x70050&&n>48&&n!=0x777) printf(" n %d",(n-48)%144==0); else if(c==1&&n!=0x777) printf(" n %d",n>40); else printf(" n %lu",n); }
static char mine[2][60];
static void self(void){ WCHAR w[200]={0}; STORAGE_DEVICE_NUMBER d={0}; DWORD n; HANDLE h=CreateFileA("\\\\.\\C:",0,3,0,OPEN_EXISTING,0,0); DeviceIoControl(h,0x2d1080,0,0,&d,sizeof d,&n,0); CloseHandle(h); QueryDosDeviceW(L"C:",w,200); sprintf(mine[0],"\\\\.\\%ls",w+8); sprintf(mine[1],"\\\\.\\Harddisk%luPartition%lu",d.DeviceNumber,d.PartitionNumber); }
static void opens(void)
{
    const char *p[]={"\\\\.\\C:","\\\\.\\c:","\\\\?\\C:","\\\\.\\C:\\","\\\\.\\PhysicalDrive0","\\\\.\\physicaldrive0","\\\\.\\PHYSICALDRIVE0","\\\\?\\PhysicalDrive0","\\\\.\\PhysicalDrive9","\\\\.\\Q:",mine[0],"\\\\.\\PhysicalDrive0\\","\\\\.\\C:x",mine[1],"\\\\.\\Scsi0:","\\\\.\\CdRom0","\\\\.\\A:"}; static const DWORD a[]={0,FILE_READ_ATTRIBUTES,GENERIC_READ,GENERIC_WRITE,GENERIC_READ|GENERIC_WRITE,SYNCHRONIZE,FILE_READ_DATA}; unsigned i,j;
    self(); for(i=0;i<N(p);i++){ printf("%s:",p[i]==mine[0]?"volume":p[i]==mine[1]?"partition":p[i]); for(j=0;j<N(a);j++){ HANDLE h; SetLastError(0); h=CreateFileA(p[i],a[j],FILE_SHARE_READ|FILE_SHARE_WRITE,0,OPEN_EXISTING,0,0); printf(" %lx=%ld",a[j],h==INVALID_HANDLE_VALUE?(long)GetLastError():(long)GetLastError()); if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);} { HANDLE h=CreateFileA(p[i],0,0,0,OPEN_EXISTING,0,0); printf(" noshare %ld",h==INVALID_HANDLE_VALUE?(long)GetLastError():0L); if(h!=INVALID_HANDLE_VALUE)CloseHandle(h); h=CreateFileA(p[i],0,3,0,CREATE_NEW,0,0); printf(" new %ld",h==INVALID_HANDLE_VALUE?(long)GetLastError():0L); if(h!=INVALID_HANDLE_VALUE)CloseHandle(h); h=CreateFileA(p[i],0,3,0,OPEN_ALWAYS,0,0); printf(" always %ld",h==INVALID_HANDLE_VALUE?(long)GetLastError():(long)GetLastError()); if(h!=INVALID_HANDLE_VALUE)CloseHandle(h); h=CreateFileA(p[i],0,3,0,OPEN_EXISTING,FILE_FLAG_BACKUP_SEMANTICS,0); printf(" backup %ld",h==INVALID_HANDLE_VALUE?(long)GetLastError():0L); if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);} printf(" attr %lx\n",GetFileAttributesA(p[i])); }
}
static void control(const char *path,DWORD access)
{
    HANDLE h=CreateFileA(path,access,3,0,OPEN_EXISTING,0,0); unsigned i; static __attribute__((aligned(16))) unsigned char b[8192]; printf("dev %s access %lx %d\n",path,access,h!=INVALID_HANDLE_VALUE); if(h==INVALID_HANDLE_VALUE)return;
    for(i=0;i<N(codes);i++){ DWORD n=0x777,full; BOOL r; memset(b,0,sizeof b); SetLastError(0); r=DeviceIoControl(h,codes[i].c,0,0,b,sizeof b,&n,0); printf("  %s %d %ld",codes[i].n,r,(long)GetLastError()); size(codes[i].c==0x4d0000||codes[i].c==0x4d0008?0:codes[i].c,n); full=n; if(r&&n&&codes[i].c!=0x4d0000&&codes[i].c!=0x4d0008)head(codes[i].c,b,n); if(r&&full){ n=0x777; SetLastError(0); r=DeviceIoControl(h,codes[i].c,0,0,b,full-1,&n,0); printf(" | short %d %ld n %lu",r,(long)GetLastError(),n); n=0x777; SetLastError(0); r=DeviceIoControl(h,codes[i].c,0,0,0,0,&n,0); printf(" | none %d %ld n %lu",r,(long)GetLastError(),n);} printf("\n"); }
    CloseHandle(h);
}
static void property(const char *path,DWORD access)
{
    HANDLE h=CreateFileA(path,access,3,0,OPEN_EXISTING,0,0); unsigned i; static __attribute__((aligned(16))) unsigned char b[8192]; printf("prop %s access %lx %d\n",path,access,h!=INVALID_HANDLE_VALUE); if(h==INVALID_HANDLE_VALUE)return;
    for(i=0;i<=22;i++){ DWORD q[3]={i,0,0},n=0x777,e[3]={i,1,0}; BOOL r; if(i==10)continue; memset(b,0,sizeof b); SetLastError(0); r=DeviceIoControl(h,0x2d1400,q,12,b,sizeof b,&n,0); printf("  id %u %d %ld",i,r,(long)GetLastError()); size(i?0:1,n); if(r&&i!=2&&i!=12)head(!i,b,n>48?48:n); if(r&&i==0){ DWORD *d=(DWORD*)b; int k; for(k=3;k<7;k++) printf(" off%d %d len %d",k,d[k]!=0,d[k]&&d[k]<n?strlen((char*)b+d[k])>0:-1); } SetLastError(0); { DWORD m=0x777; r=DeviceIoControl(h,0x2d1400,q,12,b,8,&m,0); printf(" | 8 %d %ld n %lu",r,(long)GetLastError(),m); if(r)head(!i,b,8); m=0x777; SetLastError(0); r=DeviceIoControl(h,0x2d1400,e,12,0,0,&m,0); printf(" | exists %d %ld",r,(long)GetLastError()); if(i==0||i==7){ r=DeviceIoControl(h,0x2d1400,q,8,b,64,&m,0); printf(" | in8 %d %ld n %lu",r,(long)GetLastError(),m); r=DeviceIoControl(h,0x2d1400,q,4,b,64,&m,0); printf(" in4 %d %ld",r,(long)GetLastError()); r=DeviceIoControl(h,0x2d1400,q,12,b,11,&m,0); printf(" out11 %d %ld n %lu",r,(long)GetLastError(),m);} } printf("\n"); }
    CloseHandle(h);
}
static void file(const char *path)
{
    HANDLE h=CreateFileA(path,GENERIC_READ,3,0,OPEN_EXISTING,0,0); static __attribute__((aligned(4096))) unsigned char b[8192]; DWORD n,hi; LARGE_INTEGER p; BY_HANDLE_FILE_INFORMATION bi; IO_STATUS_BLOCK io; NTSTATUS st; ULONG_PTR buf[200]; BOOL r; printf("file %s %d type %lu",path,h!=INVALID_HANDLE_VALUE,GetFileType(h)); SetLastError(0); n=GetFileSize(h,&hi); printf(" size %lx %ld",n,(long)GetLastError()); SetLastError(0); printf(" info %d %ld",GetFileInformationByHandle(h,&bi),(long)GetLastError());
    memset(buf,0,sizeof buf); st=NtQueryVolumeInformationFile(h,&io,buf,sizeof buf,4); printf(" fsdev %lx",st); if(!st)printf(" %lx %lx",((DWORD*)buf)[0],((DWORD*)buf)[1]); st=NtQueryVolumeInformationFile(h,&io,buf,sizeof buf,5); printf(" fsattr %lx",st); st=NtQueryVolumeInformationFile(h,&io,buf,sizeof buf,3); printf(" fssize %lx",st); st=NtQueryInformationFile(h,&io,buf,sizeof buf,5); printf(" std %lx",st); st=NtQueryInformationFile(h,&io,buf,sizeof buf,4); printf(" basic %lx",st); st=NtQueryInformationFile(h,&io,buf,sizeof buf,9); printf(" name %lx",st); st=NtQueryInformationFile(h,&io,buf,sizeof buf,14); printf(" pos %lx",st); st=NtQueryInformationFile(h,&io,buf,sizeof buf,17); printf(" align %lx %lx\n",st,*(DWORD*)buf);
    memset(buf,0,sizeof buf); st=NtQueryObject(h,1,buf,sizeof buf,0); { UNICODE_STRING *u=(void*)buf; WCHAR *w=u->Buffer; int k; printf("  object %lx [",st); for(k=0;w&&w[k]&&k<60;k++) printf("%c",w[k]>='0'&&w[k]<='9'?'9':w[k]); printf("]"); } { WCHAR w[300]; n=GetFinalPathNameByHandleW(h,w,300,0); printf(" final %lu %ld",n?1:0,(long)GetLastError()); }
    SetLastError(0); r=ReadFile(h,b,512,&n,0); printf("\n  read512 %d %ld %lu",r,(long)GetLastError(),n); p.QuadPart=0; SetFilePointerEx(h,p,0,0); SetLastError(0); r=ReadFile(h,b,4096,&n,0); printf(" read4096 %d %ld %lu sig %x",r,(long)GetLastError(),n,r?b[510]|b[511]<<8:0); p.QuadPart=0; r=SetFilePointerEx(h,p,&p,1); printf(" pos %d %lld",r,p.QuadPart); SetLastError(0); r=ReadFile(h,b,100,&n,0); printf(" read100 %d %ld %lu",r,(long)GetLastError(),n); p.QuadPart=100; r=SetFilePointerEx(h,p,0,0); printf(" seek100 %d",r); SetLastError(0); r=ReadFile(h,b,4096,&n,0); printf(" read %d %ld %lu",r,(long)GetLastError(),n); SetLastError(0); p.QuadPart=0; r=SetFilePointerEx(h,p,&p,2); printf(" end %d %ld\n",r,(long)GetLastError()); CloseHandle(h);
}
int main(int c,char **v)
{
    if(c<2)return 1; if(!strcmp(v[1],"opens"))opens(); if(!strcmp(v[1],"volume")){control("\\\\.\\C:",0);control("\\\\.\\C:",GENERIC_READ);} if(!strcmp(v[1],"disk")){control("\\\\.\\PhysicalDrive0",0);control("\\\\.\\PhysicalDrive0",GENERIC_READ);} if(!strcmp(v[1],"folder")){HANDLE h=CreateFileA("C:\\",0,3,0,OPEN_EXISTING,FILE_FLAG_BACKUP_SEMANTICS,0); DWORD n; char b[200]; unsigned i; for(i=0;i<N(codes);i++){ n=0x777; SetLastError(0); BOOL r=DeviceIoControl(h,codes[i].c,0,0,b,sizeof b,&n,0); printf("  %s %d %ld n %lu\n",codes[i].n,r,(long)GetLastError(),n);} }
    if(!strcmp(v[1],"property")){property("\\\\.\\C:",0);property("\\\\.\\PhysicalDrive0",0);} if(!strcmp(v[1],"file")){file("\\\\.\\C:");file("\\\\.\\PhysicalDrive0");}
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
