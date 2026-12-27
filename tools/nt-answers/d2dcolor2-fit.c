// SPDX-License-Identifier: LGPL-2.1-or-later
// d2dcolor2 的离线像素计算。标准输入只取题名，输出与原题相同的列。
// 假定设备和属性调用成功，只预测颜色转换及其 EndDraw 拒绝，不代测接口。
#include <stdio.h>
#include <stdlib.h>
#include "d2dicc.h"
#include "effect_icc.h"
typedef unsigned char BYTE;
typedef unsigned int UINT;
typedef int INT;
#include "keainie_icc.h"
#include "d2dcolor2-points.h"

static struct specimen_data sample[2];
static float rows[CM_WIDTH*16];
static struct cm_transform matrix;
static struct cm_profile profiles[2];
static unsigned space[2], dx[2], external[2], quality;
static enum cm_path path;

static int profile(unsigned r,const char *name,unsigned intent)
{
    struct cm_profile *p=profiles+r;
    struct specimen_data *s=sample+r;
    static const double xy[]={.68,.32,.265,.69,.15,.06,.95047,1.08883};
    int simple=!strncmp(name,"simple",6), dxgi=!strncmp(name,"dx",2);
    external[r]=simple || dxgi;
    dx[r]=dxgi?atoi(name+2):0;
    space[r]=!strcmp(name,"scrgb")?2:!strcmp(name,"srgb") || !strcmp(name,"unset") || !strcmp(name,"exif1");
    if (dxgi && dx[r]<2) space[r]=dx[r]+1;
    if (space[r] || external[r])
        return cm_standard(p,space[r],external[r],dx[r],simple?xy:NULL,simple?atoi(name+6):0,intent,quality,r);
    if (!strcmp(name,"exif2")) s->n=keainie_icc(s->b,KEAINIE_WIDE);
    else {
        unsigned i=0;
        if (!strcmp(name,"wic")) name="display";
        while (i<SPECIMENS && strcmp(name,labels[i])) i++;
        if (i==SPECIMENS) return 0;
        specimen(s,i);
    }
    return cm_parse(p,s->b,s->n,intent,r);
}

// 和 cm_shader 对照。标准公式、ST 2084 与窄范围在矩阵外面。
static double encode(double v,unsigned gamma)
{
    if (gamma==1) return v<=.0031308?12.92*v:1.055*pow(v,1/2.4)-.055;
    if (gamma==2) {
        double x=pow(fmax(0,v)*.008,2610./16384);
        return pow((3424./4096+2413./128*x)/(1+2392./128*x),2523./32);
    }
    return v;
}

// 只算会读到的八个节点，按 d2dcolor2 的近黑点把插值权重截到小数点后 8 位。
static void filtered(double *v)
{
    unsigned n=cm_size(profiles->gray,quality)-1, base[3];
    double f[3],sum[3]={0};
    if (profiles->gray) v[1]=v[2]=0;
    for (unsigned c=0;c<3;c++) {
        double u=cm_clip(v[c])*n;
        base[c]=fmin(n-1,u);
        f[c]=floor((u-base[c])*256)/256;
    }
    for (unsigned j=0;j<8;j++) {
        unsigned x[3];
        unsigned char node[4];
        double w=1;
        for (unsigned c=0;c<3;c++) {
            unsigned bit=(j>>c)&1;
            w*=bit?f[c]:1-f[c];
            x[c]=base[c]+bit;
        }
        if (!w) continue;
        cm_node(profiles,rows,&matrix,n+1,x[0],x[1],x[2],node);
        for (unsigned c=0;c<3;c++) sum[c]+=w*node[c]/255;
    }
    memcpy(v,sum,sizeof sum);
}

static void transform(double *v)
{
    if (path==CM_COPY) return;
    if (path==CM_STANDARD) {
        for (unsigned c=0;c<3;c++) {
            double x=cm_clip(v[c]);
            v[c]=space[0]==1?(x<=.04045?x/12.92:pow((x+.055)/1.055,2.4)):encode(x,1);
        }
    } else if (path==CM_CUBE) filtered(v);
    else {
        for (unsigned c=0;c<3;c++) {
            if (profiles->studio) v[c]=(255*v[c]-16)/219;
            if (profiles->gamma==1)
                v[c]=v[c]<=.04045?v[c]/12.92:pow((v[c]+.055)/1.055,2.4);
            if (profiles->gamma==2) {
                double x=pow(cm_clip(v[c]),32./2523);
                v[c]=125*pow(fmax(0,x-3424./4096)/(2413./128-2392./128*x),16384./2610);
            }
        }
        cm_convert(profiles,rows,&matrix,v);
        for (unsigned c=0;c<3;c++) {
            v[c]=encode(v[c],profiles[1].gamma);
            if (profiles[1].studio) v[c]=(219*v[c]+16)/255;
        }
    }
}

