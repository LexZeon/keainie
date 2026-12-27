// SPDX-License-Identifier: MIT
// 按 Learn 的 ID2D1Geometry、ID2D1PathGeometry1 和第一卷的真机差异出题。
// 复用同目录第一卷的图形、接收器和打印格式，单独编这个文件即可。
#define main d2dgeom_first_main
#include "d2dgeom.c"
#undef main

static void retry_missing(void)
{
    D2D1_STROKE_STYLE_PROPERTIES desc={3,0,3,3,2,4,.5f};
    ID2D1StrokeStyle *style=NULL;
    ID2D1PathGeometry1 *path=NULL;
    HRESULT hr=ID2D1Factory_CreateStrokeStyle(factory,&desc,NULL,0,&style);
    printf("curve/5/style7\t%08lx\n",hr);
    if (style) DROP(style);
    hr=IUnknown_QueryInterface((IUnknown *)shape[15],&IID_ID2D1PathGeometry1,(void **)&path);
    printf("empty/0/path1\t%08lx\n",hr);
    if (path) DROP(path);
}

// hollow/1 四种组合：循环移动起点、反向、开口、只平移，查裁剪后各段怎么排序。
static void hollow_cases(void)
{
    P v[]={{0,0},{20,0},{20,16},{0,16}};
    D2D1_MATRIX_3X2_F move={{{1,0,0,1,2,-3}}};
    for (int i=0;i<8;i++)
    {
        S *s;
        Path *path=open_path(&s);
        int start=i&1,step=(i&2)?3:1;
        ID2D1GeometrySink_BeginFigure(s,v[start],1);
        for (int k=1;k<4;k++) ID2D1GeometrySink_AddLine(s,v[(start+k*step)%4]);
        ID2D1GeometrySink_EndFigure(s,!(i&4));
        if (FAILED(finish(s))) exit(3);
        for (int j=0;j<2;j++) for (int op=0;op<4;op++)
        {
            char name[64];
            snprintf(name,sizeof(name),"hollow%d/%d/%s",i,j,
                    ((const char *[]){"union","intersect","xor","exclude"})[op]);
            reset(1);
            report(name,ID2D1Geometry_CombineWithGeometry((G *)path,shape[4],op,j?&move:&matrix,.25f,DEST));
        }
        DROP(path);
    }
}

// arc、trans 的 2/mesh：在半格两侧平移，同一矩阵再比折线、网格和轮廓。
static void mesh_cases(void)
{
    for (int i=0;i<2;i++) for (int j=-4;j<=4;j++)
    {
        G *g=shape[i?12:8];
        float d=j/1024.f;
        D2D1_MATRIX_3X2_F m={{{1,0,0,1,d,d}}};
        char name[64];
        snprintf(name,sizeof(name),"shift%d/2/mesh",j+4+9*i);
        reset(0);
        report(name,ID2D1Geometry_Tessellate(g,&m,.01f,(ID2D1TessellationSink *)&mesh));
        snprintf(name,sizeof(name),"shift%d/2/lines",j+4+9*i);
        reset(1);
        report(name,ID2D1Geometry_Simplify(g,1,&m,.01f,DEST));
    }
}

// arc/2/mesh、ellipse/0/intersect 等格点相同而段数不同。移动一条裁剪边，
// 另改容差和虚线偏移，分别看子弧合并、三角划分和圆头怎么分段。
static void curve_cases(void)
{
    for (int i=0;i<6;i++) for (int j=0;j<3;j++)
    {
        G *g=shape[((int[]){1,2,3,7,8,12})[i]];
        float t=((float[]){.25f,.01f,2})[j];
        char name[64];
        snprintf(name,sizeof(name),"cut%d/%d/mesh",i,j?j+1:0);
        reset(0);
        report(name,ID2D1Geometry_Tessellate(g,NULL,t,(ID2D1TessellationSink *)&mesh));
        snprintf(name,sizeof(name),"cut%d/%d/outline",i,j?j+1:0);
        reset(1);
        report(name,ID2D1Geometry_Outline(g,NULL,t,DEST));
        for (int k=0;k<3;k++)
        {
            D2D1_RECT_F box={-40,-40,9.875f+.125f*k,40};
            G *clip=NULL;
            if (FAILED(ID2D1Factory_CreateRectangleGeometry(factory,&box,(ID2D1RectangleGeometry **)&clip))) exit(9);
            snprintf(name,sizeof(name),"clip%d/%d/intersect",3*i+k,j?j+1:0);
            reset(1);
            report(name,ID2D1Geometry_CombineWithGeometry(g,clip,1,NULL,t,DEST));
            DROP(clip);
            for (int n=0;n<3;n++)
            {
                int a=((int[]){2,6,8})[n];
                float dash[]={1,.5f,2,1};
                ID2D1StrokeStyle *style=NULL;
                D2D1_STROKE_STYLE_PROPERTIES desc={a%4,(a+1)%4,a%4,a%4,2,a==2?0:a-3,.375f+.125f*k};
                if (!n && k!=1) continue;
                if (FAILED(ID2D1Factory_CreateStrokeStyle(factory,&desc,a==8?dash:NULL,a==8?4:0,&style))) exit(10);
                snprintf(name,sizeof(name),"pen%d/%d/widen%d",3*i+k,j?j+1:0,a);
                reset(1);
                report(name,ID2D1Geometry_Widen(g,2,style,NULL,t,DEST));
                DROP(style);
            }
        }
    }
}

