// SPDX-License-Identifier: MIT
// 来回发一条消息要多久（SendMessage、PostThreadMessage 各来回一趟），旁边有 0 条、8 条线程闲等消息
// x86_64-w64-mingw32-gcc -O1 -o sendback.exe sendback.c -luser32
#include <windows.h>
#include <stdio.h>
static DWORD other; static HWND w; static HANDLE up;
static LRESULT CALLBACK proc(HWND h,UINT m,WPARAM a,LPARAM b){return m==WM_APP?a+1:DefWindowProcA(h,m,a,b);}
static DWORD WINAPI t(void*p){MSG m;WNDCLASSA c={.lpfnWndProc=proc,.lpszClassName="pp"};(void)p;RegisterClassA(&c);w=CreateWindowA("pp","",0,0,0,9,9,HWND_MESSAGE,0,0,0);
 SetEvent(up);while(GetMessageA(&m,0,0,0)>0){if(m.message==WM_APP+1&&!m.hwnd)PostThreadMessageA((DWORD)m.wParam,WM_APP+1,0,0);else DispatchMessageA(&m);}return 0;}
static DWORD WINAPI idle(void*p){MSG m;(void)p;while(GetMessageA(&m,0,0,0)>0);return 0;}
int main(void){LARGE_INTEGER f,a,b;MSG m;FILETIME x,k0,u0,k1,u1;QueryPerformanceFrequency(&f);PeekMessageA(&m,0,0,0,0);up=CreateEventA(0,0,0,0);CreateThread(0,0,t,0,0,&other);WaitForSingleObject(up,9000);
 for(int extra=0;extra<2;extra++){ if(extra)for(int i=0;i<8;i++)CreateThread(0,0,idle,0,0,0);Sleep(200);
 for(int kind=0;kind<2;kind++){int n=20000;GetProcessTimes(GetCurrentProcess(),&x,&x,&k0,&u0);QueryPerformanceCounter(&a);
 for(int i=0;i<n;i++){if(!kind)SendMessageA(w,WM_APP,i,0);else{PostThreadMessageA(other,WM_APP+1,GetCurrentThreadId(),0);GetMessageA(&m,0,0,0);}}
 QueryPerformanceCounter(&b);GetProcessTimes(GetCurrentProcess(),&x,&x,&k1,&u1);
 double c=((*(ULONGLONG*)&k1-*(ULONGLONG*)&k0)+(*(ULONGLONG*)&u1-*(ULONGLONG*)&u0))/10.0/n;
 printf("%s idle=%d %.2f us cpu %.2f\n",kind?"post":"send",extra*8,(b.QuadPart-a.QuadPart)*1e6/f.QuadPart/n,c);fflush(stdout);}}ExitProcess(0);}
