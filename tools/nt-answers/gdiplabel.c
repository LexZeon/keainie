/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::DrawString、Metafile::PlayRecord 和 [MS-EMFPLUS]
 * 2.2.1.9、2.2.2.44、2.3.4.14。默认问真机记录与像素，--check 加底座边界题。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef struct { float x,y,w,h; } Box;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(CreateSolidFill,DWORD,void **);
API(CreateHatchBrush,int,DWORD,DWORD,void **);
API(DeleteBrush,void *);
API(GetGenericFontFamilySansSerif,void **);
API(GetFamilyName,void *,WCHAR *,WORD);
API(DeleteFontFamily,void *);
API(CreateFont,void *,float,int,int,void **);
API(DeleteFont,void *);
API(CreateStringFormat,int,WORD,void **);
API(StringFormatGetGenericTypographic,void **);
API(CloneStringFormat,void *,void **);
API(CreatePathGradientI,const POINT *,int,int,void **);
API(SetPathGradientFocusScales,void *,float,float);
API(DeleteStringFormat,void *);
API(SetStringFormatAlign,void *,int);
API(SetStringFormatLineAlign,void *,int);
API(SetStringFormatDigitSubstitution,void *,WORD,int);
API(SetStringFormatHotkeyPrefix,void *,int);
API(SetStringFormatTabStops,void *,float,int,const float *);
API(SetStringFormatMeasurableCharacterRanges,void *,int,const int *);
API(DrawString,void *,const WCHAR *,int,void *,const Box *,void *,void *);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { COLS=5,ROWS=8,N=COLS*ROWS,W=100*COLS,H=48*ROWS,PITCH=W+3,PIXEL=2,
       OBJECT=0x4008,STRING=0x401c };
static const Rect frame={0,0,W,H};
static const float tabs[]={7,12,15};
static const int ranges[]={0,1,1,2};
static const WCHAR *const words[]={L"ABC",L"Go42",L"Cat\nDog",L"&Save",L"Wi",L"ABCDxxxx",L"X&&Y",L"12345"};
static DWORD ref[H+2][PITCH],out[H+2][PITCH];
static WCHAR family[32];
static int rollbacks,leaked;
static int check,failed,guard,cuts,accepted,errors,labels,wrong,empty;

struct label {
    DWORD fmt[22],draw[32],brush[5];
    Box r;
    const WCHAR *text;
    int n,style,hatch;
    UINT nf,nd;
};

struct page {
    void *mf;
    int manual,variant,seen,formats,play,bad;
    int font,brush,fmt,fonts;
};

static DWORD bits(float f)
{
    DWORD d;
    memcpy(&d,&f,4);
    return d;
}

/* 每行换一种串。显式长度时尾部还有字。格式的两段可变表分别空和非空。 */
static void prepare(struct label *l,int i,int v)
{
    int row=i/COLS,col=i%COLS;
    memset(l,0,sizeof(*l));
    l->style=(i+v)%5;
    l->hatch=(row+col+v)%2;
    l->text=words[row];
    l->n=row==5?4:lstrlenW(l->text);
    l->r=(Box){col*100+3.5f,row*48+2,col==3?27:92,col==4 && l->style!=4?17:43};
    DWORD *p=l->fmt;
    *p++=0xdbc01002;
    int print=l->style==4;
    *p++=print?0x6004:(l->style && col==3?0x1000:0);
    *p++=l->style && !print?0x409:0;
    *p++=l->style?(i+v)%3:0;
    *p++=l->style?(row+v)%3:0;
    *p++=l->style?1:0;
    *p++=l->style?0x409:0;
    *p++=l->style&2?bits(2.5f):0;
    *p++=l->style?(col+v)%3:0;
    *p++=print?0:bits(1.0f/6);
    *p++=print?0:bits(1.0f/6);
    *p++=bits(print?1.0f:1.03f);
    *p++=print?0:1;
    *p++=l->style&2?3:0;
    *p++=l->style&1?2:0;
    if (l->style&2) { memcpy(p,tabs,sizeof(tabs)); p+=3; }
    if (l->style&1) { memcpy(p,ranges,sizeof(ranges)); p+=4; }
    l->nf=(UINT)(p-l->fmt)*4;
    l->brush[0]=0xdbc01002;
    l->brush[1]=1;
    l->brush[2]=4;
    l->brush[3]=0xfff01010;
    l->brush[4]=0xff3050d0;
    l->draw[0]=l->hatch?61:((i+v)%3?0xff224466:0x9fc07010);
    l->draw[1]=63;
    l->draw[2]=l->n;
    memcpy(l->draw+3,&l->r,16);
    memcpy(l->draw+7,l->text,l->n*2);
    l->nd=28+((l->n+1)&~1)*2;
}

