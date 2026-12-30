# SPDX-License-Identifier: LGPL-2.1-or-later
"""截取补丁后的任务管理和中断检查，用假时钟、假下载和假执行覆盖超时与收尾。"""
import sys
from pathlib import Path

root = Path(sys.argv[1])
session = (root / "winhttp/session.c").read_text()
js = (root / "jsproxy/main.c").read_text()

print(r"""
#include <stddef.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>
typedef int LONG, BOOL, HRESULT;
typedef unsigned int DWORD;
typedef unsigned long long ULONGLONG;
typedef void *HANDLE, *HMODULE;
typedef wchar_t WCHAR;
typedef const WCHAR *LPCWSTR;
typedef struct { DWORD dwFlags,dwAutoDetectFlags; WCHAR *lpszAutoConfigUrl; } WINHTTP_AUTOPROXY_OPTIONS;
typedef struct { DWORD dwAccessType; WCHAR *lpszProxy,*lpszProxyBypass; } WINHTTP_PROXY_INFO;
typedef struct { int unused; } IActiveScriptSite, IActiveScriptSiteInterruptPoll;
#define CONTAINING_RECORD(p,t,m) ((t *)((char *)(p)-offsetof(t,m)))
#define WINAPI
#define S_OK 0
#define S_FALSE 1
#define WINHTTP_AUTOPROXY_AUTO_DETECT 1
#define WINHTTP_AUTOPROXY_CONFIG_URL 2
#define ERROR_OUTOFMEMORY 14
#define ERROR_WINHTTP_TIMEOUT 12002
#define ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT 12166
#define ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT 12167
#define ERROR_WINHTTP_AUTODETECTION_FAILED 12180
#define GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS 4
#define WAIT_OBJECT_0 0
#define GlobalFree free
#define InterlockedDecrement(p) (--*(p))
#define InterlockedExchange(p,x) (*(p)=(x))
#define InterlockedCompareExchange(p,x,y) (*(p)==(y)?(*(p)=(x),(y)):*(p))
#define GetModuleHandleExW(a,b,p) (*(p)=(void *)1,1)
#define FreeLibraryAndExitThread(m,c) do { (void)(m); return c; } while (0)
#define FreeLibrary(m) ((void)(m))
#define CloseHandle(h) ((void)(h))
static ULONGLONG now;
static int mode;
static DWORD (*worker)(void *);
static void *pending;
static ULONGLONG GetTickCount64(void){return now;}
static void Sleep(DWORD ms){now+=ms;}
static BOOL WinHttpDetectAutoProxyConfigUrl(DWORD flags,WCHAR **url){return 0;}
static char *download_script(LPCWSTR url,DWORD *size) {
    *size=1;
    return mode==1?NULL:calloc(1,1);
}
static BOOL run_script(char *script,DWORD size,LPCWSTR url,WINHTTP_PROXY_INFO *info,DWORD flags) {
    if(mode==2) return 0;
    info->lpszProxy=wcsdup(L"proxy.invalid:80");
    return 1;
}
static HANDLE CreateThread(void *a,DWORD b,DWORD (*f)(void *),void *p,DWORD c,void *d) {
    worker=f;pending=p;return p;
}
static DWORD WaitForSingleObject(HANDLE h,DWORD ms) {
    if(mode==3) {now+=ms;return 258;}
    worker(h);return 0;
}
""")
print(js[js.index("struct pac_site\n"):js.index("static HRESULT WINAPI poll_query")])
print(js[js.index("static HRESULT WINAPI poll_continue"):js.index("static const IActiveScriptSiteInterruptPollVtbl")])
at = session.index("struct pac_job\n")
print(session[at:session.index("/****", at)])
print(r"""
int main(void) {
    struct pac_site site={.end=1000};
    WINHTTP_AUTOPROXY_OPTIONS opt={2,0,L"https://pac.invalid/p"};
    WINHTTP_PROXY_INFO result={0};
    DWORD expected[]={0,12167,12166,12002};
    now=999;
    if(poll_continue(&site.poll)!=S_OK) return 1;
    now++;
    if(poll_continue(&site.poll)!=S_FALSE) return 2;
    for(mode=0;mode<4;mode++) {
        now=0;
        if(resolve_pac(L"http://site.invalid/",&opt,&result)!=expected[mode]) return 3;
        if(!mode) { if(!result.lpszProxy) return 4; free(result.lpszProxy); result.lpszProxy=NULL; }
    }
    if(now!=5000 || !busy) return 5;
    if(resolve_pac(L"http://site.invalid/",&opt,&result)!=12002 || now!=10000) return 6;
    worker(pending);
    if(busy || result.lpszProxy) return 7;
    puts("假时钟：1000 毫秒中断、5000 毫秒超时、排队超时、迟到结果释放、下载和脚本失败通过");
}
""")
