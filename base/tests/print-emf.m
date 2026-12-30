// SPDX-License-Identifier: LGPL-2.1-or-later
// [MS-EMF]、[MS-EMFSPOOL]。手写记录保证覆盖 GDI 会先拆掉或改写的形式。
// 只调内存转换器。用 Apple CGPDFDocument 在 600 DPI 白纸上量 RGB，PDFKit 抽字。
#import <PDFKit/PDFKit.h>
#import <ImageIO/ImageIO.h>
#include <time.h>
#include "../crates/host/src/cocoa/pdf.m"

typedef unsigned char Byte;
static Byte bytes[16384];
static size_t length;
static int errors,checks;
static uint32_t seed=0x3342026;
static unsigned random_word(void){
    seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;return seed;
}
static void put(Byte *p,uint32_t n){memcpy(p,&n,4);}
static void xy(Byte *p,int x,int y){put(p,x);put(p+4,y);}
static void box(Byte *p,int x,int y,int w,int h){xy(p,x,y);xy(p+8,x+w,y+h);}
static Byte *add(int type,int size){
    Byte *p=bytes+length;
    xy(p,type,size);length+=size;
    return p;
}
static void state(int t,int v){put(add(t,12)+8,v);}
static void start(void){
    memset(bytes,0,sizeof(bytes));length=24;
    xy(bytes,0x10000,16);put(bytes+16,12);
    Byte *p=add(1,88);
    put(p+40,0x464d4520);put(p+44,0x10000);
    p=add(39,24);put(p+8,1);put(p+16,255);state(37,1);
    p=add(95,52);put(p+8,2);xy(p+28,0x12200,12);put(p+40,0xff0000);state(37,2);
}
static void end(void){
    put(add(14,20)+16,20);
    put(bytes+20,length-24);put(bytes+72,length-24);
    // [MS-EMF] nRecords 包括头尾，[MS-EMFSPOOL] 页尾指回本页 DATA。
    unsigned records=0;
    for(size_t at=24;at<length;at+=u(bytes+at+4))records++;
    put(bytes+76,records);
    size_t back=length-16;
    Byte *ext=add(13,16);put(ext+4,8);put(ext+8,back);
}
static bool grayscale;
static int sheet_width=1270;
static size_t convert(Bytes p,size_t n,Byte **out){
    struct page sheet={{sheet_width,1270,0,0,0,0},600,!grayscale};
    return keainie_pdf(p,n,&sheet,1,out);
}
// Apple CGPDFDictionaryApplyFunction：检查局部运算在 PDF 里只嵌入需要的那块图。
static void measure(const char *key,CGPDFObjectRef object,void *arg){
    CGPDFStreamRef stream=NULL;
    if(!CGPDFObjectGetValue(object,kCGPDFObjectTypeStream,&stream))return;
    CGPDFDictionaryRef dict=CGPDFStreamGetDictionary(stream);
    CGPDFInteger w=0,h=0;
    if(CGPDFDictionaryGetInteger(dict,"Width",&w) && CGPDFDictionaryGetInteger(dict,"Height",&h)){
        if(w!=160 || h!=160)errors++;
        printf("tile=%ldx%ld ",(long)w,(long)h);
        (*(int *)arg)++;
    }
}
typedef int (^ColorAt)(int,int);
static void check_data(Bytes source,size_t len,const char *name,int x,int y,int color,NSString *needle,ColorAt expected,bool (^inspect)(Bytes)){
    Byte *raw=NULL;
    size_t n=convert(source,len,&raw);
    checks++;
    if(!n || color<0){
        printf("%s bytes=%zu\n",name,n);
        if((color<0)!=(n==0))errors++;
        free(raw);return;
    }
    NSData *data=[NSData dataWithBytesNoCopy:raw length:n freeWhenDone:YES];
    CGDataProviderRef provider=CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    CGPDFDocumentRef pdf=CGPDFDocumentCreateWithProvider(provider);
    CGPDFPageRef page=pdf?CGPDFDocumentGetPage(pdf,1):NULL;
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef b=CGBitmapContextCreate(NULL,300,300,8,1200,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(b,1,1,1,1);CGContextFillRect(b,CGRectMake(0,0,300,300));
    CGContextScaleCTM(b,600./72,600./72);
    // Apple CGContextSetInterpolationQuality。只在放大核对色块时关掉阅读端的平滑，
    // 原大裁切、斜放和局部回贴仍用读 PDF 的默认设置。
    if(!strncmp(name,"enlarge ",8))CGContextSetInterpolationQuality(b,kCGInterpolationNone);
    if(page)CGContextDrawPDFPage(b,page);
    Bytes px=(Bytes)CGBitmapContextGetData(b)+4*(300*y+x);
    bool ok=page!=NULL;
    if(page && (!strcmp(name,"SRCINVERT") || !strcmp(name,"flood small"))){
        CGPDFDictionaryRef resources=NULL,objects=NULL;
        int images=0;
        if(CGPDFDictionaryGetDictionary(CGPDFPageGetDictionary(page),"Resources",&resources) &&
           CGPDFDictionaryGetDictionary(resources,"XObject",&objects))CGPDFDictionaryApplyFunction(objects,measure,&images);
        if(images!=1)ok=false;
    }
    for(int k=0;k<3;k++)if(abs(px[k]-((color>>(16-8*k))&255))>20)ok=false;
    if(needle){
        PDFDocument *doc=[[PDFDocument alloc] initWithData:data];
        NSString *text=[doc pageAtIndex:0].string;
        if(![text containsString:needle] || (inspect && [text containsString:@"X"]))ok=false;
        printf("text=%s ",text.UTF8String);
    }
    if(inspect && !inspect(CGBitmapContextGetData(b)))ok=false;
    if(expected){
        // 整页按设备像素比较，孔内、孔外和纸边都查。测试矩形均在整数边界。
        Bytes row=CGBitmapContextGetData(b);
        unsigned bad=0;
        for(int j=0;j<300;j++)for(int i=0;i<300;i++,row+=4){
            int want=expected(i,j);
            if(want==-2)continue; // 曲线参照图的边缘。
            for(int k=0;k<3;k++)if(abs(row[k]-((want>>(16-8*k))&255))>20){
                if(!bad)printf("first=%d,%d want=%06x got=%02x%02x%02x ",i,j,want,row[0],row[1],row[2]);
                bad++;break;
            }
        }
        printf("bad=%u ",bad);
        ok=ok && !bad;
    }
    printf("%s %d,%d rgb=%u,%u,%u %s\n",name,x,y,px[0],px[1],px[2],ok?"ok":"FAIL");
    if(!ok)errors++;
    CGContextRelease(b);CGColorSpaceRelease(space);
    if(pdf)CGPDFDocumentRelease(pdf);
    CGDataProviderRelease(provider);
}
static void check_spool(const char *name,int x,int y,int color,NSString *needle,ColorAt expected,bool (^inspect)(Bytes)){
    check_data(bytes,length,name,x,y,color,needle,expected,inspect);
}
static void check_sheet(const char *name,int x,int y,int color,NSString *needle,ColorAt expected,bool (^inspect)(Bytes)){
    end();
    check_spool(name,x,y,color,needle,expected,inspect);
}
static void check_page(const char *name,int x,int y,int color,NSString *needle,ColorAt expected){
    check_sheet(name,x,y,color,needle,expected,nil);
}
static void check(const char *name,int x,int y,int color,NSString *needle){
    check_page(name,x,y,color,needle,nil);
}
static void grid(const char *name,ColorAt expected){
    check_page(name,100,100,expected(100,100),nil,expected);
}
static void shape(int t){box(add(t,24)+8,40,40,160,160);}
static void line(void){xy(add(27,16)+8,40,100);xy(add(54,16)+8,200,100);}
static void rgn(int t,int how,int x){
    size_t base=t==75?16:t==71?32:t==72?40:28;
    Byte *p=add(t,base+48),*a=p+base;
    if(t==75)xy(p+8,48,how);
    else{put(p+24,48);if(t<=72)put(p+28,1);if(t==72)xy(p+32,16,8);}
    xy(a,32,1);xy(a+8,1,16);box(a+16,x,40,120,120);box(a+32,x,40,120,120);
}
// [MS-EMF] EMR_CREATEPEN、EMR_EXTCREATEPEN。旧笔的颜色在 LOGPEN 的末尾。
static void plain_pen(int style,int width){
    Byte *p=add(38,28);put(p+8,3);xy(p+12,style,width);put(p+24,0xff0000);
    state(37,3);
}
static Byte *extended_pen(int style,int width,int count,const int *parts){
    Byte *p=add(95,52+4*count);put(p+8,3);xy(p+28,style,width);put(p+40,0xff0000);
    put(p+48,count);
    for(int k=0;k<count;k++)put(p+52+4*k,parts[k]);
    state(37,3);
    return p;
}
static void dashed_lines(void){
    // Window/line_styles、extpen_draw_user、extpen_draw_alternate。按真机的行读，
    // 正反两向，连续三段，中间重新选笔，再移笔重头画。裁剪不改变节拍。
    static const char *const rows[]={"##################......","###...","#########......###......",
                                      "#########...###...###...","#########...","#."};
    static const int custom[]={3,1};
    for(int style=0;style<6;style++)for(int flags=0;flags<16;flags++){
        start();state(18,flags&1?2:1);state(25,255);
        if(style<4)plain_pen(style+1,flags&2?0:1);
        else extended_pen(style==4?7:8,1,style==4?2:0,custom);
        if(flags&2)box(add(30,24)+8,41,41,218,218);
        bool vertical=flags&4,reverse=flags&8;
        for(int j=0;j<2;j++){
            int side=100+50*j;
            for(int k=0;k<4;k++){
                if(k==2){state(37,0x80000007);state(37,3);}
                int along=k==0?0:k==1?20:k==2?40:260;
                int at=reverse?280-along:20+along;
                xy(add(k?54:27,16)+8,vertical?side:at,vertical?at:side);
            }
        }
        char name[48];snprintf(name,sizeof(name),"thin dash %d/%d",style,flags);
        grid(name,^int(int x,int y){
            int a=vertical?y:x,b=vertical?x:y;
            int k=reverse?280-a:a-20;
            if((b!=100 && b!=150) || k<0 || k>=260 || ((flags&2) && (a<41 || a>=259)))return 0xffffff;
            if(rows[style][k%strlen(rows[style])]=='#')return 255;
            return style<4 && (flags&1)?0xff0000:0xffffff;
        });
    }
    // Window/dc_path_widen_3：转角前后共用同一段。把取到的轮廓直接填色，或用作裁剪。
    for(int use=0;use<4;use++){
        start();extended_pen(0x12201,6,0,NULL);
        add(59,8);xy(add(27,16)+8,10,10);xy(add(54,16)+8,50,10);xy(add(54,16)+8,50,30);add(60,8);
        if(use==0)add(64,24);
        else{
            add(66,8);
            if(use==1)add(62,24);
            else{
                state(67,5);state(37,0x80000008);
                if(use==3)state(20,7);
                box(add(43,24)+8,0,0,80,80);
            }
        }
        grid("corner dash",^int(int x,int y){
            bool on=(y>=7 && y<13 && ((x>=10 && x<28) || (x>=34 && x<53))) ||
                    (x>=47 && x<53 && y>=18 && y<30);
            // 第二段共 18 点，拐弯后止于 y=12。
            if(x>=50 && y==12)on=false;
            // dc_shot 从高位向右读。直接描边覆盖内角，奇偶填充的两层重叠处留空。
            if(use && x>=47 && x<50 && y>=10 && y<12)on=false;
            return on?(use==0?255:use==3?0xffff:0xff0000):0xffffff;
        });
    }
    // Window/extpen_draw_geometric_dash、微软 ExtCreatePen。自定长度按逻辑单位，
    // 改映射、恢复选笔、删号重建、局部光栅、加宽后填充都应保留原表。
    static const int parts[]={13,5,2,4,7,9,1,3,4,8,6,2,1,9,2,4};
    // 段数是奇数的，第二遍画和空对调，同 base_nt::widen、Wine 的 skip_dash 和 Quartz。
    for(int count=0;count<=16;count++)for(int flags=0;flags<16;flags++){
        int width=flags&1?6:2,scale=flags&2?2:1;
        start();extended_pen(count?0x12207:0x12201,width,count,parts);
        if(scale==2){state(17,8);xy(add(11,16)+8,2,2);}
        add(33,8);state(37,0x80000007);state(40,3);plain_pen(0,4);state(34,-1);
        if(flags&4)state(20,7);
        if(flags&8)add(59,8);
        xy(add(27,16)+8,20,70);xy(add(54,16)+8,140,70);
        if(flags&8){add(60,8);add(66,8);add(62,24);}
        char name[48];snprintf(name,sizeof(name),"geometric dash %d/%d",count,flags);
        grid(name,^int(int x,int y){
            int k=x/scale-20;
            if(k<0 || k>=120 || abs(2*y+1-140*scale)>width*scale)return 0xffffff;
            bool on=k%(4*width)<3*width;
            if(count){
                int index=0;
                while(k>=parts[index%count]){k-=parts[index%count];index++;}
                on=index%2==0;
            }
            int pen=flags&8?0xff0000:255;
            return on?(flags&4?0xffffff^pen:pen):0xffffff;
        });
    }
    // Window/line_octants_* 和 line_clip。逐点沿主轴取最近格，半点落在较小坐标。
    for(int turn=0;turn<8;turn++)for(int rise=1;rise<=4;rise++){
        start();plain_pen(3,1);state(18,1);
        int sx=turn&1?-1:1,sy=turn&2?-1:1;
        bool swap=turn&4;
        int dx=sx*240,dy=sy*rise*30;
        xy(add(27,16)+8,150-(swap?dy:dx)/2,150-(swap?dx:dy)/2);
        xy(add(54,16)+8,150+(swap?dy:dx)/2,150+(swap?dx:dy)/2);
        grid("diagonal dash",^int(int x,int y){
            int t=((swap?y:x)-150)*sx+120;
            if(t<0 || t>=240 || rows[2][t%24]!='#')return 0xffffff;
            int b=ceil(149.5+(t-120)*dy/240.);
            return (swap?x:y)==b?255:0xffffff;
        });
    }

    // Window/line_dash_restart 的矩形和 extpen_draw_alternate_rect。
    // 从右上往左走；有画刷时，空段不能露出填色。
    static const char *const frame[]={
        "...###......#########.","....................#.","....................#.","....................#.",
        "....................#.",".#....................",".#....................",".#######......###....."
    };
    for(int flags=0;flags<8;flags++){
        start();plain_pen(3,1);state(18,1);
        if(flags&1)state(37,0x80000005);
        if(flags&2)state(20,7);
        box(add(43,24)+8,flags&4?120:100,flags&4?108:100,flags&4?-20:20,flags&4?-8:8);
        grid("frame dash",^int(int x,int y){
            if(x<100 || x>=120 || y<100 || y>=108)return 0xffffff;
            int rgb=frame[y-100][x-99]=='#'?255:
                (!(flags&1) && x>100 && x<119 && y>100 && y<107)?0xff0000:0xffffff;
            return rgb!=0xffffff && (flags&2)?rgb^0xffffff:rgb;
        });
    }
    // 第二次异或需重画第一段。第一次只走 20 点，下一段先空 4 点。
    start();plain_pen(1,0);state(18,1);state(20,7);
    xy(add(27,16)+8,20,100);xy(add(54,16)+8,40,100);
    state(20,13);xy(add(54,16)+8,210,100);
    state(20,7);xy(add(54,16)+8,280,100);
    grid("replay dash",^int(int x,int y){
        if(y!=100 || x<20 || x>=280 || (x-20)%24>=18)return 0xffffff;
        return x<40 || x>=210?0xffff00:255;
    });
    // 化妆笔随页面挪动，线宽和步长不变。剪掉的开头也算进长度。
    start();extended_pen(7,1,2,custom);
    state(17,8);xy(add(11,16)+8,2,3);
    xy(add(27,16)+8,-50,50);xy(add(54,16)+8,100,50);
    grid("mapped dash",^int(int x,int y){
        return y==150 && x<200 && (x+100)%12<9?255:0xffffff;
    });
    start();plain_pen(1,2);line();check("wide CreatePen",60,100,255,nil);
    start();plain_pen(1,1);state(37,0x80000013);line();
    check_sheet("DC pen after dash",0,0,0xffffff,nil,nil,^bool(Bytes px){
        for(int x=45;x<195;x++)if(px[4*(300*100+x)]>=200)return false;
        return true;
    });
    start();plain_pen(7,1);line();check("missing dash table",0,0,-1,nil);
    // ExtCreatePen 收奇数段、长度是 0 的段。以前整份作业不交，没用上的笔也一样。
    static const int uneven[][5]={{1,3},{3,2,1,3},{4,2,0,1,3},{4,0,2,1,3},{4,2,3,1,0}};
    static const char *const beats[]={"#########.........","######...#########......###.........","#########.........",
                                      "......###.........","######.........###"};
    for(int kind=0;kind<5;kind++)for(int how=0;how<3;how++){
        // 横的细笔、斜的细笔、宽 2 的几何笔
        int table[4],unit=how==2?3:1;
        for(int j=0;j<uneven[kind][0];j++)table[j]=uneven[kind][j+1]*unit;
        start();state(18,1);extended_pen(how==2?0x12207:7,how==2?2:1,uneven[kind][0],table);
        xy(add(27,16)+8,20,100);xy(add(54,16)+8,280,how==1?126:100);
        char name[48];snprintf(name,sizeof(name),"uneven dash %d/%d",kind,how);
        grid(name,^int(int x,int y){
            int k=x-20,row=how==1?(int)ceil(99.5+k*26/260.):100;
            bool on=k>=0 && k<260 && (y==row || (how==2 && y==99));
            return on && beats[kind][k%strlen(beats[kind])]=='#'?255:0xffffff;
        });
    }
    static const int nothing[]={0,0,0};
    start();extended_pen(0x12207,3,2,nothing);line();check("dash of nothing",100,100,255,nil);
    start();extended_pen(0x12207,3,3,nothing);state(37,2);shape(43);check("unused odd pen",100,100,0xff0000,nil);
    // Window/dc_path_widen_4。失败后 FillPath 对原折线闭合，三角形内部有色。
    start();extended_pen(0,1,0,NULL);add(59,8);
    xy(add(27,16)+8,10,10);xy(add(54,16)+8,50,10);xy(add(54,16)+8,50,30);
    add(60,8);add(66,8);add(62,24);check("cosmetic widen",40,16,0xff0000,nil);
    for(int bad=0;bad<6;bad++){
        start();
        int list[17]={1,1};
        Byte *p=extended_pen(bad==2?0x12201:bad==4?0x12208:0x12207,2,bad==0?0:bad==1?17:2,list);
        if(bad==3)put(p+48,3);
        if(bad==5)put(p+48,UINT32_MAX);
        line();check("invalid dash",0,0,-1,nil);
    }
}
// A4 宽的报表：横贯页面的虚线，后面放一排要读底图的小图标（SRCAND、SRCINVERT 这类，每个从页头重画一遍）。
// 离虚线很远的小块不该把整页虚线又算一遍额度，以前第二十来个图标处整份作业不交。
static void dash_under_icons(void){
    sheet_width=21000;
    for(int kind=0;kind<3;kind++){
        start();state(18,1);
        if(kind==2)extended_pen(0x12202,2,0,NULL);
        else plain_pen(2,1);
        for(int j=0;j<20;j++){
            int y=10+10*j;
            if(kind==1){
                Byte *p=add(4,44);box(p+8,0,y,4500,0);put(p+24,2);xy(p+28,0,y);xy(p+36,4500,y);
            }else{xy(add(27,16)+8,0,y);xy(add(54,16)+8,4500,y);}
        }
        // DSTINVERT
        for(int j=0;j<30;j++){Byte *p=add(76,100);xy(p+24,9*j,250);xy(p+32,8,8);put(p+40,0x550009);}
        char name[40];snprintf(name,sizeof(name),"dash under icons %d",kind);
        grid(name,^int(int x,int y){
            if(y>=250 && y<258 && x<270 && x%9<8)return 0;
            int row=(y+(kind==2))%10;
            bool on=y>=9 && y<=200 && (kind==2?row<2 && x%4<2:row==0 && x%6<3);
            return on?255:0xffffff;
        });
    }
    sheet_width=1270;
}
// 只给有展开上限的版本跑，避免旧版交给 PDF 阅读器一条长达几十亿点的虚线。
static void dash_limits(void){
    start();plain_pen(2,1);state(18,1);
    xy(add(27,16)+8,INT_MIN,100);xy(add(54,16)+8,INT_MAX,100);
    grid("offscreen dash",^int(int x,int y){return y==100 && ((int64_t)x-INT_MIN)%6<3?255:0xffffff;});
    start();plain_pen(2,1);
    Byte *p=add(2,60);put(p+24,4);xy(p+28,10,10);xy(p+36,INT_MAX,100);xy(p+44,100,INT_MIN);xy(p+52,200,100);
    check("dash huge curve",0,0,-1,nil);
    for(int widen=0;widen<2;widen++){
        start();extended_pen(0x12201,2,0,NULL);
        if(widen)add(59,8);
        xy(add(27,16)+8,10,100);xy(add(54,16)+8,INT_MAX,100);
        if(widen){add(60,8);add(66,8);add(62,24);}
        check("dash huge pen",0,0,-1,nil);
    }
    start();extended_pen(0x12201,2,0,NULL);
    for(int j=0;j<4;j++){xy(add(27,16)+8,10,100);xy(add(54,16)+8,300010,100);}
    check("dash page limit",0,0,-1,nil);
}
static void curves(void){
    start();Byte *p=add(44,32);box(p+8,40,40,160,160);xy(p+24,100,100);
    check("RoundRect",45,45,0xffffff,nil);
    for(int t=45;t<=55;t=t==47?55:t+1){
        start();xy(add(27,16)+8,40,120);
        p=add(t,40);box(p+8,40,40,160,160);xy(p+24,200,120);xy(p+32,40,120);
        check(t==45?"Arc":t==46?"Chord":t==47?"Pie":"ArcTo",120,t==45||t==55?40:75,t==45||t==55?255:0xff0000,nil);
    }
    start();p=add(41,28);xy(p+8,120,120);put(p+16,80);put(p+24,0x43340000);
    check("AngleArc",120,40,255,nil);
    for(int t=56;t<=92;t+=36){
        start();int step=t==56?8:4;
        p=add(t,32+2*step);put(p+24,2);
        if(t==56){xy(p+28,40,100);xy(p+36,200,100);}
        else xy(p+28,40+(100<<16),200+(100<<16));
        p[28+2*step]=6;p[29+2*step]=2;
        check(t==56?"PolyDraw":"PolyDraw16",120,100,255,nil);
    }
    start();line();check("flat cap",36,100,0xffffff,nil);
    start();shape(43);check("miter",35,35,255,nil);
    start();xy(add(15,20)+8,60,60);check("SetPixelV",60,60,0,nil);
    start();add(53,24);check("ExtFloodFill border",0,0,0xff0000,nil);
    // 真 Windows print.c 的 sample_Flood。空白页可填，已有图形时不能整页盖掉。
    start();xy(add(27,16)+8,40,120);p=add(53,24);xy(p+8,80,80);xy(p+16,0xffffff,1);
    check("ExtFloodFill blank",250,220,0xff0000,nil);
    start();shape(43);p=add(53,24);xy(p+8,8,8);xy(p+16,0xffffff,1);
    check("ExtFloodFill nonblank",0,0,0xff0000,nil);
    start();box(add(30,24)+8,40,40,160,160);p=add(53,24);xy(p+8,60,60);xy(p+16,0xffffff,1);
    check("ExtFloodFill clipped",120,100,0xff0000,nil);
    start();state(20,4);shape(43);check("R2_NOTCOPYPEN",100,100,0xffff,nil);
    start();state(20,7);shape(43);check("R2_XORPEN",100,100,0xffff,nil);
    for(int t=71;t<=74;t++){
        start();rgn(t,0,40);
        check(t==71?"FillRgn":t==72?"FrameRgn":t==73?"InvertRgn":"PaintRgn",48,100,t==73?0:0xff0000,nil);
    }
    for(int k=1;k<=5;k++){
        start();rgn(75,5,40);rgn(75,k,100);shape(43);
        char name[20];snprintf(name,sizeof(name),"clip-%d",k);
        check(name,k==1?80:k==2?180:k==3?120:k==4?80:180,100,k==1||k==3?0xffffff:0xff0000,nil);
    }
    start();add(59,8);shape(42);add(60,8);state(67,5);shape(43);
    check("SelectClipPath",50,50,0xffffff,nil);
    start();add(59,8);shape(42);add(60,8);add(65,8);add(63,24);
    check("FlattenPath StrokeAndFillPath",120,40,255,nil);
    start();add(59,8);line();add(60,8);add(66,8);add(62,24);
    check("WidenPath FillPath",120,100,0xff0000,nil);
    start();add(59,8);line();add(60,8);add(64,24);
    check("StrokePath",120,100,255,nil);
    start();p=add(70,44);xy(p+8,32,0x2b464d45);put(p+16,0x14001);xy(p+20,28,16);shape(43);
    p=add(70,28);xy(p+8,16,0x2b464d45);put(p+16,0x4002);xy(p+20,12,0);
    check("EMF+ dual",100,100,0xff0000,nil);
    start();p=add(70,44);xy(p+8,32,0x2b464d45);put(p+16,0x4001);xy(p+20,28,16);
    check("EMF+ incomplete",0,0,-1,nil);
    for(int kind=0;kind<3;kind++){
        start();p=add(70,44);xy(p+8,32,0x2b464d45);put(p+16,0x4001);xy(p+20,28,16);
        p=add(70,32);xy(p+8,20,0x2b464d45);put(p+16,0x24030);xy(p+20,16,4);put(p+28,0x3f800000);
        int size=kind==0?4:kind==1?16:12;
        p=add(70,28+size);xy(p+8,16+size,0x2b464d45);
        put(p+16,kind==0?0x4009:kind==1?0xc000400a:0xc000400e);xy(p+20,12+size,size);put(p+28,0xffff0000);
        if(kind==1)put(p+32,1);
        if(kind)xy(p+20+size,40+(40<<16),160+(160<<16));
        p=add(70,28);xy(p+8,16,0x2b464d45);put(p+16,0x4002);xy(p+20,12,0);
        check(kind==0?"Clear":kind==1?"FillRects":"FillEllipse",120,120,0xff0000,nil);
    }
}
static NSData *compressed(bool png,bool quadrants){
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef b=CGBitmapContextCreate(NULL,8,8,8,32,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(b,1,0,0,1);CGContextFillRect(b,CGRectMake(0,0,8,8));
    if(quadrants){
        // Quartz 位图画布的原点在左下，存到 PNG 时顶行应为红、绿。
        CGContextSetRGBFillColor(b,0,1,0,1);CGContextFillRect(b,CGRectMake(4,4,4,4));
        CGContextSetRGBFillColor(b,0,0,1,1);CGContextFillRect(b,CGRectMake(0,0,4,4));
        CGContextSetRGBFillColor(b,0,0,0,1);CGContextFillRect(b,CGRectMake(4,0,4,4));
    }
    CGImageRef img=CGBitmapContextCreateImage(b);
    NSMutableData *data=[NSMutableData data];
    CGImageDestinationRef dest=CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data,
        png?CFSTR("public.png"):CFSTR("public.jpeg"),1,NULL);
    CGImageDestinationAddImage(dest,img,NULL);CGImageDestinationFinalize(dest);
    CFRelease(dest);CGImageRelease(img);CGContextRelease(b);CGColorSpaceRelease(space);
    return data;
}
// 每条记录自己带颜色表、掩码或图片，像素全红。
static void bits(int t,int depth,int fmt,unsigned op){
    int floor=t==80?76:t==81?80:t==78?128:t==79?140:t==94||t==93?32:108;
    int k=t==80||t==81?48:t==79?96:t==94||t==93?16:84;
    int info=fmt==3?52:depth && depth<=8 && t!=93?48:40;
    NSData *encoded=fmt>=4?compressed(fmt==5,false):nil;
    int stride=(depth*8+31)/32*4;
    int len=encoded?(int)encoded.length:fmt==1||fmt==2?32:stride*8;
    int mask=t==78||t==79?72:0;
    Byte *p=add(t,floor+info+((len+3)&~3)+mask),*b=p+floor,*src=b+info;
    if(t==93||t==94)put(p+8,3);
    else{
        xy(p+24,40,40);
        if(t==80||t==81){
            xy(p+40,8,8);
            if(t==81){put(p+68,op);xy(p+72,160,160);}else put(p+72,8);
        }else if(t==79){xy(p+32,200,40);xy(p+40,60,200);xy(p+56,8,8);}
        else{xy(p+32,t==78?8:160,t==78?8:160);put(p+40,op);if(t!=78)xy(p+100,8,8);}
    }
    xy(p+k,floor,info);xy(p+k+8,floor+info,len);
    put(b,40);xy(b+4,8,8);put(b+12,1+(depth<<16));xy(b+16,fmt,len);
    if(info==48){put(b+32,2);put(b+44,0xff0000);}
    if(fmt==3){
        if(depth==16){xy(b+40,0xf800,0x7e0);put(b+48,31);}
        else{xy(b+40,0xff0000,0xff00);put(b+48,0xff);}
    }
    if(encoded)memcpy(src,encoded.bytes,len);
    else if(fmt==1 || fmt==2){
        for(int j=0;j<8;j++){src[4*j]=8;src[4*j+1]=fmt==1?1:17;}
        src[31]=1;
    }else for(int row=0;row<8;row++){
        Byte *line=src+row*stride;
        if(depth<=8)memset(line,depth==8?1:depth==4?17:255,stride);
        else for(int j=0;j<8;j++){
            if(depth==16)line[2*j+1]=fmt?248:124;
            else line[depth/8*j+2]=255;
        }
    }
    if(mask){
        Byte *m=src+len;
        xy(p+k+28,m-p,40);xy(p+k+36,m-p+40,32);
        put(m,40);xy(m+4,8,8);put(m+12,65537);
        for(int j=0;j<8;j++)m[40+4*j]=0xf0;
    }
}
// [MS-EMF] Clipping Records。真 Windows Window/clip_meta、clip_meta_more、
// clip_offset、clip_offset_none、clip_ext_fresh_and。用矩形谓词独立算期望值。
static void sheet(void){start();state(37,0x80000008);} // NULL_PEN
static void clear_clip(void){xy(add(75,16)+8,0,5);}
static void offset_clip(int x,int y){xy(add(26,16)+8,x,y);}
static void frame(void){
    shape(30);
    box(add(29,24)+8,80,80,40,40);
}
static bool in_frame(int x,int y){
    return x>=40 && x<200 && y>=40 && y<200 && !(x>=80 && x<120 && y>=80 && y<120);
}
static void pour(int x,int y){
    Byte *p=add(53,24);xy(p+8,x,y);xy(p+16,0xffffff,1);
}
static bool merged(int mode,bool a,bool b){
    switch(mode){
    case 1:return a && b;
    case 2:return a || b;
    case 3:return a!=b;
    case 4:return a && !b;
    default:return b;
    }
}
// [MS-EMFPLUS] EmfPlusObject、FillPath、FillPolygon 和 Transform Record Types。
// 一条 EMF+ 记录放进一条独立的 EMR_COMMENT，检查对象和状态能跨记录使用。
static Byte *plus_record(unsigned type,unsigned flags,int size){
    Byte *r=add(70,28+size);
    xy(r+8,16+size,0x2b464d45);put(r+16,type|(flags<<16));xy(r+20,12+size,size);
    return r+28;
}
static void plus_header(void){
    Byte *p=plus_record(0x4001,0,16);put(p,0xdbc01002);xy(p+8,600,600);
    put(plus_record(0x4030,2,4),0x3f800000);
}
static void plus_end(void){plus_record(0x4002,0,0);}
static void plus_brush(unsigned slot,unsigned argb){
    Byte *p=plus_record(0x4008,0x100|slot,12);
    put(p,0xdbc01002);put(p+8,argb);
}
static void plus_coords(Byte *p,int step,const int *v,int count){
    for(int j=0;j<count;j++,p+=step){
        float f=v[j];int16_t s=v[j];
        if(step==4)memcpy(p,&f,4);else memcpy(p,&s,2);
    }
}
static Byte *plus_shape(int kind,int step,bool solid){
    unsigned flags=solid?0x8000:0,packed=step==2?0x4000:0;
    unsigned brush=solid?0xff0000ff:63;
    const int box[]={-10,10,40,30};
    const int pts[]={-10,10,30,10,30,40,-10,40};
    Byte *p;
    if(kind==0){
        p=plus_record(0x400a,flags|packed,8+4*step);
        xy(p,brush,1);plus_coords(p+8,step,box,4);
    }else if(kind==1){
        p=plus_record(0x400c,flags|packed,8+8*step);
        xy(p,brush,4);plus_coords(p+8,step,pts,8);
    }else{
        // 上边由三个点组成一段三次曲线。内外圈同向，内圈不显式闭合。
        const int points[]={-10,10,0,10,20,10,30,10,30,40,-10,40,0,20,10,20,10,30,0,30};
        const Byte types[]={0,3,3,3,1,0x81,0,1,1,1};
        p=plus_record(0x4008,0x300,24+20*step);
        xy(p,0xdbc01002,10);put(p+8,packed);
        plus_coords(p+12,step,points,20);memcpy(p+12+20*step,types,10);
        put(plus_record(0x4014,flags,4),brush);
    }
    return p;
}
// [MS-EMFPLUS] EmfPlusPen。可选字段按位序紧排，最后是内嵌的实色画刷。
static Byte *plus_pen(unsigned unit,int width,unsigned color,unsigned fields,const unsigned *values,int count){
    Byte *p=plus_record(0x4008,0x23f,32+4*count);
    put(p,0xdbc01002);xy(p+8,fields,unit);plus_coords(p+16,4,&width,1);
    if(count)memcpy(p+20,values,count*4);
    put(p+20+4*count,0xdbc01002);put(p+28+4*count,color);
    return p;
}
static Byte *plus_segment(void){
    Byte *p=plus_record(0x400d,0x403f,12);
    put(p,2);plus_coords(p+4,2,(int[]){40,100,200,100},4);
    return p;
}
// 相同的框分别用矩形、闭合折线、路径记录。横、竖两方向用不同的放大倍数。
static void plus_strokes(void){
    for(int kind=0;kind<3;kind++)for(int step=2;step<=4;step+=2)
    for(int scale=1;scale<=2;scale++)for(int width=2;width<=10;width+=4){
        sheet();plus_header();
        plus_pen(0,width,0x80ff0000,0x80,(unsigned[]){0},1);
        float m[]={scale,0,0,3-scale,20,30};
        memcpy(plus_record(0x402a,0,24),m,24);
        unsigned packed=step==2?0x4000:0;
        int pts[]={20,20,100,20,100,100,20,100};
        if(!kind){
            Byte *p=plus_record(0x400b,packed|63,4+4*step);
            put(p,1);plus_coords(p+4,step,(int[]){20,20,80,80},4);
        }else if(kind==1){
            Byte *p=plus_record(0x400d,packed|0x203f,4+8*step);
            put(p,4);plus_coords(p+4,step,pts,8);
        }else{
            Byte *p=plus_record(0x4008,0x305,16+8*step);
            xy(p,0xdbc01002,4);put(p+8,packed);plus_coords(p+12,step,pts,8);
            memcpy(p+12+8*step,(Byte[]){0,1,1,0x81},4);
            put(plus_record(0x4015,5,4),63);
        }
        plus_end();
        char name[48];snprintf(name,sizeof(name),"stroke %d/%d/%d/%d",kind,step,scale,width);
        grid(name,^int(int x,int y){
            double d=fmax(fabs((x+.5-20)/scale-60),fabs((y+.5-30)/(3-scale)-60));
            return fabs(d-40)<width*.5?0xff7f7f:0xffffff;
        });
    }
    // 两段相接的贝塞尔、折线，第三种编码是相对位移，含负数。
    for(int step=1;step<=4;step*=2)for(int cubic=0;cubic<=1;cubic++)for(int cap=0;cap<2;cap++){
        sheet();plus_header();plus_pen(2,12,0xff0000ff,0x1e,(unsigned[]){cap,cap,2,0x40800000},4);
        int count=cubic?7:3;
        int pts[]={140,50,120,50,100,50,80,50,60,50,40,50,20,50};
        if(!cubic){pts[2]=80;pts[4]=20;}
        unsigned flags=step==1?0x800:step==2?0x4000:0;
        if(step==1)memcpy(plus_record(0x402d,0,8),(float[]){100,0},8);
        Byte *p=plus_record(cubic?0x4019:0x400d,flags|63,4+((2*count*step+3)&~3));
        put(p,count);
        if(step==1){
            // 平移后起点在 140，向左走，每一步是负的 Integer7。
            p[4]=40;p[5]=50;
            for(int j=1;j<count;j++)p[4+2*j]=128-(cubic?20:60);
        }else plus_coords(p+4,step,pts,count*2);
        plus_end();
        grid(cubic?"stroke beziers":"stroke lines",^int(int x,int y){
            return x>=20-6*cap && x<140+6*cap && y>=44 && y<56?0xff:0xffffff;
        });
    }
    for(int j=0;j<2;j++){
        sheet();plus_header();plus_pen(0,20,0xffff0000,6,(unsigned[]){2,2},2);
        plus_segment();plus_end();
        check("stroke round",j?32:31,j?100:91,j?0xff0000:0xffffff,nil);
        sheet();plus_header();plus_pen(0,10,0xffff0000,0,NULL,0);
        plus_coords(plus_record(0x400f,0x403f,8),2,(int[]){40,40,120,80},4);plus_end();
        check("stroke ellipse",100,j?80:40,j?0xffffff:0xff0000,nil);
    }
    // 三次曲线中点在 (140,80)，连首尾的直线和控制多边形都不经过这里。
    for(int j=0;j<3;j++){
        sheet();plus_header();plus_pen(0,10,0xff0000ff,0,NULL,0);
        Byte *p=plus_record(0x4019,63,36);
        put(p,4);plus_coords(p+4,4,(int[]){40,200,40,40,240,40,240,200},8);
        plus_end();
        check("stroke cubic",140,(int[]){40,80,200}[j],j==1?0xff:0xffffff,nil);
    }
    // 直角外侧相对顶点 (12,-12) 在圆内、斜切外；(16,-16) 只在尖角内。
    for(int join=0;join<=2;join++)for(int far=0;far<=1;far++){
        sheet();plus_header();plus_pen(0,40,0xff0000ff,8,(unsigned[]){join},1);
        Byte *p=plus_record(0x400d,0x403f,16);
        put(p,3);plus_coords(p+4,2,(int[]){40,100,100,100,100,200},6);
        plus_end();
        check("stroke join",112+4*far,88-4*far,!join || (join==2 && !far)?0xff:0xffffff,nil);
    }
    // 同号换笔，改变线型和颜色。黑白页连半透明线也须转灰。
    for(int style=1;style<=5;style++){
        sheet();plus_header();
        if(style==5)plus_pen(0,4,0xff0000ff,0x1a0,(unsigned[]){5,0,2,0x40000000,0x40400000},5);
        else plus_pen(0,4,0xff0000ff,0x20,(unsigned[]){style},1);
        plus_segment();
        plus_pen(0,4,0x80ff0000,0,NULL,0);
        memcpy(plus_record(0x402d,0,8),(float[]){0,30},8);plus_segment();plus_end();
        grayscale=true;
        grid("stroke dash",^int(int x,int y){
            if(x<40 || x>=200)return 0xffffff;
            if(y>=128 && y<132)return 0xa6a6a6;
            const char *pattern=(const char *[]){NULL,"1110","10","111010","11101010","11000"}[style];
            bool ink=pattern[((x-40)/4)%strlen(pattern)]=='1';
            return y>=98 && y<102 && ink?0x1d1d1d:0xffffff;
        });
        grayscale=false;
    }
    sheet();add(59,8);shape(43);plus_header();plus_pen(0,8,0xff0000ff,0,NULL,0);
    plus_segment();plus_end();add(60,8);add(62,24);bits(81,24,0,0x660046);
    grid("stroke GDI path",^int(int x,int y){return x>=40 && x<200 && y>=40 && y<200?0:0xffffff;});
    sheet();plus_header();plus_pen(0,8,0xff0000ff,0,NULL,0);
    plus_segment();plus_end();bits(81,24,0,0x660046);
    grid("stroke XOR",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return y>=96 && y<104?0xff00ff:0xffff;
    });
    // 页面比例和恢复影响线宽，笔的定义在恢复后仍有效。
    sheet();plus_header();put(plus_record(0x4025,0,4),8);
    put(plus_record(0x4030,2,4),0x40000000);
    plus_pen(0,8,0xff0000ff,0,NULL,0);plus_segment();
    put(plus_record(0x4026,0,4),8);plus_segment();plus_end();
    grid("stroke restore",^int(int x,int y){
        bool a=x>=80 && y>=192 && y<208,b=x>=40 && x<200 && y>=96 && y<104;
        return a || b?0xff:0xffffff;
    });
    for(int j=0;j<24;j++){
        sheet();plus_header();
        Byte *pen=plus_pen(0,8,0xff0000ff,0,NULL,0);
        switch(j){
        case 0:plus_brush(63,0);break;
        case 1:put(pen+4,1);break;
        case 2:put(pen+8,0x80000000);break;
        case 3:put(pen+16,0x7fc00000);break;
        case 4:put(pen+16,0xbf800000);break;
        case 5:put(pen+24,1);break;
        case 6:put(pen+8,2);break;
        case 7:plus_pen(0,4,0,0x120,(unsigned[]){5,UINT32_MAX},2);break;
        case 8:plus_pen(0,4,0,0x120,(unsigned[]){5,2,0,0},4);break;
        case 9:plus_pen(0,4,0,0x20,(unsigned[]){5},1);break;
        case 10:put(plus_record(0x4015,63,4),63);break;
        case 11:put(plus_record(0x400b,63,4),UINT32_MAX);break;
        case 12:plus_record(0x400f,63,8);break;
        case 13:put(plus_record(0x4019,0x403f,16),3);break;
        case 14:put(plus_record(0x400d,0x403f,8),1);break;
        case 15:plus_end();plus_header();break;
        case 16:plus_pen(0,4,0,0x10,(unsigned[]){0x7f800000},1);break;
        case 17:plus_pen(0,4,0,0x120,(unsigned[]){5,2,0x3f800000,0x7fc00000},4);break;
        case 18:plus_pen(0,4,0,8,(unsigned[]){9},1);break;
        case 19:plus_pen(0,4,0,6,(unsigned[]){1,2},2);break;
        case 20:plus_pen(0,4,0,0x80,(unsigned[]){0x3f800000},1);break;
        case 21:plus_pen(2,4,0,0,NULL,0);put(plus_record(0x4030,2,4),0x40000000);break;
        case 22:put(pen+16,0);break;
        case 23:plus_pen(0,4,0,0x120,(unsigned[]){5,1,0x3f800000},3);break;
        }
        plus_segment();plus_end();check("stroke invalid",0,0,-1,nil);
    }
}
static void plus_pages(void){
    for(int kind=0;kind<3;kind++)for(int step=2;step<=4;step+=2)
    for(int solid=0;solid<2;solid++)for(int order=0;order<2;order++)@autoreleasepool{
        sheet();plus_header();
        if(!solid)plus_brush(63,0xff0000ff);
        const float shift[]={40,30},scale[]={2,2};
        memcpy(plus_record(0x402d,0,8),shift,8);
        memcpy(plus_record(0x402e,order?0x2000:0,8),scale,8);
        plus_shape(kind,step,solid);
        plus_end();
        char name[48];snprintf(name,sizeof(name),"plus %d/%d/%d/%d",kind,step,solid,order);
        grid(name,^int(int x,int y){
            x-=order?80:40;y-=order?60:30;
            bool hole=kind==2 && x>=0 && x<20 && y>=40 && y<60;
            return x>=-20 && x<60 && y>=20 && y<80 && !hole?0xff:0xffffff;
        });
    }
    // 页缩放在世界变换之后。跨层恢复不撤销对象表替换。
    sheet();plus_header();plus_brush(63,0xffff0000);
    put(plus_record(0x4030,2,4),0x40000000);
    put(plus_record(0x4025,0,4),17);
    const float matrix[]={1,0,0,1,60,0};
    memcpy(plus_record(0x402a,0,24),matrix,24);
    plus_shape(1,4,false);
    put(plus_record(0x4025,0,4),42);
    put(plus_record(0x4030,2,4),0x3f800000);
    plus_brush(63,0x800000ff);
    put(plus_record(0x4026,0,4),17);
    plus_shape(1,4,false);plus_end();
    grid("plus restore",^int(int x,int y){
        if(y<20 || y>=80)return 0xffffff;
        return x<60?0x7f7fff:x>=100 && x<180?0xff0000:0xffffff;
    });
    // 复用同一路径，第二笔旋转后平移。改回单位变换时画刷仍有效。
    sheet();plus_header();plus_brush(63,0xff0000ff);
    plus_shape(2,2,false);
    const float angle=90,move[]={1,0,0,1,160,50};
    memcpy(plus_record(0x402f,0,4),&angle,4);
    memcpy(plus_record(0x402c,0x2000,24),move,24);
    put(plus_record(0x4014,0x8000,4),0xffff0000);
    plus_record(0x402b,0,0);
    plus_brush(0,0xff00ff00);
    Byte *p=plus_record(0x400e,0x4000,12);
    xy(p+4,80+(80<<16),40+(40<<16));plus_end();
    check("plus ellipse",100,100,0x00ff00,nil);
    sheet();plus_header();plus_shape(2,2,true);
    memcpy(plus_record(0x402f,0,4),&angle,4);
    memcpy(plus_record(0x402c,0x2000,24),move,24);
    put(plus_record(0x4014,0x8000,4),0xffff0000);plus_end();
    grid("plus rotate",^int(int x,int y){
        if(x<30 && y>=10 && y<40 && !(x<10 && y>=20 && y<30))return 0xff;
        if(x>=120 && x<150 && y>=40 && y<80 && !(x>=130 && x<140 && y>=50 && y<60))return 0xff0000;
        return 0xffffff;
    });
    // [MS-EMFPLUS] EmfPlusPointR 的两个 Integer7，末尾两个字节只补齐。
    sheet();plus_header();
    p=plus_record(0x400c,0x8800,20);xy(p,0xffff0000,5);
    memcpy(p+8,(Byte[]){10,10,40,0,0,40,88,0,0,88,0,0},12);plus_end();
    grid("plus relative",^int(int x,int y){return x>=10 && x<50 && y>=10 && y<50?0xff0000:0xffffff;});
    // 局部光栅运算须看见前面的 EMF+。普通 GDI 正在录制的路径不能被吃掉。
    sheet();add(59,8);shape(43);plus_header();plus_shape(1,2,true);plus_end();
    add(60,8);add(62,24);bits(81,24,0,0x660046);
    grid("plus GDI path and XOR",^int(int x,int y){
        if(x>=40 && x<200 && y>=40 && y<200)return 0;
        return x<30 && y>=10 && y<40?0xff:0xffffff;
    });
    // EMF+ 在前，红色位图按 SRCINVERT 异或其蓝色部分。蓝变品红，白变青。
    sheet();plus_header();
    const float delta[]={60,40};
    memcpy(plus_record(0x402d,0,8),delta,8);
    plus_shape(2,4,true);plus_end();bits(81,24,0,0x660046);
    grid("plus XOR overlap",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        bool hole=x>=60 && x<70 && y>=60 && y<70;
        return x>=50 && x<90 && y>=50 && y<80 && !hole?0xff00ff:0xffff;
    });
    // 曲线端点都在 y=200，中点在 y=80。只连端点或把控制点当折线都会错。
    for(int k=0;k<2;k++){
        sheet();plus_header();
        p=plus_record(0x4008,0x305,48);
        xy(p,0xdbc01002,4);
        plus_coords(p+12,4,(int[]){40,200,40,40,240,40,240,200},8);
        memcpy(p+44,(Byte[]){0,3,3,0x83},4);
        put(plus_record(0x4014,0x8005,4),0xff00ff00);plus_end();
        check("plus cubic",140,k?65:100,k?0xffffff:0xff00,nil);
    }
    grayscale=true;
    sheet();plus_header();put(plus_record(0x4009,0,4),0xffff0000);plus_end();
    grid("plus gray",^int(int x,int y){return 0x4c4c4c;});
    grayscale=false;
    // 一条注释内连续三条记录，带小数的坐标，缩放后落在整数边界。
    sheet();plus_header();
    p=add(70,16+16+52+12);xy(p+8,84,0x2b464d45);p+=16;
    put(p,0x24030);xy(p+4,16,4);put(p+12,0x40000000);p+=16;
    put(p,0x8000400c);xy(p+4,52,40);xy(p+12,0xffff0000,4);
    memcpy(p+20,(float[]){5.5,8,30,8,30,40.5,5.5,40.5},32);p+=52;
    put(p,0x4002);xy(p+4,12,0);
    grid("plus batch",^int(int x,int y){
        return x>=11 && x<60 && y>=16 && y<81?0xff0000:0xffffff;
    });
    for(int j=0;j<20;j++){
        sheet();plus_header();
        switch(j){
        case 0:plus_shape(1,2,false);break;
        case 1:plus_brush(64,0);break;
        case 2:plus_brush(0,0);put(plus_record(0x4014,0x8000,4),0);break;
        case 3:put(plus_shape(1,4,true)+4,UINT32_MAX);break;
        case 4:put(plus_shape(2,2,true)+4,UINT32_MAX);break;
        case 5:plus_shape(2,2,true)[52]=1;break;
        case 6:plus_shape(2,2,true)[55]=1;break;
        case 7:plus_shape(2,2,true)[61]=3;break;
        case 8:put(plus_shape(2,4,true)+12,0x7fc00000);break;
        case 9:put(plus_record(0x4026,0,4),17);break;
        case 10:plus_brush(63,0);plus_end();plus_header();plus_shape(0,2,false);break;
        case 11:put(plus_record(0x402d,0,8),0x7f800000);break;
        case 12:plus_record(0x402a,0,20);break;
        case 13:plus_brush(63,0);put(plus_shape(0,2,false),UINT32_MAX);break;
        case 14:plus_record(0x4008,0x8100,12);break;
        case 15:plus_record(0x4008,0x100,8);break;
        case 16:plus_shape(2,2,true)[53]=0x83;break;
        case 17:plus_shape(2,2,true);put(plus_record(0x400e,0x4000,12),0);break;
        case 18:plus_shape(2,2,true);plus_brush(0,0xff00ff00);put(plus_record(0x4014,0x8000,4),0);break;
        case 19:plus_record(0x402e,0,8);break;
        }
        plus_end();check("plus invalid",0,0,-1,nil);
    }
}
// [MS-EMFPLUS] EmfPlusRegion、EmfPlusRegionNode、Clipping Record Types。
// 两个矩形先各自决定是否取反，期望图只对点做布尔运算，不用 Quartz 合并路径。
static Byte *area_object(unsigned children,int size){
    Byte *p=plus_record(0x4008,0x407,8+size);
    xy(p,0xdbc01002,children);
    return p+8;
}
static Byte *area_rect(int mode,int x,int y,int w,int h){
    Byte *p=plus_record(0x4032,mode<<8,16);
    plus_coords(p,4,(int[]){x,y,w,h},4);
    return p;
}
static void area_band(unsigned color,int y,int h){
    Byte *p=plus_record(0x400a,0xc000,16);
    xy(p,color,1);plus_coords(p+8,2,(int[]){0,y,300,h},4);
}
static void area_path(Byte *p){
    xy(p,0xdbc01002,4);put(p+8,0x4000);
    plus_coords(p+12,2,(int[]){20,30,80,30,80,100,20,100},8);
    memcpy(p+28,(Byte[]){0,1,1,0x81},4);
}
static bool area_merge(int mode,bool a,bool b){
    return mode==5?b && !a:merged(mode,a,b);
}
static void plus_clips(void){
    for(int source=0;source<4;source++)for(int inv=0;inv<(source<2?2:4);inv++)
    for(int mode=0;mode<6;mode++)@autoreleasepool{
        sheet();plus_header();
        area_rect(inv&1?4:0,40,50,120,140);
        // 第二个框先旋转再按页面比例放大。设置后恢复原坐标，覆盖同号对象。
        memcpy(plus_record(0x402a,0,24),(float[]){0,1,-1,0,140,20},24);
        put(plus_record(0x4030,2,4),0x40000000);
        if(!source)area_rect(mode,20,30,60,70);
        else if(source==1){
            area_path(plus_record(0x4008,0x307,32));
            plus_record(0x4033,mode<<8|7,0);
        }else{
            Byte *p=area_object(inv&2?2:0,(inv&2?8:0)+(source==2?20:40));
            if(inv&2){xy(p,4,0x10000003);p+=8;}
            if(source==2){put(p,0x10000000);plus_coords(p+4,4,(int[]){20,30,60,70},4);}
            else{xy(p,0x10000001,32);area_path(p+8);}
            plus_record(0x4034,mode<<8|7,0);
        }
        plus_brush(7,0xff00ff00);
        plus_record(0x402b,0,0);put(plus_record(0x4030,2,4),0x3f800000);
        area_band(0xffff0000,0,300);plus_end();
        char name[48];snprintf(name,sizeof(name),"area %d/%d/%d",source,inv,mode);
        grid(name,^int(int x,int y){
            bool a=x>=40 && x<160 && y>=50 && y<190,b=x>=80 && x<220 && y>=80 && y<200;
            return area_merge(mode,a!=!!(inv&1),b!=!!(inv&2))?0xff0000:0xffffff;
        });
    }
    // EmfPlusFillRegion 的画刷或内联颜色。两支各自嵌一层，含无限、空和路径。
    for(int mode=1;mode<=5;mode++)for(int inv=0;inv<4;inv++)@autoreleasepool{
        sheet();plus_header();area_rect(0,20,40,200,180);
        Byte *p=area_object(6,4+8+20+8+40);
        put(p,mode);xy(p+4,3,0x10000002+(inv&1));put(p+12,0x10000000);
        plus_coords(p+16,4,(int[]){50,50,90,80},4);
        xy(p+32,3,0x10000002+(inv>>1));xy(p+40,0x10000001,32);area_path(p+48);
        memcpy(plus_record(0x402d,0,8),(float[]){10,30},8);
        plus_brush(6,0xff0000ff);
        put(plus_record(0x4013,inv&1?0x8007:7,4),inv&1?0xff0000ff:6);
        plus_end();
        grid("area fill",^int(int x,int y){
            bool a=x>=60 && x<150 && y>=80 && y<160,b=x>=30 && x<90 && y>=60 && y<130;
            return x>=20 && x<220 && y>=40 && y<220 &&
                area_merge(mode,a!=!!(inv&1),b!=!!(inv&2))?0xff:0xffffff;
        });
    }
    sheet();frame();add(28,8);box(add(30,24)+8,20,20,160,200);plus_header();
    area_rect(0,-100,0,70,300);
    memcpy(plus_record(0x4035,0,8),(float[]){160,0},8);
    put(plus_record(0x4025,0,4),13);plus_record(0x4031,0,0);
    area_band(0xff00ff00,0,80);put(plus_record(0x4025,0,4),14);
    area_rect(4,0,0,300,300);area_band(0xff0000ff,0,300);
    put(plus_record(0x4026,0,4),13);area_band(0xffff0000,80,80);
    plus_end();plus_header();area_band(0xff0000ff,160,140);plus_end();
    grid("area restore",^int(int x,int y){
        if(!in_frame(x,y) || x>=180)return 0xffffff;
        return y<80?0xff00:y>=160?0xff:x>=60 && x<130?0xff0000:0xffffff;
    });
    sheet();plus_header();area_rect(4,90,0,20,300);
    memcpy(plus_record(0x4035,0,8),(float[]){20,0},8);
    plus_pen(0,8,0xff0000ff,0,NULL,0);plus_segment();plus_end();bits(81,24,0,0x660046);
    grid("area XOR",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return y>=96 && y<104 && (x<110 || x>=130)?0xff00ff:0xffff;
    });
    sheet();add(59,8);shape(43);plus_header();area_rect(0,0,0,80,300);
    area_band(0xff0000ff,0,300);plus_end();add(60,8);add(62,24);
    grid("area GDI path",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:x<80?0xff:0xffffff;
    });
    for(int j=0;j<4;j++){
        sheet();plus_header();
        if(j<2){put(area_object(0,4),0x10000002+j);plus_record(0x4034,7,0);}
        else{area_rect(0,40,50,60,90);area_rect(j==2?3:4,40,50,60,90);}
        area_band(0xff0000ff,0,300);plus_end();
        grid("area empty",^int(int x,int y){return j==1?0xff:0xffffff;});
    }
    // 两圈同向，内圈保留开口。临时变换和重新选区不得改动区域对象。
    for(int source=0;source<2;source++)for(int inverse=0;inverse<2;inverse++){
        sheet();plus_header();
        Byte *p;
        if(source){p=area_object(0,60);xy(p,0x10000001,52);p+=8;}
        else p=plus_record(0x4008,0x307,52);
        xy(p,0xdbc01002,8);put(p+8,0x4000);
        plus_coords(p+12,2,(int[]){10,20,110,20,110,160,10,160,40,50,80,50,80,120,40,120},16);
        memcpy(p+44,(Byte[]){0,1,1,0x81,0,1,1,1},8);
        for(int j=0;j<2;j++){
            plus_record(0x4031,0,0);
            memcpy(plus_record(0x402a,0,24),(float[]){1,0,0,1,j*150,0},24);
            plus_record(source?0x4034:0x4033,inverse?0x407:7,0);
            Byte *band=plus_record(0x400a,0xc000,16);
            xy(band,0xffff0000,1);plus_coords(band+8,2,(int[]){0,0,150,200},4);
        }
        plus_end();
        grid("area rings",^int(int x,int y){
            x%=150;
            bool ring=x>=10 && x<110 && y>=20 && y<160 && !(x>=40 && x<80 && y>=50 && y<120);
            return y<200 && ring!=inverse?0xff0000:0xffffff;
        });
    }
    for(int j=0;j<3;j++){
        sheet();plus_header();
        Byte *p=area_object(0,56);xy(p,0x10000001,48);xy(p+8,0xdbc01002,4);
        plus_coords(p+20,4,(int[]){40,200,40,40,240,40,240,200},8);
        memcpy(p+52,(Byte[]){0,3,3,0x83},4);
        plus_record(0x4034,7,0);area_band(0xff0000ff,0,300);plus_end();
        check("area cubic",140,(int[]){65,100,210}[j],j==1?0xff:0xffffff,nil);
    }
    for(int j=0;j<23;j++){
        sheet();plus_header();
        switch(j){
        case 0:plus_record(0x4031,0,4);break;
        case 1:plus_record(0x4032,0,12);break;
        case 2:area_rect(6,1,2,3,4);break;
        case 3:put(area_rect(0,1,2,3,4),0x7fc00000);break;
        case 4:plus_record(0x4033,64,0);break;
        case 5:plus_brush(7,0);plus_record(0x4034,7,0);break;
        case 6:plus_record(0x4035,0,4);break;
        case 7:put(plus_record(0x4035,0,8),0x7f800000);break;
        case 8:put(area_object(0,4),0x10000000);break;
        case 9:xy(area_object(2,8),1,0x10000003);break;
        case 10:xy(area_object(0,8),0x10000001,UINT32_MAX);break;
        case 11:put(area_object(0,4),0x10000004);break;
        case 12:put(area_object(0,8),0x10000002);break;
        case 13:put(plus_record(0x4013,0x8007,4),0xffff0000);break;
        case 14:put(area_object(0,4),0x10000002);plus_end();plus_header();plus_record(0x4034,7,0);break;
        case 15:put(plus_record(0x4030,2,4),0x40000000);plus_record(0x4035,0,8);break;
        case 16:{
            Byte *p=area_object(260,1044);
            for(int k=0;k<261;k++)put(p+4*k,k<130?1:0x10000002);
            break;
        }
        case 17:put(area_object(0,4),0x10000003);plus_record(0x4033,7,0);break;
        case 18:xy(area_object(0,12),0x10000001,4);break;
        case 19:put(area_rect(0,1,2,3,4)+12,0x7fc00000);break;
        case 20:area_rect(0,1,2,3,4);put(plus_record(0x4009,0,4),0xff000000);break;
        case 21:put(area_object(0,4),0x10000003);plus_record(0x4034,7,4);break;
        case 22:area_rect(0,1,2,3,4);put(plus_record(0x4035,0,8),0x501502f9);break;
        }
        plus_end();check("area invalid",0,0,-1,nil);
    }
}
// [MS-EMF] EMR_SCALEVIEWPORTEXTEX、EMR_SCALEWINDOWEXTEX。每轴先分子再分母。
static Byte *scale_record(int kind,int xn,int xd,int yn,int yd){
    Byte *p=add(kind,24);
    xy(p+8,xn,xd);xy(p+16,yn,yd);
    return p;
}
static void mapped_box(const char *name,int left,int top,int right,int bottom){
    grid(name,^int(int x,int y){
        return x>=left && x<right && y>=top && y<bottom?0xff0000:0xffffff;
    });
}
static void mappings(void){
    // Window/dc_map_1～6 的 wext、vext、sw、sv、s0、w0 均成功且范围不动。
    // 每种物理单位都画半英寸，原点平移后纸上可见的部分应当完全一致。
    const int half[]={0,300,127,1270,50,500,720,127};
    for(int mode=1;mode<=7;mode++)for(int variant=0;variant<(mode==7?1:5);variant++){
        sheet();state(17,mode);
        xy(add(10,16)+8,10,20);xy(add(12,16)+8,35,mode==1?25:275);
        if(variant==1 || variant==4){xy(add(9,16)+8,300,200);xy(add(11,16)+8,100,-150);}
        if(variant==2 || variant==4)scale_record(32,3,2,5,4);
        if(variant==3 || variant==4)scale_record(31,2,3,7,2);
        if(variant==4){scale_record(32,1,0,1,1);xy(add(9,16)+8,0,5);}
        box(add(43,24)+8,10,20,half[mode],half[mode]);
        char name[40];snprintf(name,sizeof(name),"map fixed %d/%d",mode,variant);
        mapped_box(name,35,mode==1?25:0,300,mode==1?300:275);
    }

    // Window/dc_map_7、8：100/-150 等比取 100/-67。照原题先缩放窗口，
    // 再缩放视口，两轴最后是 66/-37 或 66/-525。取整个窗口或它的五分之一。
    for(int mode=7;mode<=8;mode++)for(int scaled=0;scaled<2;scaled++){
        sheet();state(17,mode);xy(add(9,16)+8,300,200);xy(add(11,16)+8,100,-150);
        xy(add(10,16)+8,10,20);xy(add(12,16)+8,5,233);
        if(scaled){scale_record(32,3,2,5,4);scale_record(31,2,3,7,2);}
        box(add(43,24)+8,10,20,scaled?450:300,scaled?(mode==7?250:50):200);
        int height=mode==7?(scaled?37:67):(scaled?105:150);
        char name[40];snprintf(name,sizeof(name),"map windows %d/%d",mode,scaled);
        mapped_box(name,5,233-height,scaled?71:105,233);
    }

    // 给两个方向分别换符号、交换长短边。按已知整数比例反算，另叠加世界变换和裁剪。
    for(int mode=7;mode<=8;mode++)for(int signs=0;signs<16;signs++)
    for(int swap=0;swap<2;swap++)for(int op=0;op<4;op++){
        int wx=signs&1?-1:1,wy=signs&2?-1:1,vx=signs&4?-1:1,vy=signs&8?-1:1;
        int sx=wx*vx,sy=wy*vy;
        sheet();state(17,mode);
        xy(add(9,16)+8,wx*120,wy*120);xy(add(11,16)+8,vx*120,vy*120);
        xy(add(10,16)+8,8,-6);xy(add(12,16)+8,150,150);
        if(op&1){
            scale_record(32,swap?-1:3,swap?-2:2,swap?3:-1,swap?2:-2);
        }else scale_record(31,swap?6:-2,swap?3:-3,swap?-2:6,swap?-3:3);
        // 自由比例为 2 和 2/3，等比取较小值。平移、交换两轴后仍落在整数边界。
        int dx=sx*(mode==8 && swap?6:2),dy=sy*(mode==8 && !swap?6:2);
        if(op&2){
            memcpy(add(35,32)+8,(float[]){0,1,1,0,8,-6},24);
            box(add(30,24)+8,18,6,21,30);
            box(add(43,24)+8,12,15,36,30);
        }else box(add(43,24)+8,23,12,21,21);
        int x0=150+5*dx,x1=150+12*dx,y0=150+6*dy,y1=150+13*dy;
        char name[48];snprintf(name,sizeof(name),"map grid %d/%d/%d/%d",mode,signs,swap,op);
        mapped_box(name,MIN(x0,x1),MIN(y0,y1),MAX(x0,x1),MAX(y0,y1));
    }

    // SaveDC 包含模式、原点和两个范围。恢复后再缩放，并用 XOR 重读先前的图。
    sheet();state(17,8);xy(add(9,16)+8,20,30);xy(add(11,16)+8,60,60);
    xy(add(12,16)+8,10,20);add(33,8);state(17,1);xy(add(12,16)+8,0,0);
    box(add(43,24)+8,40,40,120,120);state(34,-1);
    scale_record(32,3,2,1,1);scale_record(31,1,1,2,1);
    state(20,7);box(add(43,24)+8,35,15,60,30);
    grid("map restore XOR",^int(int x,int y){
        int base=x>=40 && x<160 && y>=40 && y<160?0xff0000:0xffffff;
        return x>=80 && x<200 && y>=80 && y<200?base^0xff0000:base;
    });
    // [MS-EMF] MM_ANISOTROPIC 保留已有范围。用缩放后的视口平移剪区，再改回 MM_TEXT。
    sheet();state(17,7);xy(add(9,16)+8,60,30);xy(add(11,16)+8,120,120);
    box(add(30,24)+8,10,20,40,30);
    state(17,8);scale_record(31,-3,2,2,1);offset_clip(-10,15);state(17,1);shape(43);
    mapped_box("map clip",50,100,130,160);
    // 乘积超过 32 位，除完还能装下。负值向零截断。
    sheet();state(17,8);xy(add(9,16)+8,INT32_MIN,INT32_MAX);
    scale_record(32,3,INT32_MAX,5,INT32_MAX);xy(add(11,16)+8,-30,50);
    scale_record(31,5,4,-4,-3);box(add(43,24)+8,3,5,9,10);
    mapped_box("map wide",37,66,148,198);
    for(int kind=31;kind<=32;kind++)for(int j=0;j<10;j++){
        sheet();state(17,8);
        if(j<4)add(kind,8+4*j);
        else if(j<8)put(scale_record(kind,1,1,1,1)+8+4*(j-4),0);
        else if(j==8){xy(add(kind==31?11:9,16)+8,2,3);scale_record(kind,INT32_MAX,1,1,1);}
        else scale_record(kind,1,1,1,2);
        shape(43);check("map invalid scale",0,0,-1,nil);
    }
    for(int j=0;j<6;j++){
        sheet();state(17,j<4?7:j==4?0:9);
        if(j<4)xy(add(j&1?9:11,16)+8,j>=2?1:0,j<2?1:0);
        shape(43);check("map invalid mode or extent",0,0,-1,nil);
    }
}