// 答案中 .1、.7 转半浮点都向零靠。
static unsigned half_bits(float x)
{
    unsigned u;
    memcpy(&u,&x,4);
    unsigned sign=(u>>16)&32768, e=(u>>23)&255;
    if (e<103) return sign;
    if (e<113) return sign|(((u&8388607)|8388608)>>(126-e));
    if (e>142) return sign|31743;
    return sign|((e-112)<<10)|((u>>13)&1023);
}

static void pixel(unsigned h,const double *v)
{
    putchar(' ');
    for (unsigned c=0;c<4;c++) {
        if (h) printf("%04x",half_bits(v[c]));
        else printf("%02x",(unsigned)nearbyint(cm_clip(v[c<3?2-c:c])*255));
    }
}

// precision 的输入和两层 ColorMatrix。逐层去预乘、相乘再预乘，中间保留 float。
static void precision(const char *key,unsigned h,unsigned n)
{
    const float bias[]={-.12499f,-.125f,-.12501f};
    printf("%s\t00000000 00000000 00000000",key);
    if (n) printf(" 00000000 00000000");
    printf(" end=00000000 map=00000000");
    for (unsigned i=0;i<16;i++) {
        float a=colors[i][3];
        double v[4]={0,0,0,a};
        if (a>0) for (unsigned c=0;c<3;c++) {
            float x=colors[i][c]*a;
            x=(x/a*1.25f+bias[c])*a;
            if (n==1) x=(x/a*.25f+.25f)*a;
            if (n==2) x=(x/a*8192-4095.5f)*a;
            v[c]=x;
        }
        pixel(h,v);
    }
    puts(" unmap=00000000");
}

int main(void)
{
    char line[2048],a[32],b[32],last[128]="",id[128];
    unsigned h,i,j,m,q;
    while (fgets(line,sizeof line,stdin)) {
        line[strcspn(line,"\t\r\n")]=0;
        if (!strcmp(line,"create/scrgb")) {
            printf("%s\t00000000 2 %u\n",line,keainie_icc(sample[0].b,KEAINIE_LINEAR));
            last[0]=0;
            continue;
        }
        if (sscanf(line,"precision/%u/%u/%u",&h,&i,&j)==3) {
            precision(line,h,j);
            continue;
        }
        if (sscanf(line,"%31[^/]/%31[^/]/%u/%u/%u/%u/%u",a,b,&h,&i,&j,&m,&q)!=7) continue;
        snprintf(id,sizeof id,"%s/%s/%u/%u/%u",a,b,i,j,q);
        if (strcmp(last,id)) {
            strcpy(last,id);
            quality=q;
            if (!profile(0,a,i) || !profile(1,b,j)) return 1;
            path=cm_choose(space[0],space[1],external[0]||external[1],i,j,q);
            if (path==CM_STAGES || path==CM_CUBE) {
                cm_matrix(profiles,profiles+1,i,j,q,&matrix);
                for (unsigned r=0;r<2;r++)
                    if (!cm_rows(profiles+r,r,rows+r*CM_WIDTH*8)) return 2;
            }
        }
        printf("%s\t00000000 00000000 00000000 00000000 00000000 00000000 00000000",line);
        if (path==CM_INVALID) { puts(" end=80070057"); continue; }
        printf(" end=00000000 map=00000000");
        for (unsigned k=0;k<16;k++) {
            double v[4];
            for (unsigned c=0;c<4;c++) v[c]=colors[k][c];
            if (m==1 && path!=CM_COPY)
                for (unsigned c=0;c<3;c++) v[c]=v[3]?(float)(v[c]*v[3])/v[3]:0;
            transform(v);
            if (m==1) for (unsigned c=0;c<3;c++) v[c]*=v[3];
            pixel(h,v);
        }
        puts(" unmap=00000000");
    }
    return 0;
}
