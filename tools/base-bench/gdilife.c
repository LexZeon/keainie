// SPDX-License-Identifier: MIT
// 图形对象还在用时，别的线程删掉它：两条线程不停地建、选、换出、删 DIB section 和 DC，四条线程拿着那个 DC 画、读。
// 什么都不带：8 位、32 位各八秒，最后印「还活着」。带 b：量填小方块、写字、建删 DC 各一万次多少毫秒。
// x86_64-w64-mingw32-gcc -O2 -static -o gdilife.exe gdilife.c -lgdi32 -luser32
#include <windows.h>
#include <stdio.h>
#include <string.h>
static volatile LONG stop, made, drawn;
static HBITMAP volatile shared; static HDC volatile sdc;
static HBITMAP dib(HDC dc,int bpp,void **p){BITMAPINFO b={{sizeof(BITMAPINFOHEADER),256,-256,1,bpp}};return CreateDIBSection(dc,&b,DIB_RGB_COLORS,p,NULL,0);}
static DWORD WINAPI churn(void *a){int bpp=(int)(INT_PTR)a;HDC s=GetDC(0);while(!stop){void*p;HDC d=CreateCompatibleDC(s);HBITMAP b=dib(d,bpp,&p),o=(HBITMAP)SelectObject(d,b);sdc=d;shared=b;SwitchToThread();SelectObject(d,o);DeleteObject(b);DeleteDC(d);InterlockedIncrement(&made);}ReleaseDC(0,s);return 0;}
static DWORD WINAPI draw(void *a){HDC s=GetDC(0),m=CreateCompatibleDC(s);void*p;HBITMAP b=dib(m,32,&p);SelectObject(m,b);while(!stop){HDC d=sdc;if(!d)continue;PatBlt(d,0,0,200,200,BLACKNESS);BitBlt(d,0,0,256,256,m,0,0,SRCCOPY);TextOutW(d,3,3,L"abcdefg",7);BitBlt(m,0,0,256,256,d,0,0,SRCCOPY);StretchBlt(d,0,0,100,100,m,0,0,200,200,SRCCOPY);BITMAPINFO i={{sizeof(BITMAPINFOHEADER),256,-256,1,32}};static __thread char buf[256*256*4];GetDIBits(d,shared,0,256,buf,&i,DIB_RGB_COLORS);MoveToEx(d,1,1,0);LineTo(d,90,90);InterlockedIncrement(&drawn);}return 0;}
static double now(void){LARGE_INTEGER a,f;QueryPerformanceCounter(&a);QueryPerformanceFrequency(&f);return a.QuadPart*1000.0/f.QuadPart;}
int main(int c,char**v){setvbuf(stdout,0,_IONBF,0);
 if(c>1&&v[1][0]=='b'){HDC s=GetDC(0),m=CreateCompatibleDC(s);void*p;HBITMAP b=dib(m,32,&p);SelectObject(m,b);for(int r=0;r<5;r++){double t=now();for(int i=0;i<10000;i++)PatBlt(m,i%200,3,4,4,WHITENESS);double u=now();for(int i=0;i<10000;i++)TextOutW(m,3,3,L"abcdefg",7);double w=now();for(int i=0;i<10000;i++){HDC d=CreateCompatibleDC(s);HBITMAP o=(HBITMAP)SelectObject(d,b);(void)o;DeleteDC(d);}printf("方块 %.2f 文字 %.2f 建删DC %.2f\n",u-t,w-u,now()-w);}return 0;}
 for(int bpp=8;bpp<=32;bpp+=24){stop=made=drawn=0;HANDLE h[6];for(int i=0;i<2;i++)h[i]=CreateThread(0,0,churn,(void*)(INT_PTR)bpp,0,0);for(int i=2;i<6;i++)h[i]=CreateThread(0,0,draw,0,0,0);Sleep(8000);stop=1;DWORD w=WaitForMultipleObjects(6,h,TRUE,15000);printf("位数 %d 等 %lu 建删 %d 画 %d\n",bpp,w,made>0,drawn>0);}
 puts("还活着");return 0;}