static void clips(void){
    sheet();offset_clip(90,50);shape(43);
    grid("offset none",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    sheet();frame();offset_clip(-20,30);box(add(43,24)+8,0,0,300,300);
    grid("offset hole",^int(int x,int y){return in_frame(x+20,y-30)?0xff0000:0xffffff;});
    // 先选纸外区域，再挪回纸内。视口原点不计入位移。
    sheet();box(add(30,24)+8,-60,20,40,40);
    state(17,8);xy(add(11,16)+8,2,3);xy(add(12,16)+8,50,30);
    offset_clip(60,20);box(add(43,24)+8,0,0,100,100);
    grid("offset scaled",^int(int x,int y){
        return x>=60 && x<100 && y>=80 && y<120?0xff0000:0xffffff;
    });
    sheet();frame();add(28,8);rgn(75,5,60);clear_clip();shape(43);
    grid("meta reset",^int(int x,int y){return in_frame(x,y)?0xff0000:0xffffff;});
    sheet();frame();add(28,8);offset_clip(50,0);rgn(75,5,20);offset_clip(40,0);add(28,8);
    clear_clip();state(20,7);shape(43);
    grid("meta twice XORPEN",^int(int x,int y){
        return in_frame(x,y) && x>=60 && x<180 && y<160?0xffff:0xffffff;
    });
    sheet();frame();add(28,8);add(33,8);rgn(75,5,60);add(33,8);
    box(add(29,24)+8,120,40,60,120);add(28,8);
    bits(81,24,0,0x660046);state(34,1);bits(81,24,0,0x660046);
    grid("meta restore SRCINVERT",^int(int x,int y){
        return in_frame(x,y) && !(x>=60 && x<120 && y<160)?0xffff:0xffffff;
    });
    // 区域中间的竖缝不能让四邻域填色越过去，即便换过程序裁剪。
    sheet();shape(30);box(add(29,24)+8,100,40,20,160);add(28,8);
    rgn(75,5,60);pour(70,100);
    grid("meta flood",^int(int x,int y){
        return x>=60 && x<100 && y>=40 && y<160?0xff0000:0xffffff;
    });
    sheet();frame();add(28,8);box(add(30,24)+8,90,90,10,10);add(28,8);
    clear_clip();bits(81,24,0,0x660046);shape(43);
    grid("empty meta",^int(int x,int y){return 0xffffff;});
    sheet();add(59,8);shape(43);box(add(43,24)+8,80,80,40,40);add(60,8);
    state(67,5);add(28,8);clear_clip();pour(60,60);
    grid("meta path",^int(int x,int y){return in_frame(x,y)?0xff0000:0xffffff;});
    sheet();rgn(75,5,40);rgn(75,3,40);shape(43);
    grid("empty XOR",^int(int x,int y){return 0xffffff;});
    sheet();add(59,8);shape(43);frame();add(60,8);add(62,24);
    grid("clip during path",^int(int x,int y){return in_frame(x,y)?0xff0000:0xffffff;});
    // 微软 SetWorldTransform：设备点 (x+y,y)。变换之前的裁剪仍在设备坐标。
    sheet();frame();
    float shear[]={1,0,1,1,0,0};
    memcpy(add(35,32)+8,shear,sizeof(shear));pour(0,60);
    grid("sheared flood",^int(int x,int y){return in_frame(x,y)?0xff0000:0xffffff;});
    sheet();frame();add(28,8);rgn(75,5,40);
    memcpy(add(35,32)+8,shear,sizeof(shear));offset_clip(-5,20);
    put(add(36,36)+32,1); // 改回单位变换
    shape(43);
    grid("sheared offset",^int(int x,int y){
        return in_frame(x,y) && x>=55 && x<175 && y>=60 && y<180?0xff0000:0xffffff;
    });
    // Window/clip_ext_fresh_*：元区域收下前一次运算后，再从无程序裁剪开始。
    for(int a=1;a<=5;a++)for(int b=1;b<=5;b++)@autoreleasepool{
        char name[32];snprintf(name,sizeof(name),"layers %d/%d",a,b);
        sheet();frame();add(28,8);rgn(75,5,40);rgn(75,a,100);offset_clip(-20,10);add(28,8);
        rgn(75,b,90);bits(81,24,0,0x660046);
        grid(name,^int(int x,int y){
            bool first=merged(a,x>=20 && x<140,x>=80 && x<200) && y>=50 && y<170;
            bool second=merged(b,true,x>=90 && x<210 && y>=40 && y<160);
            return in_frame(x,y) && first && second?0xffff:0xffffff;
        });
    }
    sheet();add(26,12);check("short OffsetClipRgn",0,0,-1,nil);
}
// [MS-EMF] EMR_STRETCHBLT、EMR_STRETCHDIBITS。两种行序写同一张 8×8 图，每点颜色不同。
static int swatch(int x,int y){
    return ((x*73+y*29)&255)<<16 | ((x*19+y*103)&255)<<8 | ((x*97+y*47)&255);
}
static void stretch_picture(int type,bool up,unsigned op,int dx,int dy,int dw,int dh,int sx,int sy,int w,int h){
    Byte *p=bytes+length;
    bits(type,32,0,op);
    bool dib=type==81;
    if(!dib){put(p+52,0x3f800000);put(p+64,0x3f800000);}
    xy(p+24,dx,dy);xy(p+(dib?72:32),dw,dh);
    xy(p+(dib?32:44),sx,sy);xy(p+(dib?40:100),w,h);
    Byte *b=p+(dib?80:108);
    put(b+8,up?-8:8);
    for(int y=0;y<8;y++)for(int x=0;x<8;x++)put(b+40+32*(up?y:7-y)+4*x,swatch(x,y));
}
// Window/stretch_mirror、stretch_tall、stretch_dibits。反推参数让四种符号都落在同一框内。
// 来源刻意偏心，区分从下边和从上边量的 y。异或白底另走局部回放。
static void stretch_pages(void){
    for(int type=77;type<=81;type+=4)for(int up=0;up<2;up++)for(int op=0;op<2;op++)
    for(int sign=0;sign<16;sign++)@autoreleasepool{
        bool dx=sign&1,dy=sign&2,sx=sign&4,sy=sign&8;
        int x=dx?(sx?106:105):100,y=dy?(sy?104:103):100;
        int u=sx?(dx?7:6):1,v=sy?(dy?5:4):1;
        sheet();state(21,3);
        stretch_picture(type,up,op?0x660046:0xcc0020,x,y,dx?-6:6,dy?-4:4,u,v,sx?-6:6,sy?-4:4);
        char name[64];snprintf(name,sizeof(name),"mirror %d up=%d xor=%d sign=%d",type,up,op,sign);
        grid(name,^int(int i,int j){
            if(i<100||i>=106||j<100||j>=104)return 0xffffff;
            return swatch(dx==sx?i-99:106-i,(type==81?3:1)+(dy==sy?j-100:103-j))^(op?0xffffff:0);
        });
    }
    // Window/stretch_rop past、stretch_mirror src。越界的部分留白，镜像只翻剩下的来源。
    for(int type=77;type<=81;type+=4)for(int op=0;op<2;op++)for(int side=0;side<4;side++){
        sheet();state(21,3);
        int sx=side==0?-2:side==1?8:2,sy=side==2?-2:side==3?6:2;
        stretch_picture(type,true,op?0x660046:0xcc0020,80,80,8,8,sx,sy,side==1?-4:4,4);
        grid("enlarge cut",^int(int i,int j){
            if(i<80||i>=88||j<80||j>=88)return 0xffffff;
            int x=side==1?7-(i-80)/2:sx+(i-80)/2,y=(type==81?4-sy:sy)+(j-80)/2;
            if((side==1 && i>=86)||x<0||x>=8||y<0||y>=8)return 0xffffff;
            return swatch(x,y)^(op?0xffffff:0);
        });
    }
    // Window/stretch_combine_1、_2、stretch_shrink、stretch_halftone。8→4 四对，按位合并或平均。
    // 两轴都缩小，先取色再做光栅运算。默认 BLACKONWHITE 和保存后恢复的模式也各画一遍。
    for(int type=77;type<=81;type+=4)for(int mode=0;mode<=4;mode++)for(int op=0;op<2;op++)
    for(int sign=0;sign<4;sign++)@autoreleasepool{
        sheet();if(mode)state(21,mode);
        add(33,8);state(21,mode==2?1:2);state(34,-1);
        stretch_picture(type,false,op?0x660046:0xcc0020,sign&1?103:100,sign&2?103:100,
                        sign&1?-4:4,sign&2?-4:4,0,0,8,8);
        char name[64];snprintf(name,sizeof(name),"shrink %d mode=%d xor=%d sign=%d",type,mode,op,sign);
        grid(name,^int(int i,int j){
            if(i<100||i>=104||j<100||j>=104)return 0xffffff;
            int x=(i-100)*2,y=(j-100)*2;
            if(sign&1)x=6-x;
            if(sign&2)y=6-y;
            int a=swatch(x,y),b=swatch(x+1,y),c=swatch(x,y+1),d=swatch(x+1,y+1);
            int v=a&b&c&d;
            if(mode==2)v=a|b|c|d;
            if(mode==3)v=swatch(x+!(sign&1),y+!(sign&2));
            if(mode==4){
                v=0;
                for(int k=0;k<24;k+=8)v|=(((a>>k&255)+(b>>k&255)+(c>>k&255)+(d>>k&255))/4)<<k;
            }
            return v^(op?0xffffff:0);
        });
    }
    // Window/stretch_pick 和 sc_draw_half。只少一个点时 StretchBlt 去尾，DIB 仍取中点。
    for(int type=77;type<=81;type+=4){
        sheet();state(21,3);stretch_picture(type,true,0xcc0020,100,100,2,2,0,type==81?5:0,3,3);
        grid("shrink one",^int(int i,int j){
            if(i<100||i>=102||j<100||j>=102)return 0xffffff;
            return swatch((i-100)*(type==81?2:1),(j-100)*(type==81?2:1));
        });
    }
    // Window/stretch_combine_1、_2、stretch_pick 的 8→3。合到第 1、4、6 点，不取尾点。
    // 先把逻辑目标放大到设备尺寸，再受 DC 裁剪。单独量左上、右下，防止按可见宽度重算组。
    for(int mode=1;mode<=3;mode++)for(int op=0;op<2;op++)for(int cut=0;cut<2;cut++){
        sheet();state(21,mode);state(17,8);xy(add(9,16)+8,2,1);xy(add(11,16)+8,1,2);
        if(cut)box(add(30,24)+8,202,51,4,2);
        stretch_picture(77,true,op?0x660046:0xcc0020,200,50,6,4,0,0,8,8);
        grid("shrink mapped",^int(int i,int j){
            if(i<100+cut||i>=103||j<100+2*cut||j>=108-2*cut)return 0xffffff;
            int stop=(int[]){1,4,6}[i-100],first=(int[]){0,2,5}[i-100],v=swatch(stop,j-100);
            for(int k=first;k<stop;k++){
                if(mode==1)v&=swatch(k,j-100);
                if(mode==2)v|=swatch(k,j-100);
            }
            return v^(op?0xffffff:0);
        });
    }
    // Window/stretch_rop。两条命令各自镜像并合点，第二条要从第一条的输出读异或底图。
    sheet();state(21,3);
    stretch_picture(81,true,0xcc0020,103,100,-4,4,0,0,8,8);
    stretch_picture(77,false,0x660046,100,103,4,-4,0,0,8,8);
    grid("shrink replay",^int(int i,int j){
        if(i<100||i>=104||j<100||j>=104)return 0xffffff;
        return swatch(6-2*(i-100),1+2*(j-100))^swatch(1+2*(i-100),6-2*(j-100));
    });
    sheet();state(21,5);check("unknown stretch mode",0,0,-1,nil);
    sheet();stretch_picture(77,false,0xcc0020,100,100,4,4,INT_MIN,0,8,8);
    grid("outside source",^int(int i,int j){return 0xffffff;});
    sheet();stretch_picture(81,true,0xcc0020,100,100,4,4,7,0,INT_MIN,8);
    check("oversize source",0,0,-1,nil);
}
// [MS-EMF] CreatePalette、SelectPalette、SetPaletteEntries、ResizePalette。
// 颜色照真机 Palette/brush_mem32、pixels_mem32、dib_table_short、PalUse/brush_*。
static Byte *make_palette(unsigned id,int count){
    Byte *p=add(49,16+4*count);
    xy(p+8,id,0x300+(count<<16));
    for(int k=0;k<count;k++)put(p+16+4*k,(k*3&255)|((255-k)&255)<<8|(k*7&255)<<16);
    return p;
}
static void change_entry(unsigned id,unsigned index,unsigned color){
    Byte *p=add(50,24);xy(p+8,id,index);xy(p+16,1,color);
}
static void indexed_brush(unsigned color){
    Byte *p=add(39,24);put(p+8,5);put(p+16,color);state(37,5);
}
static int palette_rgb(int k){
    return ((k*3&255)<<16)|((255-k)&255)<<8|(k*7&255);
}
// 颜色表恰好两个 WORD，第二项指向给定调色板编号。图案画刷要等画的时候才知道选了哪张表。
static Byte *indexed_bits(int type,int depth,int fmt,int index,unsigned op){
    Byte *p=bytes+length;
    bits(type,depth,fmt,op);
    int k=type==94?16:type==80||type==81?48:type==79?96:84;
    put(p+(k==48?64:k-4),1);
    put(p+k+4,44);
    put(p+u(p+k)+40,(unsigned)index<<16);
    return p;
}
// Palette/dib_to_device、dib_table_short。15×16 个点，故意打乱 WORD 表，
// 检查高位在前、上下两种存储方向和填到行尾的字节。普通纸和黑白纸各量一遍。
static void palette_matrix(void){
    for(int depth=1;depth<=8;depth=depth==1?4:depth*2)
    for(int up=0;up<2;up++)for(int gray=0;gray<2;gray++)@autoreleasepool {
        int count=1<<depth,stride=((15*depth+31)/32)*4,info=40+2*count;
        sheet();make_palette(4,256);state(48,4);
        Byte *p=add(81,80+info+16*stride),*b=p+80;
        xy(p+24,40,40);xy(p+40,15,16);xy(p+48,80,info);xy(p+56,80+info,16*stride);
        xy(p+64,1,0xcc0020);xy(p+72,15,16);
        put(b,40);xy(b+4,15,up?-16:16);put(b+12,1+(depth<<16));
        for(int j=0;j<count;j++){
            uint16_t index=255-13*j;
            memcpy(b+40+2*j,&index,2);
        }
        for(int y=0;y<16;y++){
            Byte *line=b+info+(up?y:15-y)*stride;
            for(int x=0;x<15;x++)line[x*depth/8]|=((16*y+x)%count)<<(8-depth-x*depth%8);
            line[stride-1]|=depth==1?0xff:depth==4?0x0f:0xff;
        }
        grayscale=gray;
        char name[80];snprintf(name,sizeof(name),"palette matrix depth=%d up=%d gray=%d",depth,up,gray);
        grid(name,^int(int x,int y){
            if(x<40 || x>=55 || y<40 || y>=56)return 0xffffff;
            int k=(16*(y-40)+x-40)%count,c=palette_rgb((255-13*k)&255);
            int l=(299*(c>>16)+587*(c>>8&255)+114*(c&255)+500)/1000;
            return gray?l*0x010101:c;
        });
        grayscale=false;
    }
}
static void palette_pages(void){
    char name[100];
    for(int k=0;k<16;k++)for(int kind=0;kind<6;kind++)@autoreleasepool {
        sheet();make_palette(4,16);state(48,4);add(52,8);
        unsigned ref=0x01000000+k;
        switch(kind){
        case 0:indexed_brush(ref);shape(43);break;
        case 1:{
            Byte *p=bytes+length;plain_pen(0,8);put(p+24,ref);line();break;
        }
        case 2:{
            Byte *p=extended_pen(0x12200,10,0,NULL);put(p+40,ref);line();break;
        }
        case 3:{
            Byte *p=add(15,20);xy(p+8,100,100);put(p+16,ref);break;
        }
        case 4:
            indexed_brush(ref);state(37,0x80000005);
            rgn(71,0,40);put(bytes+length-80+28,5);break;
        case 5:state(25,ref);bits(93,1,0,0);state(37,3);shape(43);break;
        }
        snprintf(name,sizeof(name),"palette ink kind=%d index=%d",kind,k);
        check(name,100,100,palette_rgb(k),nil);
    }
    // PalUse/saved、Palette/set_tail、resize_4、resize_8。保存的是选择，表的内容可以变。
    for(int k=0;k<16;k++)@autoreleasepool {
        sheet();make_palette(4,16);make_palette(6,16);
        indexed_brush(0x01000000+k);state(48,4);
        box(add(43,24)+8,0,0,60,300);add(33,8);
        state(48,6);change_entry(6,k,0x043355aa);change_entry(4,k,0x01ff0080);
        box(add(43,24)+8,60,0,60,300);state(34,-1);
        box(add(43,24)+8,120,0,60,300);
        xy(add(51,16)+8,4,4);box(add(43,24)+8,180,0,60,300);
        xy(add(51,16)+8,4,16);box(add(43,24)+8,240,0,60,300);
        snprintf(name,sizeof(name),"palette changes %d",k);
        grid(name,^int(int x,int y){
            int bands[]={palette_rgb(k),0xaa5533,0x8000ff,k<4?0x8000ff:palette_rgb(0),k<4?0x8000ff:0};
            return bands[x/60];
        });
    }
    for(int kind=0;kind<5;kind++)for(int fmt=0;fmt<5;fmt++)for(int j=0;j<6;j++)@autoreleasepool {
        int type=(int[]){77,80,81,94,76}[kind],depth=(int[]){1,4,8,4,8}[fmt];
        int index=(int[]){0,3,15,16,37,65535}[j],k=index%16;
        sheet();make_palette(4,16);
        if(type!=94)state(48,4);
        Byte *p=indexed_bits(type,depth,fmt<3?0:fmt==3?2:1,index,0xcc0020);
        int edge=type==80||type==76?48:200;
        if(type==76)xy(p+32,8,8);
        if(type==94){state(37,3);state(48,4);shape(43);}
        snprintf(name,sizeof(name),"palette DIB %d fmt=%d index=%d",type,fmt,index);
        grid(name,^int(int x,int y){return x>=40 && x<edge && y>=40 && y<edge?palette_rgb(k):0xffffff;});
    }
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x1000005);
    state(48,0x8000000f);shape(43);check("palette default",100,100,0x800080,nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x100012c);
    shape(43);check("palette missing",100,100,palette_rgb(0),nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x0214fa09);
    shape(43);check("palette rgb",100,100,0x09fa14,nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x1000004);shape(43);
    change_entry(4,4,0xff);indexed_bits(81,4,0,4,0x660046);
    grid("palette replay",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?(palette_rgb(4)^0xff0000):0xffffff;
    });
    sheet();make_palette(4,16);state(48,4);indexed_bits(94,8,0,5,0);state(37,3);
    change_entry(4,5,0x0000ff);shape(43);check("palette pattern change",100,100,0xff0000,nil);
    for(int k=0;k<16;k++){
        sheet();make_palette(4,16);state(48,4);change_entry(4,k,0x02000010+k);
        indexed_bits(81,8,0,k,0xcc0020);
        int vga[]={0,0x800000,0x008000,0x808000,0x000080,0x800080,0x008080,0x808080,
                  0xc0c0c0,0xff0000,0x00ff00,0xffff00,0x0000ff,0xff00ff,0x00ffff,0xffffff};
        snprintf(name,sizeof(name),"palette explicit %d",k);
        check(name,100,100,vga[k],nil);
    }
    palette_matrix();
    sheet();make_palette(4,16);state(48,4);indexed_brush(UINT32_MAX);
    shape(43);check("palette invalid COLORREF",100,100,palette_rgb(0),nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x1000001);
    state(48,0x8000000f);state(40,4);make_palette(4,2);state(48,4);
    change_entry(4,1,0x3344cc);shape(43);check("palette reuse",100,100,0xcc4433,nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x100000f);
    Byte *tail=add(50,28);xy(tail+8,4,15);put(tail+16,2);xy(tail+20,0x3344cc,0xff);
    change_entry(4,UINT32_MAX,255);shape(43);check("palette partial",100,100,0xcc4433,nil);
    sheet();make_palette(4,16);state(48,4);indexed_bits(94,1,0,0,0);state(37,3);
    grayscale=true;shape(43);check("palette gray pattern",100,100,0x969696,nil);grayscale=false;
    sheet();make_palette(4,16);state(48,4);state(24,0x1000005);
    Byte *mono=bytes+length;bits(93,1,0,0);memset(mono+72,0,32);
    state(37,3);shape(43);check("palette text mono",100,100,palette_rgb(5),nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x1000000);
    bits(81,24,0,0xf00021);check("palette PATCOPY",100,100,0x00ff00,nil);
    sheet();make_palette(4,16);state(48,4);indexed_brush(0x1000003);
    xy(add(51,16)+8,4,1024);xy(add(51,16)+8,4,1025);
    change_entry(4,1023,0x3344cc);indexed_bits(81,8,0,1023,0xcc0020);
    check("palette resize limit",100,100,0xcc4433,nil);
    for(int bad=0;bad<9;bad++){
        sheet();Byte *p=make_palette(4,16);state(48,4);
        switch(bad){
        case 0:put(p+12,0x110300);break;
        case 1:put(p+12,0x300);break;
        case 2:put(p+12,0x100301);break;
        case 3:state(48,2);break;
        case 4:state(48,65536);break;
        case 5:state(48,0x8000000f);state(40,4);state(48,4);break;
        case 6:change_entry(4,7,0);put(bytes+length-8,UINT32_MAX);break;
        case 7:put(indexed_bits(81,8,0,1,0xcc0020)+52,43);break;
        case 8:put(indexed_bits(94,4,0,1,0)+20,43);break;
        }
        snprintf(name,sizeof(name),"palette invalid %d",bad);check(name,0,0,-1,nil);
    }
}

