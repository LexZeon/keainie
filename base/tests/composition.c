/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 照 tools/nt-answers/dcomp.c 的调用和 composition-probe.h 的取点次序。
 * 仅测试时用纯色格子代替纹理。输出一套坐标，由脚本分别对屏幕、打印两份答案。 */
#include "scene.h"
#include <math.h>
#include <float.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "第 %d 行失败：%s\n", __LINE__, #x); exit(1); } } while (0)
struct tile { unsigned int pixel[64][64]; };
static atomic_int images;

void image_destroy(struct image *image)
{
    scene_lock(); /* 回收时允许重入。 */
    scene_unlock();
    free(image->data);
    free(image);
    --images;
}

/* 输入口的句柄在这里只是个数，记下关了几回。 */
static int closed;
void sink_close(void *handle) { CHECK(handle); ++closed; }
/* 接起来的两头归 joint.c 管，这里一个也没有。 */
void joint_drop(struct joint *joint) { CHECK(!joint); }

static struct image *texture(unsigned int color)
{
    struct image *image = calloc(1, sizeof(*image));
    struct tile *t = malloc(sizeof(*t));
    CHECK(t && image);
    *image = (struct image){.refs=1,.width=64,.height=64,.data=t};
    for (int y=0; y<64; ++y) for (int x=0; x<64; ++x) t->pixel[y][x] = color;
    ++images;
    return image;
}

static int inside(const float *c, float x, float y)
{
    if (x<c[0] || x>=c[2] || y<c[1] || y>=c[3]) return 0;
    if (x<c[0]+c[4] && y<c[1]+c[5] && c[4]>0 && c[5]>0)
    {
        x = (x-c[0])/c[4]-1;
        y = (y-c[1])/c[5]-1;
        return x*x+y*y <= 1;
    }
    return 1;
}

static unsigned int pixel(const struct drawing *d, float x, float y)
{
    unsigned int rgb=0;
    for (unsigned int i=0; i<d->count; ++i)
    {
        const struct paint *c = &d->commands[i];
        const float *m = c->matrix;
        if (!c->image && !c->fill.solid) continue;
        float det=m[0]*m[3]-m[1]*m[2];
        if (!det) continue;
        float a=((x-m[4])*m[3]-(y-m[5])*m[2])/det;
        float b=((y-m[5])*m[0]-(x-m[4])*m[1])/det;
        if (c->clipped && !inside(c->clip,a,b)) continue;
        if (c->fill.width && !(a>=0 && b>=0 && a<c->fill.width && b<c->fill.height)) continue;
        unsigned int src=c->fill.argb, result=0;
        float opacity=c->opacity;
        if (c->fill.solid) opacity*=(src>>24)/255.f;
        else
        {
            struct tile *t=c->image->data;
            if (c->fill.width)
            {
                float bounds[4];
                CHECK(scene_bitmap_rect(&c->fill,c->image->width,c->image->height,bounds));
                a=(a-bounds[0])*64/(bounds[2]-bounds[0]);
                b=(b-bounds[1])*64/(bounds[3]-bounds[1]);
            }
            if (!(a>=0 && b>=0 && a<64 && b<64)) continue;
            src=t->pixel[(int)b][(int)a];
        }
        for (int k=0; k<24; k+=8)
            result |= (unsigned int)roundf(((src>>k)&255)*opacity+((rgb>>k)&255)*(1-opacity))<<k;
        rgb=result;
    }
    return rgb;
}

static void frame(struct node *root, const char *name, double t)
{
    const int xy[]={1,9,15,17,24,35,48,60,70,79,92};
    struct plan *p=scene_snapshot(root, 100);
    scene_unlock();
    struct drawing *d=scene_evaluate(p, 100+t);
    CHECK(d && d->animated == (t>0 && t<3));
    puts(name);
    for (int y=0;y<11;y+=2)
    {
        printf("y%d",xy[y]);
        for (int x=0;x<11;x++) printf(" %06x",pixel(d,xy[x],xy[y]));
        puts("");
    }
    free(d);
    scene_lock();
    plan_drop(p);
}