// 第一卷只问过距段首 7。增加恰好到角、跨图和超过末段的情形。
static void measure_cases(void)
{
    typedef HRESULT (WINAPI *Measure)(void *,float,UINT,const D2D1_MATRIX_3X2_F *,float,D2D1_POINT_DESCRIPTION *);
    const float dist[]={-1,0,19.999f,20,20.001f,36,72,73,1000};
    ID2D1PathGeometry1 *path=NULL;
    if (FAILED(IUnknown_QueryInterface((IUnknown *)shape[4],&IID_ID2D1PathGeometry1,(void **)&path))) exit(4);
    for (int i=0;i<3;i++) for (unsigned j=0;j<sizeof(dist)/sizeof(*dist);j++)
    {
        D2D1_POINT_DESCRIPTION d={0};
        HRESULT hr=((Measure)(*(void ***)path)[21])(path,dist[j],i,NULL,.25f,&d);
        printf("start%d/0/segment%u\t%08lx %.6g %.6g %.6g %.6g %u %u %.6g\n",i,j,hr,
                d.point.x,d.point.y,d.unitTangentVector.x,d.unitTangentVector.y,
                d.endSegment,d.endFigure,d.lengthToEndSegment);
    }
    DROP(path);
}

// zero-group 和 zero 的退化情形：只改孤点高度，交换组序，再改变虚线偏移。
static void collapsed_cases(void)
{
    for (int i=0;i<6;i++)
    {
        float y=((float[]){0,1.9f,2,3,3.6f,5})[i];
        D2D1_RECT_F r={2,y,2,y};
        G *p=NULL;
        char name[64];
        if (FAILED(ID2D1Factory_CreateRectangleGeometry(factory,&r,(ID2D1RectangleGeometry **)&p))) exit(5);
        for (int j=0;j<2;j++)
        {
            G *pair[]={j?shape[14]:p,j?p:shape[14]},*group=NULL;
            if (FAILED(ID2D1Factory_CreateGeometryGroup(factory,1,pair,2,(ID2D1GeometryGroup **)&group))) exit(6);
            snprintf(name,sizeof(name),"pair%d/0/outline",2*i+j);
            reset(1);
            report(name,ID2D1Geometry_Outline(group,NULL,.25f,DEST));
            DROP(group);
        }
        for (int j=0;j<3;j++)
        {
            ID2D1StrokeStyle *style=NULL;
            D2D1_STROKE_STYLE_PROPERTIES desc={0,1,0,0,2,1,i*.5f};
            D2D1_MATRIX_3X2_F m={{{1,0,0,1,0,0}}};
            if (FAILED(ID2D1Factory_CreateStrokeStyle(factory,&desc,NULL,0,&style))) exit(7);
            snprintf(name,sizeof(name),"dash%d/0/widen4",3*i+j);
            reset(1);
            report(name,ID2D1Geometry_Widen(p,-2,style,j==0?NULL:j==1?&m:&matrix,.25f,DEST));
            DROP(style);
        }
        DROP(p);
    }
}

// rect、hole 的 relation：同形、外切、差一点相切、部分共边、内切，两边交换。
static void contact_cases(void)
{
    D2D1_RECT_F boxes[]={{0,0,20,16},{20,0,40,16},{20.001f,0,40,16},{20,16,30,30},
            {0,4,10,12},{1,1,19,15},{5,4,15,12}};
    for (unsigned i=0;i<sizeof(boxes)/sizeof(*boxes);i++)
    {
        G *p=NULL;
        if (FAILED(ID2D1Factory_CreateRectangleGeometry(factory,boxes+i,(ID2D1RectangleGeometry **)&p))) exit(8);
        for (int j=0;j<4;j++)
        {
            G *q=shape[j<2?0:4];
            D2D1_GEOMETRY_RELATION rel=0;
            HRESULT hr=ID2D1Geometry_CompareWithGeometry((j&1?p:q),(j&1?q:p),NULL,.25f,&rel);
            printf("contact%u/0/relation\t%08lx %u\n",4*i+j,hr,rel);
        }
        DROP(p);
    }
}

// limits 只知成功，另印矩阵作用后的边界、极小容差的回调数，不回读极端坐标。
static void numbers(void)
{
    float values[]={NAN,INFINITY,-INFINITY,FLT_MAX,FLT_MIN};
    for (int i=0;i<5;i++)
    {
        D2D1_RECT_F r={0};
        D2D1_MATRIX_3X2_F m=matrix;
        HRESULT hr;
        m._11=values[i];
        hr=ID2D1Geometry_GetBounds(shape[1],&m,&r);
        printf("number%d/0/bounds\t%08lx %.9g %.9g %.9g %.9g\n",i,hr,r.left,r.top,r.right,r.bottom);
    }
    reset(0);
    {
        HRESULT hr=ID2D1Geometry_Simplify(shape[7],1,NULL,FLT_MIN,DEST);
        printf("tiny/0/count\t%08lx %u\n",hr,count);
    }
}

int main(void)
{
    SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX);
    if (!prepare()) return 1;
    retry_missing();
    hollow_cases();
    mesh_cases();
    curve_cases();
    measure_cases();
    collapsed_cases();
    contact_cases();
    numbers();
    for (int i=0;i<20;i++) DROP(shape[i]);
    DROP(factory);
    puts("END");
    return 0;
}