// 真机 Window/dibdraw_tile_*（w_dibdraw.h）。九个色号放大成可分辨的红色阶。
// --tile-answers 从标准输入读真机的 25 行；常规卷按每个可见横段的起点独立算一遍。
static void pattern_blt(int x,int y,int w,int h,unsigned op){
    Byte *p=add(76,100);xy(p+24,x,y);xy(p+32,w,h);put(p+40,op);
    memcpy(p+52,(float[]){1,0,0,1,0,0},24);
}
static void nine_brush(bool bottom){
    Byte *p=add(94,108);
    put(p+8,3);xy(p+16,32,40);xy(p+24,72,36);put(p+32,40);
    xy(p+36,3,bottom?3:-3);put(p+44,0x200001);put(p+52,36);
    for(int y=0;y<3;y++)for(int x=0;x<3;x++)
        put(p+72+12*(bottom?2-y:y)+4*x,(1+3*y+x)*0x190000);
    state(37,3);
}
// 微软 ExtFloodFill、[MS-EMF] EMR_EXTFLOODFILL。用 BLACKNESS
// 明确给出答卷里的边界点，避开 Rectangle 的边线取整。
static void spill(int x,int y,unsigned color,int mode){
    Byte *p=add(53,24);xy(p+8,x,y);xy(p+16,color,mode);
}
static void wall(int x,int y,int w,int h){pattern_blt(x,y,w,h,0x42);}
static void flood_answers(bool answers){
    char line[1024]={0};
    if(answers && !fgets(line,sizeof(line),stdin)){errors++;return;}
    for(int step=0;step<3;step++)@autoreleasepool {
        const char *name=(const char *[]){"border=1 ","surface=1 ","hatch=1 "}[step];
        const char *want=strstr(line,name);
        if(answers){
            if(!want){errors++;return;}
            want+=strlen(name);
            if(strspn(want,"br#./")!=(step==1?34:246)){errors++;return;}
        }
        sheet();
        wall(2,2,5,1);wall(8,2,6,1);wall(2,10,12,1);wall(2,3,1,7);wall(13,3,1,7);
        wall(5,5,4,1);wall(5,7,4,1);wall(5,6,1,1);wall(8,6,1,1);
        Byte *p=add(39,24);put(p+8,3);put(p+16,0xff0000);state(37,3);
        spill(3,3,0,0);
        if(step)pour(6,6);
        if(step==2){
            p=add(39,24);xy(p+8,4,2);xy(p+16,255,4);state(37,4);state(18,1);
            spill(3,3,0xff0000,1);
        }
        grid(name,^int(int x,int y){
            if(answers && (step==1?(x>=4 && x<10 && y>=4 && y<9):(x<18 && y<13))){
                char c=want[step==1?(y-4)*7+x-4:y*19+x];
                return c=='b'?255:c=='#'?0:c=='r'?0xff0000:c=='.'?0xffffff:-1;
            }
            if((x>=2 && x<14 && ((y==2 && x!=7) || y==10)) ||
               (y>=3 && y<10 && (x==2 || x==13)))return 0;
            if(x>=5 && x<9 && y>=5 && y<8){
                if(y!=6 || x==5 || x==8)return 0;
                if(!step)return 0xffffff;
            }
            return step==2 && (x%8==4 || y%8==3)?0xff0000:255;
        });
    }
}
static void flood_pages(void){
    flood_answers(false);
    // 同一面墙分别用像素、元区域、程序剪区挡住。开一个缺口才能流到另一侧。
    // 局部取反会再访问以前填过的区域，跨孔的图案不能从回贴框左边起算。
    for(int barrier=0;barrier<3;barrier++)for(int flags=0;flags<16;flags++)
    for(int kind=0;kind<4;kind++)@autoreleasepool {
        bool gap=flags&1,reverse=flags&2,border=flags&4,replay=flags&8;
        int height=gap?299:300;
        sheet();
        if(!barrier)wall(110,0,1,height);
        else{
            box(add(29,24)+8,110,0,1,height);
            if(barrier==1)add(28,8);
        }
        if(kind==1)nine_brush(reverse);
        if(kind>=2){
            Byte *p=add(39,24);xy(p+8,3,2);xy(p+16,255,4);state(37,3);
            state(25,0xff00);state(18,kind==2?1:2);
        }
        xy(add(13,16)+8,31,5);
        add(33,8);
        if(reverse)memcpy(add(35,32)+8,(float[]){-1,0,0,1,300,0},24);
        spill(20,20,border?0:0xffffff,!border);
        state(34,-1);
        if(replay)pattern_blt(61,80,160,40,0x550009);
        char name[64];snprintf(name,sizeof(name),"flood %d/%d/%d",barrier,flags,kind);
        grid(name,^int(int x,int y){
            if(x==110 && y<height){
                // DSTINVERT 也会翻转实画的黑墙。两种剪区仍挡着后续的运算。
                return barrier || (replay && y>=80 && y<120)?0xffffff:0;
            }
            int rgb=0xffffff;
            if(gap || (x>110)==reverse){
                rgb=0xff0000;
                if(kind==1){
                    int left=x>110 && y<height?111:0;
                    int col=((unsigned)(left-31)%3+x-left)%3;
                    rgb=(1+3*((y+1)%3)+col)*0x190000;
                }
                if(kind>=2 && x%8!=3 && y%8!=0)rgb=kind==2?0xffffff:0xff00;
            }
            return replay && x>=61 && x<221 && y>=80 && y<120?rgb^0xffffff:rgb;
        });
    }
    // 从对角线不能漏出去。用第二次填色查第一次留下的洞和上一层缓存。
    sheet();wall(0,149,150,1);wall(150,150,150,1);
    pour(0,299);state(37,0x80000004);pour(0,0);
    grid("flood corners",^int(int x,int y){return y>=(x<150?150:151)?0xff0000:0;});
    sheet();wall(90,0,1,300);spill(10,20,0x01000000,0);
    grid("flood palette border",^int(int x,int y){return x<90?0xff0000:x==90?0:0xffffff;});
    sheet();wall(90,0,1,300);grayscale=true;pour(25,25);
    grid("flood gray",^int(int x,int y){return x<90?0x4c4c4c:x==90?0:0xffffff;});
    grayscale=false;
    // 只涂黑墙内的 160×160，PDF 里也应只有这一块图。单色刷按文字色、背景色取色。
    sheet();wall(39,39,162,1);wall(39,200,162,1);wall(39,40,1,160);wall(200,40,1,160);
    Byte *mono=bytes+length;bits(93,1,0,0);
    for(int j=0;j<8;j++)mono[72+4*j]=j%2?0x55:0xaa;
    state(37,3);state(24,255);state(25,0xff0000);xy(add(13,16)+8,72,19);pour(100,100);
    grid("flood small",^int(int x,int y){
        if(x<39 || x>200 || y<39 || y>200)return 0xffffff;
        if(x==39 || x==200 || y==39 || y==200)return 0;
        return (x+y)%2?0xff0000:255;
    });
    // 同一条蓝线在找白底时挡路、找黑边时不挡。起点在黑边或错色上不落墨，
    // 紧接着的局部反色仍要读到原图。见 Window/be_flood 的 again、onborder。
    for(int mode=0;mode<2;mode++){
        sheet();wall(210,0,1,300);
        Byte *p=add(39,24);put(p+8,3);put(p+16,0xff0000);state(37,3);
        pattern_blt(70,0,1,300,0xf00021);state(37,1);
        spill(20,20,mode?0xffffff:0,mode);
        state(37,3);pour(20,20);spill(210,20,0,0);
        pattern_blt(12,11,211,20,0x550009);
        grid("flood colors",^int(int x,int y){
            int rgb=x==210?0:x>210?0xffffff:!mode || x<70?0xff0000:x==70?255:0xffffff;
            return x>=12 && x<223 && y>=11 && y<31?rgb^0xffffff:rgb;
        });
    }
    // 单列、单行和角上仅剩的一点。让位图的行距与纸宽不同。
    for(int j=0;j<3;j++){
        sheet();int w=j==0?300:1,h=j==1?300:1;
        box(add(30,24)+8,300-w,300-h,w,h);pour(299,299);
        grid("flood edge",^int(int x,int y){return x>=300-w && y>=300-h?0xff0000:0xffffff;});
    }
    sheet();spill(0,0,0,2);check("flood mode",0,0,-1,nil);
    sheet();add(53,20);check("flood short",0,0,-1,nil);
}

static void pattern_answers(bool answers){
    const int offsets[][2]={{0,0},{7,5},{8,4},{-2,-1},{30,20}};
    for(int k=0;k<5;k++)for(int way=0;way<5;way++)@autoreleasepool {
        int ox=offsets[k][0],oy=offsets[k][1];
        char name[64],line[400]={0};
        snprintf(name,sizeof(name),"Window/dibdraw_tile_%d_%s",k,
                 (const char *[]){"free","clip","region","shape","patblt"}[way]);
        if(answers && (!fgets(line,sizeof(line),stdin) || strncmp(line,name,strlen(name)) ||
                       line[strlen(name)]!='\t' || strlen(line+strlen(name)+1)<249)){errors++;return;}
        const char *want=line+strlen(name)+1;
        sheet();nine_brush(k%2);xy(add(13,16)+8,ox,oy);
        if(way==2){
            // [MS-EMF] EMR_FILLRGN。逐带拆掉两个孔，与另三种裁剪作对照。
            const int spans[][4]={{1,1,22,2},{1,3,3,2},{9,3,14,2},{1,5,3,2},{9,5,3,2},
                                    {15,5,8,2},{1,7,3,1},{9,7,14,1},{1,8,22,3}};
            Byte *p=add(71,208);xy(p+24,176,3);xy(p+32,32,1);xy(p+40,9,144);box(p+48,1,1,22,10);
            for(int j=0;j<9;j++)box(p+64+16*j,spans[j][0],spans[j][1],spans[j][2],spans[j][3]);
        }else{
            if(way){
                box(add(30,24)+8,1,1,22,10);box(add(29,24)+8,4,3,5,5);box(add(29,24)+8,12,5,3,2);
            }
            if(way==4){
                box(add(30,24)+8,2,2,20,8);pattern_blt(0,0,24,12,0xf00021);
            }else if(way==3)box(add(43,24)+8,1,1,23,11);
            else pattern_blt(1,1,22,10,0xf00021);
        }
        grid(name,^int(int x,int y){
            int edge=way==4?2:1;
            if(y<1 || y>=11 || x>=24)return 0xffffff;
            if(answers){
                char ch=want[(y-1)*25+x];
                return ch=='.'?0xffffff:ch>='1' && ch<='9'?(ch-'0')*0x190000:-1;
            }
            if(x<edge || x>=24-edge || y<edge || y>=12-edge)return 0xffffff;
            int left=edge;
            if(way && y>=3 && y<8 && x>=4){if(x<9)return 0xffffff;left=9;}
            if(way && y>=5 && y<7 && x>=12){if(x<15)return 0xffffff;left=15;}
            int col=((unsigned)(left-ox)%3+x-left)%3,row=(y-oy+30)%3;
            return (1+3*row+col)*0x190000;
        });
    }
}

// Window/pattern_mono、pattern_mono_other_colours、pattern_invert 和 dibdraw_tile_*。
// 后续的局部取反会重放图案，回贴左边界故意越过画刷原点。
static void pattern_replay(void){
    for(int kind=0;kind<4;kind++)for(int way=0;way<4;way++)for(int m=0;m<3;m++)@autoreleasepool {
        sheet();
        if(kind<2){
            nine_brush(kind);
        }else{
            Byte *p=bytes+length;bits(93,1,0,0);
            for(int j=0;j<8;j++)p[72+4*j]=j%2?0x55:0xaa;
            state(37,3);state(24,255);state(25,0xff0000);
            if(kind==3){state(24,0);state(25,0xff00);}
        }
        xy(add(13,16)+8,72,19);
        box(add(30,24)+8,40,40,160,160);
        if(kind%2)add(28,8);
        box(add(29,24)+8,80,80,40,40);
        if(m==1)memcpy(add(35,32)+8,(float[]){-1,0,0,1,240,0},24);
        if(m==2){state(17,8);xy(add(11,16)+8,2,2);}
        int from=m==2?20:40,size=m==2?80:160;
        if(way<2)pattern_blt(from,from,size,size,way?0x5a0049:0xf00021);
        else{
            if(way==3)state(20,7);
            box(add(43,24)+8,from,from,size,size);
        }
        memcpy(add(35,32)+8,(float[]){1,0,0,1,0,0},24);
        if(m==2)xy(add(11,16)+8,1,1);
        pattern_blt(91,51,105,90,0x550009);
        char name[80];snprintf(name,sizeof(name),"brush replay kind=%d way=%d map=%d",kind,way,m);
        grid(name,^int(int x,int y){
            if(!in_frame(x,y))return 0xffffff;
            bool after=y>=80 && y<120 && x>=120;
            int rgb=(1+(x+(after?0:1))%3+3*((y-19)%3))*0x190000;
            if(kind>=2)rgb=(x+y)%2?(kind==2?0xff0000:0):(kind==2?255:0xff00);
            if(way%2)rgb^=0xffffff;
            return x>=91 && x<196 && y>=51 && y<141?rgb^0xffffff:rgb;
        });
    }
    // Window/line_dash_restart 的矩形细笔框。内部经两倍变换后仍按设备点取色。
    sheet();nine_brush(false);plain_pen(1,1);xy(add(13,16)+8,7,5);
    memcpy(add(35,32)+8,(float[]){2,0,0,2,0,0},24);box(add(43,24)+8,20,20,80,80);
    grid("brush thin frame",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        if(x==40 || x==199 || y==40 || y==199)return -2;
        return (1+(x+2)%3+3*((y+1)%3))*0x190000;
    });
    // 同一画刷中间改原点，再恢复 DC。检查设备点上的单色作业。
    sheet();Byte *tile=bytes+length;nine_brush(true);
    // 相邻灰阶至少差 22，超过全页比色的容差。
    for(int j=0;j<9;j++)tile[72+4*j+1]=tile[72+4*j+2];
    xy(add(13,16)+8,1,1);
    add(33,8);xy(add(13,16)+8,8,5);pattern_blt(0,0,30,30,0xf00021);state(34,-1);
    pattern_blt(0,30,30,30,0xf00021);
    grayscale=true;
    grid("brush restore",^int(int x,int y){
        if(x>=30 || y>=60)return 0xffffff;
        int n=y<30?1+(x+2)%3+3*((y+1)%3):1+x%3+3*((y+2)%3);
        return (886*25*n+500)/1000*0x010101;
    });
    grayscale=false;
}

// Window/sh_hatch：相同的空笔、透明背景和阴影线，PatBlt 看背景色，矩形、区域留白。
static void hatch_answers(bool answers){
    char line[4096]={0};
    if(answers && !fgets(line,sizeof(line),stdin)){errors++;return;}
    for(int way=0;way<3;way++){
        const char *name=(const char *[]){"tnull","tpat","trgn"}[way];
        const char *want=strstr(line,name);
        if(answers && (!want || !(want=strchr(want,' ')) || strlen(++want)<179)){errors++;return;}
        sheet();Byte *p=add(39,24);xy(p+8,3,2);xy(p+16,0,5);state(37,3);
        state(25,0xffff);state(18,1);
        if(!way){
            // 微软 Rectangle 和 tnull：空笔后实际内区宽高各少一点。
            // 用四边形给出同一内区，只核图案。EMR_RECTANGLE 的录制边界另问 printbrush。
            p=add(3,60);put(p+24,4);xy(p+28,1,1);xy(p+36,12,1);xy(p+44,12,10);xy(p+52,1,10);
        }else if(way==1)pattern_blt(1,1,12,10,0xf00021);
        else{
            p=add(74,76);put(p+24,48);xy(p+28,32,1);xy(p+36,1,16);
            box(p+44,1,1,12,10);box(p+60,1,1,12,10);
        }
        grid(name,^int(int x,int y){
            if(x>=14 || y>=12)return 0xffffff;
            if(answers){
                char c=want[15*y+x];
                return c=='#'?0:c=='y'?0xffff00:c=='.'?0xffffff:-1;
            }
            if(!x || x>=(!way?12:13) || !y || y>=(!way?10:11))return 0xffffff;
            if(x%8==y%8 || x%8+y%8==7)return 0;
            return way==1?0xffff00:0xffffff;
        });
    }
}

// Window/be_hatch_0～5、sh_hatch，微软 SetBrushOrgEx（设备单位）。
// 先画红底，孔洞里应留下红色。实线设蓝色，背景设绿色。
static void pattern_pages(void){
    pattern_answers(false);hatch_answers(false);pattern_replay();
    for(int kind=0;kind<6;kind++)for(int way=0;way<5;way++)for(int trans=0;trans<2;trans++)
    for(int m=0;m<4;m++)@autoreleasepool {
        int ox=m==0?0:m==1?3:m==2?-5:INT_MAX,oy=m==0?0:m==1?2:m==2?-1:INT_MIN;
        sheet();shape(43);frame();
        Byte *p=add(39,24);xy(p+8,3,2);xy(p+16,0xff0000,kind);state(37,3);
        state(25,0xff00);state(18,trans?1:2);xy(add(13,16)+8,ox,oy);
        if(m==1)xy(add(12,16)+8,13,21);
        if(m==2)memcpy(add(35,32)+8,(float[]){2,0,0,3,16,4},24);
        if(m==3)memcpy(add(35,32)+8,(float[]){0,1,-1,0,240,0},24);
        int x=m==1?27:m==2?12:40,y=m==1?19:m==2?12:40;
        int w=m==2?80:160,h=m==2?56:160;
        if(way==0 || way==3){
            if(way==3)state(20,7);
            box(add(43,24)+8,x,y,w,h);
        }else pattern_blt(x,y,w,h,way==2?0x5a0049:0xf00021);
        if(way==4){
            add(33,8);xy(add(13,16)+8,99,99);state(34,-1);
            pattern_blt(x,y,w,h,0x5a0049);
        }
        char name[80];snprintf(name,sizeof(name),"hatch %d way=%d trans=%d map=%d",kind,way,trans,m);
        grid(name,^int(int a,int b){
            if(a<40 || a>=200 || b<40 || b>=200)return 0xffffff;
            if(!in_frame(a,b))return 0xff0000;
            int col=(a-(unsigned)ox)%8,row=(b-(unsigned)oy)%8;
            bool mark=(bool[]){row==3,col==4,col==row,col+row==7,row==3 || col==4,col==row || col+row==7}[kind];
            if(!mark && trans && (way==0 || way==3))return 0xff0000;
            int rgb=mark?0xff:0xff00;
            return way==4?0:way==2 || way==3?rgb^0xff0000:rgb;
        });
    }
}

