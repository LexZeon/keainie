// SPDX-License-Identifier: MIT
// d2dtune、d2dtune2 没问到、照同一条路推的几样：光照的 KernelUnitLength 不是一时光源在哪、恒等核在 96 DPI 时的外框、
// 湍流在 192 DPI 时花纹跟不跟着放大；还有卷积的偶数边长、KernelOffset、PreserveAlpha、ClampOutput。
// 不带参数全问；带一个组名只问那一组。
#include "d2dfield.h"

static char key[96];

// 四个通道都印，一行一条
static void whole(ID2D1Effect *e, UINT w, UINT h) {
    D2D1_MAPPED_RECT map;
    extent(key,e);
    if (!shoot(key,e,4,4,&map)) return;
    for (UINT j=0; j<h; ++j) {
        const WORD *p = (const WORD *)(map.bits+j*map.pitch);
        printf("%s/row%u\t",key,j);
        for (UINT i=0; i<w*4; ++i) printf("%04x",p[i]);
        puts("");
    }
    CALL(cpu,Unmap);
}

static ID2D1Bitmap1 *hill(void) {
    static float p[16][16][4];
    for (UINT y=0; y<16; ++y) for (UINT x=0; x<16; ++x) {
        float a = .25f+((x*5+y*3)%8)/16.0f+(x>7&&y>5 ? .25f : 0);
        for (UINT c=0; c<3; ++c) p[y][x][c] = a*((x+c*3)%5)/4.0f;
        p[y][x][3] = a;
    }
    return field(16,16,&p[0][0][0]);
}

// 每种光源、几种格长、两种 DPI
static void light(void) {
    static const float unit[][2] = {{1,1},{2,2},{.5f,.5f},{3,1},{1,2}};
    ID2D1Bitmap1 *b = hill();
    canvas(24,24);
    for (UINT kind=0; kind<3; ++kind) for (UINT u=0; u<ARRAYSIZE(unit); ++u) for (UINT dpi=96; dpi<=192; dpi+=96) {
        if (dpi==192 && u>1) continue;
        const CLSID *id[] = {&CLSID_D2D1PointDiffuse,&CLSID_D2D1SpotDiffuse,&CLSID_D2D1DistantDiffuse};
        ID2D1Effect *e = effect(id[kind],(ID2D1Image *)b);
        if (!e) continue;
        if (kind==0) { F(0,5,6,7); F(2,3); F(4,unit[u][0],unit[u][1]); }
        if (kind==1) { F(0,5,6,12); F(1,9,8,0); F(2,2); F(3,60); F(5,3); F(7,unit[u][0],unit[u][1]); }
        if (kind==2) { F(0,40); F(1,50); F(3,3); F(5,unit[u][0],unit[u][1]); }
        snprintf(key,sizeof key,"light/%u/%u/%u",kind,u,dpi);
        CALL(rt,SetDpi,dpi,dpi);
        whole(e,24,24);
        CALL(rt,SetDpi,96,96);
        DROP(e);
    }
    DROP(b);
}

static void kernel(void) {
    static const float k[] = {1,2,0,-1,3,1,0,-2,1,1,2,1,-1,0,1,2,1,0,3,-1,1,2,0,1,1};
    static const struct { UINT x, y; float dx, dy, divisor, bias; UINT alpha, border, clamp; float unit; } ask[] = {
        {3,3,0,0,1,0,0,0,0,1},{2,2,0,0,4,0,0,0,0,1},{4,4,0,0,12,0,0,0,0,1},{2,3,0,0,5,0,0,0,0,1},{1,4,0,0,2,0,0,0,0,1},{5,5,0,0,18,0,0,0,0,1},
        {3,3,1,0,8,0,0,0,0,1},{3,3,0,-1,8,0,0,0,0,1},{3,3,2,2,8,0,0,0,0,1},{3,3,.5f,0,8,0,0,0,0,1},{4,4,1,1,12,0,0,0,0,1},
        {3,3,0,0,8,0,1,0,0,1},{3,3,0,0,8,.25f,0,0,0,1},{3,3,0,0,8,.25f,1,0,0,1},{3,3,0,0,2,0,0,0,1,1},{3,3,0,0,2,-.5f,1,0,1,1},
        {3,3,0,0,8,0,0,1,0,1},{4,4,0,0,12,0,0,1,0,1},{3,3,0,0,8,0,0,0,0,2},{4,4,1,0,12,.1f,1,1,1,1},{3,3,0,0,0,0,0,0,0,1}};
    ID2D1Bitmap1 *b = hill();
    canvas(28,28);
    // 不设任何属性：恒等核
    for (UINT dpi=96; dpi<=192; dpi+=96) {
        ID2D1Effect *e = effect(&CLSID_D2D1ConvolveMatrix,(ID2D1Image *)b);
        if (!e) continue;
        snprintf(key,sizeof key,"identity/%u",dpi);
        CALL(rt,SetDpi,dpi,dpi);
        whole(e,28,28);
        CALL(rt,SetDpi,96,96);
        DROP(e);
    }
    for (UINT i=0; i<ARRAYSIZE(ask); ++i) {
        ID2D1Effect *e = effect(&CLSID_D2D1ConvolveMatrix,(ID2D1Image *)b);
        if (!e) continue;
        F(0,ask[i].unit,ask[i].unit);
        U(2,ask[i].x);
        U(3,ask[i].y);
        HRESULT hr = CALL(e,SetValue,4,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)k,ask[i].x*ask[i].y*4);
        printf("kernel/%u/set\t%08lx\n",i,hr);
        F(5,ask[i].divisor);
        F(6,ask[i].bias);
        F(7,ask[i].dx,ask[i].dy);
        U(8,ask[i].alpha);
        U(9,ask[i].border);
        U(10,ask[i].clamp);
        snprintf(key,sizeof key,"kernel/%u",i);
        whole(e,28,28);
        DROP(e);
    }
    DROP(b);
}

