/* SPDX-License-Identifier: MIT */
/* 一串字照程序给的步长画，画到了哪：步长是 0、负的、比字窄的。不平滑、平滑都问 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
int main(int ac,char**av)
{
    static const int steps[][3]={{0,0,0},{-20,-20,0},{3,3,0},{30,0,0},{-5,12,0}}; static const char *faces[]={"Arial","Tahoma"};
    int s,h,q,f; DWORD *px;
    for(f=0;f<2;f++)for(s=0;s<5;s++)for(h=12;h<=30;h+=18)for(q=3;q<=3;q++)for(int scale=1;scale<=32;scale*=32){
        HDC dc=CreateCompatibleDC(0); BITMAPINFO bi={{sizeof(BITMAPINFOHEADER),200,-100,1,32}}; int dx[3],i,x,y,l=999,r=-1,n=0;
        HBITMAP bmp=CreateDIBSection(dc,&bi,0,(void**)&px,0,0); HGDIOBJ old=SelectObject(dc,bmp); RECT all={0,0,200,100};
        HFONT font=CreateFontA(-h*scale,0,0,0,700,0,0,0,0,0,0,q,0,faces[f]); SelectObject(dc,font); FillRect(dc,&all,GetStockObject(WHITE_BRUSH));
        if(scale!=1){ XFORM t={1.0f/scale,0,0,1.0f/scale,0,0}; SetGraphicsMode(dc,GM_ADVANCED); SetWorldTransform(dc,&t); }
        for(i=0;i<3;i++)dx[i]=steps[s][i]*scale;
        SetTextAlign(dc,TA_BASELINE|TA_LEFT); SetBkMode(dc,TRANSPARENT); ExtTextOutW(dc,100*scale,60*scale,0,0,L"WmW",3,dx); GdiFlush();
        for(y=0;y<100;y++)for(x=0;x<200;x++) if((px[y*200+x]&0xffffff)!=0xffffff){ n++; if(x<l)l=x; if(x>r)r=x; }
        printf("%s %d x%d {%d,%d,%d}: %d..%d ink %d\n",faces[f],h,scale,steps[s][0],steps[s][1],steps[s][2],l-100,r-100,n/8);
        SelectObject(dc,old); DeleteObject(bmp); DeleteObject(font); DeleteDC(dc);
    }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0);
}