static void pictures(void){
    const int kinds[][2]={{1,0},{4,0},{8,0},{16,0},{24,0},{32,0},{16,3},{32,3},{4,2},{8,1},{0,4},{0,5}};
    for(int t=80;t<=81;t++)for(int j=0;j<12;j++){
        int d=kinds[j][0],f=kinds[j][1];
        char name[48];snprintf(name,sizeof(name),"EMR%d depth=%d fmt=%d",t,d,f);
        start();bits(t,d,f,0xcc0020);check(name,44,44,0xff0000,nil);
    }
    start();size_t off=length;bits(80,24,0,0xcc0020);xy(bytes+off+68,2,3);
    check("partial scans",42,44,0xff0000,nil);
    start();bits(78,32,0,0xaacc0020);check("MaskBlt on",42,43,0xff0000,nil);
    start();bits(78,32,0,0xaacc0020);check("MaskBlt off",46,43,0xffffff,nil);
    start();bits(79,32,0,0);check("PlgBlt",75,90,0xff0000,nil);
    start();bits(116,32,0,0xff00);check("opaque",80,80,0xff0000,nil);
    start();bits(116,32,0,255);check("TransparentBlt",80,80,0xffffff,nil);
    start();size_t k=length;bits(81,8,0,0xcc0020);put(bytes+k+56,0xfffffffc);
    check("offset",0,0,-1,nil);
    // [MS-EMF] 源矩形宽度有符号，不能在检查前转为无符号数组长度。
    start();k=length;bits(81,24,0,0xcc0020);put(bytes+k+40,0xfffffffe);
    // Window/stretch_mirror src：从 0 向左取两点，只剩第 0 点，目标只画右半。
    grid("enlarge negative extent",^int(int x,int y){
        return x>=120 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    start();k=length;bits(80,16,3,0xcc0020);put(bytes+k+76+40,0x7e0);
    check("overlap",0,0,-1,nil);
    start();k=length;bits(81,4,2,0xcc0020);bytes[k+80+48]=9;
    check("RLE overrun",0,0,-1,nil);
    start();bits(81,24,0,0x330008);check("NOTSRCCOPY",80,80,0xffff,nil);
    start();shape(43);bits(81,24,0,0x660046);check("SRCINVERT",80,80,0,nil);
    start();bits(81,24,0,0x8800c6);check("SRCAND",80,80,0xff0000,nil);
    start();bits(81,24,0,0x8800c6);bits(81,24,0,0xee0086);check("SRCPAINT",80,80,0xff0000,nil);
    start();bits(94,24,0,0);state(37,3);shape(43);check("pattern",80,80,0xff0000,nil);
    start();state(25,255);bits(93,1,0,0);state(37,3);shape(43);check("mono",80,80,0xff0000,nil);
    start();Byte *p=add(39,24);xy(p+8,3,2);put(p+16,255);state(37,3);shape(43);
    // Window/be_hatch_0 横线在第 3 行（从 0 起）。
    check("hatch",80,83,0xff0000,nil);
}
// [MS-EMF] EMR_EXTTEXTOUTW、EMR_POLYTEXTOUTW、EmrText。字形号只在同一个字体里
// 有意义，用 Apple CTFontGetGlyphsForCharacters 现场查。另出一页原文作逐点对照。
static void glyph_face(int angle,int lines){
    start();state(25,255);
    Byte *lf=add(82,104);
    xy(lf+8,3,-32);xy(lf+20,angle,angle);lf[33]=lines&1;lf[34]=lines>>1;
    memcpy(lf+40,u"Helvetica",18);state(37,3);
}
static Byte *glyph_run(const CGGlyph *ids,int mode,int flags,int x,int y){
    int len=mode==0?0:mode==1?12:24;
    Byte *p=add(84,84+len);
    xy(p+36,x,y);xy(p+44,3,76);put(p+52,flags|(ids?16:0)|(mode==2?0x2000:0));
    box(p+56,90,90,120,120);
    if(ids)memcpy(p+76,ids,6);
    else memcpy(p+76,u"HIH",6);
    if(mode)put(p+72,84);
    if(mode==1)memcpy(p+84,(int[]){44,24,40},12);
    if(mode==2)memcpy(p+84,(int[]){44,16,24,-16,40,0},24);
    return p;
}
// Window/path_text、path_text_o、path_text_dx、path_text_glyph、path_text_turned。
// 用普通文字作参照。PDF 阅读器给文字和曲线的边缘覆盖率不同，避开一圈边界。
// 两个方向都查，另查有没有提前画出的黑字、漏掉的字孔、裁剪外的墨迹。
static void outline_pages(const CGGlyph *ids,double space){
    for(int angle=0;angle<4;angle++)for(int mode=0;mode<3;mode++)for(int align=0;align<3;align++)@autoreleasepool{
        NSMutableData *ref=[NSMutableData dataWithLength:90000*4];
        for(int k=0;k<5;k++){
            glyph_face(angle*900,0);state(18,1);state(22,24+2*align);
            state(24,k?0:255);
            if(k)add(59,8);
            glyph_run(k==2 || k==4?ids:NULL,mode,0,150,150);
            if(k){
                add(60,8);
                if(k<=2)add(62,24);
                else{
                    state(67,5);state(37,0x80000008);
                    box(add(43,24)+8,0,0,300,300);
                }
            }
            char name[80];snprintf(name,sizeof(name),"outline angle=%d mode=%d align=%d op=%d",angle,mode,align,k);
            check_sheet(name,0,0,0xffffff,nil,nil,^bool(Bytes px){
                if(!k){memcpy(ref.mutableBytes,px,ref.length);return true;}
                Bytes other=ref.bytes;
                int ink=0,bad=0;
                for(int j=301;j<90000-301;j++){
                    if(px[4*j]<230){bad++;continue;}
                    if(px[4*j+1]<60)ink++;
                    int lo=255,hi=0;
                    for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){
                        int v=other[4*(j+y*300+x)+1];
                        lo=MIN(lo,v);hi=MAX(hi,v);
                    }
                    int v=px[4*j+1];
                    if(v<lo-40 || v>hi+40)bad++;
                }
                printf("wrong=%d ",bad);
                return ink>100 && !bad;
            });
        }
    }
    // Window/path_left_text_*、path_text_rect：裁剪记录不画、不入路径。保留之前的矩形。
    // AbortPath 丢掉整条路径，不能留字格、文字或装饰线。
    for(int g=0;g<2;g++)for(int flags=0;flags<=6;flags+=2)for(int back=1;back<=2;back++){
        glyph_face(0,3);state(18,back);state(25,0xff00);add(59,8);
        box(add(43,24)+8,10,10,40,40);
        glyph_run(g?ids:NULL,1,flags,110,110);
        if(flags&4){add(60,8);add(62,24);}else add(68,8);
        grid(flags&4?"outline clipped":"outline abort",^int(int x,int y){
            return (flags&4) && x>=10 && x<50 && y>=10 && y<50?0xff0000:0xffffff;
        });
    }
    // Window/path_left_both_backs、path_left_space_back、path_text_lined。交叠按奇偶填色。
    CGGlyph spaces[]={ids[3],ids[3],ids[3]};
    for(int back=1;back<=2;back++)for(int lines=0;lines<4;lines++)for(int opaque=0;opaque<=2;opaque+=2){
        glyph_face(0,lines);state(18,back);state(22,24);state(25,0xff00);add(59,8);
        glyph_run(spaces,1,opaque,60,120);
        add(60,8);add(62,24);
        grid("outline spaces",^int(int x,int y){
            bool red=opaque && x>=90 && x<210 && y>=90 && y<210;
            if(x>=60 && x<168){
                if(y>=85 && y<96)return -2;
                if(y>=124 && y<131)return -2;
                if(back==2 && y>=96 && y<124)red=!red;
                if(lines&1){if(y==122)red=!red;else if(y==121 || y==123)return -2;}
                if(lines&2){if(y==109)red=!red;else if(y==108 || y==110)return -2;}
            }
            return red?0xff0000:0xffffff;
        });
    }
    // Window/path_empty、path_left_empty：空路径压平加宽后仍能消费，
    // SelectClipPath 失败也消费路径，不能把下一幅图剪掉。
    for(int j=0;j<4;j++){
        glyph_face(0,0);state(18,1);add(59,8);
        glyph_run(spaces,0,0,80,100);add(60,8);
        if(j==3)state(67,5);
        else{add(65,8);add(66,8);add(62+j,24);}
        state(37,0x80000008);shape(43);
        grid("outline blank",^int(int x,int y){
            return x>=40 && y>=40 && x<200 && y<200?0xff0000:0xffffff;
        });
    }
    // Window/path_text_fill：空串照涂矩形，放弃路径也不撤销。
    glyph_face(0,0);add(59,8);
    Byte *empty=glyph_run(NULL,0,2,50,50);put(empty+44,0);
    add(68,8);check("outline empty",100,100,0xff0000,nil);
    // Window/path_text_cp：跟着 LineTo，从更新后的笔尖另起一段，不能接到字的末端。
    for(int g=0;g<2;g++)for(int right=0;right<2;right++){
        glyph_face(0,0);state(18,1);state(22,25+2*right);
        xy(add(27,16)+8,right?258:42,100);add(59,8);
        glyph_run(g?ids:NULL,1,0,20,20);
        xy(add(54,16)+8,150,240);
        add(60,8);add(64,24);
        check_sheet("outline cp",150,180,255,nil,nil,^bool(Bytes p){
            for(int x=0;x<300;x++){
                Bytes v=p+4*(180*300+x);
                if(v[2]<235 || (v[0]<20)!=(x>=144 && x<156))return false;
            }
            Bytes stem=p+4*(90*300+(right?154:46));
            return stem[0]<20 && stem[2]>235;
        });
    }
    // 同一条路径上先有图形，再加有内孔的字，改视口后才填。字孔仍透底。
    for(int op=0;op<5;op++){
        glyph_face(0,0);state(18,1);state(22,24);add(59,8);
        box(add(43,24)+8,10,10,20,20);
        Byte *p=glyph_run(NULL,1,0,100,120);memcpy(p+76,u"OOO",6);
        add(60,8);xy(add(12,16)+8,50,50);
        if(op==1)add(65,8);
        if(op==2)add(66,8);
        add(op==3?64:op==4?63:62,24);
        check_sheet("outline curve",op<2?103:op==2?97:101,109,op<3?0xff0000:255,nil,nil,^bool(Bytes px){
            Bytes mid=px+4*(109*300+112),old=px+4*(20*300+(op<2?15:8));
            return mid[0]>235 && mid[1]>235 && mid[2]>235 && old[1]<20;
        });
    }
    // Window/path_text_raster、path_left_raster_back：明确选入 SYSTEM_FONT 时，
    // 不能把替代字体的轮廓或字格擅自放进路径。换回轮廓字体后照常落笔。
    for(int back=1;back<=2;back++){
        glyph_face(0,0);state(18,back);state(22,24);add(59,8);
        state(37,0x8000000d);glyph_run(NULL,1,0,50,90);
        state(37,3);state(18,1);glyph_run(NULL,1,0,50,180);
        add(60,8);add(62,24);
        check_sheet("outline stock",54,170,0xff0000,nil,nil,^bool(Bytes p){
            for(int j=0;j<300*120*4;j++)if(p[j]<235)return false;
            return true;
        });
    }
    // [MS-EMF] SmallTextOut、PolyTextOutA/W、ExtTextOutA/W。各串有独立原点。
    // 路径结束后再选画刷，不应提前取文字色或用录制时的刷子。
    for(int t=0;t<6;t++)for(int gray=0;gray<2;gray++){
        glyph_face(0,0);state(18,1);state(22,24);add(59,8);state(37,0x80000004);
        bool wide=t%2;
        if(t<2){
            Byte *p=add(108,44);xy(p+8,60,120);xy(p+16,3,wide?0x100:0x300);
            if(wide)memcpy(p+36,u"HIH",6);else memcpy(p+36,"HIH",3);
        }else{
            int base=t<4?36:40,count=t<4?1:2;
            Byte *p=add((t<4?83:96)+wide,base+48*count);
            if(t>=4)put(p+36,count);
            for(int j=0;j<count;j++){
                Byte *e=p+base+40*j;
                int off=base+count*40+j*8;
                xy(e,60,120+80*j);xy(e+8,3,off);
                if(wide)memcpy(p+off,u"HIH",6);else memcpy(p+off,"HIH",3);
            }
        }
        add(60,8);state(37,1);add(62,24);grayscale=gray;
        check_sheet("outline record",64,110,gray?0x4c4c4c:0xff0000,nil,nil,^bool(Bytes p){
            Bytes v=p+4*(190*300+64);
            return t>=4?v[1]<95 && v[0]>60:v[1]>235;
        });
        grayscale=false;
    }
    // 替代字体和组合符按实际排版取轮廓。另让同一段的末字越过 128 项边界。
    for(int j=0;j<3;j++){
        glyph_face(0,0);state(18,1);state(22,24);add(59,8);
        if(!j){
            Byte *p=add(84,76+260*2);xy(p+36,180-(int)round(259*space),160);xy(p+44,260,76);
            for(int k=0;k<259;k++)p[76+2*k]=' ';
            p[76+2*259]='H';
        }else{
            Byte *p=glyph_run(NULL,j==1?0:1,0,50,160);
            memcpy(p+76,u"e\u0301中",6);
            if(j==2)xy(p+84,60,0);
        }
        add(60,8);add(62,24);
        check_sheet("outline runs",0,0,0xffffff,nil,nil,^bool(Bytes px){
            int left=0,right=0;
            for(int y=110;y<180;y++)for(int x=0;x<300;x++){
                Bytes v=px+4*(y*300+x);
                if(v[0]<235)return false;
                if(v[1]<90){if(x<69)left++;else right++;}
            }
            printf("ink=%d,%d ",left,right);
            return j?left>35 && right>60:right>80;
        });
    }
    // 局部异或回放。红色字干遇到红色来源变黑，空白处是青色。
    glyph_face(0,0);state(18,1);state(22,24);add(59,8);
    glyph_run(ids,1,0,80,120);add(60,8);add(62,24);bits(81,24,0,0x660046);
    check_sheet("outline replay",84,110,0,nil,nil,^bool(Bytes px){
        Bytes v=px+4*(110*300+115);
        return v[0]<20 && v[1]>235 && v[2]>235;
    });
    // Window/path_text_cp、moved_origin。用下一笔的映射，不能把字形的旧原点
    // 与这段竖线接起来。连续两段共享一个起笔点，换视口不改变已记好的字形。
    glyph_face(0,0);state(18,1);state(22,25);xy(add(27,16)+8,42,100);
    add(59,8);glyph_run(NULL,1,0,0,0);xy(add(12,16)+8,50,0);
    xy(add(54,16)+8,150,210);xy(add(54,16)+8,200,210);add(60,8);add(64,24);
    check_sheet("outline moved",200,150,255,nil,nil,^bool(Bytes px){
        Bytes left=px+4*(150*300+175),bar=px+4*(210*300+225),h=px+4*(90*300+46);
        return left[0]>235 && bar[0]<20 && bar[2]>235 && h[0]<20 && h[2]>235;
    });
    // 字形号、表长和位移错误不能交一页残图。
    for(int j=0;j<4;j++){
        glyph_face(0,0);add(59,8);
        Byte *bad=glyph_run(j==3?NULL:ids,1,0,30,30);
        if(!j)put(bad+76,65535);
        if(j==1)put(bad+72,88);
        if(j>=2)put(bad+84,INT32_MAX);
        add(60,8);add(62,24);
        check("outline invalid",0,0,-1,nil);
    }
}
static void text_brush_pages(const CGGlyph *ids);
static void driver_pages(const CGGlyph *ids);
static void glyph_pages(void){
    void *ct=dlopen("/System/Library/Frameworks/CoreText.framework/CoreText",RTLD_LAZY|RTLD_LOCAL);
    __typeof__(&CTFontCreateWithName) create=ct?dlsym(ct,"CTFontCreateWithName"):NULL;
    __typeof__(&CTFontGetGlyphsForCharacters) lookup=ct?dlsym(ct,"CTFontGetGlyphsForCharacters"):NULL;
    CTFontRef font=create?create(CFSTR("Helvetica"),32,NULL):NULL;
    CGGlyph ids[4];
    bool ok=font && lookup && lookup(font,(const UniChar *)u"HIH ",ids,4);
    __typeof__(&CTFontGetAdvancesForGlyphs) widths=ct?dlsym(ct,"CTFontGetAdvancesForGlyphs"):NULL;
    CGSize advance={0};
    if(ok && widths)widths(font,kCTFontOrientationHorizontal,ids+3,&advance,1);
    if(font)CFRelease(font);
    if(ct)dlclose(ct);
    if(!ok || !advance.width){errors++;return;}
    outline_pages(ids,advance.width);
    driver_pages(ids);
    text_brush_pages(ids);
    for(int a=0;a<9;a++)for(int mode=0;mode<3;mode++)for(int k=0;k<6;k++)@autoreleasepool{
        int align=(int[]){0,2,6}[a%3]|(int[]){0,8,24}[a/3];
        NSMutableData *ref=[NSMutableData dataWithLength:300*300*4];
        for(int g=0;g<2;g++){
            glyph_face((k%4)*900,k%4);state(22,align);
            if(k==1 || k==4)state(18,1);
            if(k==5)grayscale=true;
            glyph_run(g?ids:NULL,mode,k==4?2:k==5?4:0,150,150);
            char name[60];snprintf(name,sizeof(name),"%s align=%d mode=%d style=%d",g?"glyph":"control",align,mode,k);
            check_sheet(name,0,0,0xffffff,nil,nil,^bool(Bytes px){
                if(!g){memcpy(ref.mutableBytes,px,ref.length);return true;}
                Bytes other=ref.bytes;
                int bad=0,ink=0;
                for(int j=0;j<90000;j++,px+=4,other+=4){
                    if(px[0]<50 && px[1]<50 && px[2]<50)ink++;
                    if(abs(px[0]-other[0])>20 || abs(px[1]-other[1])>20 || abs(px[2]-other[2])>20)bad++;
                }
                printf("bad=%d ",bad);
                return ink>15 && !bad;
            });
            grayscale=false;
        }
    }
    // Window/text_out_align、tn_place_*。另量空格的字格，不依赖原文分支。
    // 把像素中心转回基线坐标，横向查全宽，纵向看参考点两侧的色带，避开字高取整处。
    CGGlyph blanks[]={ids[3],ids[3],ids[3]};
    for(int a=0;a<9;a++)for(int k=0;k<4;k++){
        glyph_face(900*k,0);state(22,(int[]){0,2,6}[a%3]|(int[]){0,8,24}[a/3]);
        glyph_run(blanks,1,0,150,150);
        int left=(int[]){0,-108,-54}[a%3],dx=(int[]){1,0,-1,0}[k],dy=(int[]){0,-1,0,1}[k];
        char name[50];snprintf(name,sizeof(name),"glyph cell align=%d angle=%d",a,k);
        check_sheet(name,0,0,0xffffff,nil,nil,^bool(Bytes px){
            for(int v=-12;v<=12;v+=8)for(int u=-120;u<120;u++){
                int x=floor(150+dx*(u+.5)-dy*v),y=floor(150+dy*(u+.5)+dx*v);
                bool vertical=a<3?v>0:a<6?v<0:v<=4;
                Bytes rgb=px+4*(300*y+x);
                int want=vertical && u>=left && u<left+108?0:255;
                if(rgb[0]!=255 || rgb[1]!=want || rgb[2]!=want)return false;
            }
            return true;
        });
    }
    // Window/text_out_align、tn_place_*。不给 TextOut 的参考点机会，画完从当前位置
    // 拉蓝线，确认末字宽也算进去，旋转后沿基线推进。纸上的 x、y 均从左上角量。
    for(int g=0;g<2;g++)for(int a=0;a<4;a++)for(int r=0;r<2;r++){
        glyph_face(900*a,0);state(22,25+2*r);xy(add(27,16)+8,150,150);
        glyph_run(g?ids:NULL,1,0,10,10);
        int dx=(int[]){1,0,-1,0}[a],dy=(int[]){0,-1,0,1}[a];
        int x=150+(r?-108:108)*dx,y=150+(r?-108:108)*dy;
        xy(add(54,16)+8,x-70*dy,y+70*dx);
        char name[50];snprintf(name,sizeof(name),"glyph cp ids=%d angle=%d right=%d",g,a,r);
        check(name,x-25*dy,y+25*dx,255,nil);
    }
    // Window/text_extra 的 center_odd。用空格量框，奇数宽向左多半格。
    for(int g=0;g<2;g++){
        glyph_face(0,0);state(22,6);
        Byte *p=glyph_run(g?ids:NULL,1,0,150,150);
        for(int j=0;j<3;j++)memcpy(p+76+j*2,g?&ids[3]:(const UniChar *)u" ",2);
        put(p+92,41);
        check_sheet(g?"glyph odd":"control odd",95,156,0xff0000,nil,nil,^bool(Bytes px){
            for(int x=0;x<300;x++)if(px[4*(156*300+x)+1]!=(x>=95 && x<204?0:255))return false;
            return true;
        });
    }
    // 两段共用同一张表，第一段的矩形只裁自己，位置传给第二段。
    // 第二个串的偏移仍然相对记录头。
    for(int right=0;right<2;right++){
        glyph_face(0,0);state(22,1+right*2);xy(add(27,16)+8,right?240:60,80);
        Byte *p=add(97,136);
        put(p+36,2);
        for(int j=0;j<2;j++){
            Byte *e=p+40+40*j;
            xy(e+8,2,120);put(e+16,j?16:20);box(e+20,right?192:72,80,36,40);
            put(e+36,124);memcpy(p+120,ids,4);xy(p+124,40,36);
        }
        check_sheet("glyph poly",right?95:200,84,0xff0000,nil,nil,^bool(Bytes px){
            return px[(84*300+(right?236:62))*4+1]==255 && px[(84*300+(right?200:80))*4+1]==0;
        });
    }
    // 无字距表时，最后一字也要按它自己的宽度收笔。前面全是空格，
    // 只有 H 应该贴着右边界。跨越一次和两次分批读取的边界。
    for(int count=255;count<=514;count++)if(count<=258 || count>=511){
        glyph_face(0,0);state(22,26);
        Byte *p=add(84,76+4*((count+1)/2));
        xy(p+36,180,140);xy(p+44,count,76);put(p+52,16);
        for(int j=0;j<count;j++)memcpy(p+76+j*2,&ids[j+1<count?3:0],2);
        check_sheet("glyph long",179,144,0xff0000,nil,nil,^bool(Bytes px){
            int left=300,right=0;
            for(int y=100;y<140;y++)for(int x=0;x<300;x++)if(px[(300*y+x)*4]<32){
                left=MIN(left,x);right=MAX(right,x);
            }
            return left>=155 && left<=163 && right>=174 && right<180;
        });
    }
    // ETO_PDY 给相邻字起点之差。中间一个 I 的顶边比两个 H 低 16 点。
    // 另测负横移和零推进。分开量每个字，不能只看两端的总宽。
    for(int j=0;j<3;j++){
        glyph_face(0,0);state(22,24);state(18,1);
        Byte *p=glyph_run(ids,2,0,100,120);
        int mid=j==1?56:j==2?100:144;
        xy(p+84,mid-100,j==2?40:16);xy(p+92,168-mid,j==2?-40:-16);
        check_sheet("glyph offset",0,0,0xffffff,nil,nil,^bool(Bytes px){
            int hit[3]={0};
            for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4)if(px[0]<32){
                int row=j==2?160:136;
                if(y>=94 && y<120 && x>=100 && x<124)hit[0]++;
                else if(y>=row-26 && y<row && x>=mid && x<mid+10)hit[1]++;
                else if(y>=94 && y<120 && x>=168 && x<192)hit[2]++;
                else return false;
            }
            return hit[0]>50 && hit[1]>25 && hit[2]>50;
        });
    }
    // 复用已有的局部异或，核对重画时 A 的背景、B 的位置，以及 RestoreDC
    // 把笔尖放回 A 的起点。空格也有字宽，不能只取可见字形的外框。
    glyph_face(0,0);state(22,3);xy(add(27,16)+8,254,110);add(33,8);
    glyph_run(blanks,1,0,0,0);state(25,0xff00);glyph_run(blanks,1,0,0,0);
    state(34,-1);xy(add(54,16)+8,254,200);bits(81,24,0,0x660046);
    check_sheet("glyph replay",160,120,0,nil,nil,^bool(Bytes px){
        Bytes b=px+(300*120+70)*4,line=px+(300*170+254)*4;
        return b[0]>240 && b[1]>240 && b[2]<15 && line[0]<15 && line[1]<15 && line[2]>240;
    });
    for(int j=0;j<10;j++){
        glyph_face(0,0);Byte *p=glyph_run(ids,2,0,80,50);
        if(j==0)put(p+44,UINT32_MAX);
        if(j==1)put(p+48,74);
        if(j==2)put(p+48,104);
        if(j==3)put(p+72,88);
        if(j==4)put(p+72,UINT32_MAX);
        if(j==5)put(p,83);
        if(j==6)put(p+72,68);
        if(j==7)put(p+84,INT32_MAX);
        if(j==8)put(p+88,INT32_MIN);
        if(j==9)put(p+76,0xffff);
        check("glyph invalid",0,0,-1,nil);
    }
}
static void letters(int t){
    start();state(25,255);
    Byte *lf=add(82,104);xy(lf+8,3,-36);lf[33]=1;state(37,3);
    xy(add(120,16)+8,8,1);
    if(t==109){
        Byte *p=add(108,44);xy(p+8,30,30);xy(p+16,3,0x100);memcpy(p+36,"A\0B\0C\0",6);
    }else if(t==108){
        Byte *p=add(t,40);xy(p+8,30,30);xy(p+16,3,0x300);memcpy(p+36,"ABC",3);
    }else{
        int base=t==96||t==97?40:36;
        Byte *p=add(t,base+60),*e=p+base;
        if(base==40)put(p+36,1);
        xy(e,30,30);xy(e+8,3,base+40);put(e+36,base+48);
        if(t==83||t==96)memcpy(e+40,"A C",3);else memcpy(e+40,"A\0 \0C\0",6);
        xy(e+48,30,50);put(e+56,30);
    }
    char name[24];snprintf(name,sizeof(name),"text-%d",t);
    check(name,31,32,0xff0000,t>=108?@"ABC":@"A C");
    if(t==84){
        length-=36;
        check("justified background",145,32,0xff0000,nil);
        length-=36;
        check("underline",80,60,0,nil);
    }
}
// 随机翻位、改长度和截断。分配恰好 n 字节，让 ASan 能看见跨输入末端的读。
static void mutate(void){
    unsigned accepted=0;
    for(unsigned j=0;j<30000;j++)@autoreleasepool{
        start();
        switch(j%8){
        case 0:bits(81,4,2,0xcc0020);break;
        case 1:bits(78,32,0,0xaacc0020);break;
        case 2:rgn(75,5,40);shape(43);break;
        case 3:bits(80,16,3,0xcc0020);break;
        case 4:bits(94,8,0,0);state(37,3);shape(43);break;
        case 5:add(59,8);shape(42);add(60,8);add(65,8);add(62,24);break;
        case 6:{Byte *p=add(84,88);xy(p+44,2,76);put(p+72,80);xy(p+80,24,24);put(p+76,0x420041);break;}
        default:bits(79,24,0,0);break;
        }
        end();
        size_t n=j%7?length:random_word()%length;
        Byte *p=malloc(n),*out=NULL;
        memcpy(p,bytes,n);
        for(int change=0;change<1+j%4 && n;change++){
            size_t k=random_word()%n;
            if(j%3 || n-k<4)p[k]^=1<<(random_word()%8);else put(p+k,random_word());
        }
        if(convert(p,n,&out))accepted++;
        free(out);free(p);
    }
    printf("seed=03342026 cases=30000 accepted=%u rejected=%u\n",accepted,30000-accepted);
}
// [MS-EMFPLUS] EmfPlusBitmap、EmfPlusPalette。四角依次是红、绿、蓝、黑。
// 索引从高位起，真彩按 BGR 放。每行对齐后多留四字节，不能把它读进下一行。
static Byte *picture_object(int format){
    unsigned types[]={0x30101,0x30402,0x30803,0x21808,0x22009,0x26200a,0xe200b};
    if(format>=7){
        NSData *data=compressed(format==7,format==7);
        Byte *p=plus_record(0x4008,0x505,28+((data.length+3)&~3));
        xy(p,0xdbc01002,1);put(p+24,1);memcpy(p+28,data.bytes,data.length);
        return p;
    }
    unsigned depth=types[format]>>8&255,stride=((depth+3)&~3)+4,count=!format?2:format<3?4:0;
    Byte *p=plus_record(0x4008,0x505,28+(count?8+count*4:0)+stride*8);
    xy(p,0xdbc01002,1);xy(p+8,8,8);xy(p+16,stride,types[format]);
    Byte *row=p+28;
    unsigned colors[]={0xffff0000,0xff00ff00,0xff0000ff,0xff000000};
    if(count){
        put(row+4,count);memcpy(row+8,colors,count*4);row+=8+count*4;
    }
    for(int y=0;y<8;y++,row+=stride)for(int x=0;x<8;x++){
        int k=(x>=4)+2*(y>=4);
        if(!format)k=(x>=4)^(y>=4);
        if(count)row[x*depth/8]|=k<<(8-depth-x*depth%8);
        else{
            unsigned color=colors[k];
            if(format==4)color&=0xffffff;
            if(format==5)color&=0x80ffffff;
            if(format==6)color&=0x80808080;
            memcpy(row+x*(depth/8),&color,depth/8);
        }
    }
    return p;
}
// EmfPlusDrawImage 和 EmfPlusDrawImagePoints。五种写法都落在同一个框。
// 相对点的最后一步向左下方走，不能把负位移当成正数。
static Byte *picture_draw(int kind,int inset,bool attr){
    int step=kind%2?2:4;
    unsigned flags=kind==4?0x800:step==2?0x4000:0;
    Byte *p=plus_record(kind<2?0x401a:0x401b,flags|5,kind<2?24+4*step:kind==4?36:28+6*step);
    xy(p,attr?6:UINT32_MAX,2);plus_coords(p+8,4,(int[]){inset,inset,8-2*inset,8-2*inset},4);
    if(kind<2)plus_coords(p+24,step,(int[]){10,10,40,40},4);
    else{
        put(p+24,3);
        if(kind==4)memcpy(p+28,(Byte[]){10,10,40,0,88,40},6);
        else plus_coords(p+28,step,(int[]){10,10,50,10,10,50},6);
    }
    return p;
}
static void plus_pictures(void){
    for(int format=0;format<9;format++)for(int kind=0;kind<5;kind++)for(int gray=0;gray<2;gray++){
        sheet();plus_header();picture_object(format);
        if(gray){
            Byte *a=plus_record(0x4008,0x806,24);put(a,0xdbc01002);put(a+8,kind);
            area_rect(0,30,60,130,130);
        }
        put(plus_record(0x4030,2,4),0x40000000);
        memcpy(plus_record(0x402a,0,24),(float[]){2,0,0,2,0,0},24);
        picture_draw(kind,kind%2?0:1,gray);plus_end();
        char name[48];snprintf(name,sizeof(name),"enlarge %d/%d/%d",format,kind,gray);
        grayscale=gray;
        grid(name,^int(int x,int y){
            if(x<40 || x>=200 || y<40 || y>=200 || (gray && (y<60 || y>=190 || x>=160)))return 0xffffff;
            int k=format==8?0:format?(x>=120)+2*(y>=120):(x>=120)^(y>=120);
            int color=gray?(int[]){76,150,29,0}[k]*0x10101:(int[]){0xff0000,0xff00,0xff,0}[k];
            return format==5 || format==6?0x7f7f7f+((color&0xfefefe)>>1):color;
        });
        grayscale=false;
    }
    // 同一张图连续取两块不同的长方形，第二块在 GDI 路径录制期间再剪掉一列。
    for(int format=0;format<9;format++){
        sheet();plus_header();picture_object(format);
        Byte *first=picture_draw(0,0,false);
        plus_coords(first+8,4,(int[]){2,3,6,4,98,99,6,4},8);
        add(59,8);box(add(43,24)+8,10,10,20,20);area_rect(0,211,0,50,300);
        Byte *second=picture_draw(1,0,false);
        plus_coords(second+8,4,(int[]){1,0,5,8},4);
        plus_coords(second+24,2,(int[]){210,20,5,8},4);
        plus_end();add(60,8);add(62,24);
        char name[32];snprintf(name,sizeof(name),"native %d",format);
        grid(name,^int(int x,int y){
            int a,b;
            if(x>=10 && x<30 && y>=10 && y<30)return 0xff0000;
            if(x>=98 && x<104 && y>=99 && y<103){a=x-96;b=y-96;}
            else if(x>=211 && x<215 && y>=20 && y<28){a=x-209;b=y-20;}
            else return 0xffffff;
            int k=format==8?0:format?(a>=4)+2*(b>=4):(a>=4)^(b>=4);
            int color=(int[]){0xff0000,0xff00,0xff,0}[k];
            return format==5 || format==6?0x7f7f7f+((color&0xfefefe)>>1):color;
        });
    }
    // 从第一张只取右上角。保存期间同号换图，恢复后竖着贴，再在局部异或。
    sheet();plus_header();picture_object(3);
    put(plus_record(0x4025,0,4),7);
    Byte *p=picture_draw(0,0,false);
    plus_coords(p+8,4,(int[]){4,0,4,4,40,40,80,160},8);
    picture_object(1);put(plus_record(0x4026,0,4),7);
    p=picture_draw(3,0,false);plus_coords(p+28,2,(int[]){200,40,200,200,120,40},6);
    plus_end();bits(81,24,0,0x660046);
    grid("picture turn XOR",^int(int x,int y){
        if(x<40 || y<40 || x>=200 || y>=200)return 0xffffff;
        return 0xff0000^(x<120?0xff00:(int[]){0xff0000,0xff00,0xff,0}[(y>=120)+2*(x<160)]);
    });
    for(int j=0;j<4;j++){
        sheet();plus_header();picture_object(3);
        p=picture_draw(2,0,false);plus_coords(p+28,4,(int[]){40,40,200,40,100,200},6);
        plus_end();check("picture shear",j%2?190:110,j<2?80:160,(int[]){0xff0000,0xff00,0xff,0}[j],nil);
    }
    // 双格式要跳过单格式中的图。半透明的左上角若贴了两次，底色也会变。
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    picture_object(5);picture_draw(1,0,false);plus_end();shape(43);
    grid("picture dual",^int(int x,int y){
        return x>=40 && y>=40 && x<200 && y<200?0xff0000:0xffffff;
    });
    for(int j=0;j<40;j++){
        sheet();plus_header();
        Byte *obj=picture_object(j==11?1:j==12?0:j==13?6:j==14?7:5);
        if(j==0)plus_brush(5,0xff0000ff);
        if(j==1){plus_end();plus_header();}
        if(j==2)plus_brush(6,0xff0000ff);
        p=picture_draw(j>=24?4:2,0,j==2);
        switch(j){
        case 0:case 1:case 2:break;
        case 3:put(obj+4,2);break;
        case 4:put(obj+8,0);break;
        case 5:put(obj+12,UINT32_MAX);break;
        case 6:put(obj+16,28);break;
        case 7:put(obj+16,35);break;
        case 8:put(obj+16,40);break;
        case 9:put(obj+20,0);break;
        case 10:put(obj+24,2);break;
        case 11:put(obj+32,UINT32_MAX);break;
        case 12:put(obj+32,1);break;
        case 13:obj[31]=0;break;
        case 14:obj[28]=0;break;
        case 15:put(p,64);break;
        case 16:put(p+4,3);break;
        case 17:put(p+8,0xbf800000);break;
        case 18:put(p+12,0x7fc00000);break;
        case 19:put(p+16,0x41100000);break;
        case 20:put(p+20,0);break;
        case 21:put(p+24,4);break;
        case 22:put(p+28,0x7f800000);break;
        case 23:memcpy(p+36,p+28,8);break;
        case 24:p[33]=0x80;break;
        case 25:put(p-4,32);break;
        case 26:put(p-12,0x2805401b);break;
        case 27:put(obj-4,27);break;
        case 28:put(obj-4,28+36*8-1);break;
        case 29:put(p-12,0x0840401b);break;
        case 30:put(p+8,0x3f000000);put(p+16,0x40800000);break;
        case 31:put(obj-12,0x85054008);break;
        case 32:put(p-12,0x4005401a);put(p-4,32);put(p+28,0);break;
        case 33:put(p-12,0x5401a);break;
        case 34:put(obj+16,0xffffffe0);break;
        case 35:put(obj+8,65537);break;
        case 36:put(p-4,23);break;
        case 37:put(plus_record(0x4008,0x806,24)+8,5);break;
        case 38:put(plus_record(0x4008,0x806,24)+16,2);break;
        case 39:plus_record(0x4008,0x806,20);break;
        }
        plus_end();check("picture invalid",0,0,-1,nil);
    }
}
// 据 [MS-EMFPLUS] EmfPlusTextureBrushData 和 gdiptexture.c 的对象检查。
// 笔和画刷都用 63 号。虚线笔在画刷前还有长度表。
static Byte *texture_record(int wrap,int matrix,bool pen,bool dash,int size){
    int prefix=pen?(dash?36:24):0;
    Byte *p=plus_record(0x4008,pen?0x23f:0x13f,prefix+44+(matrix?24:0)+size);
    if(pen){
        put(p,0xdbc01002);put(p+8,dash?0x120:0x80);put(p+16,0x41800000);
        if(dash){
            xy(p+20,5,2);plus_coords(p+28,4,(int[]){1,1},2);
        }
        p+=prefix;
    }
    xy(p,0xdbc01002,2);xy(p+8,matrix?2:0,wrap);
    Byte *im=p+16;
    if(matrix){
        const int m[][6]={{1,0,0,1,73,67},{0,1,-1,0,92,85},{2,0,0,3,67,49},{-1,0,0,1,64,0},{1,0,2,1,0,0}};
        plus_coords(im,4,m[matrix-1],6);
    }
    return p;
}
static Byte *texture(int wrap,int matrix,bool pen,bool dash){
    Byte *p=texture_record(wrap,matrix,pen,dash,8*6*4);
    Byte *im=p+16+(matrix?24:0);
    xy(im,0xdbc01002,1);xy(im+8,8,6);xy(im+16,32,0x26200a);
    for(int y=0;y<6;y++)for(int x=0;x<8;x++)
        put(im+28+4*(8*y+x),(unsigned[]){0xffff0000,0x8000ff00,0xff0000ff,0xff000000}[(x>=4)+2*(y>=3)]);
    return p;
}
// 据微软 WrapMode。独立按纸上点的中心反推原图坐标，负坐标也要逐块翻面。
static int tile_color(int x,int y,int wrap,int matrix,bool gray){
    if(matrix==1){x-=73;y-=67;}
    if(matrix==2){int old=x;x=y-85;y=91-old;}
    if(matrix==3){x=floor((x-67)/2.);y=floor((y-49)/3.);}
    if(matrix==4)x=63-x;
    if(matrix==5)x-=2*y+1;
    x=(x%16+16)%16;y=(y%12+12)%12;
    int k=((x%8>=4)^((wrap&1) && x>=8))+2*((y%6>=3)^((wrap&2) && y>=6));
    return gray?(int[]){76,202,29,0}[k]*0x10101:(int[]){0xff0000,0x7fff7f,0xff,0}[k];
}
static void brush_shape(int kind){
    Byte *p;
    switch(kind){
    case 0:
        p=plus_record(0x400a,0x4000,24);xy(p,63,2);
        plus_coords(p+8,2,(int[]){40,40,67,160,107,40,93,160},8);break;
    case 1:
        p=plus_record(0x400c,0,40);xy(p,63,4);
        plus_coords(p+8,4,(int[]){40,40,200,40,200,200,40,200},8);break;
    case 2:
        p=plus_record(0x4008,0x301,48);xy(p,0xdbc01002,4);
        plus_coords(p+12,4,(int[]){40,40,200,40,200,200,40,200},8);
        memcpy(p+44,(Byte[]){0,1,1,0x81},4);put(plus_record(0x4014,1,4),63);break;
    case 3:
        p=area_object(0,20);put(p,0x10000000);plus_coords(p+4,4,(int[]){40,40,160,160},4);
        put(plus_record(0x4013,7,4),63);break;
    case 4:
        p=plus_record(0x400b,0x403f,12);put(p,1);plus_coords(p+4,2,(int[]){40,40,160,160},4);break;
    case 5:plus_segment();break;
    }
}
// [MS-EMFPLUS] EmfPlusBitmap、PixelFormat。八点照 wic2.c 的第一行，
// 每行错开三点。windows-2025.tsv 的 BGRA 转成白纸上的 RGB，透明点还能透出底色。
static const unsigned packed_formats[]={0x21005,0x21006,0x61007};
static int packed_color(int format,int x,int y,bool gray,int paper){
    const int colors[][8]={
        {0x290018,0x6b8c29,0xb51039,0xf79c4a,0x39215a,0x7bad6b,0xc6317b,0x00bd8c},
        {0x108218,0x31c729,0x5a0839,0x7b4d4a,0x9c925a,0xbdd76b,0xe7187b,0x005d8c},
        {-1,-1,-1,-1,0x39215a,0x7bad6b,0xc6317b,-1}
    };
    int c=colors[format][(x+3*y)%8];
    if(c<0)return paper;
    return gray?((299*(c>>16)+587*((c>>8)&255)+114*(c&255)+500)/1000)*0x10101:c;
}
static void packed_image(Byte *p,int format){
    xy(p,0xdbc01002,1);xy(p+8,8,8);xy(p+16,20,packed_formats[format]);
    p+=28;
    for(int y=0;y<8;y++,p+=20){
        for(int x=0;x<16;x++)p[x]=((x+6*y)%16)*17+3;
        put(p+16,0xdeadbeef);
    }
}

// 位布局照微软 GDI+ Pixel Format Constants。逐个字对照预乘 RGBA，
// 不借阅读器的容差。16 位值跨越奇数宽的行，行尾另留两个字节。
static void packed_sweep(int format){
    enum {width=255,height=258,stride=512};
    NSMutableData *raw=buffer(28+height*stride);
    Byte *p=raw.mutableBytes;
    if(!p){errors++;return;}
    xy(p,0xdbc01002,1);xy(p+8,width,height);xy(p+16,stride,packed_formats[format]);
    for(unsigned i=0;i<65536;i++){
        Byte *pair=p+28+i/width*stride+i%width*2;
        pair[0]=i;pair[1]=i>>8;
    }
    struct plus_state s={0};
    struct dib d={0};
    bool ok=plus_raw(&s,&d,p,raw.length) && d.data.length==width*height*4;
    unsigned bad=0;
    if(ok){
        Bytes px=d.data.bytes;
        for(unsigned i=0;i<65536;i++,px+=4){
            unsigned green=format==1?64:32;
            unsigned r=i/(32*green)%32,g=i/32%green,b=i%32;
            bool opaque=format!=2 || i>=32768;
            if(!opaque)r=g=b=0;
            if(px[0]!=r*33/4 || px[1]!=(green==64?g*65/16:g*33/4) ||
               px[2]!=b*33/4 || px[3]!=(opaque?255:0))bad++;
        }
    }
    printf("packed %x decoded=%d bad=%u\n",packed_formats[format],ok?65536:0,bad);
    checks++;if(!ok || bad)errors++;
}

static void plus_packed(void){
    for(int format=0;format<3;format++)@autoreleasepool{
        packed_sweep(format);
        // 黑底下核透明度，三点图再绕左上角旋转。局部来源只取内部六行六列。
        for(int kind=0;kind<5;kind++)for(int cut=0;cut<2;cut++)for(int gray=0;gray<2;gray++)@autoreleasepool{
            sheet();plus_header();
            put(plus_record(0x4009,0,4),0xff000000);
            packed_image(plus_record(0x4008,0x505,188),format);
            if(gray)area_rect(0,52,50,102,110);
            bool turn=kind>=2;
            int scale=cut?3:4;
            plus_coords(plus_record(0x402a,0,24),4,turn?(int[]){0,scale,-scale,0,60*scale,0}:
                        (int[]){scale,0,0,scale,0,0},6);
            picture_draw(kind,cut,false);plus_end();
            char name[60];snprintf(name,sizeof(name),"enlarge packed %d/%d/%d/%d",format,kind,cut,gray);
            grayscale=gray;
            grid(name,^int(int x,int y){
                if(gray && (x<52 || x>=154 || y<50 || y>=160))return 0;
                if(x<10*scale || y<10*scale || x>=50*scale || y>=50*scale)return 0;
                int u=((turn?y:x)-10*scale)/20,v=(turn?50*scale-1-x:y-10*scale)/20;
                return packed_color(format,u+cut,v+cut,gray,0);
            });
            grayscale=false;
        }
        // 纹理和笔各自内嵌 EmfPlusImage。平移后跨过负坐标，核四种平铺。
        for(int wrap=0;wrap<4;wrap++)for(int kind=0;kind<6;kind++)@autoreleasepool{
            sheet();plus_header();
            bool pen=kind>=4,gray=kind==2 || kind==5;
            Byte *p=texture_record(wrap,1,pen,kind==5,20*8);
            packed_image(p+40,format);
            brush_shape(kind);plus_end();
            char name[48];snprintf(name,sizeof(name),"packed tile %d/%d/%d",format,wrap,kind);
            grayscale=gray;
            grid(name,^int(int x,int y){
                bool hit=x>=40 && x<200 && y>=40 && y<200;
                if(kind==4)hit=x>=32 && x<208 && y>=32 && y<208 && !(x>=48 && x<192 && y>=48 && y<192);
                if(kind==5)hit=x>=40 && x<200 && y>=92 && y<108 && (x-40)%32<16;
                if(!hit)return 0xffffff;
                int a=(x+7)%16,b=(y+13)%16;
                return packed_color(format,(wrap&1)&&a>=8?15-a:a%8,(wrap&2)&&b>=8?15-b:b%8,gray,0xffffff);
            });
            grayscale=false;
        }
        for(int j=0;j<7;j++){
            sheet();plus_header();
            Byte *p=plus_record(0x4008,0x505,188);
            packed_image(p,format);
            if(!j)put(p-4,187);
            if(j==1)put(p+16,12);
            if(j==2)put(p+16,18);
            if(j==3)put(p+8,11);
            if(j==4)put(p+12,UINT32_MAX);
            if(j==5)put(p+20,packed_formats[format]^0x1000000);
            if(j==6)put(p+16,-20);
            picture_draw(0,0,false);plus_end();check("packed invalid",0,0,-1,nil);
        }
    }
}