static void noise(void) {
    canvas(24,24);
    for (UINT i=0; i<4; ++i) for (UINT dpi=96; dpi<=192; dpi+=96) {
        ID2D1Effect *e = effect(&CLSID_D2D1Turbulence,NULL);
        if (!e) continue;
        F(0,i==3 ? 3 : 0,i==3 ? 5 : 0);
        F(1,10,8);
        F(2,.1f,.07f);
        U(3,1+i%2);
        U(5,i/2);
        snprintf(key,sizeof key,"noise/%u/%u",i,dpi);
        CALL(rt,SetDpi,dpi,dpi);
        whole(e,24,24);
        CALL(rt,SetDpi,96,96);
        DROP(e);
    }
}

// 追问：格长除不尽时外框怎么取整，缩放方式管不管用；偏移量的正负和保留透明度、夹边怎么配
static void grid(void) {
    static const float unit[] = {1.5f,1.2f,2.5f,3,5,.7f,20};
    ID2D1Bitmap1 *b = hill();
    canvas(48,48);
    for (UINT u=0; u<ARRAYSIZE(unit); ++u) for (UINT kind=0; kind<2; ++kind) for (UINT mode=0; mode<6; ++mode) {
        if (mode!=1 && u!=0 && u!=4) continue;
        ID2D1Effect *e = effect(kind ? &CLSID_D2D1ConvolveMatrix : &CLSID_D2D1DistantDiffuse,(ID2D1Image *)b);
        if (!e) continue;
        if (kind) {
            static const float k[] = {0,1,0,1,2,1,0,0,0};
            F(0,unit[u],unit[u]); U(1,mode); F(5,5);
            CALL(e,SetValue,4,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)k,36);
            if (mode==1) F(7,1,0);
        } else { F(0,40); F(1,50); F(3,3); F(5,unit[u],unit[u]); U(6,mode); }
        snprintf(key,sizeof key,"grid/%u/%u/%u",u,kind,mode);
        whole(e,mode==1 ? 48 : 28,mode==1 ? 48 : 12);
        DROP(e);
    }
    DROP(b);
}

static void bias(void) {
    static const float k[] = {1,2,0,-1,3,1,0,-2,1};
    static const float by[] = {.25f,-.25f,.5f,-.5f,.1f};
    ID2D1Bitmap1 *b = hill();
    canvas(24,24);
    for (UINT i=0; i<ARRAYSIZE(by); ++i) for (UINT flags=0; flags<8; ++flags) {
        ID2D1Effect *e = effect(&CLSID_D2D1ConvolveMatrix,(ID2D1Image *)b);
        if (!e) continue;
        CALL(e,SetValue,4,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)k,36);
        F(5,6);
        F(6,by[i]);
        U(8,flags&1);
        U(9,flags>>1&1);
        U(10,flags>>2);
        snprintf(key,sizeof key,"bias/%u/%u",i,flags);
        whole(e,24,9);
        DROP(e);
    }
    DROP(b);
}

int main(int argc, char **argv) {
    static const struct { const char *name; void (*run)(void); } groups[] = {{"light",light},{"kernel",kernel},{"noise",noise},{"grid",grid},{"bias",bias}};
    if (start()) for (UINT i=0; i<ARRAYSIZE(groups); ++i)
        if (argc<2 || !strcmp(argv[1],groups[i].name)) groups[i].run();
    DROP(target);
    DROP(cpu);
    return finish();
}