static int play(struct page *t,int type,UINT flags,UINT size,const void *data)
{
    int s=GdipPlayMetafileRecord(t->mf,type,flags,size,data);
    if (s && !t->play) t->play=s;
    return s;
}

/* 只给底座。格式对象和文字逐字节截短，再用完整的对象画。 */
static void reject(struct page *t,int type,UINT flags,UINT size,const void *data)
{
    cuts++;
    if (!GdipPlayMetafileRecord(t->mf,type,flags,size,data)) accepted++;
}

static void manual(struct page *t)
{
    DWORD f[24]={0xdbc01002,0,PIXEL,0,0,0};
    f[1]=bits(14);
    f[5]=lstrlenW(family);
    memcpy(f+6,family,f[5]*2);
    play(t,OBJECT,0x63e,24+((f[5]+1)&~1u)*2,f);
    for (int i=0;i<N;i++) {
        struct label l;
        prepare(&l,i,t->variant);
        UINT flags=62|(l.hatch?0:0x8000);
        if (l.hatch) play(t,OBJECT,0x13d,20,l.brush);
        if (check && i<5) {
            for (UINT k=1;k<l.nf;k++) reject(t,OBJECT,0x73f,k,l.fmt);
        }
        int status=play(t,OBJECT,0x73f,l.nf,l.fmt);
        if (check && i<5) {
            /* 失败的替换不能改掉第 63 号对象。 */
            for (int j=13;j<=14;j++) {
                DWORD saved=l.fmt[j];
                l.fmt[j]=0xffffffff;
                reject(t,OBJECT,0x73f,l.nf,l.fmt);
                l.fmt[j]=0x7fffffff;
                reject(t,OBJECT,0x73f,l.nf,l.fmt);
                l.fmt[j]=saved;
            }
            for (UINT k=1;k<l.nd;k++) reject(t,STRING,flags,k,l.draw);
            reject(t,STRING,flags+2,l.nd,l.draw);
            reject(t,STRING,flags+1,l.nd,l.draw);
            l.draw[2]=0;
            reject(t,STRING,flags,l.nd,l.draw);
            l.draw[2]=l.n;
            l.draw[1]=64;
            reject(t,STRING,flags,l.nd,l.draw);
            l.draw[1]=62;
            reject(t,STRING,flags,l.nd,l.draw);
            l.draw[1]=63;
            if (l.hatch) {
                l.draw[0]=62;
                reject(t,STRING,flags,l.nd,l.draw);
                l.draw[0]=61;
            }
        }
        /* 奇数长度的补齐字节不属于文字。 */
        if (l.n&1) l.draw[l.nd/4-1]|=0x00420000;
        int s=play(t,STRING,flags,l.nd,l.draw);
        if (!check && i<5) printf("manual i=%d format=%d draw=%d\n",i,status,s);
        t->seen++;
    }
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *arg)
{
    struct page *t=arg;
    if (type==0x4002 && t->manual) manual(t);
    if (type==OBJECT) {
        int id=flags&255;
        if ((flags>>8)==6) { t->font=id; t->fonts++; }
        if ((flags>>8)==1) t->brush=id;
        if ((flags>>8)==7) {
            struct label l;
            prepare(&l,t->formats%N,t->variant);
            if (check && (size!=l.nf || memcmp(l.fmt,data,size))) t->bad++;
            t->fmt=id;
            t->formats++;
        }
    }
    if (!check && (type==STRING || (type==OBJECT && (flags>>8)==7)) && t->seen<5) {
        printf("record=%x flags=%x size=%u",type,flags,size);
        for (UINT j=0;j+4<=size;j+=4) {
            DWORD d;
            memcpy(&d,data+j,4);
            printf(" %08lx",d);
        }
        printf("\n");
    }
    if (type==STRING) {
        struct label l;
        prepare(&l,t->seen%N,t->variant);
        if (l.hatch) l.draw[0]=t->brush;
        l.draw[1]=t->fmt;
        if (check && (flags!=((UINT)t->font|(l.hatch?0:0x8000)) || size!=l.nd ||
                memcmp(l.draw,data,28+l.n*2))) t->bad++;
        t->seen++;
    }
    play(t,type,flags,size,data);
    return TRUE;
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)
static int canvas(DWORD pixels[][PITCH],void **image,void **g)
{
    memset(pixels,0x55,sizeof(ref));
    for (int y=1;y<=H;y++) memset(pixels[y],0,W*4);
    int s=GdipCreateBitmapFromScan0(W,H,PITCH*4,0x26200a,(BYTE *)pixels[1],image);
    if (!s) s=GdipGetImageGraphicsContext(*image,g);
    if (!s) s=GdipSetPageUnit(*g,PIXEL);
    return s;
}

