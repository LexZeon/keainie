// SPDX-License-Identifier: MIT
// Learn「Brightness effect」「2D affine transform effect」「Blend effect」「Shadow effect」。
// 对照 d2ddraw 的五个缺口。沿用两种目标、同一图案和坐标，另逐点读灰阶。
#define main draw_main
#include "d2ddraw.c"
#undef main

static void ramp(void) {
    // 32×32，每八行一遍 0～255。第二遍改成半透明，检查去预乘的时机。
    BYTE data[32][32][4];
    for (UINT y=0;y<32;y++) for (UINT x=0;x<32;x++) {
        UINT a=y<8 ? 255 : 128;
        BYTE *p=data[y][x];
        p[0]=p[1]=p[2]=((y%8)*32+x)*a/255;
        p[3]=a;
    }
    DROP(input[0]);
    input[0]=NULL;
    HRESULT hr=bitmap(&input[0],DXGI_FORMAT_B8G8R8A8_UNORM,0,&data[0][0][0]);
    printf("%s/ramp/input\t%08lx\n",format,hr);
    if (FAILED(hr)) return;
    for (UINT k=0;k<8;k++) {
        snprintf(key,sizeof key,"%s/ramp/%u",format,k);
        ID2D1Effect *e=create("Brightness",&CLSID_D2D1Brightness,1);
        if (!e) continue;
        if (k&1) F(0,.875f,1);
        if (k&2) F(1,.125f,0);
        if (k==4) F(0,1,.75f);
        if (k==5) F(1,0,.25f);
        if (k==6) F(1,.25f,0);
        if (k==7) F(0,.75f,1);
        ID2D1Image *image=NULL;
        CALL(e,GetOutput,&image);
        if (image) {
            begin();
            draw(image,0,0,NULL,0);
            hr=end(key);
            CALL(dc,SetTarget,NULL);
            if (SUCCEEDED(hr)) hr=ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)target,NULL);
            D2D1_MAPPED_RECT map={0};
            if (SUCCEEDED(hr)) hr=CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,&map);
            printf("%s/map\t%08lx\n",key,hr);
            if (SUCCEEDED(hr)) {
                for (UINT y=0;y<16;y++) {
                    printf("%s/row%u\t",key,y);
                    for (UINT x=0;x<32;x++) {
                        const BYTE *p=map.bits+y*map.pitch+x*bytes;
                        if (bytes==4) printf("%02x",p[2]);
                        else printf("%04x",p[0]+256*p[1]);
                    }
                    puts("");
                }
                printf("%s/unmap\t%08lx\n",key,CALL(cpu,Unmap));
            }
            DROP(image);
        }
        DROP(e);
    }
}

static void variants(void) {
    // 逐次加入缩小、剪切、锐度。溶解重复画并改偏移，看随机数是否跟着图走。
    CASE(2DAffineTransform,1,10)
        U(0,4+k%2);
        F(2,.75f,k>=4?.25f:0,k>=6?-.125f:0,k>=2?1.125f:1,4.5f,1);
        if (k>=8) F(3,.75f);
    DONE
    CASE(Blend,2,3)
        U(0,4);
        render(e,k==2 ? TWICE : NORMAL,0);
        DROP(e);
    }
    // 裁剪边界奇偶与起点符号分开问，再接两层，核对 graph 右下多出的一格。
    for (UINT k=0;k<8;k++) {
        snprintf(key,sizeof key,"%s/edge/%u",format,k);
        ID2D1Effect *e=create("Crop",&CLSID_D2D1Crop,1);
        ID2D1Effect *blur=create("GaussianBlur",&CLSID_D2D1GaussianBlur,1);
        ID2D1Effect *s=create("Shadow",&CLSID_D2D1Shadow,1);
        if (e && blur && s) {
            F(0,k&1,0,32-(k>>1&1),31);
            link_effect(blur,e);
            link_effect(s,k&4 ? blur : e);
            render(s,NORMAL,0);
        }
        DROP(s);
        DROP(blur);
        DROP(e);
    }
    ramp();
}

int main(void) {
    if (start()) for (UINT k=0;k<2;k++) {
        format=k?"rgba16f":"bgra8";
        if (surfaces(format,k?DXGI_FORMAT_R16G16B16A16_FLOAT:DXGI_FORMAT_B8G8R8A8_UNORM)) variants();
        cleanup();
    }
    return finish();
}