static void plus_textures(void){
    for(int wrap=0;wrap<4;wrap++)for(int matrix=0;matrix<6;matrix++)
    for(int kind=0;kind<6;kind++)@autoreleasepool{
        sheet();plus_header();
        bool pen=kind>=4,gray=kind==2 || kind==5;
        texture(wrap,matrix,pen,kind==5);
        // 页面先放大，图内裁剪独立于画刷的平移、旋转和缩放。
        if(gray){
            area_rect(0,33,52,217,173);
            put(plus_record(0x4030,2,4),0x40000000);
            memcpy(plus_record(0x402d,0,8),(float[]){-13,-21},8);
        }
        brush_shape(kind);
        plus_end();
        char name[64];snprintf(name,sizeof(name),"%stexture %d/%d/%d",gray || matrix==3?"enlarge ":"",wrap,matrix,kind);
        grayscale=gray;
        grid(name,^int(int x,int y){
            int paper_x=x,paper_y=y;
            if(gray){
                if(x<33 || x>=250 || y<52 || y>=225)return 0xffffff;
                x=x/2+13;y=y/2+21;
            }
            bool hit=x>=40 && x<200 && y>=40 && y<200;
            if(kind==4)hit=x>=32 && x<208 && y>=32 && y<208 && !(x>=48 && x<192 && y>=48 && y<192);
            if(kind==5)hit=x>=40 && x<200 && y>=92 && y<108 && (x-40)%32<16;
            if(!hit)return 0xffffff;
            if(gray && matrix==5){
                // 放大两倍后，同一格的左右两个纸上点沿错切的横轴可能在不同格内。
                int column=floor((paper_x+.5)/2+13-2*((paper_y+.5)/2+21));
                return tile_color(column,y,wrap,0,true);
            }
            return tile_color(x,y,wrap,matrix,gray);
        });
        grayscale=false;
    }
    // 同号在 Save 期间从画刷换成笔，恢复后仍是笔。局部回贴要从同一原点重画。
    sheet();plus_header();texture(1,2,false,false);
    Byte *r=plus_record(0x400a,0x4000,16);xy(r,63,1);
    plus_coords(r+8,2,(int[]){40,40,160,40},4);
    put(plus_record(0x4025,0,4),5);
    texture(3,1,true,false);put(plus_record(0x4026,0,4),5);
    plus_segment();plus_brush(63,0xff0000ff);
    r=plus_record(0x400a,0x4000,16);xy(r,63,1);
    plus_coords(r+8,2,(int[]){40,120,160,80},4);
    plus_end();bits(81,24,0,0x660046);
    grid("texture XOR",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        int c=y<80?tile_color(x,y,1,2,false):y>=92 && y<108?tile_color(x,y,3,1,false):y>=120?0xff:0xffffff;
        return c^0xff0000;
    });
    // 区域只移一次。外层 GDI 的路径要能接着填，且压缩和索引图也能作纹理。
    for(int format=0;format<9;format++)@autoreleasepool{
        sheet();add(59,8);box(add(43,24)+8,10,10,25,25);plus_header();
        Byte *image=picture_object(format);
        size_t n=u(image-4);
        r=plus_record(0x4008,0x13f,16+n);
        xy(r,0xdbc01002,2);put(r+12,3);memcpy(r+16,image,n);
        memcpy(plus_record(0x402d,0,8),(float[]){31,17},8);
        r=area_object(0,20);put(r,0x10000000);plus_coords(r+4,4,(int[]){20,30,197,199},4);
        put(plus_record(0x4013,7,4),63);plus_end();add(60,8);add(62,24);
        char name[32];snprintf(name,sizeof(name),"texture format %d",format);
        grid(name,^int(int x,int y){
            if(x>=10 && x<35 && y>=10 && y<35)return 0xff0000;
            if(x<51 || y<47 || x>=248 || y>=246)return 0xffffff;
            int a=(x-31)%16,b=(y-17)%16;
            bool right=a>=4 && a<12,bottom=b>=4 && b<12;
            int k=format==8?0:format?right+2*bottom:right^bottom;
            int c=(int[]){0xff0000,0xff00,0xff,0}[k];
            return format==5 || format==6?0x7f7f7f+((c&0xfefefe)>>1):c;
        });
    }
    for(int j=0;j<4;j++){
        sheet();plus_header();texture(3,2,j&1,false);
        r=plus_record(j&1?0x400f:0x400e,j&1?0x403f:0x4000,j&1?8:12);
        if(!(j&1)){put(r,63);r+=4;}
        plus_coords(r,2,(int[]){40,40,160,120},4);plus_end();
        int x=j==0 || j==3?120:j==1?40:220;
        check("texture ellipse",x,100,j<2?tile_color(x,100,3,2,false):0xffffff,nil);
    }
    // 一像素的图案铺整页。逐个像素下命令会超过图块额度。
    sheet();plus_header();
    r=plus_record(0x4008,0x13f,48);
    xy(r,0xdbc01002,2);xy(r+16,0xdbc01002,1);xy(r+24,1,1);xy(r+32,4,0x26200a);
    put(r+44,0x80ff0000);
    r=plus_record(0x400a,0x4000,16);xy(r,63,1);plus_coords(r+8,2,(int[]){0,0,300,300},4);
    plus_end();grid("texture pixel",^int(int x,int y){return 0xff7f7f;});
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    texture(1,0,true,false);plus_segment();plus_end();shape(43);
    grid("texture dual",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    for(int j=0;j<22;j++){
        sheet();plus_header();
        bool pen=j>=16;
        Byte *p=texture(1,1,pen,pen);
        switch(j){
        case 0:put(p+4,1);break;
        case 1:put(p+8,0x100);break;
        case 2:put(p+12,4);break; // Clamp 的图外颜色另问真机
        case 3:put(p+12,UINT32_MAX);break;
        case 4:put(p+16,0x7fc00000);break;
        case 5:put(p+36,0x7f800000);break;
        case 6:put(p+28,0);break;
        case 7:put(p+16,0x3a000000);put(p+28,0x3a000000);break;
        case 8:put(p-4,36);break;
        case 9:put(p-4,60);break;
        case 10:put(p-4,u(p-4)-4);break;
        case 11:put(p+44,2);break;
        case 12:put(p+48,UINT32_MAX);break;
        case 13:put(p+56,12);break;
        case 14:put(p+64,2);break;
        case 15:put(p+32,0x501502f9);break;
        case 16:put(p-12,4);break;
        case 17:put(p-12,UINT32_MAX);break;
        case 18:put(p+8,0);break;
        case 19:put(p+60,0);break;
        case 20:put(p+16,0x3b000000);put(p+28,0x3b000000);break;
        case 21:put(p-16,0);break;
        }
        if(pen)plus_segment();
        else{
            r=plus_record(0x400a,0x4000,16);xy(r,63,1);plus_coords(r+8,2,(int[]){0,0,300,300},4);
        }
        plus_end();check("texture invalid",0,0,-1,nil);
    }
}
// [MS-EMFPLUS] EmfPlusLinearGradientBrushData。用线性、曲线采样、先升后降三种横向比例表。
// 原点在框内，左右两边都有重复。笔宽 16，画刷变换不应改变笔宽。
static Byte *ramp(int wrap,int matrix,int table,bool pen){
    int prefix=pen?20:0,count=table==0?2:table==1?33:table==2?3:table;
    Byte *p=plus_record(0x4008,pen?0x23f:0x13f,prefix+52+(matrix?24:0)+8*count);
    if(pen){
        put(p,0xdbc01002);put(p+16,0x41800000);p+=20;
    }
    xy(p,0xdbc01002,4);xy(p+8,matrix?10:8,wrap);
    plus_coords(p+16,4,(int[]){90,77,80,32},4);
    xy(p+32,0xffff0000,0xff0000ff);memcpy(p+40,p+32,8);
    Byte *v=p+48;
    if(matrix){
        const int m[][6]={{1,0,0,1,-19,27},{0,1,-1,0,210,3},{-2,0,0,1,300,0},{1,0,2,1,-200,0}};
        plus_coords(v,4,m[matrix-1],6);v+=24;
    }
    put(v,count);
    if(table==2){
        memcpy(v+4,(float[]){0,.25,1,.25,1,0},24);
    }else for(int j=0;j<count;j++){
        float t=(float)j/(count-1),f=table==1?t*t:t;
        memcpy(v+4+4*j,&t,4);memcpy(v+4+4*(j+count),&f,4);
    }
    return p;
}
// 据 LinearGradientBrush::SetBlend 和 WrapMode。
// 从纸上点中心反推横向距离，直接按曲线和三角形比例算，负区间也要翻面。
static int ramp_color(double x,double y,int wrap,int matrix,int table,bool gray){
    if(matrix==1)x+=19;
    if(matrix==2)x=y-3;
    if(matrix==3)x=(300-x)/2;
    if(matrix==4)x+=200-2*y;
    double t=(x-90)/80;
    if(wrap&1)t=1-fabs(t-2*floor(t/2)-1);
    else t-=floor(t);
    double b=table==1?t*t:table==2?(t<.25?.25+3*t:(1-t)*4/3):t;
    double r=1-b,g=0;
    if(gray)r=g=b=.299*r+.587*g+.114*b;
    return (lround(255*r)<<16)|(lround(255*g)<<8)|lround(255*b);
}
static void plus_ramps(void){
    for(int wrap=0;wrap<4;wrap++)for(int matrix=0;matrix<5;matrix++)
    for(int table=0;table<3;table++)for(int kind=0;kind<5;kind++)@autoreleasepool{
        sheet();plus_header();
        ramp(wrap,matrix,table,kind==4);
        bool gray=kind==2;
        if(gray){
            area_rect(0,33,52,217,173);
            put(plus_record(0x4030,2,4),0x40000000);
            memcpy(plus_record(0x402d,0,8),(float[]){-13,-21},8);
        }
        brush_shape(kind);plus_end();
        char name[64];snprintf(name,sizeof(name),"ramp %d/%d/%d/%d",wrap,matrix,table,kind);
        grayscale=gray;
        grid(name,^int(int i,int j){
            double x=i+.5,y=j+.5;
            if(gray){
                if(i<33 || i>=250 || j<52 || j>=225)return 0xffffff;
                x=x/2+13;y=y/2+21;
            }
            bool hit=x>=40 && x<200 && y>=40 && y<200;
            if(kind==4)hit=x>=32 && x<208 && y>=32 && y<208 && !(x>=48 && x<192 && y>=48 && y<192);
            return hit?ramp_color(x,y,wrap,matrix,table,gray):0xffffff;
        });
        grayscale=false;
    }
    sheet();plus_header();texture(1,0,false,false);
    put(plus_record(0x4025,0,4),5);ramp(1,1,1,false);
    put(plus_record(0x4026,0,4),5);brush_shape(0);
    plus_brush(63,0xff0000ff);
    Byte *r=plus_record(0x400a,0x4000,16);xy(r,63,1);plus_coords(r+8,2,(int[]){40,120,160,80},4);
    plus_end();bits(81,24,0,0x660046);
    grid("ramp XOR",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return (y<120?ramp_color(x+.5,y+.5,1,1,1,false):0xff)^0xff0000;
    });
    sheet();plus_header();
    Byte *p=ramp(0,0,0,false);xy(p+32,0x80ff0000,0x800000ff);memcpy(p+40,p+32,8);
    brush_shape(0);plus_end();
    grid("ramp alpha",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return 0x7f7f7f+((ramp_color(x+.5,y+.5,0,0,0,false)&0xfefefe)>>1);
    });
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    ramp(3,1,2,false);brush_shape(1);plus_end();shape(43);
    grid("ramp dual",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    sheet();plus_header();ramp(1,0,256,false);brush_shape(1);plus_end();
    grid("ramp limit",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return ramp_color(x+.5,y+.5,1,0,0,false);
    });
    for(int j=0;j<30;j++){
        sheet();plus_header();
        p=ramp(1,1,j==26?257:j==27?256:2,false);
        switch(j){
        case 0:put(p+8,6);put(p+88,0x80ffffff);break;
        case 1:put(p+8,14);break;
        case 2:put(p+8,18);break;
        case 3:put(p+8,0x8a);break;
        case 4:put(p+12,4);break;
        case 5:put(p+16,0x7fc00000);break;
        case 6:put(p+24,0);break;
        case 7:put(p+28,0xbf800000);break;
        case 8:put(p+36,0x000000ff);put(p+44,0x000000ff);break;
        case 9:put(p+48,0);break;
        case 10:put(p+72,UINT32_MAX);break;
        case 11:put(p+72,1);break;
        case 12:put(p+72,2);break;
        case 13:put(p+76,1);break;
        case 14:put(p+80,0x7f800000);break;
        case 15:put(p+80,0);break;
        case 16:put(p+84,0x3f000000);break;
        case 17:put(p+88,0x7fc00000);break;
        case 18:put(p+92,0x40000000);break;
        case 19:put(p+96,0xbf800000);break;
        case 20:put(p+24,0x3c000000);break;
        case 21:put(p+24,0x7f7fffff);break;
        case 22:put(p-4,47);break;
        case 23:put(p-4,68);break;
        case 24:put(p+40,0);break;
        case 25:put(p+44,0);break;
        case 26:break;
        case 27:put(p+24,0x3e800000);break;
        case 28:put(p+8,2);put(p-4,72);break;
        case 29:put(p+8,6);break;
        }
        brush_shape(0);plus_end();check("ramp invalid",0,0,-1,nil);
    }
}
// [MS-EMFPLUS] 2.3.4.2、12、18。FillPie 先放颜色或画刷号，另两种用标志低字节选笔。
static Byte *pie_record(int kind,int step,bool solid,float start,float sweep,const float *box){
    bool fill=kind==0x4010;
    unsigned flags=fill?(solid?0x8000:0):63;
    Byte *p=plus_record(kind,flags|(step==2?0x4000:0),8+4*step+(fill?4:0));
    if(fill){put(p,solid?0x80ff0000:63);p+=4;}
    memcpy(p,&start,4);memcpy(p+4,&sweep,4);
    if(step==4)memcpy(p+8,box,16);
    else for(int i=0;i<4;i++){
        int16_t v=box[i];memcpy(p+8+2*i,&v,2);
    }
    return p;
}

// 微软 Graphics.DrawPie。参照图每隔至多四分之一度从中心发射射线，
// 用椭圆方程解出距离并连接交点。单独画在灰度位图上，不调用圆弧接口。
static NSData *pie_mask(int kind,double start,double sweep,const float *box,const float *m){
    NSMutableData *mask=[NSMutableData dataWithLength:300*300];
    CGColorSpaceRef space=CGColorSpaceCreateDeviceGray();
    CGContextRef c=CGBitmapContextCreate(mask.mutableBytes,300,300,8,300,space,(CGBitmapInfo)kCGImageAlphaNone);
    CGColorSpaceRelease(space);
    CGContextTranslateCTM(c,0,300);CGContextScaleCTM(c,1,-1);
    CGContextConcatCTM(c,(CGAffineTransform){m[0],m[1],m[2],m[3],m[4],m[5]});
    CGContextSetGrayStrokeColor(c,1,1);CGContextSetGrayFillColor(c,1,1);
    CGContextSetLineWidth(c,12);CGContextSetLineJoin(c,kCGLineJoinRound);CGContextSetLineCap(c,kCGLineCapRound);
    double rx=box[2]/2,ry=box[3]/2,x=box[0]+rx,y=box[1]+ry;
    sweep=fmax(-360,fmin(360,sweep));
    int steps=ceil(fabs(sweep)*4);
    if(kind!=0x4012)CGContextMoveToPoint(c,x,y);
    for(int j=0;j<=steps;j++){
        double ray=(start+sweep*j/steps)*M_PI/180,dx=cos(ray),dy=sin(ray);
        double r=1/hypot(dx/rx,dy/ry);
        if(!j && kind==0x4012)CGContextMoveToPoint(c,x+r*dx,y+r*dy);
        else CGContextAddLineToPoint(c,x+r*dx,y+r*dy);
    }
    if(kind!=0x4012)CGContextClosePath(c);
    CGContextDrawPath(c,kind==0x4010?kCGPathFill:kCGPathStroke);
    CGContextRelease(c);
    return mask;
}
static void plus_pies(void){
    static const float angles[][2]={{0,90},{360,-115},{315,105},{41.5,-65.5},{-45,270},
        {1105.5,193},{63,-284},{13,355},{0,180},{17,-180},{53,360},{12,-480}};
    static const float boxes[][4]={{50,50,200,200},{-114,-48,228,96},{-46.5,-96.25,93,192.5}};
    static const float maps[][6]={{1,0,0,1,0,0},{-1,.25,0,1.5,150,150},{1.25,0,.5,1,150,150}};
    for(int kind=0x4010;kind<=0x4012;kind++)for(int step=2;step<=4;step+=2)
    for(int j=0;j<3;j++)for(int k=0;k<12;k++)@autoreleasepool{
        if(kind==0x4011 && fabs(angles[k][1])>=360)continue;
        float box[4];memcpy(box,boxes[j],16);
        if(step==2)for(int i=0;i<4;i++)box[i]=roundf(box[i]);
        bool gray=j==2,solid=k%2;
        sheet();plus_header();
        if(gray)area_rect(0,40,55,218,213);
        memcpy(plus_record(0x402a,0,24),maps[j],24);
        if(kind!=0x4010)plus_pen(0,12,0x80ff0000,14,(unsigned[]){2,2,2},3);
        else if(!solid)plus_brush(63,0x80ff0000);
        pie_record(kind,step,solid,angles[k][0],angles[k][1],box);plus_end();
        NSData *mask=pie_mask(kind,angles[k][0],angles[k][1],box,maps[j]);
        char name[64];snprintf(name,sizeof(name),"pie %04x/%d/%d/%d",kind,step,j,k);
        grayscale=gray;
        // PDF 阅读器和折线的平滑不同，略过距轮廓一格内的点。另核确实有色块。
        __block int inside=0,skipped=0;
        check_page(name,0,0,0xffffff,nil,^int(int x,int y){
            if(gray && (x<40 || x>=258 || y<55 || y>=268))return 0xffffff;
            if(!x || !y || x==299 || y==299)return 0xffffff;
            Bytes p=(Bytes)mask.bytes+300*y+x;
            for(int a=-1;a<=1;a++)for(int b=-1;b<=1;b++){
                if((p[0]!=0 && p[0]!=255) || p[a*300+b]!=p[0]){skipped++;return -2;}
            }
            if(!*p)return 0xffffff;
            inside++;return gray?0xa6a6a6:0xff7f7f;
        });
        if((inside || skipped) && (inside<100 || skipped>9000)){
            printf("%s inside=%d skipped=%d\n",name,inside,skipped);errors++;
        }
        grayscale=false;
    }
    const float *box=boxes[0];
    // DashStyleDash 的周期为四倍笔宽。用弧长定取样位置，正反向和整圈都从指定起点数。
    for(int sign=-1;sign<=1;sign+=2)for(int turn=1;turn<=2;turn++)for(int j=0;j<8;j++){
        sheet();plus_header();plus_pen(0,10,0xff0000ff,0x20,(unsigned[]){1},1);
        pie_record(0x4012,2,false,90,sign*180*turn,box);plus_end();
        double angle=M_PI/2+sign*(15+20*j)/100.;
        check("pie dash",floor(150+100*cos(angle)),floor(150+100*sin(angle)),j%2?0xffffff:0xff,nil);
    }
    for(int sign=-1;sign<=1;sign+=2){
        sheet();plus_header();plus_pen(0,12,0xff0000ff,0,NULL,0);
        pie_record(0x4012,4,false,180,sign*.01,box);plus_end();
        check("pie short",249,150,0xffffff,nil);
    }
    // 横向渐变填扇形，纹理笔画弧，径向边不许多出来。再核外层路径、局部重画和双格式。
    for(int j=0;j<2;j++){
        sheet();plus_header();ramp(1,0,0,false);
        pie_record(0x4010,2,false,0,90,box);plus_end();
        check("pie gradient",190,150+(j?25:-25),j?ramp_color(190.5,175.5,1,0,0,false):0xffffff,nil);
        sheet();plus_header();texture(0,0,true,false);
        pie_record(0x4012,4,false,315,90,box);plus_end();
        int x=j?250:200,y=j?150:100;
        check("pie texture",x,y,j?tile_color(x,y,0,0,false):0xffffff,nil);
    }
    sheet();add(59,8);shape(43);plus_header();
    pie_record(0x4010,2,true,0,90,box);plus_end();add(60,8);add(62,24);
    check("pie GDI path",80,80,0xff0000,nil);
    sheet();plus_header();pie_record(0x4010,2,true,180,90,box);plus_end();bits(81,24,0,0x660046);
    check("pie XOR",100,100,0x007f7f,nil);
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    pie_record(0x4010,4,true,0,90,box);plus_end();shape(43);
    grid("pie dual",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    for(int j=0;j<19;j++){
        sheet();plus_header();
        if(j==17)plus_pen(0,12,0xffff0000,0x20,(unsigned[]){2},1);
        else if(j!=10)plus_pen(0,12,0xffff0000,0,NULL,0);
        Byte *p=pie_record(j==9?0x4010:j==10?0x4012:0x4011,4,false,45,120,box);
        if(j<6)put(p+4*j,j%2?0xff800000:0x7fc00000);
        if(j==6)put(p+16,0);
        if(j==7)put(p+20,0xbf800000);
        if(j==8)put(p+8,0x4f000000);
        if(j==11)put(p-4,20);
        if(j==12)put(p-12,0x407f4011);
        if(j==13)put(p-12,0x403f4011);
        if(j==14)put(p+4,0);
        if(j==15 || j==16)plus_coords(p+4,4,(int[]){j==15?360:-400},1);
        if(j==18){put(p-12,0x403f4011);put(p-4,16);}
        plus_end();check("pie invalid",0,0,-1,nil);
    }
}
// 微软 Nested Graphics Containers 和 [MS-EMFPLUS] 2.3.7。
// 在纸面反推每个点落在哪一层，独立核对裁剪、变换次序和退栈。
static void plus_level(unsigned kind,unsigned index){
    put(plus_record(kind,0,4),index);
}
static void plus_containers(void){
    // 父层先裁剪，子层替换、取补或重置，孙层再设一个局部选区。
    // 内层重置以后仍应受外面两层约束。Save 不产生新容器。
    for(int parent=0;parent<3;parent++)for(int child=0;child<3;child++)
    for(int mode=0;mode<6;mode++)for(int pop=0;pop<3;pop++)@autoreleasepool{
        sheet();plus_header();
        if(parent<2)area_rect(parent?4:0,35,20,217,212);
        else {put(area_object(0,4),0x10000002);plus_record(0x4034,7,0);}
        plus_level(0x4025,5);
        plus_level(0x4028,9);
        area_rect(child==1?4:0,87,45,193,221);
        if(child==2)plus_record(0x4031,0,0);
        plus_level(0x4028,0xffffffff);
        area_rect(0,112,0,65,300);
        area_rect(mode,147,50,70,207);
        area_band(0xffff0000,0,110);
        plus_level(0x4025,37);
        plus_record(0x4031,0,0);
        area_band(0xff00ff00,110,30);
        plus_level(0x4026,37);
        area_band(0xff0000ff,140,30);
        // End 可越过 Save。恢复外面的 Save 也会丢掉内层。
        plus_level(0x4025,39);area_rect(0,1,1,1,1);
        if(!pop)plus_level(0x4029,0xffffffff);
        if(pop<2)plus_level(0x4029,9);
        plus_level(0x4026,5);
        area_band(0xffff00ff,170,130);plus_end();
        char name[64];snprintf(name,sizeof(name),"container clip %d/%d/%d/%d",parent,child,mode,pop);
        grid(name,^int(int x,int y){
            bool a=x>=35 && x<252 && y>=20 && y<232;
            bool b=x>=87 && x<280 && y>=45 && y<266;
            if(parent==2 || a==parent)return 0xffffff;
            if(y>=170)return 0xff00ff;
            if(child!=2 && b==child)return 0xffffff;
            if(y>=110 && y<140)return 0xff00;
            if(!area_merge(mode,x>=112 && x<177,x>=147 && x<217 && y>=50 && y<257))return 0xffffff;
            return y<110?0xff0000:0xff;
        });
    }
    // 子层的 Set、Reset 和后乘都只改本层。父层旋转或镜像时，先减平移再交换轴。
    const float parents[][6]={{1,0,0,1,70,40},{0,1,-1,0,230,40},{-1,0,0,1,230,40},{2,0,0,2,70,40}};
    for(int j=0;j<4;j++)for(int op=0;op<4;op++)for(int kind=0;kind<3;kind++)@autoreleasepool{
        sheet();plus_header();
        memcpy(plus_record(0x402a,0,24),parents[j],24);
        plus_brush(63,0xffff0000);
        plus_level(0x4028,0);
        memcpy(plus_record(0x402d,0,8),(float[]){16,12},8);
        plus_level(0x4028,1);
        memcpy(plus_record(0x402e,0,8),(float[]){2,1},8);
        if(op==0)plus_record(0x402b,0,0);
        if(op==1)memcpy(plus_record(0x402a,0,24),(float[]){1,0,0,1,8,9},24);
        if(op>=2)memcpy(plus_record(0x402d,op==2?0:0x2000,8),(float[]){10,4},8);
        plus_shape(kind,4,false);
        plus_brush(63,0xff0000ff);
        plus_level(0x4029,1);
        area_band(0xff00ff00,60,4);
        plus_level(0x4029,0);
        plus_shape(0,2,false);plus_end();
        char name[64];snprintf(name,sizeof(name),"container map %d/%d/%d",j,op,kind);
        grid(name,^int(int x,int y){
            double u=x+.5-70,v=y+.5-40;
            if(j==1){u=y+.5-40;v=230-x-.5;}
            if(j==2)u=230-x-.5;
            if(j==3){u/=2;v/=2;}
            if(u>=-10 && u<30 && v>=10 && v<40)return 0xff;
            u-=16;v-=12;
            if(u>=0 && u<300 && v>=60 && v<64)return 0xff00;
            if(op==1){u-=8;v-=9;}
            if(op>=2){u=(u-(op==2?20:10))/2;v-=4;}
            if(kind==2 && u>=0 && u<10 && v>=20 && v<30)return 0xffffff;
            return u>=-10 && u<30 && v>=10 && v<40?0xff0000:0xffffff;
        });
    }
    // 两层都在变换后裁剪。父层先放大再旋转，内层放大后画四色图。
    // 最后落在纸上的两个选区分别为 [70,190)×[80,190) 和 [48,168)×[52,192)。
    for(int format=3;format<=7;format+=2)for(int kind=0;kind<5;kind++)@autoreleasepool{
        sheet();plus_header();picture_object(format);
        memcpy(plus_record(0x402a,0,24),(float[]){0,2,-2,0,240,20},24);
        area_rect(0,30,25,55,60);plus_level(0x4028,3);
        memcpy(plus_record(0x402e,0,8),(float[]){2,2},8);
        area_rect(0,8,18,35,30);plus_level(0x4028,4);
        plus_record(0x4031,0,0);plus_record(0x402b,0,0);
        picture_draw(kind,0,false);plus_level(0x4029,4);plus_level(0x4029,3);plus_end();
        char name[64];snprintf(name,sizeof(name),"enlarge container %d/%d",format,kind);
        grid(name,^int(int x,int y){
            if(x<70 || x>=168 || y<80 || y>=190)return 0xffffff;
            int color=(int[]){0xff0000,0xff00,0xff,0}[(y>=140)+2*(x<120)];
            return format==5?0x7f7f7f+((color&0xfefefe)>>1):color;
        });
    }
    // 外层 GDI 还在构造路径。只有父容器有裁剪时也要保住它。
    sheet();add(59,8);shape(43);plus_header();area_rect(0,0,0,80,300);
    plus_level(0x4028,3);area_band(0xff0000ff,0,300);plus_level(0x4029,3);
    plus_end();add(60,8);add(62,24);
    grid("container GDI path",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:x<80?0xff:0xffffff;
    });
    sheet();plus_header();area_rect(4,110,0,20,300);
    plus_level(0x4028,2);area_rect(0,80,40,90,160);
    plus_pen(0,8,0xff0000ff,0,NULL,0);plus_segment();plus_level(0x4029,2);
    plus_end();bits(81,24,0,0x660046);
    grid("container XOR",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return y>=96 && y<104 && x>=80 && x<170 && (x<110 || x>=130)?0xff00ff:0xffff;
    });
    sheet();plus_header();
    for(int j=0;j<128;j++){
        plus_level(0x4028,j);
        memcpy(plus_record(0x402d,0,8),(float[]){1,1},8);
    }
    plus_shape(0,2,true);plus_level(0x4029,0);plus_end();
    grid("container depth",^int(int x,int y){
        return x>=118 && x<158 && y>=138 && y<168?0xff:0xffffff;
    });
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    plus_level(0x4028,9);area_band(0xff0000ff,0,300);plus_level(0x4029,9);plus_end();shape(43);
    grid("container dual",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    for(int j=0;j<19;j++){
        sheet();plus_header();
        switch(j){
        case 0:plus_record(0x4028,0,0);break;
        case 1:plus_record(0x4028,0,8);break;
        case 2:plus_level(0x4029,7);break;
        case 3:plus_level(0x4028,7);plus_level(0x4029,9);break;
        case 4:plus_level(0x4028,7);plus_level(0x4026,7);break;
        case 5:plus_level(0x4025,7);plus_level(0x4029,7);break;
        case 6:plus_level(0x4028,7);plus_record(0x4029,0,0);break;
        case 7:plus_level(0x4028,7);put(plus_record(0x4029,0,8),7);break;
        case 8:plus_level(0x4028,7);plus_level(0x4029,7);plus_level(0x4029,7);break;
        case 9:for(int k=0;k<129;k++)plus_level(0x4028,k);break;
        case 10:plus_level(0x4028,7);break;
        case 11:plus_level(0x4028,7);put(plus_record(0x4009,0,4),0xffffffff);plus_level(0x4029,7);break;
        case 12:put(plus_record(0x4028,0,8)-4,4);plus_level(0x4029,0);break;
        case 13:plus_level(0x4028,0);put(plus_record(0x4029,0,8)-4,4);break;
        case 14:
            for(int k=0;k<4;k++){
                plus_level(0x4028,k);
                memcpy(plus_record(0x402e,0,8),(float[]){1000000,1},8);
            }
            area_band(0xffff0000,0,300);plus_level(0x4029,0);break;
        case 15:
            plus_coords(plus_record(0x4027,2,36),4,(int[]){48,40,32,32,32,32,16,16},8);
            plus_level(0x4029,0);break;
        case 16:put(plus_record(0x4030,2,4),0x40000000);plus_level(0x4028,0);plus_level(0x4029,0);break;
        case 17:plus_level(0x4028,0);put(plus_record(0x4030,2,4),0x40000000);plus_level(0x4029,0);break;
        case 18:plus_level(0x4028,1);plus_level(0x4028,2);plus_level(0x4029,1);plus_level(0x4029,2);break;
        }
        plus_end();check("container invalid",0,0,-1,nil);
    }
}
// [MS-EMFPLUS] EmfPlusFont、EmfPlusStringFormat、EmfPlusDrawString。
// 奇数长度后故意填非零字，核对输出 PDF 的文字和墨迹，两者都不能多出一个字。
static Byte *label_font(int traits){
    Byte *p=plus_record(0x4008,0x63e,44);
    put(p,0xdbc01002);put(p+4,0x42000000);xy(p+8,2,traits);put(p+20,9);
    memcpy(p+24,u"HelveticaX",20);
    return p;
}
static Byte *label_format(unsigned flags,int x,int y,bool normal){
    Byte *p=plus_record(0x4008,0x73f,60);
    xy(p,0xdbc01002,flags);xy(p+12,x,y);
    if(normal){
        memcpy(p+36,(float[]){1.f/6,1.f/6,1.03f},12);put(p+48,1);
    }else put(p+44,0x3f800000);
    return p;
}
static Byte *label_draw(NSString *str,int w,int h,bool solid){
    int count=(int)str.length,bytes=2*count;
    Byte *p=plus_record(0x401c,solid?0x803e:62,28+((bytes+3)&~3));
    xy(p,solid?0xff0000ff:61,63);put(p+8,count);
    plus_coords(p+12,4,(int[]){40,40,w,h},4);
    memcpy(p+28,[str dataUsingEncoding:NSUTF16LittleEndianStringEncoding].bytes,bytes);
    if(count&1)p[28+bytes]='X';
    return p;
}
// 不钉死字体度量。在白底上量包围盒、实色点、分离的行数和各行所在的区域。
static void label_check(const char *name,NSString *needle,CGRect box,int lines,int color){
    plus_end();
    check_sheet(name,0,0,0xffffff,needle,nil,^bool(Bytes px){
        int left=300,top=300,right=0,bottom=0,rows=0,last=-2,ink=0;
        for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4){
            if(px[0]>=245 && px[1]>=245 && px[2]>=245)continue;
            if(last+1<y)rows++;
            last=y;
            left=MIN(left,x);top=MIN(top,y);right=MAX(right,x+1);bottom=MAX(bottom,y+1);
            if(abs(px[0]-(color>>16))<15 && abs(px[1]-((color>>8)&255))<15 && abs(px[2]-(color&255))<15)ink++;
        }
        if(ink<=15)printf("ink=%d ",ink);
        printf("rows=%d box=%d,%d,%d,%d ",rows,left,top,right,bottom);
        return ink>15 && (!lines || rows==lines) &&
            CGRectContainsRect(box,CGRectMake(left,top,right-left,bottom-top));
    });
}
// [MS-EMFPLUS] EmfPlusDrawDriverString。字形号或字符后紧接每个基线原点，
// 只在整条记录末尾补齐。末尾填非零值，免得错读半个坐标也能过。
static Byte *driver_record(const CGGlyph *ids,int count,bool solid,const float *positions){
    int size=(16+10*count+3)&~3;
    Byte *p=plus_record(0x4036,solid?0x803e:62,size);
    xy(p,solid?0xff2040c0:61,!ids);put(p+12,count);
    for(int j=0;j<count;j++){
        uint16_t v=ids?ids[j%4]:u"HIHI"[j%4];
        memcpy(p+16+2*j,&v,2);
        memcpy(p+16+2*count+8*j,positions+2*(j%4),8);
    }
    if(count%2)memset(p+size-2,0xfe,2);
    return p;
}