/* wincomp 的 tree、clip 和 surface。故意先改写画刷，再取旧快照。 */
static void wincomp(void)
{
    float rect[4];
    struct fill f={.width=80,.height=40,.x=.5f,.y=.5f,.stretch=2};
    CHECK(scene_bitmap_rect(&f,64,64,rect) && rect[0]==20 && rect[2]==60);
    f.stretch=3;
    CHECK(scene_bitmap_rect(&f,64,64,rect) && rect[1]==-20 && rect[3]==60);
    f.stretch=1;
    CHECK(scene_bitmap_rect(&f,64,64,rect) && rect[2]==80 && rect[3]==40);
    f.stretch=0;
    CHECK(scene_bitmap_rect(&f,64,64,rect) && rect[0]==8 && rect[1]==-12);
    CHECK(!scene_bitmap_rect(&f,0,64,rect));
    f.x=NAN;
    CHECK(!scene_bitmap_rect(&f,64,64,rect));
    scene_lock();
    struct node *root=node_new(VISUAL), *v=node_new(VISUAL), *color=node_new(SOLID);
    CHECK(root && v && color && node_insert(root,v,0,NULL));
    v->values.f[0]=v->values.f[1]=8;
    v->fill.width=v->fill.height=64;
    v->content=color;
    color->fill.argb=0xffff0000;
    puts("== wincomp.tree");
    frame(root,"red",0);
    struct plan *old=scene_snapshot(root,1);
    CHECK(old);
    puts("== wincomp.clip");
    frame(root,"red",0);
    v->clip=node_new(INSET);
    CHECK(v->clip);
    v->clip->values.f[0]=16;
    frame(root,"clip",0);
    node_set(&v->clip,NULL);
    puts("== wincomp.surface");
    frame(root,"red",0);
    color->fill.argb=0xff00ff00;
    node_drop(color);
    struct node *brush=v->content=node_new(BITMAP_BRUSH);
    CHECK(brush && (brush->content=node_new(SWAP)));
    brush->fill=(struct fill){.stretch=2,.x=.5f,.y=.5f};
    brush->content->image=texture(0x0000ff);
    brush->content->image->swap=1;
    frame(root,"chain",0);
    node_drop(v);
    node_drop(root);
    scene_unlock();
    struct drawing *d=scene_evaluate(old,2);
    CHECK(d && !d->animated && pixel(d,17,24)==0xff0000);
    free(d);
    scene_lock();
    plan_drop(old);
    scene_unlock();
}

static struct node *group(enum kind kind, struct node *first, struct node *second)
{
    struct node *g=node_new(kind);
    CHECK(g && (g->elements=calloc(2,sizeof(*g->elements))));
    g->count=2;
    g->elements[0]=first;
    g->elements[1]=second;
    return g;
}

/* comprt 的 window 段：大小和位置跟着上一级走，窗口变大不用重新提交；内缩裁剪照这时的大小算。
 * 效果画刷的来源跟在后面，没给来源的那个是空的。 */
static void relative(void)
{
    scene_lock();
    struct node *root=node_new(VISUAL), *v=node_new(VISUAL), *color=node_new(SOLID), *mix=node_new(MIX);
    CHECK(root && v && color && mix && node_insert(root,v,0,NULL));
    root->extent=(struct extent){.size={1,1}};
    v->extent=(struct extent){.size={.5f,0},.offset={.25f,0}};
    v->fill.width=10; v->fill.height=60;
    v->content=color; color->fill.argb=0xffff0000;
    CHECK((v->clip=node_new(INSET)));
    v->clip->values.f[2]=20;
    struct plan *p=scene_snapshot(root,1);
    CHECK(p);
    for (p->width=200, p->height=100; p->width<=400; p->width+=200)
    {
        struct drawing *d=scene_evaluate(p,1);
        CHECK(d);
        const struct paint *c=&d->commands[1];
        CHECK(c->fill.width==p->width/2+10 && c->fill.height==60 && c->matrix[4]==p->width/4);
        CHECK(c->clipped && c->clip[2]==p->width/2-10 && c->clip[3]==60);
        free(d);
    }
    plan_drop(p);
    CHECK((mix->elements=calloc(2,sizeof(*mix->elements))));
    mix->count=2; mix->elements[1]=color; ++color->refs;
    node_set(&v->content,mix);
    CHECK((p=scene_snapshot(root,1)));
    p->width=200; p->height=100;
    struct drawing *d=scene_evaluate(p,1);
    CHECK(d && d->count==6 && d->commands[1].fill.effect && d->commands[2].input && !d->commands[2].fill.solid);
    CHECK(d->commands[3].input && d->commands[3].fill.solid && d->commands[4].leave);
    free(d);
    plan_drop(p);
    node_drop(mix); node_drop(v); node_drop(root);
    scene_unlock();
}

