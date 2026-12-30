// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 OPENFILENAMEW/A、GetOpenFileName、WideCharToMultiByte。用 -fshort-wchar 编，
// 文件夹、字符集和对话框都用替身。给的容量小于真数组，能检查边界，不开窗口。
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef unsigned short WCHAR, WORD;
typedef WCHAR *LPWSTR;
typedef const WCHAR *LPCWSTR;
typedef int BOOL, HWND, LPITEMIDLIST, PCIDLIST_ABSOLUTE;
typedef unsigned UINT, DWORD;
typedef struct { LPWSTR lpstrFile; UINT nMaxFile, Flags, nFileOffset, nFileExtension; } Wide, *LPOPENFILENAMEW;
typedef struct { char *lpstrFile; UINT nMaxFile, Flags, nFileOffset, nFileExtension; } *LPOPENFILENAMEA;
typedef struct { int unicode; Wide *ofnInfos; struct { int dwDlgProp; } DlgInfos; } FileOpenDlgInfos;
static Wide ofn;
static FileOpenDlgInfos dialog = {1, &ofn};
static int error, sent, ended, failed;
#define TRUE 1
#define FALSE 0
#define MAX_PATH 260
#define FODPROP_SAVEDLG 1
#define OFN_EXPLORER 1
#define OFN_NOVALIDATE 2
#define OFN_FILEMUSTEXIST 4
#define FNERR_BUFFERTOOSMALL 0x3003
#define CP_ACP 0
#define TRACE(...)
#define FIXME(...)
#define get_filedlg_infoptr(h) (&dialog)
#define GetPidlFromName(...) 1
#define ILFree(x)
#define LoadStringW(...)
#define MessageBoxW(...)
#define FILEDLG95_SendFileOK(...) (++sent)
#define FILEDLG95_Clean(...)
#define min(a,b) ((a)<(b)?(a):(b))
#define EndDialog(h,v) (ended=(v))
#define COMDLG32_SetCommDlgExtendedError(e) (error=(e))
#define GetCurrentDirectoryW(n,p) 0
#define PathGetDriveNumberW(p) ((p)[1]==':' ? 2 : -1)
#define PathIsRelativeW(p) (*(p)!='\\' && PathGetDriveNumberW(p)<0)
#define COMDLG32_GetDisplayNameOf(id,p) (lstrcpyW(p, L"C:\\文"),1)
static int lstrlenW(LPCWSTR p) { int n=0; while(p[n]) ++n; return n; }
static void lstrcpyW(LPWSTR p,LPCWSTR s) { while ((*p++=*s++)) {} }
#define lstrcatW(p,s) lstrcpyW((p)+lstrlenW(p),s)
#define PathCanonicalizeW(p,s) (lstrlenW(s)>=260 ? (*(p)=0,0) : (lstrcpyW(p,s),1))
static LPWSTR PathAddBackslashW(LPWSTR p) { lstrcatW(p,L"\\"); return p+lstrlenW(p); }
// 模拟双字节代码页，不借本机区域设置。
static int WideCharToMultiByte(int cp,int flags,LPCWSTR p,int len,char *buf,int cap,void *a,void *b)
{
    int n=0;
    if (len<0) len=lstrlenW(p)+1;
    while (len--) {
        if (*p>127) { if (n<cap) buf[n]='~'; n++; }
        if (n<cap) buf[n]=(char)*p;
        p++; n++;
    }
    return cap && n>cap ? 0 : n;
}
#include "daily.inc"
#define CHECK(x) do { if (!(x)) { printf("FAIL %s\n",#x); failed++; } } while(0)

static void multiple(int wide, int short_by)
{
    WCHAR names[]=L"a\0文\0", buf[32];
    int prefix=wide ? 5 : 6, need=prefix+(wide ? 5 : 6);
    int cap=need-short_by;
    memset(buf,0x5a,sizeof(buf));
    dialog.unicode=wide;
    ofn=(Wide){buf,cap,OFN_EXPLORER};
    error=sent=0; ended=-1;
    FILEDLG95_OnOpenMultipleFiles(1,names,2,5);
    CHECK(((unsigned char *)buf)[cap*(wide ? 2 : 1)]==0x5a);
    if (short_by) {
        CHECK(error==FNERR_BUFFERTOOSMALL && ended==0 && !sent);
        CHECK(buf[0]==need);
    } else {
        CHECK(!error && ended==1 && sent==1 && ofn.nFileOffset==prefix);
        if (wide) CHECK(!memcmp(buf,L"C:\\文\0a\0文\0",need*2));
        else CHECK(!memcmp(buf,"C:\\~\207\0a\0~\207\0",need));
    }
}
static volatile unsigned sink;
__attribute__((noinline)) static void ordinary(LPWSTR dest, LPWSTR file)
{
    COMDLG32_GetCanonicalPath(0,file,dest);
    sink+=dest[5];
}
int main(void)
{
    WCHAR path[300]={0}, name[300]={0};
    setbuf(stdout,NULL);
    printf("len=%d sizeof=%zu %x %x %x %x\n",lstrlenW(L"C:\\文"),sizeof(L"C:\\文"),L"C:\\文"[0],L"C:\\文"[1],L"C:\\文"[2],L"C:\\文"[3]);
    for (int round=0; round<7; ++round) {
        clock_t start=clock();
        for (int i=0;i<1000000;++i) ordinary(path,L"report.txt");
        printf("%ld ",(long)(clock()-start));
    }
    printf("ticks/%ld\n",(long)CLOCKS_PER_SEC);
    for (int w=0;w<=1;w++) for (int s=0;s<=1;s++) multiple(w,s);
    COMDLG32_GetCanonicalPath(0,L"\U0001f600.txt",path);
    CHECK(!memcmp(path,L"C:\\文\\\U0001f600.txt",24));
    COMDLG32_GetCanonicalPath(0,L"\\\\srv\\doc",path);
    CHECK(!memcmp(path,L"\\\\srv\\doc",20));
    for (int i=0;i<254;i++) name[i]='a';
    COMDLG32_GetCanonicalPath(0,name,path);
    CHECK(lstrlenW(path)==259);
    printf("path len=%d head=%x %x %x %x %x\n",lstrlenW(path),path[0],path[1],path[2],path[3],path[4]); if (lstrlenW(path)!=259) return 1;
    name[254]='a'; path[260]=0x5555;
    COMDLG32_GetCanonicalPath(0,name,path);
    CHECK(path[260]==0x5555);
    printf("failures=%d\n",failed);
    return !!failed;
}
