// SPDX-License-Identifier: LGPL-2.1-or-later
// ICC.1:2010。直接编入补丁的解析器，用恰好这么长的堆块检查末尾读取。
#include <stdio.h>
#include <stdlib.h>
#include "d2dicc.h"
#include "effect_icc.h"

static float rows[CM_WIDTH*8];
static int test(const unsigned char *b, unsigned n, int full)
{
    struct cm_profile p;
    for (int r=0;r<2;r++) {
        if (!cm_parse(&p,b,n,1,r)) return 0;
        for (unsigned i=0;i<3;i++) {
            double y=cm_lookup(&p.trc[i],.55,r&&!p.grid);
            if (!isfinite(y)) return 0;
        }
        if (full && !cm_rows(&p,r,rows)) return 0;
        if (p.grid) {
            float *cube=malloc(sizeof(float)*4*p.grid*p.grid*p.grid);
            if (!cube) return 0;
            cm_unpack(&p,cube);
            free(cube);
        }
    }
    return 1;
}

int main(void)
{
    struct specimen_data s;
    struct cm_profile a,b;
    unsigned total=0;
    double xy[]={.64,.33,.30,.60,.15,.06,.95047,1.08883}, red[3], rgb[3];
    float scale[3],bias[3];
    for (unsigned k=0;k<SPECIMENS;k++) {
        specimen(&s,k);
        if (test(s.b,s.n,1)!=(k<SHORT_ICC)) return 1;
        for (unsigned i=0;i<s.n;i++) {
            unsigned char *q=malloc(i?i:1);
            if (!q) return 2;
            memcpy(q,s.b,i);
            if (test(q,i,0)) return 3;
            free(q);
            q=malloc(s.n);
            if (!q) return 2;
            memcpy(q,s.b,s.n);
            q[i]^=255;
            test(q,s.n,0);
            free(q);
        }
        total+=s.n;
        printf("%s %u\n",labels[k],s.n);
    }
    printf("truncated=%u mutated=%u\n",total,total);
    specimen(&s,DISPLAY);
    if (!cm_simple(&a,xy,1,0) || !cm_parse(&b,s.b,s.n,0,1)) return 4;
    cm_pcs(&a,&b,0,0,scale,bias);
    for (unsigned i=0;i<3;i++) red[i]=a.matrix[3*i]*scale[i]+bias[i];
    for (unsigned i=0;i<3;i++) rgb[i]=cm_lookup(&b.trc[i],fmin(1,fmax(0,cm_dot(b.matrix+3*i,red))),1);
    printf("red -> P3 %.6f %.6f %.6f\n",rgb[0],rgb[1],rgb[2]);
    if (fabs(rgb[0]-.91749)>.001 || fabs(rgb[1]-.20029)>.001 || fabs(rgb[2]-.13856)>.001) return 5;
    specimen(&s,BLACK);
    if (!cm_parse(&a,s.b,s.n,0,0)) return 6;
    cm_pcs(&a,&b,0,0,scale,bias);
    if (fabs(a.black[1]*scale[1]+bias[1])>1e-6 || fabs(scale[1]+bias[1]-1)>1e-6) return 7;
    // ICC 的蓝轴最快。两个版本的表都要把纯红送到蓝轴的 1.0。
    for (unsigned k=LUT;k<=AB;k++) {
        float grid[27*4];
        specimen(&s,k);
        if (!cm_parse(&a,s.b,s.n,0,0) || a.grid!=3) return 8;
        cm_unpack(&a,grid);
        if (grid[8] || grid[9] || fabs(grid[10]-32768./65535)>.00001) return 9;
        if (!cm_parse(&a,s.b,s.n,0,1) || a.grid!=3) return 10;
        cm_unpack(&a,grid);
        if (grid[36]!=1 || grid[37] || grid[38]) return 11;
    }
    // 参数曲线、表、简单指数在有效的非平台段应当能反查。
    for (unsigned k=G18;k<=GRAY;k++) {
        specimen(&s,k);
        if (!cm_parse(&a,s.b,s.n,0,0)) return 12;
        for (int i=2;i<=9;i++) {
            double x=i/10., y=cm_lookup(a.trc,x,0);
            if (fabs(cm_lookup(a.trc,y,1)-x)>1e-6) return 13;
        }
    }
    puts("END");
    return 0;
}
