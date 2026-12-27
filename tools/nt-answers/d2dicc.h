// SPDX-License-Identifier: MIT
// ICC.1:2010 第 7 至 10 章。只写下面列出的固定题，最大的是三条 4096 点曲线。
#pragma once
#include <math.h>
#include <string.h>
#include <stdint.h>

enum specimen { G18, G22, P0, P1, P2, P3, P4, T256, T4096, DISPLAY, ADOBE, GRAY,
                LUT, AB, BLACK, SHORT_ICC, OFFSET_ICC, MISSING_ICC, SPECIMENS };
static const char *const labels[]={"g18","g22","p0","p1","p2","p3","p4","t256","t4096",
    "display","adobe","gray","lut","ab","black","short","offset","missing"};
struct specimen_data { unsigned char b[32768]; unsigned n, tags; };

static void be16(unsigned char *p, unsigned v) { p[0]=v>>8; p[1]=v; }
static void be32(unsigned char *p, unsigned v) { be16(p,v>>16); be16(p+2,v); }
static void fixed16(unsigned char *p, double x) { be32(p,(uint32_t)lround(x*65536)); }

static unsigned char *tag(struct specimen_data *s, const char *name, const char *type, unsigned bytes)
{
    unsigned char *entry=s->b+132+12*s->tags++, *p=s->b+s->n;
    memcpy(entry,name,4);
    be32(entry+4,s->n);
    be32(entry+8,bytes);
    memcpy(p,type,4);
    s->n+=(bytes+3)&~3u;
    return p;
}

static void xyz(struct specimen_data *s, const char *name, double x, double y, double z)
{
    unsigned char *p=tag(s,name,"XYZ ",20);
    fixed16(p+8,x); fixed16(p+12,y); fixed16(p+16,z);
}

static void trc(struct specimen_data *s, const char *name, enum specimen k)
{
    unsigned char *p;
    if ((k>=P0 && k<=P4) || k==DISPLAY) {
        static const unsigned lengths[]={1,3,4,5,7};
        unsigned f=k==DISPLAY?4:k-P0;
        double a[]={2.4,1/1.055,.055/1.055,1/12.92,.04045,0,0};
        if (f<3) { a[0]=2.2; a[1]=1.1; a[2]=-.1; a[3]=.012; }
        if (f==4 && k!=DISPLAY) { a[5]=.005; a[6]=.005; }
        p=tag(s,name,"para",12+4*lengths[f]);
        be16(p+8,f);
        for (unsigned i=0;i<lengths[f];i++) fixed16(p+12+4*i,a[i]);
    } else {
        unsigned n=k==T256?256:k==T4096?4096:1;
        p=tag(s,name,"curv",12+2*n);
        be32(p+8,n);
        if (n==1) be16(p+12,k==G18?461:563);
        else for (unsigned i=0;i<n;i++) be16(p+12+2*i,lround(pow((double)i/(n-1),2.2)*65535));
    }
}

// lut16Type。XYZ PCS 的 1.0 编成 0x8000。蓝轴最快，正向交换红蓝，反向换回来。
static void cube(struct specimen_data *s, int reverse)
{
    unsigned char *p=tag(s,reverse?"B2A0":"A2B0","mft2",52+24+27*6);
    p[8]=p[9]=p[10]=3;
    for (unsigned i=0;i<3;i++) fixed16(p+12+16*i,1);
    be16(p+48,2); be16(p+50,2);
    for (unsigned i=0;i<3;i++) {
        be16(p+54+4*i,65535);
        be16(p+64+162+2+4*i,65535);
    }
    for (unsigned i=0;i<27;i++) for (unsigned c=0;c<3;c++) {
        unsigned v=(i/(c==0?1:c==1?3:9))%3;
        be16(p+64+6*i+2*c,reverse?(v?65535:0):v*16384);
    }
}

