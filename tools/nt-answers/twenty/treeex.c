/* SPDX-License-Identifier: MIT */
/* 树控件的扩展样式：记哪些位、答什么 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
#define SETX (TV_FIRST+44)
#define GETX (TV_FIRST+45)
static void act(void){ static const char m[]="<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"; WCHAR d[MAX_PATH],f[MAX_PATH]; HANDLE h; DWORD n; ACTCTXW a={sizeof a}; ULONG_PTR c; GetTempPathW(MAX_PATH,d); GetTempFileNameW(d,L"kea",0,f); h=CreateFileW(f,GENERIC_WRITE,0,0,CREATE_ALWAYS,0,0); WriteFile(h,m,sizeof m-1,&n,0); CloseHandle(h); a.lpSource=f; h=CreateActCtxW(&a); if(h!=INVALID_HANDLE_VALUE) ActivateActCtx(h,&c); DeleteFileW(f); }
int main(int c,char **v)
{
    static const DWORD t[][2]={{0,4},{4,0},{0,0xffffffff},{0xffffffff,0},{4,4},{4,0x40},{0x44,0x40},{0,0x2},{0x80,0x80},{2,2},{2,0},{0xffff0000,0xffff0000}}; const char *s=c>1?v[1]:"new"; INITCOMMONCONTROLSEX ic={sizeof ic,0x7fff}; BOOL (WINAPI *init)(INITCOMMONCONTROLSEX*); HWND w; int i,k;
    setvbuf(stdout,0,_IONBF,0); if(strcmp(s,"old")) act(); init=(void*)GetProcAddress(LoadLibraryW(L"comctl32.dll"),"InitCommonControlsEx"); init(&ic);
    for(k=0;k<32;k++){ w=CreateWindowExW(0,WC_TREEVIEWW,0,WS_POPUP,0,0,100,100,0,0,0,0); if(!k) printf("start %lx style %lx\n",(DWORD)SendMessageW(w,GETX,0,0),(DWORD)GetWindowLongW(w,GWL_STYLE)); printf("bit %d answer %lx",k,(DWORD)SendMessageW(w,SETX,1u<<k,1u<<k)); printf(" now %lx style %lx ex %lx\n",(DWORD)SendMessageW(w,GETX,0,0),(DWORD)GetWindowLongW(w,GWL_STYLE),(DWORD)GetWindowLongW(w,GWL_EXSTYLE)); DestroyWindow(w); }
    w=CreateWindowExW(0,WC_TREEVIEWW,0,WS_POPUP,0,0,100,100,0,0,0,0); for(i=0;i<12;i++){ printf("mask %lx value %lx answer %lx",t[i][0],t[i][1],(DWORD)SendMessageW(w,SETX,t[i][0],t[i][1])); printf(" now %lx\n",(DWORD)SendMessageW(w,GETX,0,0)); }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