static void run(HDC dc,void *font,int mode,int type,int v)
{
    struct page t={.manual=mode,.variant=v,.font=-1,.fmt=-1,.brush=-1};
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL,*mf=NULL,*rec=NULL,*br=NULL,*fmt=NULL;
    HENHMETAFILE emf=NULL;
    int s,diff=0,bad=0,blank=0;
    DWORD hash=0;
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipRecordMetafileI(dc,type,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    for (int i=0;i<N;i++) {
        struct label l;
        prepare(&l,i,v);
        if (l.style) {
            if (l.style==4) {
                void *generic;
                TRY(GdipStringFormatGetGenericTypographic(&generic));
                TRY(GdipCloneStringFormat(generic,&fmt));
            } else TRY(GdipCreateStringFormat(l.fmt[1],0x409,&fmt));
            TRY(GdipSetStringFormatAlign(fmt,l.fmt[3]));
            TRY(GdipSetStringFormatLineAlign(fmt,l.fmt[4]));
            TRY(GdipSetStringFormatDigitSubstitution(fmt,0x409,1));
            TRY(GdipSetStringFormatHotkeyPrefix(fmt,l.fmt[8]));
            if (l.style&2) TRY(GdipSetStringFormatTabStops(fmt,2.5f,3,tabs));
            if (l.style&1) TRY(GdipSetStringFormatMeasurableCharacterRanges(fmt,2,ranges));
        }
        /* 0767 还不能录单轴焦点。这一笔失败后，下一笔不能多带字体和格式。 */
        if (!mode && check && i%10==3) {
            const POINT tri[]={{0,0},{20,0},{20,20}};
            TRY(GdipCreatePathGradientI(tri,3,0,&br));
            TRY(GdipSetPathGradientFocusScales(br,0,0.75f));
            rollbacks++;
            if (GdipDrawString(rec,l.text,l.n,font,&l.r,fmt,br)!=6) leaked++;
            GdipDeleteBrush(br);
            br=NULL;
        }
        if (l.hatch) TRY(GdipCreateHatchBrush(4,l.brush[3],l.brush[4],&br));
        else TRY(GdipCreateSolidFill(l.draw[0],&br));
        int len=i/COLS==5 || (i+v)%2?l.n:-1;
        TRY(GdipDrawString(ga,l.text,len,font,&l.r,fmt,br));
        if (!mode) TRY(GdipDrawString(rec,l.text,len,font,&l.r,fmt,br));
        if (fmt) {
            TRY(GdipSetStringFormatAlign(fmt,0));
            GdipDeleteStringFormat(fmt);
            fmt=NULL;
        }
        GdipDeleteBrush(br);
        br=NULL;
    }
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    TRY(GdipGetHemfFromMetafile(mf,&emf));
    GdipDisposeImage(mf); mf=NULL;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&frame,&frame,PIXEL,visit,&t,NULL));
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
        else hash=hash*33+out[y][x];
    }
    for (int i=0;i<N;i++) {
        int d=0,ink=0;
        for (int y=1;y<=48;y++) for (int x=0;x<100;x++) {
            int j=y+i/COLS*48,k=x+i%COLS*100;
            d+=ref[j][k]!=out[j][k];
            ink+=ref[j][k]!=0;
        }
        diff+=d;
        bad+=!!d;
        blank+=!ink;
    }
    printf("%s type=%d v=%d play=%d formats=%d strings=%d bad=%d diff=%d cells=%d blank=%d hash=%08lx\n",
        mode?"manual":"file",type,v,t.play,t.formats,t.seen,t.bad,diff,bad,blank,hash);
    labels+=N;
    empty+=blank;
    wrong+=diff;
    if (!mode && check && (t.fonts!=N || t.formats!=N)) leaked++;
    if (diff || t.play || blank || t.bad || t.seen!=N || (!mode && t.formats!=N)) failed++;