// ICC.1:2010 的 lutAToBType 和 lutBToAType。A、B 各三条线性曲线。
static void ab_cube(struct specimen_data *s, int reverse)
{
    unsigned char *p=tag(s,reverse?"B2A0":"A2B0",reverse?"mBA ":"mAB ",32+72+20+162);
    p[8]=p[9]=3;
    be32(p+12,32); be32(p+24,104); be32(p+28,68);
    for (unsigned i=0;i<6;i++) memcpy(p+32+i*12,"curv",4);
    p[104]=p[105]=p[106]=3;
    p[120]=2;
    for (unsigned i=0;i<27;i++) for (unsigned c=0;c<3;c++) {
        unsigned v=(i/(c==0?1:c==1?3:9))%3;
        be16(p+124+6*i+2*c,reverse?(v?65535:0):v*16384);
    }
}

static void specimen(struct specimen_data *s, enum specimen k)
{
    // CSS Color 4 的 sRGB、Display P3、A98 原色，用 Bradford 从 D65 适应到 D50，按列写。
    static const double primaries[][9]={
        {.436066,.222493,.013924,.385151,.716887,.097081,.143078,.060620,.714099},
        {.515146,.241200,-.001050,.291977,.692223,.041884,.157172,.066577,.784370},
        {.609775,.311125,.019470,.205301,.625653,.060879,.149219,.063222,.744855}};
    static const double adapt[]={1.04793,.022947,-.050192,.029628,.990434,-.017074,-.009243,.015055,.751874};
    const double *m=primaries[k==DISPLAY?1:k==ADOBE?2:0];
    int v2=k==G18 || k==ADOBE || k==BLACK;
    unsigned char *p=s->b;
    memset(s,0,sizeof *s);
    s->n=132+12*((v2?3:4)+(k==BLACK)+(k==GRAY?1:k==LUT||k==AB?2:k==MISSING_ICC?5:6));
    be32(p+8,v2?0x02100000:0x04300000);
    memcpy(p+12,k==GRAY?"mntrGRAYXYZ ":"mntrRGB XYZ ",12);
    be16(p+24,2026); be16(p+26,1); be16(p+28,1);
    memcpy(p+36,"acsp",4);
    be32(p+68,0xf6d6); be32(p+72,65536); be32(p+76,0xd32d);
    if (v2) {
        p=tag(s,"desc","desc",96);
        be32(p+8,6); memcpy(p+12,"probe",5);
        memcpy(tag(s,"cprt","text",12)+8,"CC0",3);
    } else {
        for (unsigned i=0;i<2;i++) {
            p=tag(s,i?"cprt":"desc","mluc",38);
            be32(p+8,1); be32(p+12,12); memcpy(p+16,"enUS",4);
            be32(p+20,10); be32(p+24,28);
            for (unsigned j=0;j<5;j++) p[29+j*2]="probe"[j];
        }
        p=tag(s,"chad","sf32",44);
        for (unsigned i=0;i<9;i++) fixed16(p+8+4*i,adapt[i]);
    }
    if (v2) xyz(s,"wtpt",.95047,1,1.08883);
    else xyz(s,"wtpt",.9642,1,.8249);
    if (k==BLACK) xyz(s,"bkpt",.019284,.02,.016498);
    if (k==LUT) { cube(s,0); cube(s,1); }
    else if (k==AB) { ab_cube(s,0); ab_cube(s,1); }
    else if (k==GRAY) trc(s,"kTRC",k);
    else {
        xyz(s,"rXYZ",m[0],m[1],m[2]);
        xyz(s,"gXYZ",m[3],m[4],m[5]);
        xyz(s,"bXYZ",m[6],m[7],m[8]);
        trc(s,"rTRC",k); trc(s,"gTRC",k);
        if (k!=MISSING_ICC) trc(s,"bTRC",k);
    }
    be32(s->b,s->n); be32(s->b+128,s->tags);
    if (k==SHORT_ICC) s->n-=7;
    if (k==OFFSET_ICC) be32(s->b+136,0xfffffff0);
}
