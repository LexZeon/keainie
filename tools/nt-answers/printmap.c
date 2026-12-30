/* SPDX-License-Identifier: MIT
 * 微软 SetMapMode、ScaleWindowExtEx、ScaleViewportExtEx 和 EnumEnhMetaFile。
 * 接 Window/dc_map_7、8。问两端范围的取整、异常返回、后续状态以及实际录下的记录。
 * 只建内存 DC 和内存 EMF。MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <limits.h>

static void show(HDC dc)
{
    SIZE w={0},v={0};
    POINT p={100,200};
    BOOL ok=GetWindowExtEx(dc,&w) && GetViewportExtEx(dc,&v) && LPtoDP(dc,&p,1);
    printf(" %d:%ld,%ld/%ld,%ld>%ld,%ld",ok,w.cx,w.cy,v.cx,v.cy,p.x,p.y);
}

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;(void)table;(void)count;(void)data;
    switch (r->iType) {
    case EMR_SETMAPMODE:case EMR_SETWINDOWEXTEX:case EMR_SETVIEWPORTEXTEX:
    case EMR_SCALEVIEWPORTEXTEX:case EMR_SCALEWINDOWEXTEX:
        printf(" %lu[%lu]",r->iType,r->nSize);
        for (DWORD j=0;j<4 && 12+4*j<=r->nSize;j++) printf(",%ld",(LONG)r->dParm[j]);
        break;
    }
    return 1;
}

static int sample(HDC dc,int mode,int viewport,int k)
{
    static const int ratio[][4]={
        {2,3,7,2},{-2,3,7,-2},{1,501,1,1},{1,-501,1,1},{1,0,1,1},
        {1,1,0,1},{INT_MAX,1,1,1},{INT_MAX,INT_MAX,1,1},{3,2,5,4}
    };
    int prev=SetMapMode(dc,mode);
    int w=SetWindowExtEx(dc,300,200,NULL);
    int v=SetViewportExtEx(dc,100,-150,NULL);
    if (k==8 && !SetMapMode(dc,MM_ANISOTROPIC)) return 1;
    printf(" init=%d,%d,%d",prev,w,v);
    show(dc);
    const int *r=ratio[k];
    SIZE old={-777,-777};
    SetLastError(0xdead);
    BOOL ok=viewport?ScaleViewportExtEx(dc,r[0],r[1],r[2],r[3],&old):
                     ScaleWindowExtEx(dc,r[0],r[1],r[2],r[3],&old);
    DWORD error=GetLastError();
    printf(" scale=%d,%lx old=%ld,%ld",ok,error,old.cx,old.cy);
    show(dc);
    return !prev || !w || !v;
}

int main(void)
{
    int failed=0;
    for (int mode=7;mode<=8;mode++) for (int viewport=0;viewport<=1;viewport++)
    for (int k=0;k<9;k++) {
        HDC dc=CreateCompatibleDC(NULL);
        if (!dc) return 1;
        HDC rec=CreateEnhMetaFileW(dc,NULL,NULL,NULL);
        if (!rec) { DeleteDC(dc);return 1; }
        printf("Map/%d_%d_%d direct",mode,viewport,k);
        failed|=sample(dc,mode,viewport,k);
        printf(" record");
        failed|=sample(rec,mode,viewport,k);
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if (!emf || !EnumEnhMetaFile(NULL,emf,visit,NULL,NULL)) failed=1;
        if (emf) DeleteEnhMetaFile(emf);
        DeleteDC(dc);
        puts("");
    }
    return failed;
}