// 微软 Graphics::DrawString、DrawDriverString 和 [MS-EMFPLUS] 的 BrushId。
// 参照页用普通 EMF 把字选成剪区，再用 EMF+ 画一个大矩形。核对字孔、纹理原点、
// 画刷自己的变换和世界变换。逐字定位用直接字形号和字符表两种记录。
static void text_brush_pages(const CGGlyph *ids){
    const float pos[]={64,100,164,146,128,84,90,176};
    const float maps[][6]={{1,0,0,1,0,0},{0,1,-1,0,260,20},{-1,0,0,1,270,0},
                           {1,.25f,.5f,1,-25,0},{1.25f,0,0,.75f,0,20}};
    for(int m=0;m<5;m++)for(int t=0;t<2;t++)for(int b=0;b<2;b++)
    for(int v=0;v<5;v++)for(int gray=0;gray<2;gray++)@autoreleasepool{
        grayscale=gray;
        NSMutableData *ref=[NSMutableData dataWithLength:90000*4];
        for(int k=0;k<(t?3:2);k++){
            if(!k){
                glyph_face(0,0);state(18,1);state(19,2);state(22,t?24:0);
                memcpy(add(35,32)+8,maps[m],24);
                add(59,8);
                if(!t)memcpy(glyph_run(NULL,0,0,40,40)+76,u"BOO",6);
                else for(int j=0;j<3;j++){
                    Byte *p=glyph_run(ids,0,0,pos[2*j],pos[2*j+1]);
                    put(p+44,1);memcpy(p+76,ids+j,2);
                }
                add(60,8);state(67,5);
            }else sheet();
            plus_header();
            if(gray)area_rect(0,54,38,160,130);
            memcpy(plus_record(0x402a,0,24),maps[m],24);
            Byte *paint=b?texture(3,v,false,false):ramp(1,v,2,false);
            if(!k){
                Byte *p=plus_record(0x400a,0,24);xy(p,63,1);
                plus_coords(p+8,4,(int[]){0,0,250,250},4);
            }else{
                put(paint-12,0x013d4008); // 画刷 61，字体 62，格式 63。
                label_font(0);
                if(t)driver_record(k==1?ids:NULL,3,false,pos);
                else{label_format(0,0,0,false);label_draw(@"BOO",190,200,false);}
            }
            plus_end();
            char name[80];snprintf(name,sizeof(name),"text brush %d/%d/%d/%d/%d/%d",m,t,b,v,gray,k);
            check_sheet(name,0,0,0xffffff,nil,nil,^bool(Bytes px){
                if(!k){memcpy(ref.mutableBytes,px,ref.length);return true;}
                Bytes other=ref.bytes;
                int ink=0,bad=0;
                for(int j=0;j<90000;j++,px+=4,other+=4){
                    if(MIN(px[0],MIN(px[1],px[2]))<180)ink++;
                    if(abs(px[0]-other[0])>20 || abs(px[1]-other[1])>20 || abs(px[2]-other[2])>20)bad++;
                }
                printf("ink=%d bad=%d ",ink,bad);
                return ink>15 && !bad;
            });
        }
        grayscale=false;
    }
    // 一整笔只有空格或排不下一行，不能把空路径当成整页。然后再画一条横带。
    for(int k=0;k<4;k++){
        sheet();plus_header();label_font(0);
        put(texture(0,0,false,false)-12,0x013d4008);
        if(k==0)driver_record(ids+3,1,false,pos);
        else{
            label_format(k==1?0x2000:0,0,0,false);
            label_draw(k==1?@"ABC":k==2?@"    ":@"\n\n",120,20,false);
        }
        area_band(0xff0000ff,238,20);plus_end();
        grid("text brush empty",^int(int x,int y){return y>=238 && y<258?255:0xffffff;});
    }
    // 切回实色时保留 PDF 文字。多行、替代字体、空行和嵌套容器用同一把画刷。
    for(int b=0;b<2;b++)for(int t=0;t<4;t++){
        sheet();plus_header();label_font(t);label_format(0,1,1,false);
        put((b?texture(1,2,false,false):ramp(1,2,1,false))-12,0x013d4008);
        plus_level(0x4028,9);area_rect(0,80,45,100,130);
        label_draw(@"OO中\n\nBOO",180,140,false);
        plus_level(0x4029,9);plus_brush(61,0xff0000ff);
        driver_record(NULL,1,false,(float[]){40,240});plus_end();
        check_sheet("text brush lines",0,0,0xffffff,@"H",nil,^bool(Bytes px){
            int upper=0,lower=0;
            for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4){
                if(MIN(px[0],MIN(px[1],px[2]))>220)continue;
                if(x>=40 && x<70 && y>=210 && y<240 && px[2]>220)continue;
                if(x<80 || x>=180 || y<45 || y>=175 || (y>=100 && y<120))return false;
                if(y<100)upper++;else lower++;
            }
            return upper>50 && lower>50;
        });
    }
    // 第一批和第三批各有一个可见字。中间的空格不能吃掉剪区。
    sheet();plus_header();label_font(0);put(texture(3,0,false,false)-12,0x013d4008);
    Byte *p=driver_record(NULL,515,false,pos);
    for(int j=1;j<514;j++)memcpy(p+16+2*j,u" ",2);
    plus_end();
    check_sheet("text brush batches",68,90,tile_color(68,90,3,0,false),nil,nil,^bool(Bytes px){
        Bytes last=px+4*(74*300+132);
        int want=tile_color(132,74,3,0,false);
        for(int j=0;j<3;j++)if(abs(last[j]-((want>>(16-8*j))&255))>20)return false;
        return true;
    });
    // 外层 GDI 路径、半透明画刷和异或底图重放。
    for(int k=0;k<3;k++){
        sheet();plus_header();label_font(0);
        Byte *r=ramp(1,0,2,false);put(r-12,0x013d4008);
        xy(r+32,0x80ff0000,0x800000ff);memcpy(r+40,r+32,8);
        if(!k){
            add(59,8);box(add(43,24)+8,5,5,20,20);
        }
        driver_record(NULL,3,false,pos);plus_end();
        if(!k){add(60,8);add(62,24);}
        if(k==2)bits(81,24,0,0x660046);
        int want=0x7f7f7f+((ramp_color(68.5,90.5,1,0,2,false)&0xfefefe)>>1);
        check_sheet("text brush replay",68,90,k==2?want^0xff0000:want,nil,nil,^bool(Bytes px){
            Bytes corner=px+4*(10*300+10);
            return corner[0]>235 && (!k?corner[1]<20:corner[1]>235);
        });
    }
    // [MS-EMFPLUS] 一笔的多行共用画刷原点，短框内的末行必须截断。
    for(int b=0;b<2;b++){
        sheet();plus_header();label_font(0);label_format(0x1000,0,0,false);
        put((b?texture(0,0,false,false):ramp(3,0,0,false))-12,0x013d4008);
        label_draw(@"HHHHHH",55,22,false);plus_end();
        check_sheet("text brush clip",0,0,0xffffff,nil,nil,^bool(Bytes px){
            int ink=0;
            for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4){
                if(MIN(px[0],MIN(px[1],px[2]))>220)continue;
                if(x<40 || x>=95 || y<40 || y>=62)return false;
                ink++;
            }
            return ink>50;
        });
    }
    // 独立查错切后恰过像素中心的镜像接缝，不能由两张都漏点的页相互作证。
    // 按纸面点中心反推画刷坐标，含 x=90 的接缝和负数段。
    for(int gray=0;gray<2;gray++){
        sheet();plus_header();area_rect(0,54,38,160,130);
        memcpy(plus_record(0x402a,0,24),maps[3],24);
        ramp(1,0,2,false);
        Byte *rect=plus_record(0x400a,0,24);xy(rect,63,1);
        plus_coords(rect+8,4,(int[]){-300,-300,700,700},4);plus_end();
        grayscale=gray;
        grid("text brush seam",^int(int x,int y){
            if(x<54 || y<38 || x>=214 || y>=168)return 0xffffff;
            return ramp_color((x+.5+25-.5*(y+.5))/.875,0,1,0,2,gray);
        });
        grayscale=false;
    }
    // 镜像换向时两个相邻色标因精度而重合，仍可逐段打印。下一笔复用同号但不再镜像。
    sheet();plus_header();
    Byte *tiny=ramp(1,0,2,false);put(tiny+56,1);
    brush_shape(1);ramp(0,0,0,false);brush_shape(1);plus_end();
    grid("text brush reset",^int(int x,int y){
        if(x<40 || x>=200 || y<40 || y>=200)return 0xffffff;
        return ramp_color(x+.5,y+.5,0,0,0,false);
    });
    // 复用画刷号后类型不对、末批坏字形、变换异常或记录截短时整页不交。
    for(int j=0;j<6;j++){
        sheet();plus_header();label_font(0);label_format(0,0,0,false);
        put(ramp(1,0,1,false)-12,0x013d4008);
        if(!j)put(texture(1,0,true,false)-12,0x023d4008);
        p=j<3?label_draw(@"OOO",150,80,false):driver_record(ids,257,false,pos);
        if(j==1)put(p,317);
        if(j==2)put(p-4,28);
        if(j==3)memset(p+16+512,255,2);
        if(j==4)put(p+16+514+8*256,0x7fc00000);
        if(j==5)put(p+12,258);
        plus_end();check("text brush invalid",0,0,-1,nil);
    }
}

// GetEnhMetaFileBits 导出的十六进制原页。只套 [MS-EMFSPOOL] 页头页尾，
// 保留录制端的记录计数、编号和补齐。
static bool read_emf(void){
    char line[2*sizeof(bytes)+4];
    if(!fgets(line,sizeof(line),stdin))return false;
    size_t n=strcspn(line,"\r\n");
    if(n%2 || !n || n/2>sizeof(bytes)-40)return false;
    start();length=24;
    for(size_t j=0;j<n;j+=2){
        unsigned v;
        if(sscanf(line+j,"%2x",&v)!=1)return false;
        bytes[length++]=v;
    }
    put(bytes+20,n/2);
    size_t back=length-16;
    Byte *ext=add(13,16);put(ext+4,8);put(ext+8,back);
    return true;
}
// gdipembed.c --packed-emf。五种记录都按原大贴图，选区左上为 (1,1)。
static void packed_files(void){
    for(int f=0;f<3;f++)for(int k=0;k<5;k++){
        if(!read_emf()){errors++;return;}
        char name[40];snprintf(name,sizeof(name),"packed file %d/%d",f,k);
        check_spool(name,5,6,packed_color(f,1,1,false,0xffffff),nil,^int(int x,int y){
            if(x<5 || x>=15 || y<6 || y>=12)return 0xffffff;
            return packed_color(f,x-4,y-5,false,0xffffff);
        },nil);
    }
}
// gdipdriver.c --emf。现场字体可替代，按各自的原点分格查墨迹。
static void driver_files(bool brush){
    for(int page=0;page<(brush?4:2);page++){
        int count=3+page%2;
        if(!read_emf()){errors++;return;}
        if(brush){
            // gdipdriver.c --brush-emf。半透明红蓝两色，先排两行再逐字定位。
            bool lines=page%2==0;
            // 字体可以替代，核对两行或四格都有墨迹，白纸上没有二次叠色。
            check_spool("text brush file",0,0,0xffffff,nil,nil,^bool(Bytes px){
                int ink[4]={0},red=0,blue=0,bad=0;
                for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4){
                    if(px[1]>230)continue;
                    if(px[1]<120)bad++;
                    if(px[0]>px[2]+20)red++;
                    if(px[2]>px[0]+20)blue++;
                    if(lines){
                        if(x<40 || x>=250 || y<40 || y>=130)bad++;
                        else ink[y>=75]++;
                    }else{
                        int k=0;
                        for(;k<4;k++){
                            int dx=x-(int[]){64,164,128,90}[k],dy=y-(int[]){100,146,84,176}[k];
                            if(dx>=-3 && dx<32 && dy>=-33 && dy<3){ink[k]++;break;}
                        }
                        if(k==4)bad++;
                    }
                }
                printf("ink=%d,%d,%d,%d red=%d blue=%d bad=%d ",ink[0],ink[1],ink[2],ink[3],red,blue,bad);
                return !bad && red>15 && blue>15 && ink[0]>15 && ink[1]>15 && (lines || (ink[2]>15 && ink[3]>15));
            });
            continue;
        }
        check_spool("driver file",0,0,0xffffff,@"H",nil,^bool(Bytes px){
            int ink[4]={0},outside=0;
            for(int y=0;y<300;y++)for(int x=0;x<300;x++,px+=4){
                if(px[0]>=230)continue;
                int k=0;
                for(;k<count;k++){
                    int dx=x-(int[]){64,164,128,90}[k],dy=y-(int[]){100,146,84,176}[k];
                    if(dx>=-3 && dx<32 && dy>=-33 && dy<3){ink[k]++;break;}
                }
                if(k==count)outside++;
            }
            printf("ink=%d,%d,%d,%d outside=%d ",ink[0],ink[1],ink[2],ink[3],outside);
            return !outside && ink[0]>15 && ink[1]>15 && ink[2]>15 && (count==3 || ink[3]>15);
        });
    }
}

// 微软 ExtTextOutW 的 TA_BASELINE 和 ETO_GLYPH_INDEX。参照页逐字单独画，
// 不用字距推位置。把旋转、镜像、错切、剪区和黑白页交叉，逐点对照整张纸。
static void driver_pages(const CGGlyph *ids){
    const CGGlyph run[]={ids[0],ids[1],ids[0],ids[1]};
    const float pos[]={64,100,164,146,128,84,90,176};
    const float maps[][6]={{1,0,0,1,0,0},{0,1,-1,0,260,20},{-1,0,0,1,270,0},
                           {1,.25f,.5f,1,-25,0},{1.25f,0,0,.75f,0,20}};
    for(int m=0;m<5;m++)for(int n=3;n<=4;n++)for(int t=0;t<4;t++)@autoreleasepool {
        NSMutableData *ref=[NSMutableData dataWithLength:90000*4];
        grayscale=t&1;
        for(int k=0;k<5;k++){
            if(!k){
                glyph_face(0,0);state(18,1);state(22,24);state(24,0xc04020);
                if(t&2)box(add(30,24)+8,80,40,125,120);
                memcpy(add(35,32)+8,maps[m],24);
                for(int j=0;j<n;j++){
                    Byte *p=glyph_run(run,0,0,pos[j*2],pos[j*2+1]);
                    put(p+44,1);memcpy(p+76,run+j,2);
                }
            }else{
                sheet();plus_header();label_font(0);
                if(t&2)area_rect(0,80,40,125,120);
                if(k>2)plus_brush(61,0xff2040c0);
                memcpy(plus_record(0x402a,0,24),maps[m],24);
                driver_record(k&1?run:NULL,n,k<=2,pos);plus_end();
            }
            char name[80];snprintf(name,sizeof(name),"driver m=%d n=%d t=%d k=%d",m,n,t,k);
            check_sheet(name,0,0,0xffffff,nil,nil,^bool(Bytes px){
                if(!k){memcpy(ref.mutableBytes,px,ref.length);return true;}
                Bytes other=ref.bytes;
                int ink=0,bad=0;
                for(int j=0;j<90000;j++,px+=4,other+=4){
                    if(px[0]<180)ink++;
                    if(abs(px[0]-other[0])>20 || abs(px[1]-other[1])>20 || abs(px[2]-other[2])>20)bad++;
                }
                printf("bad=%d ",bad);
                return ink>15 && !bad;
            });
        }
        grayscale=false;
    }
    for(int trait=0;trait<4;trait++){
        sheet();plus_header();label_font(trait);plus_brush(61,0x80ff0000);
        plus_level(0x4028,9);area_rect(0,50,40,160,100);
        memcpy(plus_record(0x402d,0,8),(float[]){10.5f,5.25f},8);
        driver_record(NULL,4,false,pos);plus_level(0x4029,9);
        label_check("driver container",@"H",CGRectMake(65,50,140,90),0,0xff7f7f);
    }
    // 两个整批空格后还有一个可见的字。
    sheet();plus_header();label_font(0);
    Byte *longrun=driver_record(NULL,513,true,pos);
    for(int j=0;j<512;j++)memcpy(longrun+16+2*j,u" ",2);
    label_check("driver 513",@"H",CGRectMake(60,70,36,34),1,0x2040c0);
    // 局部异或重新画字。字干和红色来源异或，空白处变青色。
    sheet();plus_header();label_font(0);
    driver_record(run,3,true,pos);plus_end();bits(81,24,0,0x660046);
    check_sheet("driver replay",68,90,0xdf40c0,nil,nil,^bool(Bytes px){
        Bytes v=px+4*(110*300+115);
        return v[0]<20 && v[1]>235 && v[2]>235;
    });
    // 在同一页交替两种文字记录，复用字体号后按新字号画。
    sheet();plus_header();label_font(0);label_format(0,0,0,true);
    label_draw(@"HI",120,60,true);put(label_font(1)+4,0x41800000);
    driver_record(NULL,1,true,pos);label_check("driver replace",@"HI",CGRectMake(35,32,95,72),2,255);
    sheet();add(59,8);shape(43);plus_header();label_font(0);
    driver_record(run,4,true,pos);plus_end();add(60,8);add(62,24);
    grid("driver path",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    label_font(0);driver_record(run,4,true,pos);plus_end();
    grid("driver dual",^int(int x,int y){return 0xffffff;});
    sheet();plus_header();label_font(0);
    Byte *late=driver_record(run,257,true,pos);
    memset(late+16+512,255,2);plus_end();check("driver late invalid",0,0,-1,nil);
    for(int j=0;j<26;j++){
        sheet();plus_header();Byte *face=label_font(0);
        if(j==23)memcpy(plus_record(0x402e,0,8),(float[]){2,2},8);
        if(j==0)plus_brush(62,0);
        Byte *p=driver_record(j==1?run:NULL,3,true,pos);
        switch(j){
        case 1:memset(p+20,255,2);break;
        case 2:put(p+12,0);break;
        case 3:put(p+12,0x80000003);break;
        case 4:put(p+12,2);break;
        case 5:put(p+12,4);break;
        case 6:put(p+8,1);break;
        case 7:put(p+4,2);break;
        case 8:put(p+4,5);break;
        case 9:put(p+4,9);break;
        case 10:put(p-12,0x80404036);break;
        case 11:put(p-12,0x003e4036);put(p,62);break;
        case 12:put(p-12,0x003e4036);put(p,317);break;
        case 13:put(p-4,47);break;
        case 14:put(p-4,52);break;
        case 15:put(p+22,0x7fc00000);break;
        case 16:put(p+42,0xff800000);break;
        case 17:put(p+38,0x7f7fffff);break;
        case 18:put(p+16,0x0049d800);break;
        case 19:put(p+16,0x00490000);break;
        case 20:put(face+24,0x0049dc00);break;
        case 21:put(p+4,0x80000001);break;
        case 22:put(p-4,8);break;
        case 23:memcpy(p+22,(float[]){600000000},4);break;
        case 24:put(p+16,0x0049ffff);break;
        case 25:put(p+16,0xdc65d835);break;
        }
        plus_end();check("driver invalid",0,0,-1,nil);
    }
}

static void plus_labels(void){
    for(int x=0;x<3;x++)for(int y=0;y<3;y++)for(int t=0;t<8;t++)@autoreleasepool {
        sheet();plus_header();label_font(t&3);label_format(t&4?0:0x6004,x,y,t&4);
        plus_brush(61,0x80ff0000);
        label_draw(@"HHH",200,200,t&1);
        char name[64];snprintf(name,sizeof(name),"label align %d/%d/%d",x,y,t);
        label_check(name,@"HHH",CGRectMake(34+62*x,36+80*y,92,50),1,t&1?255:0xff7f7f);
    }
    for(int j=0;j<14;j++)@autoreleasepool {
        sheet();plus_header();label_font(0);label_format(0,0,0,true);
        switch(j){
        case 0:label_draw(@"ABC\r\nDEF\nABC",190,200,true);label_check("label CRLF",@"DEF",CGRectMake(40,40,100,130),3,255);break;
        case 1:label_draw(@"ABC ABC",100,200,true);label_check("label wrap",@"ABC",CGRectMake(40,40,100,90),2,255);break;
        case 2:label_draw(@"你好",190,200,true);label_check("label fallback",@"你好",CGRectMake(40,40,100,65),0,255);break;
        case 3:
            plus_level(0x4025,7);label_format(0x1000,0,0,false);plus_level(0x4026,7);
            label_draw(@"HHHHHH",55,22,true);label_check("label clipped",nil,CGRectMake(40,40,55,22),1,255);break;
        case 4:
            plus_level(0x4028,9);area_rect(0,55,0,80,300);
            label_format(0x5000,0,0,false);label_draw(@"HHHHHH",55,22,true);plus_level(0x4029,9);
            label_check("label outer",nil,CGRectMake(55,40,80,45),1,255);break;
        case 5:
            memcpy(plus_record(0x402a,0,24),(float[]){0,1,-1,0,250,10},24);
            label_draw(@"HHH",200,200,true);label_check("label rotate",nil,CGRectMake(165,50,45,90),0,255);break;
        case 6:
            grayscale=true;label_draw(@"Test",180,100,true);
            label_check("label gray",@"Test",CGRectMake(40,40,100,50),0,0x1d1d1d);grayscale=false;break;
        case 7:
            label_format(0x2000,0,0,false);label_draw(@"AAA\nBBB",180,53,true);
            label_check("label full lines",@"AAA",CGRectMake(40,40,100,45),1,255);break;
        case 8:
            label_font(1);label_draw(@"AB",200,50,true);label_font(0);
            memcpy(plus_record(0x402d,0,8),(float[]){0,100},8);
            label_draw(@"CD",200,50,true);label_check("label replace",@"CD",CGRectMake(40,40,80,145),2,255);break;
        case 9:
            label_draw(@"A𝑥B",200,80,true);label_check("label pair",nil,CGRectMake(40,40,120,60),0,255);break;
        case 10:
            label_draw(@"HH\n\nHH",180,200,true);label_check("label blank line",@"HH",CGRectMake(40,40,80,130),2,255);break;
        case 11:
            label_format(0x1000,0,0,true);label_draw(@"HHHHHH",90,90,true);
            label_check("label trim",@"HHH",CGRectMake(40,40,82,45),1,255);break;
        case 12:
            label_format(0,0,0,false);label_draw(@"HH",180,80,true);
            area_band(0xff0000ff,100,20);label_check("label followed by band",@"HH",CGRectMake(0,40,300,80),2,255);break;
        case 13:
            area_rect(0,50,0,200,300);plus_level(0x4028,3);
            memcpy(plus_record(0x402e,0,8),(float[]){1.5f,1.5f},8);
            label_draw(@"HHH",150,80,true);plus_level(0x4029,3);
            label_check("label scaled",@"HHH",CGRectMake(60,60,125,60),1,255);break;
        }
    }
    // EMF+ 的排版框不能吃掉 GDI 正在画的路径。双格式的文字只画备份。
    sheet();add(59,8);shape(43);plus_header();label_font(0);label_format(0,0,0,true);
    label_draw(@"HHH",120,80,true);plus_end();add(60,8);add(62,24);
    grid("label GDI path",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    sheet();size_t at=length;plus_header();put(bytes+at+16,0x14001);
    label_font(0);label_format(0,0,0,true);label_draw(@"HHH",180,100,true);plus_end();
    grid("label dual",^int(int x,int y){return 0xffffff;});
    for(int j=0;j<34;j++){
        sheet();plus_header();Byte *f=label_font(0),*s=label_format(0,0,0,true);
        if(j==0)plus_brush(62,0);
        if(j==1)plus_brush(63,0);
        Byte *d=label_draw(@"ABC",150,80,true);
        switch(j){
        case 2:put(f+20,UINT32_MAX);break;
        case 3:put(f+4,0x7fc00000);break;
        case 4:put(f+8,7);break;
        case 5:put(f+12,0x10);break;
        case 6:put(s+52,0x40000000);break;
        case 7:put(s+56,UINT32_MAX);break;
        case 8:put(s+12,3);break;
        case 9:put(s+16,3);break;
        case 10:put(s+36,0x7f800000);break;
        case 11:put(s+4,2);break;
        case 12:put(d+4,64);break;
        case 13:put(d+8,UINT32_MAX);break;
        case 14:put(d+8,0);break;
        case 15:put(d+12,0x7fc00000);break;
        case 16:put(d+20,0xbf800000);break;
        case 17:put(d-4,28);break;
        case 18:put(s-4,56);break;
        case 19:put(f-4,20);break;
        case 20:put(d-12,0x8040401c);break;
        case 21:put(d-12,0x003e401c);put(d,62);break;
        case 22:put(d+28,0x0041d800);break;
        case 23:put(d+8,1);break;
        case 24:put(f+20,0);break;
        case 25:put(s+44,0x7fc00000);break;
        case 26:put(d+24,0x7f800000);break;
        case 27:put(d+32,0x0058d800);break;
        case 28:put(d+28,0x0041dc00);break;
        case 29:put(f+24,0x0041d800);break;
        case 30:put(d+28,0x00410009);break;
        case 31:put(d+28,0x00410000);break;
        case 32:put(s+32,2);break;
        case 33:put(s+48,3);break;
        }
        plus_end();check("label invalid",0,0,-1,nil);
    }
}
// [MS-EMF] EMR_GRADIENTFILL、TriVertex、GradientTriangle。索引表紧随顶点表。
// RGB 用 0x00～0xff 的高字节，末尾的 Alpha 不影响纸上的遮盖。
static Byte *mesh(int vertices,int count){
    Byte *p=add(118,36+16*vertices+12*count);
    xy(p+24,vertices,count);put(p+32,2);
    return p+36;
}
static void mesh_vertex(Byte *p,int x,int y,unsigned color,unsigned alpha){
    xy(p,x,y);put(p+8,((color>>8)&0xff00)|((color&0xff00)<<16));
    put(p+12,((color&255)<<8)|(alpha<<16));
}
static void indices(Byte *p,int a,int b,int c){
    xy(p,a,b);put(p+8,c);
}
static int paper_rgb(Bytes row,int x){
    return row[4*x]*65536+row[4*x+1]*256+row[4*x+2];
}
static Byte *mesh_square(int perm,bool flip){
    Byte *p=mesh(4,2);
    mesh_vertex(p,40,40,0,0);mesh_vertex(p+16,200,40,0xff0000,0x4000);
    mesh_vertex(p+32,40,200,0x00ff00,0x8000);mesh_vertex(p+48,200,200,0xffff00,0xff00);
    int first[]={0,1,2},second[]={1,2,3};
    if(flip){first[2]=3;second[0]=0;}
    for(int k=0;k<3;k++){
        int j=(perm+(perm>=3?2:1)*k)%3;
        put(p+64+4*k,first[j]);put(p+76+4*k,second[j]);
    }
    return p;
}
static void triangles(void){
    // 真 Windows 2025 Window/be_gradient_tri：逐行查第一、末一点的坐标和 RGB。
    for(int k=0;k<6;k++){
        sheet();Byte *p=mesh(3,1);
        mesh_vertex(p,1,1,0xff0000,0);mesh_vertex(p+16,17,3,0xff00,0);mesh_vertex(p+32,5,14,255,0);
        indices(p+48,k%3,(k+1+(k>=3))%3,(k+2-(k>=3))%3);
        check_sheet("triangle windows",2,2,0xe10b11,nil,nil,^bool(Bytes pixels){
            int row[][4]={{2,8,0xe10b11,0x8d6e02},{2,16,0xd20626,0x0eee02},{2,15,0xc3013a,0x0cd819},
                {3,14,0xa50c4c,0x0bc330},{3,13,0x960760,0x0aad47},{3,12,0x870275,0x08975e},
                {4,11,0x690e87,0x078275},{4,10,0x5a089b,0x066c8c},{4,9,0x4b03af,0x0556a3},
                {5,8,0x2d0fc1,0x0341ba},{5,7,0x1e0ad6,0x022bd1},{5,6,0x0f05ea,0x0115e8}};
            for(int y=0;y<16;y++,pixels+=1200){
                int *v=y<2 || y>=14?NULL:row[y-2];
                for(int x=0;x<20;x++){
                    int got=paper_rgb(pixels,x);
                    if((got!=0xffffff)!=(v && x>=v[0] && x<=v[1]))return false;
                    if(v && ((x==v[0] && got!=v[2]) || (x==v[1] && got!=v[3])))return false;
                }
            }
            return true;
        });
    }
    // Window/dibdraw_triangle_*：先剪纸面再分配，按原三点插值。
    for(int k=0,n=1000;k<5;k++,n*=10){
        sheet();box(add(30,24)+8,0,0,100,50);
        Byte *p=mesh(3,1);mesh_vertex(p,-n,-n,0xff0000,0);mesh_vertex(p+16,n,-n,0xff00,0);
        mesh_vertex(p+32,0,n,255,0);indices(p+48,0,1,2);
        check_sheet("triangle far",0,0,0x3f3f7f,nil,nil,^bool(Bytes pixels){
            int mid[]={0x374482,0x3e407f,0x3f3f7f,0x3f3f7f,0x3f3f7f};
            int last[]={0x304985,0x3e4080,0x3f3f7f,0x3f3f7f,0x3f3f7f};
            for(int y=0;y<300;y++)for(int x=0;x<300;x++)
                if((paper_rgb(pixels+1200*y,x)!=0xffffff)!=(x<100 && y<50))return false;
            return paper_rgb(pixels,0)==0x3f3f7f && paper_rgb(pixels+1200*25,50)==mid[k] &&
                   paper_rgb(pixels+1200*49,99)==last[k];
        });
    }
    // 方块的两条对角线分别切两片。直接用设备位置反推红绿，不借用被测的三角形计算。
    for(int k=0;k<6;k++)for(int flip=0;flip<2;flip++)for(int m=0;m<7;m++)for(int gray=0;gray<2;gray++){
        sheet();grayscale=gray;
        if(m==1)frame();
        if(m==2)xy(add(12,16)+8,-60,32);
        if(m==3)memcpy(add(35,32)+8,(float[]){0,1,-1,0,260,0},24);
        if(m==4)memcpy(add(35,32)+8,(float[]){-1,0,0,1,270,0},24);
        if(m==5)memcpy(add(35,32)+8,(float[]){1,0,.5,1,-12,0},24);
        // Window/dc_map_4、dc_world：正负半格都向大处取整。
        if(m==6)memcpy(add(35,32)+8,(float[]){1,0,0,1,-35.51,17.48},24);
        mesh_square(k,flip);
        char label[48];snprintf(label,sizeof(label),"triangle grid %d/%d/%d/%d",k,flip,m,gray);
        check_sheet(label,299,299,0xffffff,nil,nil,^bool(Bytes data){
            unsigned bad=0;
            for(int y=0;y<300;y++,data+=1200)for(int x=0;x<300;x++){
                int a=x-40,b=y-40;
                if(m==2){a+=60;b-=32;}
                if(m==3){a=y-40;b=220-x;}
                if(m==4)a=230-x;
                if(m==5)a+=12;
                if(m==6){a+=35;b-=18;}
                int got=paper_rgb(data,x),want=0xffffff;
                if(m==5)a=2*a-y;else a*=2;
                bool inside=(m==3?b>0 && b<=160:b>=0 && b<160) &&
                            (m==4?a>0 && a<=320:a>=0 && a<320);
                if(inside && (m!=1 || in_frame(x,y))){
                    int red=a*255/320,green=b*255/160;
                    want=gray?((299*red+587*green+500)/1000)*0x10101:(red<<16)|(green<<8);
                }
                if(got!=want){
                    if(!bad)printf("at=%d,%d got=%06x want=%06x ",x,y,got,want);
                    bad++;
                }
            }
            printf("bad=%u ",bad);
            return !bad;
        });
        grayscale=false;
    }
    sheet();shape(43);
    Byte *p=mesh(3,1);mesh_vertex(p,40,40,0xff,0);mesh_vertex(p+16,200,40,0xff,0);
    mesh_vertex(p+32,40,200,0xff,0);indices(p+48,0,1,2);
    grid("triangle background",^int(int x,int y){
        if(x<40 || y<40 || x>=200 || y>=200)return 0xffffff;
        return x+y<240?255:0xff0000;
    });
    sheet();add(59,8);shape(43);mesh_square(0,false);add(60,8);add(62,24);
    grid("triangle path",^int(int x,int y){
        return x>=40 && x<200 && y>=40 && y<200?0xff0000:0xffffff;
    });
    sheet();mesh_square(4,true);bits(81,24,0,0x660046);
    grid("triangle XOR",^int(int x,int y){
        if(x<40 || y<40 || x>=200 || y>=200)return 0xffffff;
        return ((255-(x-40)*255/160)<<16)|((y-40)*255/160<<8);
    });
    sheet();p=mesh(3,1);
    mesh_vertex(p,INT32_MIN,INT32_MIN,0xff0000,0);mesh_vertex(p+16,INT32_MAX,INT32_MIN,0xff00,0);
    mesh_vertex(p+32,0,INT32_MAX,255,0);indices(p+48,0,1,2);
    grid("triangle extreme",^int(int x,int y){return 0x3f3f7f;});
    for(int j=0;j<3;j++){
        sheet();
        if(!j)box(add(29,24)+8,0,0,300,300);
        p=mesh_square(0,false);
        if(j==1){indices(p+64,1,1,2);indices(p+76,3,1,3);}
        if(j==2)for(int i=0;i<4;i++)put(p+16*i,500+100*(i&1));
        grid("triangle empty",^int(int x,int y){return 0xffffff;});
    }
    // Window/be_gradient_h：低字节也参与插值，三角形沿水平边应得相同的色阶。
    sheet();p=mesh(3,1);
    xy(p,3,5);put(p+8,0x56781234);put(p+12,0x9abc);
    xy(p+16,20,5);put(p+24,0xffff);put(p+28,0x100);
    mesh_vertex(p+32,3,30,0,0);indices(p+48,0,1,2);
    check_sheet("triangle precision",3,5,0x12569a,nil,nil,^bool(Bytes pixels){
        int row[]={0x12569a,0x205191,0x2e4c88,0x3c477f,0x4a4276,0x583d6d,0x663764,0x74325b,
                   0x822d52,0x902849,0x9e2340,0xac1e37,0xba192e,0xc81425,0xd60f1c,0xe40a13,0xf2050a};
        for(int x=0;x<17;x++)if(paper_rgb(pixels+6000,3+x)!=row[x])return false;
        return true;
    });
    // 两个矩形模式仍走轴向渐变。第三个下标不是它们的一部分。
    for(int k=0;k<2;k++){
        sheet();p=add(118,76);xy(p+24,2,1);put(p+32,k);
        mesh_vertex(p+36,40,40,0xff0000,0);mesh_vertex(p+52,200,200,255,0);
        xy(p+68,0,1);
        grid("gradient rect",^int(int x,int y){
            if(x<40 || y<40 || x>=200 || y>=200)return 0xffffff;
            int blue=((k?y:x)-40)*255/160;
            return ((255-blue)<<16)|blue;
        });
    }
    for(int j=0;j<13;j++){
        sheet();if(j==12)box(add(29,24)+8,0,0,300,300);
        p=mesh_square(0,false);
        if(j<6)put(p+64+4*j,j%2?4:UINT32_MAX);
        else if(j==6)put(p-12,UINT32_MAX);
        else if(j==7)put(p-8,UINT32_MAX);
        else if(j==8)put(p-8,0);
        else if(j==9)put(p-4,3);
        else if(j==10)put(p-12,0);
        else if(j==11){length-=4;put(p-32,120);}
        else put(p+84,4);
        check("triangle invalid",0,0,-1,nil);
    }
}

// GetDeviceCaps、打印 Page::cap(8/10)：两头各取整再相减。每边留约 0.47 个设备点，
// 三页的视口宽应是 150、300、600。只改窗口范围，能看出视口是不是沿用了上一页或少了一点。
static void map_pages(void){
    NSMutableData *job=[NSMutableData data];
    struct page paper[4];
    for(int j=0;j<4;j++){
        int margin=j<3?4>>j:0;
        paper[j]=(struct page){{1270,1270,margin,margin,margin,margin},j<3?300<<j:600,true};
        sheet();
        if(j<3){
            state(17,4);state(17,8);xy(add(9,16)+8,300,-300);
        }
        box(add(43,24)+8,60,60,180,180);end();
        size_t off=j?16:0;
        [job appendBytes:bytes+off length:length-off];
    }
    Byte *raw=NULL;
    size_t n=keainie_pdf(job.bytes,job.length,paper,4,&raw);
    checks++;
    if(!n){errors++;printf("map pages bytes=0\n");return;}
    NSData *data=[NSData dataWithBytesNoCopy:raw length:n freeWhenDone:YES];
    CGDataProviderRef provider=CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    CGPDFDocumentRef pdf=CGPDFDocumentCreateWithProvider(provider);
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    int bad=0;
    for(int j=0;j<4;j++){
        CGPDFPageRef page=pdf?CGPDFDocumentGetPage(pdf,1+j):NULL;
        CGContextRef b=CGBitmapContextCreate(NULL,300,300,8,1200,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGContextSetRGBFillColor(b,1,1,1,1);CGContextFillRect(b,CGRectMake(0,0,300,300));
        double margin=paper[j].size[2]*600./2540;
        CGContextTranslateCTM(b,-margin,margin);
        CGContextScaleCTM(b,600./72,600./72);
        if(page)CGContextDrawPDFPage(b,page);
        Bytes row=CGBitmapContextGetData(b);
        for(int y=0;y<300;y++,row+=1200)for(int x=0;x<300;x++){
            int want=x>=60 && x<240 && y>=60 && y<240?0xff0000:0xffffff;
            if(paper_rgb(row,x)!=want)bad++;
        }
        CGContextRelease(b);
    }
    if(!pdf || CGPDFDocumentGetNumberOfPages(pdf)!=4 || bad)errors++;
    printf("map pages samples=360000 bad=%d\n",bad);
    CGColorSpaceRelease(space);if(pdf)CGPDFDocumentRelease(pdf);
    CGDataProviderRelease(provider);
}

// 只量内存 EMF 转 PDF，不含 PDF 阅读。首张热身，后五张各记进程用时和字节数。
static void pattern_cost(bool flood){
    struct page paper={{5080,5080,0,0,0,0},600,true};
    sheet();
    if(flood){
        box(add(30,24)+8,50,50,1100,1100);wall(500,50,1,1099);pour(51,51);
    }else{
        nine_brush(false);xy(add(13,16)+8,7,5);pattern_blt(0,0,1200,1200,0xf00021);
    }
    end();
    for(int j=0;j<6;j++)@autoreleasepool {
        Byte *raw=NULL;
        clock_t start=clock();
        size_t n=keainie_pdf(bytes,length,&paper,1,&raw);
        double ms=1000.*(clock()-start)/CLOCKS_PER_SEC;
        if(!n)errors++;
        if(j)printf("%s 1200x1200 bytes=%zu cpu_ms=%.3f\n",flood?"flood":"PATCOPY",n,ms);
        free(raw);
    }
}

// 600 DPI 的 Letter 纸有 3366 万点，超过单块位图的上限。用 PATCOPY 平铺图案或用两片拼出红绿平面，
// 从 PDF 里只读回分块交界和四角的 32×32 小窗。用同一记录另验整页上限。
enum letter_kind { LetterMesh, LetterBrush, LetterFlood };
static void letter_test(enum letter_kind kind){
    bool tile=kind==LetterBrush;
    const char *name=kind==LetterFlood?"flood":tile?"brush":"triangle";
    sheet();Byte *p=NULL;
    if(kind==LetterFlood){
        // 只有末行连通，第二道墙封到底。上下两处回贴分别用到首带和末带。
        wall(2048,0,1,6599);wall(4096,0,1,6600);
        pour(0,0);
        pattern_blt(2020,0,60,16,0x550009);pattern_blt(2020,6584,60,16,0x550009);
    }else if(tile){
        nine_brush(true);xy(add(13,16)+8,7,5);pattern_blt(0,0,5100,6600,0xf00021);
    }else{
        p=mesh(4,2);
        mesh_vertex(p,0,0,0,0);mesh_vertex(p+16,5100,0,0xff0000,0);
        mesh_vertex(p+32,0,6600,0xff00,0);mesh_vertex(p+48,5100,6600,0xffff00,0);
        indices(p+64,0,1,2);indices(p+76,2,3,1);
    }
    end();
    struct page paper={{21590,27940,0,0,0,0},600,true};
    Byte *raw=NULL;
    size_t n=keainie_pdf(bytes,length,&paper,1,&raw);
    checks++;
    if(!n){errors++;printf("%s letter bytes=0\n",name);return;}
    NSData *data=[NSData dataWithBytesNoCopy:raw length:n freeWhenDone:YES];
    CGDataProviderRef provider=CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    CGPDFDocumentRef pdf=CGPDFDocumentCreateWithProvider(provider);
    CGPDFPageRef page=pdf?CGPDFDocumentGetPage(pdf,1):NULL;
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    int bad=0;
    // 填色每带 4000000 / 5100 = 784 行，核对全部八条带缝。
    int count=kind==LetterFlood?10:5,step=kind==LetterFlood?784:2048;
    for(int i=0;i<4;i++)for(int j=0;j<count;j++){
        int x0=i==0?0:i==3?5068:i*2048-16,y0=j==0?0:j==count-1?6568:j*step-16;
        CGContextRef b=CGBitmapContextCreate(NULL,32,32,8,128,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGContextSetRGBFillColor(b,1,1,1,1);CGContextFillRect(b,CGRectMake(0,0,32,32));
        CGContextTranslateCTM(b,-x0,y0+32-6600);
        CGContextScaleCTM(b,600./72,600./72);
        if(page)CGContextDrawPDFPage(b,page);
        Bytes row=CGBitmapContextGetData(b);
        for(int y=0;y<32;y++,row+=128)for(int x=0;x<32;x++){
            int want=((x+x0)*255/5100<<16)|((y+y0)*255/6600<<8);
            if(tile)want=(1+(x+x0)%3+3*((y+y0+1)%3))*0x190000;
            if(kind==LetterFlood){
                int xx=x+x0,yy=y+y0;
                want=(xx==2048 && yy<6599) || xx==4096?0:xx<4096?0xff0000:0xffffff;
                if(xx>=2020 && xx<2080 && (yy<16 || yy>=6584))want^=0xffffff;
            }
            if(paper_rgb(row,x)!=want)bad++;
        }
        CGContextRelease(b);
    }
    if(bad)errors++;
    printf("%s letter samples=%d bad=%d\n",name,4096*count,bad);
    CGColorSpaceRelease(space);if(pdf)CGPDFDocumentRelease(pdf);CGDataProviderRelease(provider);
    if(tile)return;
    if(kind==LetterMesh){xy(p+16,10200,0);xy(p+32,0,13200);xy(p+48,10200,13200);}
    paper.dpi=1200;
    raw=NULL;checks++;
    n=keainie_pdf(bytes,length,&paper,1,&raw);
    printf("%s budget bytes=%zu\n",name,n);
    if(n)errors++;
    free(raw);
}

// 微软 PatBlt、Ternary Raster Operations。无来源的操作只需目标剪区，
// 带来源或掩码的记录仍要验图。用纸面很小、逻辑尺寸超过 3200 万的目标分开查。
static void rop_pages(void){
    for(int op=0;op<3;op++)for(int map=0;map<3;map++)for(int cut=0;cut<4;cut++)@autoreleasepool {
        sheet();wall(110,0,50,300);
        add(33,8);
        if(cut&1){box(add(30,24)+8,12,17,264,253);add(28,8);}
        if(cut&2)box(add(29,24)+8,90,80,120,130);
        if(op==2){nine_brush(false);xy(add(13,16)+8,-8,11);}
        if(map==1)memcpy(add(35,32)+8,(float[]){-1,0,0,1,300,0},24);
        if(map==2){state(17,8);xy(add(9,16)+8,20,20);}
        if(map==2)pattern_blt(0,0,6000,6000,op?0x5a0049:0x550009);
        else pattern_blt(20,10,6000,6000,op?0x5a0049:0x550009);
        state(34,-1);
        pattern_blt(4,24,286,180,0x550009);
        char name[64];snprintf(name,sizeof(name),"rop %d map=%d cut=%d",op,map,cut);
        grid(name,^int(int x,int y){
            int color=x>=110 && x<160?0:0xffffff;
            bool inside=map==2 || (y>=10 && (map?x<280:x>=20));
            if(cut&1)inside&=x>=12 && x<276 && y>=17 && y<270;
            if(cut&2)inside&=x<90 || x>=210 || y<80 || y>=210;
            if(inside)color^=op==0?0xffffff:op==1?0xff0000:(1+(x+8)%3+3*((y+1)%3))*0x190000;
            return x>=4 && x<290 && y>=24 && y<204?color^0xffffff:color;
        });
    }
    sheet();pattern_blt(0,0,6000,6000,0x660046);check("rop missing source",0,0,-1,nil);
    sheet();Byte *p=bytes+length;bits(78,24,0,0xaa550009);xy(p+32,6000,6000);
    check("rop short mask",0,0,-1,nil);
}

static void check_letter(const char *name,Bytes spool,size_t len,bool reject,ColorAt expected){
    struct page paper={{21590,27940,0,0,0,0},600,true};
    Byte *raw=NULL;
    size_t n=keainie_pdf(spool,len,&paper,1,&raw);
    checks++;
    if(!n || reject){
        if((reject)!=(n==0))errors++;
        printf("%s letter bytes=%zu\n",name,n);free(raw);return;
    }
    NSData *data=[NSData dataWithBytesNoCopy:raw length:n freeWhenDone:YES];
    CGDataProviderRef provider=CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    CGPDFDocumentRef pdf=CGPDFDocumentCreateWithProvider(provider);
    CGPDFPageRef page=pdf?CGPDFDocumentGetPage(pdf,1):NULL;
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef b=CGBitmapContextCreate(NULL,5100,6600,8,20400,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    unsigned bad=0;
    if(b && page){
        CGContextSetRGBFillColor(b,1,1,1,1);CGContextFillRect(b,CGRectMake(0,0,5100,6600));
        CGContextScaleCTM(b,600./72,600./72);
        CGContextDrawPDFPage(b,page);
        Bytes row=CGBitmapContextGetData(b);
        for(int y=0;y<6600;y++,row+=20400)for(int x=0;x<5100;x++){
            int want=expected(x,y);
            if(paper_rgb(row,x)!=want){
                if(!bad)printf("first=%d,%d want=%06x got=%06x ",x,y,want,paper_rgb(row,x));
                bad++;
            }
        }
        if(bad)errors++;
        printf("%s letter samples=33660000 bad=%u\n",name,bad);
    }else {errors++;printf("%s letter read failed\n",name);}
    if(b)CGContextRelease(b);
    CGColorSpaceRelease(space);if(pdf)CGPDFDocumentRelease(pdf);CGDataProviderRelease(provider);
}

// Window/line_rop2、stretch_rop、dibdraw_tile_* 和微软 InvertRgn。
// 左半白、右半黑。裁剪孔横跨多带，最后在贯穿纸面的窄条上再反色一次。
// 用完整页读回，边缘、带缝和缓存重放逐点核对。
enum rop_kind { InvertDest, InvertBrush, InvertSource, XorPath, XorPen, InvertRegion, OverBudget };
static void rop_letter(enum rop_kind kind){
    const char *names[]={"DSTINVERT","PATINVERT","SRCINVERT","FillPath","R2_XORPEN","InvertRgn","budget"};
    const char *name=names[kind];
    sheet();wall(2550,0,2550,6600);
    add(33,8);
    // 5054 列时每带 791 行，与三行图案不同周期。
    if(kind!=InvertDest){
        box(add(30,24)+8,25,31,5054,6520);add(28,8);
        box(add(29,24)+8,171,610,360,3210);
    }
    if(kind==InvertSource){
        stretch_picture(81,true,0x660046,0,0,5100,6600,0,0,8,8);
    }else if(kind==XorPath){
        state(20,7);add(59,8);
        box(add(43,24)+8,0,0,5100,6600);
        box(add(43,24)+8,1800,350,950,5000);
        add(60,8);add(62,24);
    }else if(kind==XorPen){
        // Window/line_rop2 的红笔在白、黑底各得青、红。放大为宽 12 的直角框。
        state(20,7);state(37,0x80000005);
        put(extended_pen(0x12200,12,0,NULL)+40,255);
        box(add(43,24)+8,48,64,5000,6464);
    }else if(kind==InvertRegion){
        Byte *p=add(73,92),*r=p+28;
        put(p+24,64);xy(r,32,1);xy(r+8,2,32);box(r+16,0,0,5100,6600);
        box(r+32,0,0,1700,6600);box(r+48,3500,0,1600,6600);
    }else if(kind==InvertBrush){
        nine_brush(true);xy(add(13,16)+8,-5,13);
        memcpy(add(35,32)+8,(float[]){-2,0,0,2,5100,0},24);
        pattern_blt(0,0,2550,3300,0x5a0049);
    }else pattern_blt(0,0,5100,6600,0x550009);
    state(34,-1);
    if(kind==OverBudget)pattern_blt(0,0,5100,6600,0x550009);
    else pattern_blt(430,0,240,6600,0x550009);
    end();
    check_letter(name,bytes,length,kind==OverBudget,^int(int x,int y){
        int want=x<2550?0xffffff:0;
        bool visible=x>=25 && x<5079 && y>=31 && y<6551 && !(x>=171 && x<531 && y>=610 && y<3820);
        if(kind==InvertDest || visible){
            if(kind==InvertSource)want^=swatch((2*x+1)*4/5100,(2*y+1)*4/6600);
            else if(kind==InvertBrush)want^=(1+(x+5)%3+3*((y+2)%3))*0x190000;
            else if(kind==XorPath){
                if(x<1800 || x>=2750 || y<350 || y>=5350)want^=0xff0000;
            }else if(kind==XorPen){
                if(x>=42 && x<5054 && y>=58 && y<6534 &&
                   (x<54 || x>=5042 || y<70 || y>=6522))want^=0xff0000;
            }else if(kind!=InvertRegion || x<1700 || x>=3500)want^=0xffffff;
        }
        if(x>=430 && x<670)want^=0xffffff;
        return want;
    });
}

// [MS-EMF] EMR_SETDIBITSTODEVICE、Window/dib_to_device。Letter 600 DPI 单色图
// 每行 638 字节另补两字节。整图和三条错序记录都跨内部带缝，再反色一条竖带。
static void scan_letter(int mode){
    const char *names[]={"bottom","top","bottom parts","top parts","short last","scan budget"};
    bool top=mode&1,parts=mode==2 || mode==3;
    int count=parts?3:mode==5?2:1;
    sheet();size_t at=length;
    pattern_blt(123,0,211,6600,0x550009);end();
    size_t extra=124*count+640*6600*(mode==5?2:1);
    Byte *spool=calloc(1,length+extra);
    if(!spool){errors++;return;}
    memcpy(spool,bytes,at);memcpy(spool+at+extra,bytes+at,length-at);
    put(spool+20,u(bytes+20)+extra);put(spool+72,u(bytes+72)+extra);
    put(spool+76,u(bytes+76)+count);put(spool+length+extra-8,u(bytes+length-8)+extra);
    for(int k=0;k<count;k++){
        int first=parts?(int[]){1111,0,5555}[k]:0,lines=parts?(int[]){4444,1111,1045}[k]:6600;
        int len=640*lines;
        Byte *p=spool+at,*b=p+76;
        xy(p,80,124+len);xy(p+40,5100,6600);xy(p+48,76,48);xy(p+56,124,len-(mode==4));
        xy(p+68,first,lines);put(b,40);xy(b+4,5100,top?-6600:6600);put(b+12,65537);
        put(b+40,0x225588);put(b+44,0xffcc11);
        for(int j=0;j<lines;j++){
            int row=top?first+j:6599-first-j;
            for(int i=0;i<638;i++)p[124+640*j+i]=(Byte)(i*7+row*23);
        }
        at+=124+len;
    }
    check_letter(names[mode],spool,length+extra,mode>=4,^int(int x,int y){
        int bit=((x/8*7+y*23)>>(7-x%8))&1;
        int want=bit?0xffcc11:0x225588;
        return x>=123 && x<334?want^0xffffff:want;
    });
    free(spool);
}

// Window/sc_draw_* 的 todevice。与 w_scale.h 一样从 (2,2) 贴同一张 4×3 的正高度图。
static void scan_map(int mode){
    if(mode>=1 && mode<=4){
        state(17,8);xy(add(9,16)+8,mode==2 || mode==4?2:1,mode==2?2:1);
        xy(add(11,16)+8,mode==1?2:mode==4?3:1,mode==1?2:mode==3?-1:1);
        if(mode==3)xy(add(12,16)+8,0,40);
    }else if(mode==5)memcpy(add(35,32)+8,(float[]){1.5,0,0,1.5,0,0},24);
    else if(mode==6)memcpy(add(35,32)+8,(float[]){.8,.6,-.6,.8,9,0},24);
}
static Byte *scan_record(int width,int height,int first,int lines){
    int len=width*4*lines;
    Byte *p=add(80,116+len);
    xy(p+24,2,2);xy(p+40,width,abs(height));xy(p+48,76,40);xy(p+56,116,len);
    xy(p+68,first,lines);put(p+76,40);xy(p+80,width,height);put(p+88,0x200001);
    return p;
}
static void scan_pages(void){
    static const int px[]={0xff0000,0,0,0xff,0,0xff0000,0xffffff,0,0,0xffff00,0,0xff};
    for(int mode=1;mode<=6;mode++){
        int dx=(int[]){2,4,1,2,3,3,9}[mode],dy=(int[]){2,4,1,38,2,3,3}[mode];
        sheet();scan_map(mode);
        memcpy(scan_record(4,3,0,3)+116,px,sizeof(px));
        grid("scan map",^int(int x,int y){
            x-=dx;y-=dy;
            return x>=0 && x<4 && y>=0 && y<3?px[4*(2-y)+x]:0xffffff;
        });
    }
    // Window/dib_to_device。只给中间几行，按整图坐标取一个偏心框。大图和小图呈现相同。
    for(int large=0;large<2;large++)for(int top=0;top<2;top++)for(int mode=0;mode<4;mode++)
    for(int clip=0;clip<2;clip++)for(int part=0;part<6;part++)@autoreleasepool {
        int width=large?512:12,height=large?65536:10;
        int first=(int[]){0,1,3,5,7,8}[part],count=part==5?2:3;
        // 大图用每行 1 位的图另测。这里用高而窄的 32 位图，最多给三行。
        sheet();add(33,8);
        if(clip){box(add(30,24)+8,101,100,6,6);box(add(29,24)+8,103,102,2,3);}
        if(mode==1)memcpy(add(35,32)+8,(float[]){2,0,0,2,96,96},24);
        if(mode==2)memcpy(add(35,32)+8,(float[]){0,1,-1,0,102,98},24);
        if(mode==3)memcpy(add(35,32)+8,(float[]){-1,0,0,-1,102,102},24);
        Byte *p=scan_record(width,top?-height:height,top?first:height-first-count,count);
        if(!mode)xy(p+24,100,100);
        xy(p+32,3,height-8);xy(p+40,8,6);
        for(int j=0;j<count;j++)for(int x=0;x<width;x++)
            put(p+116+4*(j*width+x),swatch(x,first+(top?j:count-1-j)));
        state(34,-1);pattern_blt(102,99,4,9,0x550009);
        char name[80];snprintf(name,sizeof(name),"scans large=%d top=%d mode=%d clip=%d part=%d",large,top,mode,clip,part);
        grid(name,^int(int x,int y){
            int col=x-100,row=y-100,v=0xffffff;
            bool visible=!clip || (col>=1 && col<7 && !(col>=3 && col<5 && row>=2 && row<5));
            if(visible && col>=0 && col<8 && row>=0 && row<6 && row+2>=first && row+2<first+count)
                v=swatch(col+3,row+2);
            return x>=102 && x<106 && y>=99 && y<108?v^0xffffff:v;
        });
    }
    // [MS-WMF] DeviceIndependentBitmap。位域、索引和整幅压缩图也应按设备格贴。
    const int kinds[][2]={{1,0},{4,0},{8,0},{16,0},{24,0},{32,0},{16,3},{32,3},{4,2},{8,1},{0,4},{0,5}};
    for(int k=0;k<12;k++)for(int gray=0;gray<2;gray++)@autoreleasepool {
        sheet();scan_map(1);Byte *p=bytes+length;bits(80,kinds[k][0],kinds[k][1],0);
        xy(p+32,1,1);xy(p+40,6,5);grayscale=gray;
        grid("scans format",^int(int x,int y){
            return x>=80 && x<86 && y>=80 && y<85?(gray?0x4c4c4c:0xff0000):0xffffff;
        });
        grayscale=false;
    }
    for(int k=0;k<8;k++){
        sheet();Byte *p=scan_record(512,-65536,0,2);
        switch(k){
        case 0:put(p+60,4095);break;
        case 1:put(p+68,65535);break;
        case 2:put(p+72,0);break;
        case 3:put(p+72,UINT32_MAX);break;
        case 4:put(p+84,-65537);break;
        case 5:put(p+92,1);break;
        case 6:put(p+80,65537);break;
        case 7:put(p+56,76);break;
        }
        check("invalid scans",0,0,-1,nil);
    }
}
// printscans.c --emit。每张 8×6 图收到三条记录，顺序为中、头、尾。
static void scan_files(void){
    for(int mode=0;mode<3;mode++)for(int top=0;top<2;top++){
        if(!read_emf()){errors++;return;}
        check_spool("scan file",0,0,0xffffff,nil,^int(int x,int y){
            x-=mode==1?8:mode==2?20:4;y-=mode==1?8:4;
            return x>=0 && x<8 && y>=0 && y<6?(x+1)*0x1b0000+(y+1)*0x2300+0x55:0xffffff;
        },nil);
    }
}

// [MS-EMF] EMR_BITBLT、EMR_STRETCHBLT、EMR_STRETCHDIBITS。将整图插到小页头尾之间，
// 使其后的反色记录必须重用铺好的各带。大页逐点比，偏心取图另用 300×300 纸。
static Byte *insert_record(size_t at,int size){
    Byte *spool=calloc(1,length+size);
    if(!spool){errors++;return NULL;}
    memcpy(spool,bytes,at);memcpy(spool+at+size,bytes+at,length-at);
    put(spool+20,u(bytes+20)+size);put(spool+72,u(bytes+72)+size);
    put(spool+76,u(bytes+76)+1);put(spool+length+size-8,u(bytes+length-8)+size);
    length+=size;
    return spool;
}
static Byte *large_record(size_t at,int type,int depth,int width,int height,int info){
    int header=type==81?80:type==76?100:108,k=type==81?48:84;
    int len=((depth*width+31)/32)*4*abs(height),size=header+info+len;
    Byte *spool=insert_record(at,size);
    if(!spool)return NULL;
    Byte *p=spool+at,*b=p+header;
    xy(p,type,size);xy(p+k,header,info);xy(p+k+8,header+info,len);
    put(p+(type==81?68:40),0xcc0020);
    if(type!=81){put(p+52,0x3f800000);put(p+64,0x3f800000);}
    put(b,40);xy(b+4,width,height);put(b+12,1+(depth<<16));
    return spool;
}
static int large_ink(int x,int y){
    return ((x/8*7+y*23)>>(7-x%8))&1?0xffcc11:0x225588;
}
// 微软 Ternary Raster Operations。用逐个公式核结果，避免照抄回放器的真值表算法。
static int source_color(unsigned op,int src,int dst,int pat){
    switch(op){
    case 0xcc0020:return src;
    case 0x660046:return src^dst;
    case 0x8800c6:return src&dst;
    case 0xee0086:return src|dst;
    case 0x330008:return src^0xffffff;
    case 0x1100a6:return (src|dst)^0xffffff;
    case 0x440328:return src&~dst;
    case 0xbb0226:return (src^0xffffff)|dst;
    case 0xc000ca:return src&pat;
    case 0xfb0a09:return (src^0xffffff)|pat|dst;
    default:return -1;
    }
}
// Window/stretch_mirror、stretch_pick、stretch_combine_* 和 stretch_halftone。
// 5100×6600 原大或两轴各减半。中途挖孔，末尾再反色，覆盖各带的起止行。
static void large_letter(int mode,bool rop){
    int type=mode==0?76:mode&1?77:81;
    bool top=mode&1,flip=mode==2 || mode==4 || mode==5;
    int scale=mode>=3?2:1,w=5100/scale,h=6600/scale;
    unsigned op=rop?(unsigned[]){0x660046,0xc000ca,0xee0086,0x8800c6,0x660046,0xfb0a09,0x330008}[mode]:0xcc0020;
    sheet();state(21,scale==1?3:mode-2);
    if(rop){
        wall(1290,0,3810,6600);
        nine_brush(top);xy(add(13,16)+8,-5,13);
    }
    add(33,8);box(add(29,24)+8,130,779,194,1801);
    size_t at=length;
    state(34,-1);pattern_blt(123,0,211,6600,0x550009);end();
    Byte *spool=large_record(at,type,1,5100,top?-6600:6600,48);
    if(!spool)return;
    Byte *p=spool+at,*b=p+u(p+(type==81?48:84));
    put(p+(type==81?68:40),op);
    put(b+40,0x225588);put(b+44,0xffcc11);
    if(flip)xy(p+24,w-1,h-1);
    xy(p+(type==81?72:32),flip?-w:w,flip?-h:h);
    if(type!=76)xy(p+(type==81?40:100),5100,6600);
    for(int y=0;y<6600;y++)for(int j=0;j<638;j++)
        b[48+640*(top?y:6599-y)+j]=(Byte)(j*7+y*23);
    char name[40];snprintf(name,sizeof(name),"whole %d mode=%d op=%x",type,mode,op);
    check_letter(name,spool,length,false,^int(int x,int y){
        int bg=rop && x>=1290?0:0xffffff,want=bg;
        if(x<w && y<h && !(x>=130 && x<324 && y>=779 && y<2580)){
            int i=scale*(flip?w-1-x:x),j=scale*(flip?h-1-y:y);
            int a=large_ink(i,j);
            if(scale==1)want=a;
            else{
                int b=large_ink(i+1,j),c=large_ink(i,j+1),d=large_ink(i+1,j+1);
                if(mode==3)want=a&b&c&d;
                if(mode==4)want=a|b|c|d;
                if(mode==5)want=a;
                if(mode==6){
                    want=0;
                    for(int k=0;k<24;k+=8)want|=(((a>>k&255)+(b>>k&255)+(c>>k&255)+(d>>k&255))/4)<<k;
                }
            }
            want=source_color(op,want,bg,(1+(x+5)%3+3*((y+2)%3))*0x190000);
        }
        return x>=123 && x<334?want^0xffffff:want;
    });
    free(spool);
}
// Palette/dib_table_short、Window/stretch_dibits。宽度故意不对齐，彩色图取末列，
// 来源纵坐标一份从上量，一份从下量。16 位另查 565，32 位另查换通道位域。
static void large_crops(void){
    for(int variant=0;variant<8;variant++)for(int type=76;type<=81;type+=type==76?1:4)
    for(int top=0;top<2;top++)@autoreleasepool {
        int depth=(int[]){1,4,8,16,16,24,32,32}[variant],width=5101,height=6600;
        int stride=(width*depth+31)/32*4;
        bool fields=variant==4 || variant==7,gray=top && type==77;
        int info=fields?52:depth<=8?48:40,k=type==81?48:84;
        sheet();state(21,3);size_t at=length;
        pattern_blt(104,97,3,13,0x550009);end();
        Byte *spool=large_record(at,type,depth,width,top?-height:height,info);
        if(!spool)return;
        Byte *p=spool+at,*b=p+u(p+k);
        xy(p+24,100,100);xy(p+(type==81?72:32),8,7);xy(p+(type==81?32:44),width-8,13);
        if(type!=76)xy(p+(type==81?40:100),8,7);
        if(depth<=8){put(b+32,2);put(b+40,0xff0000);put(b+44,0xff);}
        if(fields){
            put(b+16,3);xy(b+40,depth==16?0xf800:255,depth==16?0x7e0:0xff00);put(b+48,depth==16?31:0xff0000);
        }
        for(int y=0;y<7;y++)for(int x=0;x<8;x++){
            int j=type==81?height-20+y:13+y,i=width-8+x;
            Byte *v=b+info+stride*(top?j:height-1-j)+i*depth/8;
            bool blue=(x+y*3)%5<2;
            if(depth<=8)*v|=blue<<(8-depth-i*depth%8);
            else if(depth==16){uint16_t ink=blue?31:fields?0xf800:0x7c00;memcpy(v,&ink,2);}
            else v[blue==fields?2:0]=255;
        }
        grayscale=gray;
        char name[48];snprintf(name,sizeof(name),"crop %d variant=%d top=%d",type,variant,top);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,want=0xffffff;
            if(x>=0 && x<8 && y>=0 && y<7){
                bool blue=(x+y*3)%5<2;
                want=gray?(blue?0x1d1d1d:0x4c4c4c):blue?255:0xff0000;
            }
            return x>=4 && x<7 && y>=-3 && y<10?want^0xffffff:want;
        },nil);
        grayscale=false;free(spool);
    }
}

// Window/stretch_pick、stretch_rop、Palette/brush_mem32。两轴 8→3 选 1、4、6，
// 放大两倍则每点占四格。剪区挖掉一列，确认没有相对剪区重新取样。
static void large_edges(void){
    for(int type=77;type<=81;type+=4)for(int mode=0;mode<5;mode++)for(int sign=0;sign<4;sign++){
        bool xflip=sign&1,yflip=sign&2;
        sheet();make_palette(4,64);state(48,4);state(21,3);
        add(33,8);box(add(29,24)+8,101,0,1,300);
        state(17,8);xy(add(9,16)+8,2,2);xy(add(11,16)+8,1,1);
        size_t at=length;
        state(34,-1);pattern_blt(102,100,1,16,0x550009);end();
        Byte *spool=large_record(at,type,1,5100,-6600,44);
        if(!spool)return;
        int k=type==81?48:84,side=mode==0?3:mode==1?16:8;
        Byte *p=spool+at,*b=p+u(p+k);
        put(p+(type==81?64:80),1);put(b+40,5+(37<<16));
        xy(p+24,200+(xflip?2*side-1:0),200+(yflip?2*side-1:0));
        xy(p+(type==81?72:32),xflip?-2*side:2*side,yflip?-2*side:2*side);
        xy(p+(type==81?32:44),mode==2?-2:mode==3?5098:mode==4?5100:0,type==81?6592:0);
        xy(p+(type==81?40:100),8,8);
        for(int j=0;j<8;j++){
            b[44+640*j]=(Byte)(0x87+j*17);
            b[44+640*j+637]=(Byte)(0x92+j*33);
        }
        char name[48];snprintf(name,sizeof(name),"%s %d/%d/%d",mode==1?"enlarge whole":"mapped whole",type,mode,sign);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,want=0xffffff;
            int start=mode==2?2:0,last=mode==3?2:mode==4?0:side;
            if(x!=1 && x>=start && x<last && y>=0 && y<side){
                int u=xflip?last-1-x:x-start,v=yflip?side-1-y:y;
                // 同 base_nt::stretch::Axis，翻的是选中的来源位置。
                if(!mode){
                    u=(int[]){1,4,6}[x];v=(int[]){1,4,6}[y];
                    if(xflip)u=7-u;
                    if(yflip)v=7-v;
                }
                if(mode==1){u/=2;v/=2;}
                int bits=mode==3?0x92+v*33:0x87+v*17;
                want=palette_rgb((bits>>(7-u-(mode==3?2:0)))&1?37:5);
            }
            return x==2 && y>=0 && y<16?want^0xffffff:want;
        },nil);
        free(spool);
    }
    // 本地限额按整图扣。正好 6400 万点时仅缩成一个点，下一张再读一格底就超额。
    for(int mode=0;mode<14;mode++){
        int width=mode<=2?8000:5100,height=mode<=2?8000+(mode==2):6600;
        sheet();state(21,mode==0?4:3);size_t at=length;
        if(mode==1)pattern_blt(100,100,1,1,0x550009);
        end();
        Byte *spool=large_record(at,77,1,width,-height,48);
        if(!spool)return;
        Byte *p=spool+at,*b=p+108;
        put(b+40,0x3296ca);put(b+44,0xcc0000);xy(p+24,100,100);xy(p+32,1,1);xy(p+100,width,height);
        switch(mode){
        case 3:put(p+96,u(p+96)-1);break;
        case 4:put(p+92,110);break;
        case 5:put(p+88,44);break;
        case 6:put(b+32,1);b[48+3300*640+318]=255;break;
        case 7:put(p+100,INT_MIN);break;
        case 8:put(p+52,0);break;
        case 9:put(b+16,1);break;
        case 10:put(p+40,0x660046);break;
        case 11:put(p+32,65537);break;
        case 12:put(b+4,65537);break;
        case 13:put(p+104,0);break;
        }
        check_data(spool,length,"whole limit",100,100,mode==10?0xcd6935:mode?-1:0x3296ca,nil,nil,nil);
        free(spool);
    }
}

// Window/stretch_rop、stretch_pick 和 dibdraw_tile_*。来源在纸外很远，剪区再从
// 目标里切掉一列。反色跨过目标和孔，要求重画时仍能找到原先的纸面和画刷相位。
static void source_pages(void){
    const unsigned ops[]={0x660046,0x8800c6,0xee0086,0x330008,0x1100a6,0x440328,0xbb0226,0xc000ca,0xfb0a09};
    for(int kind=0;kind<9;kind++)for(int type=76;type<=81;type+=type==76?1:4)
    for(int mode=0;mode<4;mode++)@autoreleasepool {
        unsigned op=ops[kind];
        bool dib=type==81,top=mode&1,pattern=mode&2,gray=mode==1;
        bool flip=type!=76 && (mode==1 || mode==2);
        int w=type==76?8:mode==1?3:mode==2?16:8,h=type==76?8:mode==1?16:mode==2?3:8;
        sheet();wall(102,0,4,300);state(21,3);
        if(pattern){nine_brush(top);xy(add(13,16)+8,-5,13);}
        add(33,8);box(add(29,24)+8,101,0,1,300);
        if(mode==3){box(add(30,24)+8,104,102,4,3);add(28,8);}
        int scale=type==76?1:2;
        state(17,8);xy(add(9,16)+8,scale,scale);xy(add(11,16)+8,1,1);
        size_t at=length;
        state(34,-1);pattern_blt(100,103,13,2,0x550009);end();
        Byte *spool=large_record(at,type,1,5100,top?-6600:6600,48);
        if(!spool)return;
        Byte *p=spool+at,*b=p+u(p+(dib?48:84));
        put(b+40,0x225588);put(b+44,0xffcc11);put(p+(dib?68:40),op);
        xy(p+24,(100+(flip?w:0))*scale-flip,(100+(flip?h:0))*scale-flip);
        xy(p+(dib?72:32),(flip?-w:w)*scale,(flip?-h:h)*scale);
        xy(p+(dib?32:44),5088,dib?0:6592);
        if(type!=76)xy(p+(dib?40:100),8,8);
        for(int j=0;j<8;j++)b[48+640*(top?6592+j:7-j)+636]=(Byte)(j*23);
        grayscale=gray;
        char name[64];snprintf(name,sizeof(name),"source %x/%d/%d",op,type,mode);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,bg=x>=2 && x<6?0:0xffffff,want=bg;
            if(x>=0 && x<w && y>=0 && y<h && x!=1 && (mode!=3 || (x>=4 && y>=2 && y<5))){
                int a=(8*x+4)/w,b=(8*y+4)/h;
                int src=large_ink(flip?7-a:a,flip?7-b:b);
                int pat=pattern?(1+(i+5)%3+3*((j+2)%3))*0x190000:0xff0000;
                want=source_color(op,src,bg,pat);
                if(gray)want=(int)(.299*(want>>16)+.587*(want>>8&255)+.114*(want&255))*0x10101;
            }
            return y>=3 && y<5 && x>=0 && x<13?want^0xffffff:want;
        },nil);
        grayscale=false;free(spool);
    }
    // 限额按来源和可见目标的较大者计。最后两页空交集，不应在后续读底时重扣。
    for(int k=0;k<10;k++)@autoreleasepool {
        sheet();state(21,3);size_t at=length;
        if(k==1 || k>=8)pattern_blt(100,100,1,1,0x550009);
        end();
        Byte *spool=large_record(at,77,1,8000,-8000-(k==2),48);
        if(!spool)return;
        Byte *p=spool+at;
        put(p+148,0x225588);put(p+152,0xffcc11);put(p+40,0x660046);
        xy(p+24,100,100);xy(p+32,1,1);xy(p+100,8,8);
        switch(k){
        case 3:put(p+52,0);break;
        case 4:put(p+96,u(p+96)-1);break;
        case 5:put(p+140,1);p[156+4000]=8;break;
        case 6:put(p+32,65537);break;
        case 7:put(p+100,0);break;
        case 8:put(p+44,8000);break;
        case 9:put(p+24,300);break;
        }
        check_data(spool,length,"source limit",100,100,k==0?0xddaa77:k>=8?0:-1,nil,nil,nil);
        free(spool);
    }
}

