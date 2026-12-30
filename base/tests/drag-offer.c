// SPDX-License-Identifier: LGPL-2.1-or-later
// drag.inc 取自本地打过 0576 的构建树，命令见 docs/research/drop-rtf.md。
// 微软 IDataObject::GetData 和 ReleaseStgMedium。替身仅代答宿主的四步请求。
// 在局部测试中编入补丁后的三个函数和手测程序的数据源，不调用窗口入口。
#define main window_main
#include "macfeel.c"
#undef main

typedef struct {
    IDataObject *dataObject;
    DWORD dwOKEffect, dwKeyState;
    void *curDragTarget,*curFileHWND;
    DWORD *pdwEffect;
    HRESULT returnValue;
} TrackerWindowInfo;
static unsigned seen,failed;
static DWORD host_drag_request(DWORD op,DWORD arg,const void *buf,DWORD len) {
    if (op==1 || op==3) return 1;
    if (op==4) return 3;
    if (op!=2 || !buf || !len) {failed++; return 0;}
    if (arg==CF_UNICODETEXT) seen+=1;
    else if (arg==rtf && len>=sizeof(rich) && !memcmp(buf,rich,sizeof(rich))) seen+=2;
    else if (arg==CF_DIB) seen+=4;
    else if (arg==CF_HDROP) seen+=8;
    else if (arg==group) seen+=16;
    else failed++;
    return !failed;
}
#include "drag.inc"

int main(void) {
    group=RegisterClipboardFormatW(L"FileGroupDescriptorW");
    contents=RegisterClipboardFormatW(L"FileContents");
    rtf=RegisterClipboardFormatW(L"Rich Text Format");
    if (!group || !contents || !rtf) return 1;
    unsigned want[]={0,1,4,8,16,2,3};
    for(mode=1;mode<=6;mode++) {
        DWORD effect=0;
        TrackerWindowInfo info={&data,DROPEFFECT_COPY,MK_LBUTTON,NULL,NULL,&effect,E_FAIL};
        seen=0;
        if(!host_drag(&info) || info.returnValue!=DRAGDROP_S_DROP || effect!=1 || failed || seen!=want[mode]) {
            printf("mode %d seen %u want %u failed %u\n",mode,seen,want[mode],failed);
            return 2;
        }
        printf("%d:%u ",mode,seen);
    }
    puts("OK");
    return 0;
}
