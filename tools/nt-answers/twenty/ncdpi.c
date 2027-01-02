/* SPDX-License-Identifier: MIT */
/* EnableNonClientDpiScaling：哪种窗口、哪种 DPI 认法、在不在 WM_NCCREATE 里，答什么 */
#include <windows.h>
#include <stdio.h>
#define N(a) (sizeof(a)/sizeof((a)[0]))
typedef HANDLE CTX; static CTX (WINAPI *setctx)(CTX); static BOOL (WINAPI *enable)(HWND); static UINT (WINAPI *dpiof)(HWND);
static int when; static const char *tag;
static void ask(const char *how,HWND h){ BOOL r; DWORD e; SetLastError(0xbeef); r=enable(h); e=GetLastError(); printf("%s %s %d %lu\n",tag,how,r,r?0:e); }
static LRESULT CALLBACK proc(HWND h,UINT m,WPARAM w,LPARAM l)
{
    if(m==WM_GETMINMAXINFO&&when==1) ask("minmax",h);
    if(m==WM_NCCREATE&&(when==1||when==2)) { ask("nccreate",h); if(when==2) ask("nccreate again",h); }
    if(m==WM_CREATE&&when==1) ask("create",h);
    return DefWindowProcW(h,m,w,l);
}
static DWORD WINAPI other(void *p){ ask("other thread",p); return 0; }
int main(int c,char **v)
{
    static const struct { const char *n; INT_PTR v; } ctxs[]={{"unaware",-1},{"system",-2},{"monitor",-3},{"monitor2",-4},{"gdiscaled",-5}}; unsigned i; HMODULE u=GetModuleHandleA("user32.dll"); WNDCLASSW k={0}; (void)c; (void)v;
    setctx=(void*)GetProcAddress(u,"SetThreadDpiAwarenessContext"); enable=(void*)GetProcAddress(u,"EnableNonClientDpiScaling"); dpiof=(void*)GetProcAddress(u,"GetDpiForWindow"); k.lpfnWndProc=proc; k.hInstance=GetModuleHandleW(0); k.lpszClassName=L"KeaNcDpi"; RegisterClassW(&k);
    for(i=0;i<N(ctxs);i++)
    {
        HWND h,ch,m; char b[40]; HANDLE t; int j; setctx((CTX)ctxs[i].v); tag=ctxs[i].n;
        when=1; h=CreateWindowExW(0,L"KeaNcDpi",L"a",WS_OVERLAPPEDWINDOW,10,10,300,200,0,0,0,0); when=0; ask("after",h);
        when=2; ch=CreateWindowExW(0,L"KeaNcDpi",L"b",WS_CHILD|WS_CAPTION,0,0,50,50,h,0,0,0); when=0; ask("child after",ch);
        when=2; m=CreateWindowExW(0,L"KeaNcDpi",L"c",0,0,0,50,50,HWND_MESSAGE,0,0,0); when=0; ask("message after",m);
        when=2; j=!!CreateWindowExW(0,L"KeaNcDpi",L"d",WS_POPUP,0,0,50,50,0,0,0,0); when=0; printf("%s popup %d\n",tag,j);
        when=2; j=!!CreateWindowExW(0,L"KeaNcDpi",L"e",WS_OVERLAPPEDWINDOW,0,0,50,50,h,0,0,0); when=0; printf("%s owned %d\n",tag,j);
        ask("null",0); ask("bad",(HWND)0x12345678); ask("desktop",GetDesktopWindow()); ask("shell",FindWindowA("Shell_TrayWnd",0)?GetDesktopWindow():0); t=CreateThread(0,0,other,h,0,0); WaitForSingleObject(t,5000);
        { RECT r1,r2; GetClientRect(h,&r1); GetWindowRect(h,&r2); printf("%s client %ld %ld\n",tag,r1.right,r1.bottom); } (void)b; DestroyWindow(h); ask("gone",h);
    }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