// [MS-EMF] EMR_MASKBLT、EMR_PLGBLT。两幅图各有自己的行方向和步长。
// 来源用两种颜色，掩码故意把 0 写成白色、1 写成黑色。Window/dibdraw_mask_10 看位值。
static Byte *mask_record(size_t at,int kind,int sw,int sh,int mw,int mh){
    bool plg=kind>=4;
    int header=plg?140:128,k=plg?96:84;
    int ss=(sw+31)/32*4,ms=(mw+31)/32*4,sl=ss*abs(sh),ml=ms*abs(mh);
    int size=header+(sw?48+sl:0)+(mw?48+ml:0);
    Byte *spool=calloc(1,length+size);
    if(!spool){errors++;return NULL;}
    memcpy(spool,bytes,at);memcpy(spool+at+size,bytes+at,length-at);
    put(spool+20,u(bytes+20)+size);put(spool+72,u(bytes+72)+size);
    put(spool+76,u(bytes+76)+1);put(spool+length+size-8,u(bytes+length-8)+size);
    length+=size;
    Byte *p=spool+at;
    xy(p,plg?79:78,size);
    if(!plg)put(p+40,(unsigned[]){0xaacc0020,0xcc660046,0xf08800c6,0x55f00021}[kind]);
    put(p+k-32,0x3f800000);put(p+k-20,0x3f800000);
    if(sw){
        Byte *b=p+header;
        xy(p+k,header,48);xy(p+k+8,header+48,sl);
        put(b,40);xy(b+4,sw,sh);put(b+12,65537);xy(b+40,0x225588,0xffcc11);
        for(int y=0;y<abs(sh);y++)for(int x=0;x<(sw+7)/8;x++)
            b[48+ss*(sh<0?y:sh-y-1)+x]=(Byte)(x*7+y*23);
    }
    if(mw){
        Byte *m=p+size-ml-48;
        xy(p+k+28,m-p,48);xy(p+k+36,m-p+48,ml);
        put(m,40);xy(m+4,mw,mh);put(m+12,65537);put(m+40,0xffffff);
        for(int y=0;y<abs(mh);y++)for(int x=0;x<(mw+7)/8;x++)
            m[48+ms*(mh<0?y:mh-y-1)+x]=(Byte)(x*19+y*31+0x51);
    }
    return spool;
}
// Window/be_maskblt、be_plgblt。用布尔式核两种运算，掩码起点和来源起点都不在字节边界。
static int mask_color(int kind,int x,int y,int src,int dst,int pat){
    bool on=kind==7 || (((x/8*19+y*31+0x51)>>(7-x%8))&1);
    if(kind==1)return on?src^dst:src;
    if(kind==2)return on?src&dst:pat;
    if(kind==3)return on?pat:dst^0xffffff;
    return on?src:dst;
}
static void mask_pages(void){
    for(int kind=0;kind<8;kind++)for(int big=1;big<=3;big++)for(int mode=0;mode<4;mode++)@autoreleasepool {
        bool plg=kind>=4,turn=kind==5,flip=kind==6,gray=mode==2;
        int sw=kind==3?0:big&1?5100:21,sh=sw==5100?6600:13;
        int mw=kind==7?0:big&2?5107:16,mh=mw==5107?6603:12;
        if(sw<5100 && mw<5100)continue;
        int sx=sw-13,sy=sh-7,mx=mw-11,my=mh-6;
        sheet();wall(102,0,4,300);
        if(kind==2 || kind==3){nine_brush(mode&1);xy(add(13,16)+8,-5,13);}
        add(33,8);box(add(29,24)+8,101,0,1,300);
        if(mode==3)memcpy(add(35,32)+8,(float[]){1,0,0,1,10,20},24);
        size_t at=length;
        state(34,-1);pattern_blt(100,103,13,2,0x550009);end();
        Byte *spool=mask_record(at,kind,sw,mode&1?-sh:sh,mw,mode&2?-mh:mh);
        if(!spool)return;
        Byte *p=spool+at;
        int a=mode==3?90:100,b=mode==3?80:100;
        xy(p+24,a+(turn?6:flip?11:0),b);
        if(plg){
            xy(p+32,a+(turn?6:flip?0:11),b+(turn?11:0));
            xy(p+40,a+(flip?11:0),b+(turn?0:6));xy(p+56,11,6);
        }else xy(p+32,11,6);
        xy(p+(plg?48:44),sx,sy);xy(p+(plg?112:100),mx,my);
        grayscale=gray;
        char name[50];snprintf(name,sizeof(name),"mask %d/%d/%d",kind,big,mode);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,dst=x>=2 && x<6?0:0xffffff;
            int u=turn?y:flip?10-x:x,v=turn?5-x:y;
            if(x!=1 && u>=0 && u<11 && v>=0 && v<6){
                int pat=(1+(i+5)%3+3*((j+2)%3))*0x190000;
                dst=mask_color(kind,mx+u,my+v,sw?large_ink(sx+u,sy+v):0,dst,pat);
                if(gray)dst=(int)(.299*(dst>>16)+.587*(dst>>8&255)+.114*(dst&255))*0x10101;
            }
            return y>=3 && y<5 && x>=0 && x<13?dst^0xffffff:dst;
        },nil);
        grayscale=false;free(spool);
    }
    for(int mode=0;mode<16;mode++)@autoreleasepool {
        sheet();size_t at=length;
        if(mode==1 || mode==15)pattern_blt(100,100,1,1,0x550009);
        end();
        Byte *spool=mask_record(at,0,8000,8000,8000,-8000-(mode==2));
        if(!spool)return;
        Byte *p=spool+at,*m=p+u(p+112);
        xy(p+24,100,100);xy(p+32,8,8);xy(p+100,1,0);
        switch(mode){
        case 3:put(p+52,0);break;
        case 4:put(p+96,u(p+96)-1);break;
        case 5:put(p+124,u(p+124)-1);break;
        case 6:put(p+100,-1);break;
        case 7:put(p+104,7993);break;
        case 8:put(p+44,7993);break;
        case 9:put(p+48,-1);break;
        case 10:put(p+32,INT_MIN);break;
        case 11:put(m+12,0x80001);break;
        case 12:put(m+16,1);break;
        case 13:put(p+120,u(p+112));break;
        case 14:put(p+112,0);break;
        case 15:put(p+24,300);break;
        }
        check_data(spool,length,"mask limit",100,100,mode==0?0x225588:mode==15?0:-1,nil,nil,nil);
        free(spool);
    }
}
static void mask_letter(int kind){
    bool turn=kind==5,flip=kind==6;
    int w=turn?6600:5100,h=turn?5100:6600;
    sheet();wall(1290,0,3810,6600);
    if(kind==2 || kind==3){nine_brush(true);xy(add(13,16)+8,-5,13);}
    add(33,8);box(add(29,24)+8,130,779,194,1801);
    size_t at=length;
    state(34,-1);pattern_blt(123,0,211,6600,0x550009);end();
    Byte *spool=mask_record(at,kind,kind==3?0:w,-h,kind==7?0:w+3,h+1);
    if(!spool)return;
    Byte *p=spool+at;
    if(kind>=4){
        xy(p+24,turn||flip?5100:0,0);xy(p+32,flip?0:5100,turn?6600:0);
        xy(p+40,flip?5100:0,turn?0:6600);xy(p+56,w,h);
    }else xy(p+32,w,h);
    xy(p+(kind>=4?112:100),3,1);
    char name[40];snprintf(name,sizeof(name),"mask %d",kind);
    check_letter(name,spool,length,false,^int(int x,int y){
        int u=turn?y:flip?5099-x:x,v=turn?5099-x:y;
        int dst=x>=1290?0:0xffffff;
        if(!(x>=130 && x<324 && y>=779 && y<2580))
            dst=mask_color(kind,u+3,v+1,large_ink(u,v),dst,(1+(x+5)%3+3*((y+2)%3))*0x190000);
        return x>=123 && x<334?dst^0xffffff:dst;
    });
    free(spool);
}

// 微软 GetEnhMetaFileBits。题目在每页前加四字节长度。
static Byte *recorded_page(uint32_t *n,uint32_t limit){
    if(fread(n,4,1,stdin)!=1 || *n<88 || *n>limit*1024*1024){errors++;return NULL;}
    Byte *spool=calloc(1,*n+40);
    if(!spool || fread(spool+24,1,*n,stdin)!=*n){free(spool);errors++;return NULL;}
    xy(spool,0x10000,16);xy(spool+16,12,*n);xy(spool+24+*n,13,8);put(spool+32+*n,*n+8);
    return spool;
}