done:
    if (fmt) GdipDeleteStringFormat(fmt);
    if (br) GdipDeleteBrush(br);
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
}

/* 微软 Graphics::DrawString、StringFormatFlags、StringAlignment。与 print-emf.m
 * 相同的 32 像素字号和左上角。量基准墨迹、换行和零尺寸框，完全在内存里画。 */
static void paper(void *fam)
{
    static const struct { const WCHAR *text; int w,h,flags; } cases[]={
        {L"HHH",200,200,0}, {L"ABC\r\nDEF\nABC",190,200,0}, {L"ABC ABC",100,200,0},
        {L"HHHHHH",90,90,0x1000}, {L"AAA\nBBB",180,53,0x2000}, {L"HH\n\nHH",180,200,0},
        {L"HHH",0,0,0}, {L"HHH",0,200,0}, {L"HHH",200,0,0}, {L"HHH",55,22,0x5000},
        {L"HHH   ",200,200,0}, {L"HHH   ",200,200,0x800}
    };
    void *font=NULL,*br=NULL,*bmp=NULL,*g=NULL,*fmt=NULL;
    int s;
    TRY(GdipCreateFont(fam,32,0,PIXEL,&font));
    TRY(GdipCreateSolidFill(0xff0000ff,&br));
    for (unsigned j=0;j<sizeof(cases)/sizeof(*cases);j++) for (int a=0;a<9;a++) {
        Box rect={40,40,cases[j].w,cases[j].h};
        int left=W,right=0,top=H,bottom=0,rows=0,ink=0;
        TRY(canvas(ref,&bmp,&g));
        TRY(GdipCreateStringFormat(cases[j].flags,0,&fmt));
        TRY(GdipSetStringFormatAlign(fmt,a%3));
        TRY(GdipSetStringFormatLineAlign(fmt,a/3));
        s=GdipDrawString(g,cases[j].text,-1,font,&rect,fmt,br);
        GdipDeleteGraphics(g); g=NULL;
        GdipDisposeImage(bmp); bmp=NULL;
        GdipDeleteStringFormat(fmt); fmt=NULL;
        for (int y=0;y<H;y++) for (int x=0;x<W;x++) if (ref[y+1][x]>>24) {
            if (x<left) left=x;
            if (x>=right) right=x+1;
            if (y<top) top=y;
            if (!ink || y>bottom) rows++;
            bottom=y+1;
            ink++;
        }
        printf("label=%u align=%d/%d status=%d ink=%d rows=%d box=%d,%d,%d,%d\n",
               j,a%3,a/3,s,ink,rows,left,top,right,bottom);
    }
done:
    if (g) GdipDeleteGraphics(g);
    if (bmp) GdipDisposeImage(bmp);
    if (fmt) GdipDeleteStringFormat(fmt);
    if (br) GdipDeleteBrush(br);
    if (font) GdipDeleteFont(font);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    void *fam=NULL,*font=NULL;
    HDC dc;
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    dc=CreateCompatibleDC(NULL);
    if (!dc || GdipGetGenericFontFamilySansSerif(&fam) || GdipGetFamilyName(fam,family,0) ||
        GdipCreateFont(fam,14,0,PIXEL,&font)) return 2;
    if (argc==2 && !strcmp(argv[1],"--paper")) {
        paper(fam);
        goto done;
    }
    for (int mode=1;mode>=0;mode--)
        for (int type=4;type<=(check?5:4);type++)
            for (int v=0;v<(check?3:1);v++) run(dc,font,mode,type,v);
    if (check) printf("rollbacks=%d bad=%d\n",rollbacks,leaked);
    printf("total labels=%d failed_pages=%d wrong=%d empty=%d guard=%d errors=%d cuts=%d accepted=%d\n",
        labels,failed,wrong,empty,guard,errors,cuts,accepted);
done:
    GdipDeleteFont(font);
    GdipDeleteFontFamily(fam);
    DeleteDC(dc);
    GdiplusShutdown(token);
    return errors || (check && (failed || guard || !cuts || accepted || leaked || !rollbacks));
}