static void sample_cases(void)
{
    struct node *root=node_new(VISUAL), *a=node_new(VISUAL), *b=node_new(VISUAL), *parent=node_new(VISUAL);
    struct node *s=node_new(SURFACE), *sc=node_new(SWAP);
    scene_lock();
    CHECK(node_insert(root,a,0,NULL));
    CHECK(!node_insert(a,root,1,NULL) && !node_insert(a,a,0,NULL));
    a->values.f[0]=a->values.f[1]=8;
    b->values.f[0]=b->values.f[1]=24;
    a->content=s;
    for (int mode=0; mode<2; ++mode)
    {
        puts(mode ? "== virtual" : "== surface");
        s->kind=mode ? VIRTUAL_SURFACE : SURFACE;
        image_drop(s->image);
        s->image=texture(0xff0000);
        frame(root,"first",0);
        struct tile *t=s->image->data;
        for (int y=8; y<32; ++y) for (int x=8;x<32;++x) t->pixel[y][x]=0x00ff00;
        frame(root,"partial",0);
        struct copy_area area;
        CHECK(scene_scroll(64,64,&(struct box){8,8,32,32},NULL,8,8,&area));
        struct tile before=*t;
        for (int y=0; y<area.src.bottom-area.src.top; ++y)
            for (int x=0;x<area.src.right-area.src.left;++x)
                t->pixel[area.y+y][area.x+x]=before.pixel[area.src.top+y][area.src.left+x];
        frame(root,"scroll",0);
    }
    image_drop(s->image);
    s->image=texture(0xff0000);
    sc->image=texture(0x0000ff);
    sc->image->swap=1;
    b->content=sc;
    puts("== tree");
    frame(root,"first",0);
    CHECK(node_insert(root,b,1,NULL));
    frame(root,"above-null",0);
    CHECK(!node_insert(parent,b,0,NULL) && !node_remove(parent,b));
    CHECK(node_remove(root,b) && node_insert(root,b,0,NULL));
    frame(root,"below-null",0);
    CHECK(node_remove(root,b) && node_insert(root,b,1,a));
    frame(root,"above-a",0);
    CHECK(node_remove(root,b) && node_insert(root,b,0,a));
    frame(root,"below-a",0);
    CHECK(node_remove(root,b) && !node_remove(root,b));
    CHECK(node_insert(parent,b,1,NULL) && node_insert(root,parent,1,a));
    frame(root,"reparent",0);
    CHECK(node_remove(root,parent));
    puts("== swap");
    node_set(&a->content,sc);
    frame(root,"first",0);
    node_set(&a->content,NULL);
    a->content=node_new(SURFACE);
    a->content->image=texture(0xff0000);
    puts("== transform");
    a->transform=node_new(MATRIX);
    float m[]={1,0,0,1,2,3};
    CHECK(node_matrix(a->transform,m,6));
    a->clip=node_new(CLIP);
    memcpy(a->clip->values.f,(float[]){1,1,60,60},4*sizeof(float));
    frame(root,"matrix-rect",0);
    node_drop(a->transform);
    a->transform=group(GROUP,node_new(TRANSLATE),node_new(SCALE));
    a->transform->elements[0]->values.f[0]=4;
    a->transform->elements[1]->values.f[1]=.8f;
    frame(root,"group2",0);
    a->effect=node_new(EFFECT);
    a->effect->transform=group(GROUP3,node_new(TRANSLATE3),node_new(SCALE3));
    a->effect->transform->elements[0]->values.f[2]=4;
    a->effect->transform->elements[1]->values.f[0]=.75f;
    a->effect->values.f[0]=.5f;
    frame(root,"group3-opacity",0);
    memcpy(a->clip->values.f,(float[]){2,2,56,56,16,16},6*sizeof(float));
    frame(root,"first",0);
    node_set(&a->effect,NULL);
    node_set(&a->transform,NULL);
    node_set(&a->clip,NULL);
    puts("== animation");
    struct node *anim=node_new(MOTION);
    CHECK(curve_append(anim,(struct segment){CUBIC,0,0,{0,16}}));
    CHECK(!curve_append(anim,(struct segment){CUBIC,-1,0,{1}}));
    CHECK(curve_append(anim,(struct segment){SINE,1,0,{16,4,1,0}}));
    CHECK(curve_append(anim,(struct segment){REPEAT,2,1,{0}}));
    CHECK(curve_append(anim,(struct segment){END_VALUE,3,0,{16}}));
    CHECK(!curve_append(anim,(struct segment){CUBIC,4,0,{0}}));
    CHECK(node_number(a,0,0,anim->curve));
    node_drop(anim);
    frame(root,"first",.08);
    frame(root,"end",3.18);
    node_drop(parent); node_drop(b); node_drop(a); node_drop(root);
    scene_unlock();
    CHECK(!images);
}