// printrle.c --emit。取上下两端的八行，跨过第 255 点，RLE4 每段重起。
static void rle_files(void){
    for(int k=0;k<4;k++)@autoreleasepool {
        uint32_t n;
        Byte *spool=recorded_page(&n,1);
        if(!spool)return;
        check_data(spool,n+40,"rle file",0,0,(k==0 || k==3)?0xff:0xff0000,nil,^int(int x,int y){
            if(x>=8 || y>=8)return 0xffffff;
            return (y+k%2+(k<2?x+1:x>=4))%2?0xff:0xff0000;
        },nil);
        free(spool);
    }
}

// printwhole.c、printblend.c、printmask.c --emit、--emit-zoom 或 --emit-rop。原封不动地包进 EMRI_METAFILE_DATA，逐点核对。
static void large_files(bool blend,bool rop,bool mask,bool zoom){
    for(int k=0;k<(blend?3:mask?6:zoom?8:9);k++)@autoreleasepool {
        uint32_t n;
        Byte *spool=recorded_page(&n,blend?136:16);
        if(!spool)return;
        check_data(spool,n+40,blend?"blend file":mask?"mask file":zoom?"zoom file":rop?"source file":"whole file",0,0,0xffffff,nil,^int(int i,int j){
            if(blend){
                if(!i || !j || i>3 || j>3)return 0xffffff;
                int at[]={0,1,4,6};
                // Window/be_alpha_pixel。蓝色键、整图 153 和预乘后再乘 153，纸底为白。
                const int rgb[][4]={{0x550000,0,0xffffff,0xff00},{0x996666,0x666666,0x6666ff,0x66ff66},
                                    {0xffcccc,0xffffff,0x6666ff,0x66ff66}};
                return rgb[k][(at[i]+3*at[j])%4];
            }
            if(mask){
                if(!i || !j || i>8 || j>8)return 0xffffff;
                int x=k==4?j-1:k==5?8-i:i-1,y=k==4?8-i:j-1;
                int src=((0x87+y*17)>>(7-x))&1?0xff:0xff0000;
                int bits=((0x51+y*31)<<8)|((0xa3+y*27)&255);
                bool on=(bits>>(12-x))&1;
                if(k==2)return on?src^0xffffff:src;
                return on?src:k<2?0:0xffffff;
            }
            if(zoom){
                int bg=(k&1) && i==2 && j>=1 && j<=8?0:0xffffff;
                if(!i || !j || i>7 || j>7)return bg;
                int pick[]={0,0,0,1,2,2,3,3};
                int x=k&1?3-pick[i]:pick[i],y=k&2?3-pick[j]:pick[j];
                int src=((0x87+y*17)>>(7-x))&1?0xff:0xff0000;
                if(k&1)return k&2?src^0xffffff:src&bg;
                return src;
            }
            int side=k?3:8;
            int bg=rop && i==2 && j>=1 && j<=8?0:0xffffff;
            if(!i || !j || i>side || j>side)return bg;
            int x=i-1,y=j-1;
            if(k){
                x=(int[]){1,4,6}[x];y=(int[]){1,4,6}[y];
                if((k-1)&1)x=7-x;
                if((k-1)&2)y=7-y;
            }
            int src=((0x87+y*17)>>(7-x))&1?0xff:0xff0000;
            unsigned op=(unsigned[]){0x660046,0x8800c6,0xee0086,0x330008}[k?(k-1)%4:0];
            return rop?source_color(op,src,bg,0):src;
        },nil);
        free(spool);
    }
    if(getchar()!=EOF)errors++;
}

// Window/be_alpha_pixel、be_alpha_const_*、be_transparent_down。白纸和黑条上放红、蓝、透明点。
// 逐点透明的红色已乘 85/255；再乘整图的 153/255 后是 51。抠色只看低三字节。
static unsigned blend_source(int x,int y,int kind){
    int index=(x+3*y+y/7)%4;
    if(kind>=2)return (unsigned[]){0x55550000,0,0xff0000ff,0xff00ff00}[index];
    return (unsigned[]){0x00ff0000,0x550000ff,0xff0000ff,0x8000ff00}[index];
}
static unsigned blend_word(int kind){
    return (unsigned[]){0x80ff0000,0x00990000,0x01ff0000,0x01990000,0x01000000}[kind];
}
static int blend_expected(int x,int y,int kind,bool black,bool gray){
    int index=(x+3*y+y/7)%4;
    if((!kind && (index==1 || index==2)) || (kind>=2 && index==1) || kind==4)
        return black?0:0xffffff;
    int alpha=kind==1 || kind==3?153:255;
    if(kind>=2 && !index)alpha/=3;
    int paper=black?0:255-alpha;
    int color=!index?0xff0000:index==3?0xff00:0xff;
    if(gray)color=(!index?76:index==3?149:29)*0x010101;
    int want=paper*0x010101;
    for(int k=0;k<24;k+=8)want+=(((color>>k&255)*alpha+127)/255)<<k;
    return want;
}
// [MS-EMF] EMR_ALPHABLEND、EMR_TRANSPARENTBLT。读回横跨带缝的黑条和白底，
// 裁剪孔在反色前恢复。缩小时故意选 HALFTONE，检验两种操作仍取中点。
static void blend_letter(int kind,bool half){
    int size=half?2:1,w=5100/size,h=6600/size;
    sheet();wall(112,0,100,6600);state(21,4);add(33,8);box(add(29,24)+8,155,773,132,1800);
    size_t at=length;
    state(34,-1);pattern_blt(88,0,190,6600,0x550009);end();
    Byte *spool=large_record(at,kind?114:116,32,5100,half?6600:-6600,40);
    if(!spool)return;
    Byte *p=spool+at;
    xy(p+32,w,h);put(p+40,blend_word(kind));xy(p+100,5100,6600);
    for(int y=0;y<6600;y++)for(int x=0;x<5100;x++)
        put(p+148+4*(5100*(half?6599-y:y)+x),blend_source(x,y,kind));
    char name[40];snprintf(name,sizeof(name),"blend %d scale=%d",kind,size);
    check_letter(name,spool,length,false,^int(int x,int y){
        bool black=x>=112 && x<212;
        int want=black?0:0xffffff;
        if(x<w && y<h && !(x>=155 && x<287 && y>=773 && y<2573))
            want=blend_expected(x*size+half,y*size+half,kind,black,false);
        return x>=88 && x<278?want^0xffffff:want;
    });
    free(spool);
}
// Window/sc_draw_half 和 be_alpha_stretch。只取右下角，覆盖行序、单轴缩小、
// 放大、非整倍缩小、半透明转灰、裁剪和反色时重放的落点。
static void blend_crops(bool zoom){
    for(int kind=0;kind<5;kind++)for(int top=0;top<2;top++)for(int gray=0;gray<2;gray++)
    for(int mode=0;mode<5;mode++)@autoreleasepool {
        int w=zoom?(int[]){12,13,5,9,17}[mode]:(int[]){8,4,3,16,7}[mode];
        int h=zoom?(int[]){13,3,12,16,9}[mode]:(int[]){8,8,3,16,5}[mode];
        sheet();wall(99,90,4,30);state(21,mode%4+1);add(33,8);
        box(add(29,24)+8,101,101,2,4);
        state(17,8);xy(add(9,16)+8,2,2);xy(add(11,16)+8,1,1);
        size_t at=length;
        state(34,-1);pattern_blt(102,99,4,19,0x550009);end();
        Byte *spool=large_record(at,kind?114:116,32,5100,top?-6600:6600,40);
        if(!spool)return;
        Byte *p=spool+at;
        xy(p+24,200,200);xy(p+32,2*w,2*h);put(p+40,blend_word(kind));xy(p+44,5092,6592);xy(p+100,8,8);
        for(int y=0;y<8;y++)for(int x=0;x<8;x++)
            put(p+148+4*(5100*(top?6592+y:7-y)+5092+x),blend_source(x,y,kind));
        grayscale=gray;
        char name[64];snprintf(name,sizeof(name),"%s blend %d/%d/%d/%d",mode==3?"enlarge":"crop",kind,top,gray,mode);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100;
            bool black=i>=99 && i<103 && j>=90 && j<120;
            int want=black?0:0xffffff;
            if(x>=0 && x<w && y>=0 && y<h && !(x>=1 && x<3 && y>=1 && y<5))
                want=blend_expected((8*x+4)/w,(8*y+4)/h,kind,black,gray);
            return i>=102 && i<106 && j>=99 && j<118?want^0xffffff:want;
        },nil);
        grayscale=false;free(spool);
    }
}
static void blend_limits(void){
    // [MS-EMF]、BLENDFUNCTION 和 Window/be_alpha_bad、be_alpha_24、be_transparent。
    // 截断、错格式、越界和超预算都不交页。另测非 32 位的整图透明和抠色。
    for(int k=0;k<19;k++)@autoreleasepool {
        bool key=k==1 || k==14 || k==16 || k==18;
        int height=k==18?8001:8000;
        sheet();size_t at=length;
        if(k==17)pattern_blt(0,0,1,1,0x550009);
        end();
        Byte *spool=large_record(at,key?116:114,1,8000,-height,48);
        if(!spool)return;
        Byte *p=spool+at;
        put(p+148,0xff0000);put(p+152,0xff);
        xy(p+32,1,1);put(p+40,key?0xff0000:0x990000);xy(p+100,8000,height);
        switch(k){
        case 2:put(p+40,0x1ff0000);break;
        case 3:put(p+40,0x2ff0000);break;
        case 4:put(p+40,0xff0001);break;
        case 5:put(p+40,0xff0100);break;
        case 6:put(p+96,u(p+96)-1);break;
        case 7:put(p+44,1);break;
        case 8:put(p+48,-1);break;
        case 9:put(p+100,INT_MIN);break;
        case 10:put(p+104,0);break;
        case 11:put(p+32,-1);break;
        case 12:put(p+52,0);break;
        case 13:put(p+36,65537);break;
        case 14:put(p+44,-1);break;
        case 15:put(p+104,8001);break;
        case 16:put(p+36,-1);break;
        }
        check_data(spool,length,"blend limits",0,0,k>=2?-1:key?0xff0000:0xff6666,nil,nil,nil);
        free(spool);
    }
}

// Window/stretch_wide、stretch_tall、stretch_up_modes。8→12 和 4→7 直接查真机序列，
// 另一轴减半时另验与、或、中点、平均。底色、剪区和反色都跨过取样边界。
static void zoom_pages(void){
    for(int type=77;type<=81;type+=4)for(int mode=1;mode<=4;mode++)
    for(int sign=0;sign<4;sign++)for(int mix=0;mix<3;mix++)@autoreleasepool {
        bool dib=type==81,fx=sign&1,fy=sign&2,top=(mode+sign+mix)&1;
        int w=mix==1?4:12,h=mix==2?2:7;
        unsigned op=(unsigned[]){0xcc0020,0x660046,0xc000ca}[(mode+sign+mix)%3];
        sheet();wall(104,0,3,300);state(21,mode);
        if(op==0xc000ca){nine_brush(top);xy(add(13,16)+8,-5,13);}
        add(33,8);box(add(30,24)+8,101,101,10,6);box(add(29,24)+8,105,102,2,2);
        state(17,8);xy(add(9,16)+8,2,2);xy(add(11,16)+8,1,1);
        size_t at=length;
        state(34,-1);pattern_blt(102,99,4,10,0x550009);end();
        Byte *spool=large_record(at,type,1,5100,top?-6600:6600,48);
        if(!spool)return;
        Byte *p=spool+at,*b=p+u(p+(dib?48:84));
        put(b+40,0x225588);put(b+44,0xffcc11);put(p+(dib?68:40),op);
        xy(p+24,200+(fx?2*w-1:0),200+(fy?2*h-1:0));
        xy(p+(dib?72:32),fx?-2*w:2*w,fy?-2*h:2*h);
        xy(p+(dib?32:44),5088,dib?4:6592);xy(p+(dib?40:100),8,4);
        for(int j=0;j<4;j++)b[48+640*(top?6592+j:7-j)+636]=(Byte)(j*23);
        char name[64];snprintf(name,sizeof(name),"zoom %d/%d/%d/%d",type,mode,sign,mix);
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,bg=x>=4 && x<7?0:0xffffff,want=bg;
            if(x>=1 && x<MIN(w,11) && y>=1 && y<h && !(x>=5 && x<7 && y>=2 && y<4)){
                int a=mix==1?2*x:(int[]){0,1,1,2,3,3,4,5,5,6,7,7}[x];
                int b=mix==2?2*y:(int[]){0,0,1,2,2,3,3}[y];
                int c=a+(mix==1),d=b+(mix==2);
                int lo=large_ink(fx?7-a:a,fy?3-b:b),hi=large_ink(fx?7-c:c,fy?3-d:d);
                int src=mode==1?lo&hi:mode==2?lo|hi:mode==3?hi:(lo&hi)+(((lo^hi)&0xfefefe)>>1);
                want=source_color(op,src,bg,(1+(i+5)%3+3*((j+2)%3))*0x190000);
            }
            return x>=2 && x<6 && y>=-1 && y<9?want^0xffffff:want;
        },nil);
        free(spool);
    }
    // 本地限额按整图和可见目标较大者。图外仍要保留原来的取样相位，不能分配 65536²。
    for(int k=0;k<7;k++)@autoreleasepool {
        sheet();state(21,k==5?4:3);size_t at=length;
        if(k==1 || k==3)pattern_blt(0,0,1,1,0x550009);
        end();
        Byte *spool=large_record(at,77,1,8000,-8000-(k==2),48);
        if(!spool)return;
        Byte *p=spool+at;
        put(p+148,0x225588);put(p+152,0xffcc11);
        xy(p+24,k==3?301:-32768,-32768);xy(p+32,65536,65536);xy(p+100,7,7);
        if(k==4)put(p+96,u(p+96)-1);
        if(k==5){xy(p+24,0,0);xy(p+32,12,3);}
        if(k==6)put(p+32,65537);
        p[156+3000]=0x10;
        check_data(spool,length,"zoom limit",0,0,k==0?0xffcc11:k==3?0:-1,nil,nil,nil);
        free(spool);
    }
}

// Window/stretch_wide、be_alpha_stretch、be_transparent。两轴放大到 3/2，
// 每三点取前一个一次、后一个两次。剪掉纸外一圈，跨过带缝再读回反色。
static void zoom_letter(int kind){
    int type=(int[]){77,81,77,116,114}[kind];
    bool dib=type==81,blend=kind>=3,top=kind&1;
    int info=blend?40:48,ink=kind==3?0:3;
    sheet();wall(112,0,100,6600);state(21,3);add(33,8);box(add(29,24)+8,155,773,132,1800);
    size_t at=length;
    state(34,-1);pattern_blt(88,0,190,6600,0x550009);end();
    Byte *spool=large_record(at,type,blend?32:1,5100,top?-6600:6600,info);
    if(!spool)return;
    Byte *p=spool+at,*b=p+u(p+(dib?48:84));
    xy(p+24,dib?5101:-1,-2);xy(p+(dib?72:32),dib?-5103:5103,6603);
    xy(p+(dib?40:100),3402,4402);xy(p+(dib?32:44),0,dib?2198:0);
    if(blend)put(p+40,blend_word(ink));
    else{
        if(kind==2)put(p+40,0x660046);
        put(b+40,0x225588);put(b+44,0xffcc11);
    }
    for(int y=0;y<4402;y++){
        int row=top?y:6599-y;
        if(blend)for(int x=0;x<3402;x++)put(b+info+4*(5100*row+x),blend_source(x,y,ink));
        else for(int j=0;j<426;j++)b[info+640*row+j]=(Byte)(j*7+y*23);
    }
    char name[40];snprintf(name,sizeof(name),"zoom %d kind=%d",type,kind);
    check_letter(name,spool,length,false,^int(int x,int y){
        bool black=x>=112 && x<212;
        int want=black?0:0xffffff;
        if(!(x>=155 && x<287 && y>=773 && y<2573)){
            int a=2*((x+1)/3)+((x+1)%3!=0),b=2*((y+2)/3)+((y+2)%3!=0);
            if(blend)want=blend_expected(a,b,ink,black,false);
            else want=large_ink(dib?3401-a:a,b)^(kind==2?want:0);
        }
        return x>=88 && x<278?want^0xffffff:want;
    });
    free(spool);
}

// 微软 Bitmap Compression、Print/sample_stretchRLE4 和 stretchRLE8。每行先放七个
// 编码点，再放九个原样点（两种位深都要补一个字节），最后用最长游程填满。
static int rle_index(int x,int y,bool four){
    int k=x<7?(four?x%2:0):x<16?x-5:11+((x-16)/255)%4;
    return (k+y*3)&(four?15:255);
}
static int rle_color(int x,int y,bool four,bool pal){
    int k=rle_index(x,y,four);
    return pal?palette_rgb(255-k):((k*97)&255)*0x010101;
}
static Byte *rle_record(size_t at,int width,int height,bool four,bool pal,bool lastLine){
    int colors=four?16:256,info=40+colors*(pal?2:4);
    int row=2+(four?8:12)+2*((width-16+254)/255)+2;
    int len=row*height+(lastLine?2:0),size=80+info+((len+3)&~3);
    Byte *spool=insert_record(at,size);
    if(!spool)return NULL;
    Byte *p=spool+at,*b=p+80,*v=b+info;
    xy(p,81,size);xy(p+48,80,info);xy(p+56,80+info,len);xy(p+64,pal,0xcc0020);
    put(b,40);xy(b+4,width,height);put(b+12,1+((four?4:8)<<16));
    xy(b+16,four?2:1,len);put(b+32,colors);
    for(int k=0;k<colors;k++){
        if(pal)b[40+2*k]=255-k;
        else put(b+40+4*k,((k*97)&255)*0x010101);
    }
    for(int y=height-1;y>=0;y--){
        *v++=7;*v++=four?(rle_index(0,y,true)<<4)|rle_index(1,y,true):rle_index(0,y,false);
        *v++=0;*v++=9;
        for(int x=7;x<16;x+=four?2:1)
            *v++=four?(rle_index(x,y,true)<<4)|(x==15?15:rle_index(x+1,y,true)):rle_index(x,y,false);
        *v++=0;
        for(int x=16;x<width;x+=255){
            *v++=MIN(255,width-x);
            *v++=rle_index(x,y,four)*(four?17:1);
        }
        *v++=0;*v++=!y && !lastLine;
    }
    if(lastLine){*v++=0;*v++=1;}
    if(v!=b+info+len)errors++;
    return spool;
}

// Window/stretch_mirror、stretch_pick、stretch_combine_*。取样框跨过奇数游程和补齐字节。
// 纸上再挖洞和反色，查的是前一次贴好的像素。
static void rle_pages(void){
    for(int four=0;four<2;four++)for(int pal=0;pal<2;pal++)for(int mode=1;mode<=4;mode++)
    for(int sign=0;sign<4;sign++)@autoreleasepool {
        bool fx=sign&1,fy=sign&2,gray=(mode+sign)%2;
        int sx=sign==3?5081:3,sy=mode==1?0:mode==2?6592:2751;
        int w=mode==3?23:8,h=mode==3?13:4;
        unsigned op=fx?0x660046:0xcc0020;
        sheet();make_palette(4,256);state(48,4);state(21,mode);
        add(33,8);box(add(29,24)+8,103,102,3,5);
        size_t at=length;
        state(34,-1);pattern_blt(102,99,3,16,0x550009);end();
        Byte *spool=rle_record(at,5100,6600,four,pal,fy);
        if(!spool)return;
        Byte *p=spool+at;
        xy(p+24,fx?99+w:100,fy?99+h:100);
        xy(p+32,sx,6600-sy-8);xy(p+40,16,8);put(p+68,op);xy(p+72,fx?-w:w,fy?-h:h);
        char name[64];snprintf(name,sizeof(name),"rle %d/%d/%d/%d",four,pal,mode,sign);
        grayscale=gray;
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-100,y=j-100,want=0xffffff;
            if(x>=0 && x<w && y>=0 && y<h && !(x>=3 && x<6 && y>=2 && y<7)){
                int a=mode==3?(2*x+1)*8/w:2*x,b=mode==3?(2*y+1)*4/h:2*y;
                int sum[3]={0};
                want=mode==1?0xffffff:0;
                for(int k=0;k<(mode==3?1:4);k++){
                    int u=a+k%2,v=b+k/2;
                    int color=rle_color(sx+(fx?15-u:u),sy+(fy?7-v:v),four,pal);
                    if(mode==1)want&=color;
                    else if(mode==4)for(int ch=0;ch<3;ch++)sum[ch]+=(color>>(8*ch))&255;
                    else want|=color;
                }
                if(mode==4)for(int ch=0;ch<3;ch++)want|=(sum[ch]/4)<<(ch*8);
                if(fx)want^=0xffffff;
                if(gray)want=(int)(.299*(want>>16)+.587*((want>>8)&255)+.114*(want&255))*0x010101;
            }
            return x>=2 && x<5 && y>=-1 && y<15?want^0xffffff:want;
        },nil);
        grayscale=false;free(spool);
    }
    // 只取左上角也必须核完所有行。超额、跳点和缺点不交页。
    for(int four=0;four<2;four++)for(int k=0;k<19;k++)@autoreleasepool {
        int height=k==1?8001:8000;
        sheet();state(21,3);size_t at=length;
        if(k==2)pattern_blt(0,0,1,1,0x550009);
        end();
        Byte *spool=rle_record(at,8000,height,four,false,true);
        if(!spool)return;
        Byte *p=spool+at,*b=p+80,*v=p+u(p+56);
        xy(p+32,0,height-1);xy(p+40,1,1);xy(p+72,1,1);
        switch(k){
        case 3:v[0]=0;v[1]=1;break;
        case 4:v[0]=0;v[1]=0;break;
        case 5:v[0]=0;v[1]=2;v[2]=1;v[3]=1;break;
        case 6:v[0]=8;break;
        case 7:v[0]=6;break;
        case 8:put(b+20,u(b+20)-1);break;
        case 9:put(b+20,u(b+20)+1);break;
        case 10:put(b+20,four?9:13);break;
        case 11:put(b+8,-height);break;
        case 12:put(b+16,four?1:2);break;
        case 13:put(b+32,1);break;
        case 14:put(p+64,2);break;
        case 15:v[u(b+20)-1]=0;break;
        default:
            if(k<16)break;
            // 短表。原样段尾部的半字节或补齐字节可以超出色表，真正的像素不行。
            put(b+32,2);
            for(int row=0;row<height;row++){
                v[1]=four?0x10:1;
                memset(v+4,0,four?6:10);
                v[four?8:13]=15;
                if(k==17 && !row)v[4]=four?0x02:2;
                if(k==18 && !row)v[1]=four?0x12:2;
                v+=four?10:14;
                for(int x=16;x<8000;x+=255,v+=2)v[1]=0;
                v+=2;
            }
            break;
        }
        check_data(spool,length,"rle limit",0,0,!k?0:k==16?0x616161:-1,nil,nil,nil);
        free(spool);
    }
}

static void rle_letter(int kind){
    bool four=kind&1,flip=kind&2;
    sheet();make_palette(4,256);state(48,4);state(21,3);
    add(33,8);box(add(29,24)+8,130,779,194,1801);
    size_t at=length;
    state(34,-1);pattern_blt(123,0,211,6600,0x550009);end();
    Byte *spool=rle_record(at,5100,6600,four,true,flip);
    if(!spool)return;
    Byte *p=spool+at;
    xy(p+40,5100,6600);xy(p+72,5100,flip?-6600:6600);
    if(flip){put(p+28,6599);put(p+68,0x660046);}
    char name[40];snprintf(name,sizeof(name),"rle %d",kind);
    check_letter(name,spool,length,false,^int(int x,int y){
        int want=0xffffff;
        if(!(x>=130 && x<324 && y>=779 && y<2580))
            want=rle_color(x,flip?6599-y:y,four,true)^(flip?0xffffff:0);
        return x>=123 && x<334?want^0xffffff:want;
    });
    free(spool);
}

// [MS-EMF] EMR_STRETCHDIBITS 和 EMR_SETDIBITSTODEVICE。用 ImageIO 编一张
// Letter 大小的图，再独立整幅解码作参考，JPEG 也能逐点精确比较。
enum { PhotoW=5100,PhotoH=6600 };
static NSData *photo_data(bool png){
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef b=CGBitmapContextCreate(NULL,PhotoW,PhotoH,8,4*PhotoW,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    if(!b)return nil;
    Byte *v=CGBitmapContextGetData(b);
    for(int y=0;y<PhotoH;y++)for(int x=0;x<PhotoW;x++,v+=4){
        v[0]=(x/32)*43;v[1]=(y/13)*37;v[2]=(x/19+y/17)*97;v[3]=255;
        if(png && y>=784 && y<1568 && x%11<4)memset(v,0,4);
    }
    CGImageRef img=CGBitmapContextCreateImage(b);
    CGContextRelease(b);
    if(!img)return nil;
    NSMutableData *data=[NSMutableData data];
    CGImageDestinationRef dest=CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data,
        png?CFSTR("public.png"):CFSTR("public.jpeg"),1,NULL);
    if(dest)CGImageDestinationAddImage(dest,img,NULL);
    bool ok=dest && CGImageDestinationFinalize(dest);
    if(dest)CFRelease(dest);
    CGImageRelease(img);
    return ok?data:nil;
}
static CGContextRef photo_reference(NSData *data){
    CGImageSourceRef source=CGImageSourceCreateWithData((__bridge CFDataRef)data,NULL);
    if(!source)return NULL;
    CGImageRef img=CGImageSourceCreateImageAtIndex(source,0,NULL);
    CFRelease(source);
    if(!img)return NULL;
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef b=CGBitmapContextCreate(NULL,PhotoW,PhotoH,8,4*PhotoW,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    if(b)CGContextDrawImage(b,CGRectMake(0,0,PhotoW,PhotoH),img);
    CGImageRelease(img);
    return b;
}
static Byte *photo_record(size_t at,NSData *data,bool png,bool scans){
    int header=scans?76:80,len=(int)data.length,size=header+40+((len+3)&~3);
    Byte *spool=insert_record(at,size);
    if(!spool)return NULL;
    Byte *p=spool+at,*b=p+header;
    xy(p,scans?80:81,size);xy(p+40,PhotoW,PhotoH);xy(p+48,header,40);xy(p+56,header+40,len);
    if(scans)xy(p+68,0,PhotoH);
    else{put(p+68,0xcc0020);xy(p+72,PhotoW,PhotoH);}
    put(b,40);xy(b+4,PhotoW,PhotoH);put(b+12,1);xy(b+16,png?5:4,len);
    memcpy(b+40,data.bytes,len);
    return spool;
}
static void photo_letter(NSData *data,Bytes ref,bool png,int mode){
    sheet();state(21,mode==2?4:3);add(33,8);box(add(29,24)+8,873,342,129,4876);
    size_t at=length;
    state(34,-1);pattern_blt(230,0,73,6600,0x550009);end();
    Byte *spool=photo_record(at,data,png,mode==0);
    if(!spool)return;
    if(mode==2){xy(spool+at+24,2549,3299);xy(spool+at+72,-2550,-3300);}
    char name[48];snprintf(name,sizeof(name),"photo %d/%d",png,mode);
    check_letter(name,spool,length,false,^int(int x,int y){
        int want=0xffffff;
        if(x<873 || x>=1002 || y<342 || y>=5218){
            if(mode!=2)want=paper_rgb(ref+4*y*PhotoW,x);
            else if(x<2550 && y<3300){
                Bytes v=ref+4*((6598-2*y)*PhotoW+5098-2*x);
                want=0;
                for(int c=0;c<3;c++,v++)
                    want=(want<<8)+(v[0]+v[4]+v[4*PhotoW]+v[4*PhotoW+4])/4;
            }
        }
        return x>=230 && x<303?want^0xffffff:want;
    });
    free(spool);
}
// Window/dib_to_device、stretch_dibits、stretch_combine_1 和 _2。翻向、选区与整图比对。
static void photo_crops(NSData *data,Bytes ref,bool png){
    for(int mode=0;mode<8;mode++)@autoreleasepool {
        bool scans=mode<2,gray=mode%2,flip=mode==3 || mode==5;
        int sx=mode%2?4972:3,sy=mode%2?6536:0;
        int w=mode==2 || mode==3?187:mode>=4?64:128,h=mode>=4?32:64;
        sheet();state(21,mode==4?1:mode==5?2:mode==7?4:3);
        add(33,8);box(add(29,24)+8,99,80,8,7);
        if(scans)memcpy(add(35,32)+8,(float[]){2,0,0,2,10,10},24);
        size_t at=length;
        state(34,-1);pattern_blt(103,60,7,100,0x550009);end();
        Byte *spool=photo_record(at,data,png,scans);
        if(!spool)return;
        Byte *p=spool+at;
        xy(p+24,scans?25:flip?59+w:60,scans?30:70);xy(p+32,sx,PhotoH-sy-64);xy(p+40,128,64);
        if(!scans)xy(p+72,flip?-w:w,h);
        char name[48];snprintf(name,sizeof(name),"photo crop %d/%d",png,mode);
        grayscale=gray;
        check_data(spool,length,name,0,0,0xffffff,nil,^int(int i,int j){
            int x=i-60,y=j-70,want=0xffffff;
            if(x>=0 && x<w && y>=0 && y<h && !(i>=99 && i<107 && j>=80 && j<87)){
                int a=(2*x+1)*64/w,b=(2*y+1)*32/h;
                want=0;
                for(int c=0;c<3;c++){
                    int sum=mode==4?255:0;
                    for(int k=0;k<(mode>=4 && mode!=6?4:1);k++){
                        int col=a-k%2,row=b-k/2;
                        int v=ref[4*((sy+row)*PhotoW+sx+(flip?127-col:col))+c];
                        if(mode==4)sum&=v;else if(mode==5)sum|=v;else sum+=v;
                    }
                    want=(want<<8)+(mode==7?sum/4:sum);
                }
                if(gray)want=(int)(.299*(want>>16)+.587*((want>>8)&255)+.114*(want&255))*0x010101;
            }
            return i>=103 && i<110 && j>=60 && j<160?want^0xffffff:want;
        },nil);
        grayscale=false;
        free(spool);
    }
    // 来源在图外或目标被剪光时不留缓存，反色读前文应当仍是白纸。
    for(int cut=0;cut<2;cut++)@autoreleasepool {
        sheet();state(21,3);
        size_t at=length;pattern_blt(0,0,8,8,0x550009);end();
        Byte *spool=photo_record(at,data,png,false);
        if(!spool)return;
        Byte *p=spool+at;
        xy(p+24,cut?0:301,0);xy(p+32,cut?PhotoW:0,0);xy(p+40,16,16);xy(p+72,23,23);
        check_data(spool,length,"photo empty",0,0,0,nil,^int(int x,int y){
            return x<8 && y<8?0:0xffffff;
        },nil);
        free(spool);
    }
    // 一行的累加横跨九带。整幅图的分量和可能超过 32 位。
    sheet();state(21,4);
    size_t pos=length;end();
    Byte *single=photo_record(pos,data,png,false);
    if(!single)return;
    xy(single+pos+72,1,1);
    uint64_t sum[3]={0};
    for(int k=0;k<PhotoW*PhotoH;k++)for(int c=0;c<3;c++)sum[c]+=ref[4*k+c];
    int mean=0;
    for(int c=0;c<3;c++)mean=(mean<<8)+sum[c]/(PhotoW*PhotoH);
    check_data(single,length,"photo mean",0,0,mean,nil,nil,^bool(Bytes row){return paper_rgb(row,0)==mean;});
    free(single);
    for(int scans=0;scans<2;scans++)for(int k=0;k<12;k++)@autoreleasepool {
        sheet();
        size_t at=length;end();
        Byte *spool=photo_record(at,data,png,scans);
        if(!spool)return;
        Byte *p=spool+at,*b=p+u(p+48);
        switch(k){
        case 0:put(b+4,PhotoW+1);break;
        case 1:put(b+8,-PhotoH);break;
        case 2:put(b+12,0x180001);break;
        case 3:put(b+20,0);break;
        case 4:put(b+20,data.length+1);break;
        case 5:b[40]^=1;break;
        case 6:b[39+data.length]^=1;break;
        case 7:put(p+64,1);break;
        case 8:put(p+56,80);break;
        case 9:put(b+8,13000);break;
        case 10:{
            // 连贴两次小选区也不能超过整图额度。复制整条记录并更新页尾。
            size_t size=u(p+4);
            xy(p+40,8,8);
            if(!scans)xy(p+72,8,8);
            Byte *twice=realloc(spool,length+size);
            if(!twice){free(spool);errors++;return;}
            spool=twice;
            memmove(spool+at+size,spool+at,length-at);
            length+=size;
            put(spool+20,u(spool+20)+size);put(spool+72,u(spool+72)+size);
            put(spool+76,u(spool+76)+1);put(spool+length-8,u(spool+length-8)+size);
            break;
        }
        case 11:if(scans)put(p+72,PhotoH-1);else put(p+68,0x660046);break;
        }
        char name[48];snprintf(name,sizeof(name),"photo reject %d/%d/%d",png,scans,k);
        check_data(spool,length,name,0,0,-1,nil,nil,nil);
        free(spool);
    }
}
static void photo_pages(bool letter){
    for(int png=0;png<2;png++)@autoreleasepool {
        NSData *data=photo_data(png);
        CGContextRef ref=data?photo_reference(data):NULL;
        if(!ref){errors++;return;}
        if(letter){
            for(int k=0;k<3;k++)@autoreleasepool {photo_letter(data,CGBitmapContextGetData(ref),png,k);}
        }else photo_crops(data,CGBitmapContextGetData(ref),png);
        CGContextRelease(ref);
    }
}

// printphoto.c --emit。红在上、蓝在下。只包假脱机头尾，压缩流和来源框均来自实录。
static void photo_files(void){
    for(int k=0;k<6;k++)@autoreleasepool {
        uint32_t n;
        Byte *spool=recorded_page(&n,8);
        if(!spool)return;
        int want=k%3==1?0xff:0xff0000;
        check_data(spool,n+40,"photo file",0,0,want,nil,^int(int x,int y){
            return x<8 && y<8?want:0xffffff;
        },nil);
        free(spool);
    }
}

int main(int argc,char **argv){
    @autoreleasepool {
        if(argc==2 && !strcmp(argv[1],"--photo-files")){
            photo_files();
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--photo") || !strcmp(argv[1],"--photo-letter"))){
            photo_pages(!strcmp(argv[1],"--photo-letter"));
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--rle") || !strcmp(argv[1],"--rle-letter") || !strcmp(argv[1],"--rle-files"))){
            if(!strcmp(argv[1],"--rle-files"))rle_files();
            else if(!strcmp(argv[1],"--rle"))rle_pages();
            else for(int k=0;k<4;k++)@autoreleasepool {rle_letter(k);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--zoom") || !strcmp(argv[1],"--zoom-letter"))){
            if(!strcmp(argv[1],"--zoom")){zoom_pages();blend_crops(true);}
            else for(int k=0;k<5;k++)@autoreleasepool {zoom_letter(k);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--mask") || !strcmp(argv[1],"--mask-letter"))){
            if(!strcmp(argv[1],"--mask"))mask_pages();
            else for(int k=0;k<8;k++)@autoreleasepool {mask_letter(k);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--source") || !strcmp(argv[1],"--source-letter"))){
            if(!strcmp(argv[1],"--source"))source_pages();
            else for(int k=0;k<7;k++)@autoreleasepool {large_letter(k,true);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--blend") || !strcmp(argv[1],"--blend-letter"))){
            if(!strcmp(argv[1],"--blend")){blend_crops(false);blend_limits();}
            else for(int kind=0;kind<4;kind++)for(int half=0;half<2;half++)@autoreleasepool {blend_letter(kind,half);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--zoom-files") || !strcmp(argv[1],"--whole-files") || !strcmp(argv[1],"--blend-files") ||
                             !strcmp(argv[1],"--source-files") || !strcmp(argv[1],"--mask-files"))){
            large_files(!strcmp(argv[1],"--blend-files"),!strcmp(argv[1],"--source-files"),!strcmp(argv[1],"--mask-files"),!strcmp(argv[1],"--zoom-files"));
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--whole-letter") || !strcmp(argv[1],"--whole"))){
            if(!strcmp(argv[1],"--whole")){large_crops();large_edges();}
            else for(int k=0;k<7;k++)@autoreleasepool {large_letter(k,false);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && !strcmp(argv[1],"--scan-letter")){
            for(int k=0;k<6;k++)@autoreleasepool {scan_letter(k);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--scans") || !strcmp(argv[1],"--scan-files"))){
            if(!strcmp(argv[1],"--scans"))scan_pages();else scan_files();
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--rop-letter") || !strcmp(argv[1],"--rop"))){
            if(!strcmp(argv[1],"--rop"))rop_pages();
            else for(int k=InvertDest;k<=OverBudget;k++)@autoreleasepool {rop_letter(k);}
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--flood-answers") || !strcmp(argv[1],"--flood"))){
            if(!strcmp(argv[1],"--flood"))flood_pages();else flood_answers(true);
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && !strcmp(argv[1],"--hatch-answers")){
            hatch_answers(true);
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && (!strcmp(argv[1],"--patterns") || !strcmp(argv[1],"--tile-answers"))){
            if(!strcmp(argv[1],"--patterns"))pattern_pages();else pattern_answers(true);
            printf("checks=%d errors=%d\n",checks,errors);
        }else if(argc==2 && !strcmp(argv[1],"--mutate"))mutate();
        else if(argc==2 && !strcmp(argv[1],"--driver"))driver_files(false);
        else if(argc==2 && !strcmp(argv[1],"--packed-emf"))packed_files();
        else if(argc==2 && !strcmp(argv[1],"--brush-emf"))driver_files(true);
        else if(argc==2 && !strcmp(argv[1],"--dash-limits"))dash_limits();
        else if(argc==2 && !strcmp(argv[1],"--brush-cost"))pattern_cost(false);
        else if(argc==2 && !strcmp(argv[1],"--flood-cost"))pattern_cost(true);
        else if(argc==2 && !strcmp(argv[1],"--brush-letter"))letter_test(LetterBrush);
        else if(argc==2 && !strcmp(argv[1],"--flood-letter"))letter_test(LetterFlood);
        else if(argc==2 && !strcmp(argv[1],"--mesh-letter"))letter_test(LetterMesh);
        else{
            curves();dashed_lines();dash_under_icons();pictures();scan_pages();rop_pages();flood_pages();pattern_pages();palette_pages();stretch_pages();clips();mappings();map_pages();triangles();plus_pages();plus_strokes();plus_clips();plus_pictures();plus_packed();plus_textures();plus_ramps();plus_pies();plus_containers();
            if(argc!=2 || strcmp(argv[1],"--graphics")){
                plus_labels();glyph_pages();
                letters(83);letters(84);letters(96);letters(97);letters(108);letters(109);
            }
            printf("checks=%d errors=%d\n",checks,errors);
        }
        return errors!=0;
    }
}