/* Commit 后改表面、拆树、释放动画，读者仍看见原来的内容和时钟。
 * 照 animation 题，检查段内的值、重复段、End 和同一条曲线的再次提交。 */
static void retained_frame(void)
{
    scene_lock();
    struct node *v=node_new(VISUAL), *s=node_new(SURFACE), *a=node_new(MOTION);
    CHECK(v && s && a);
    s->image=texture(0xff0000);
    node_set(&v->content,s);
    CHECK(curve_append(a,(struct segment){CUBIC,0,0,{0,16}}));
    CHECK(curve_append(a,(struct segment){SINE,1,0,{16,4,1,0}}));
    CHECK(curve_append(a,(struct segment){REPEAT,2,1,{0}}));
    CHECK(curve_append(a,(struct segment){END_VALUE,3,0,{16}}));
    CHECK(node_number(v,0,0,a->curve));
    struct plan *red=scene_snapshot(v,10);
    CHECK(red);
    image_drop(s->image);
    s->image=texture(0x00ff00);
    struct plan *green=scene_snapshot(v,11);
    CHECK(green);
    node_drop(a);
    node_drop(s);
    node_drop(v);
    scene_unlock();
    CHECK(images==2);
    double at[]={10.5,11.25,12.25,13.5};
    float offset[]={8,20,20,16};
    for (unsigned int i=0;i<4;i++)
    {
        struct drawing *old=scene_evaluate(red,at[i]), *now=scene_evaluate(green,at[i]);
        CHECK(old && now && old->animated==(i!=3) && now->animated==old->animated);
        CHECK(old->commands[0].matrix[4]==offset[i] && now->commands[0].matrix[4]==offset[i]);
        CHECK(pixel(old,24,24)==0xff0000 && pixel(now,24,24)==0x00ff00);
        free(old);
        free(now);
    }
    scene_lock();
    plan_drop(red);
    plan_drop(green);
    scene_unlock();
    CHECK(!images);
}

/* 浮点数本身有限也可能在矩阵相乘时溢出。拒绝整份绘制单，下一次提交仍能用。 */
static void invalid_transform(void)
{
    scene_lock();
    struct node *parent=node_new(VISUAL), *child=node_new(VISUAL);
    CHECK(parent && child && node_insert(parent,child,0,NULL));
    parent->transform=node_new(MATRIX);
    child->transform=node_new(MATRIX);
    float m[]={FLT_MAX,0,0,1,0,0};
    CHECK(node_matrix(parent->transform,m,6) && node_matrix(child->transform,m,6));
    m[3]=NAN;
    CHECK(!node_matrix(parent->transform,m,6) && parent->transform->values.f[3]==1);
    struct plan *bad=scene_snapshot(parent,1);
    node_set(&child->transform,NULL);
    node_set(&parent->transform,NULL);
    struct plan *good=scene_snapshot(parent,2);
    node_drop(parent);
    node_drop(child);
    scene_unlock();
    CHECK(bad && good && !scene_evaluate(bad,1) && !scene_evaluate(good,NAN));
    struct drawing *d=scene_evaluate(good,2);
    CHECK(d && !d->animated && d->count==4);
    free(d);
    scene_lock();
    plan_drop(bad);
    plan_drop(good);
    scene_unlock();
}

static struct node *shared;
static struct plan *published;
static void *writer(void *arg)
{
    for (int i=0;i<2000;i++)
    {
        scene_lock();
        float x=(float)(uintptr_t)arg+i;
        CHECK(node_number(shared,0,x,NULL));
        struct plan *old=published, *p=scene_snapshot(shared,1);
        CHECK(p);
        published=p;
        ++p->refs;
        plan_drop(old);
        scene_unlock();
        struct drawing *d=scene_evaluate(p,1);
        CHECK(d && d->commands[0].matrix[4]==x);
        free(d);
        scene_lock();
        plan_drop(p);
        scene_unlock();
    }
    return NULL;
}

/* Learn：3D transform effect。子节点的深度先经过父投影，绕 X、Y 轴和
 * 四元数旋转都应保留深度，不能提前压扁成 3×2。 */
static void projection(void)
{
    struct node *root=node_new(VISUAL), *child=node_new(VISUAL);
    struct plan *p;
    struct drawing *d;
    float x,y;
    CHECK(root && child);
    root->transform=node_new(MATRIX3);
    child->transform=node_new(ROTATE3);
    CHECK(root->transform && child->transform && node_insert(root,child,1,NULL));
    root->transform->values.f[11]=.125f;
    child->values.f[2]=8;
    for (int k=0;k<3;++k)
    {
        float *v=child->transform->values.f;
        v[0]=90; v[1]=k==0; v[2]=k==1; v[3]=0;
        if (k==2)
        {
            child->transform->kind=ORIENT;
            v[0]=v[1]=0; v[2]=v[3]=.70710678f;
        }
        CHECK((p=scene_snapshot(root,1)) && (d=scene_evaluate(p,2)));
        const struct paint *item=&d->commands[1];
        CHECK(item->perspective && item->world[14]==8);
        CHECK(scene_project(item->world,4,8,&x,&y));
        if (!k) CHECK(fabsf(x-4.f/3)<.001 && fabsf(y)<.001);
        if (k==1) CHECK(fabsf(x)<.001 && fabsf(y-8.f/1.5f)<.001);
        if (k==2) CHECK(fabsf(x+4)<.001 && fabsf(y-2)<.001);
        if (k==1) CHECK(!scene_project(item->world,32,0,&x,&y));
        free(d);
        plan_drop(p);
    }
    node_drop(child);
    node_drop(root);
    fprintf(stderr,"projection=x,y,quaternion,depth,w\n");
}

/* 画出来的哪一块归哪个输入口，照 twenty/inputsink.cpp 的答案：跟着上一级，变换、裁剪都算，没画的、不透明度 0 的不算，
 * 没挂的盖在上面会挡住。 */
static void place(struct node *v, const float *m)
{
    struct node *t=node_new(MATRIX);
    CHECK(t && node_matrix(t,m,6));
    node_set(&v->transform,t);
    node_drop(t);
}

static struct node *block(struct node *parent, float x, float y, float w, float h, int sink)
{
    struct node *v=node_new(VISUAL);
    CHECK(v && node_insert(parent,v,0,NULL));
    place(v,(float[]){1,0,0,1,x,y});
    if (w>0) { CHECK((v->content=node_new(SOLID))); v->content->fill.argb=0xffffffff; v->fill.width=w; v->fill.height=h; }
    if (sink) CHECK((v->sink=sink_new((void *)(uintptr_t)sink)));
    node_drop(v);
    return v;
}

static unsigned int hits(struct node *root, struct hit *out)
{
    struct plan *p=scene_snapshot(root,1);
    CHECK(p);
    p->width=p->height=400;
    struct drawing *d=scene_evaluate(p,1);
    CHECK(d);
    unsigned int n=scene_hits(d,out);
    free(d);
    plan_drop(p);
    return n;
}

static int at(const struct hit *h, int sink, int left, int top, int right, int bottom)
{
    return h->sink==(unsigned int)sink && h->box.left==left && h->box.top==top && h->box.right==right && h->box.bottom==bottom;
}

static void sinks(void)
{
    static struct hit h[SCENE_HITS];
    int before=closed;
    scene_lock();
    struct node *root=node_new(VISUAL);
    CHECK(root && !hits(root,h));
    struct node *plain=block(root,0,0,50,50,0);
    CHECK(!hits(root,h)); /* 一个输入口都没有，一块也不记 */
    struct node *a=block(root,10,20,100,80,1);
    /* 垫在底下、没挂的那块不用记 */
    CHECK(hits(root,h)==1 && at(h,1,10,20,110,100) && h[0].world[12]==10 && h[0].world[13]==20);
    /* 孩子跟着上一级：套在里面的并掉，探出去的另算一块，坐标还是挂着的那一级的 */
    struct node *kid=block(a,5,5,20,20,0);
    CHECK(hits(root,h)==1);
    place(kid,(float[]){1,0,0,1,90,0});
    CHECK(hits(root,h)==2 && at(h+1,1,100,20,120,40) && h[1].world[12]==10);
    /* 孩子自己挂了就归自己的 */
    CHECK((kid->sink=sink_new((void *)2)));
    CHECK(hits(root,h)==2 && at(h+1,2,100,20,120,40) && h[1].world[12]==100);
    /* 裁剪、放大都算；像素的中心在里面才算 */
    CHECK((a->clip=node_new(INSET)));
    a->clip->values.f[0]=30;
    CHECK(hits(root,h)==2 && at(h,1,40,20,110,100));
    node_set(&a->clip,NULL);
    place(a,(float[]){2,0,0,2,10.4f,20.6f});
    CHECK(hits(root,h)==2 && at(h,1,10,21,210,181) && at(h+1,2,190,21,230,61));
    place(a,(float[]){1,0,0,1,10,20});
    /* 盖在上面、没挂的会挡住，离得远的不记 */
    struct node *cover=block(root,30,30,10,10,0), *far=block(root,300,300,10,10,0);
    CHECK(hits(root,h)==3 && at(h+2,0,30,30,40,40));
    /* 挡在中间的隔开了，同一家的就不能并 */
    struct node *again=block(root,0,0,200,200,0);
    CHECK((again->sink=sink_new((void *)1)));
    CHECK(hits(root,h)==4 && at(h+3,1,0,0,200,200));
    CHECK(node_remove(root,again));
    /* 什么都没画的、藏起来的不算 */
    cover->hidden=1;
    CHECK(hits(root,h)==2);
    node_set(&a->content,NULL);
    CHECK(hits(root,h)==1 && at(h,2,100,20,120,40));
    CHECK(node_remove(root,plain) && node_remove(root,cover) && node_remove(root,far));
    CHECK(closed==before+1);
    /* 太多了记不下：后面的并进最后一块，不越界 */
    for (int i=0; i<SCENE_HITS+40; ++i) block(root,i%100*3,i/100*3,2,2,7);
    CHECK(hits(root,h)==SCENE_HITS && h[SCENE_HITS-1].sink==7 && h[SCENE_HITS-1].box.right>h[SCENE_HITS-1].box.left+2);
    node_drop(root);
    CHECK(closed==before+3+SCENE_HITS+40);
    scene_unlock();
}

int main(void)
{
    projection();
    sinks();
    sample_cases();
    wincomp();
    relative();
    retained_frame();
    invalid_transform();
    scene_lock();
    shared=node_new(VISUAL);
    shared->content=node_new(SWAP);
    shared->content->image=texture(0);
    shared->content->image->opaque=shared->content->image->swap=1;
    struct plan *p=scene_snapshot(shared,1);
    node_set(&shared->content,NULL);
    scene_unlock();
    struct drawing *d=scene_evaluate(p,2);
    CHECK(images==1 && d && scene_direct(d,64,64) && !scene_direct(d,65,64));
    d->commands[0].opacity=.5f;
    CHECK(!scene_direct(d,64,64));
    free(d);
    scene_lock();
    plan_drop(p);
    CHECK(!node_matrix(shared,(float[]){1,0,0,NAN,0,0},6));
    CHECK(!node_number(shared,0,INFINITY,NULL));
    CHECK(!scene_size(UINT_MAX,UINT_MAX) && !scene_size(0,1));
    struct copy_area out;
    CHECK(!scene_scroll(64,64,NULL,NULL,INT_MIN,INT_MAX,&out));
    struct node *chain=node_new(VISUAL);
    for (int i=1; i<=SCENE_DEPTH; ++i)
    {
        struct node *top=node_new(VISUAL);
        CHECK(node_insert(top,chain,1,NULL)==(i<SCENE_DEPTH));
        node_drop(chain);
        chain=top;
    }
    node_drop(chain);
    scene_unlock();
    CHECK(!images);
    pthread_t threads[4];
    for (uintptr_t i=0;i<4;++i) CHECK(!pthread_create(&threads[i],NULL,writer,(void *)i));
    for (int i=0;i<4;++i) CHECK(!pthread_join(threads[i],NULL));
    scene_lock();
    plan_drop(published);
    node_drop(shared);
    scene_unlock();
    fprintf(stderr,"commits=8000 images=%d\n",images);
    return 0;
}
