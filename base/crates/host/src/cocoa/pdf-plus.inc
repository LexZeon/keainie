// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMFPLUS] EmfPlusHeader、EmfPlusObject、EmfPlusSave 和 EmfPlusRestore。
// 同一页的几条 EMR_COMMENT 共用对象表。恢复图形状态不恢复对象表。
// 只接显式像素单位，双格式仍只画 GDI 备份，单格式遇到不认识的画法就不交页。
struct plus_area {
    id path;
    bool inverse;
};
struct plus_map {
    struct plus_area clip,outer;
    CGAffineTransform world,parent;
    double scale;
    bool nested;
};
struct plus_saved {
    struct plus_map map;
    bool container;
    uint32_t index;
};
struct plus_pen {
    double width,miter;
    bool pixel;
    CGLineCap cap;
    CGLineJoin join;
    unsigned style,count;
    Bytes dashes;
};
struct plus_object {
    id path,picture,gradient;
    struct plus_area region;
    Bytes text; // 本页的字体或格式记录。和笔的虚线表一样，借用到换对象或本页结束。
    unsigned points,stops;
    enum {PLUS_EMPTY,PLUS_BRUSH,PLUS_PEN,PLUS_PATH,PLUS_REGION,PLUS_IMAGE,PLUS_ATTRIBUTES,PLUS_FONT,PLUS_FORMAT} kind;
    struct plus_pen pen;
    CGAffineTransform brush;
    CGRect rect;
    NSData *mirror; // 横向镜像渐变的原表。先是各位置，随后是对应的 RGBA。
    uint32_t argb;
};
struct plus_state {
    bool active,dual;
    unsigned depth,changes;
    size_t pixels;
    struct plus_map map;
    struct plus_saved stack[128];
    struct plus_object objects[64];
};

// 与外层 EMF 一样，不给 Quartz 奇异矩阵或过大的坐标。容器还要检查组合后的矩阵。
static bool plus_valid_transform(CGAffineTransform t){
    return isfinite(t.a+t.b+t.c+t.d+t.tx+t.ty) && fabs(t.a)+fabs(t.b)+fabs(t.c)+fabs(t.d)<=1e7 &&
           fabs(t.tx)<=1e12 && fabs(t.ty)<=1e12 && fabs(t.a*t.d-t.b*t.c)>=1e-15;
}

// [MS-EMFPLUS] Transform Record Types。A 位为 1 时新矩阵接在原来的后面。
// GDI+ 先从世界坐标变到页面，再乘页面比例。这里不改外层 GDI 的变换。
static bool plus_transform(struct quartz *q,struct plus_state *s,unsigned kind,unsigned flags,Bytes p,size_t n){
    CGAffineTransform t=identity;
    switch(kind){
    case 0x402a:case 0x402c:
        if(n!=24)return false;
        t=(CGAffineTransform){real(p),real(p+4),real(p+8),real(p+12),real(p+16),real(p+20)};
        break;
    case 0x402b:
        if(n)return false;
        s->map.world=identity;
        return true;
    case 0x402d:
        if(n!=8)return false;
        t.tx=real(p);t.ty=real(p+4);
        break;
    case 0x402e:
        if(n!=8)return false;
        t.a=real(p);t.d=real(p+4);
        break;
    case 0x402f:{
        if(n!=4 || !isfinite(real(p)))return false;
        double angle=real(p)*(M_PI/180.);
        t.a=t.d=cos(angle);t.b=sin(angle);t.c=-t.b;
        break;
    }
    case 0x4030:
        if(n!=4 || flags!=2 || !isfinite(real(p)) || real(p)<=0 || real(p)>10000)return false;
        if(s->map.nested && real(p)!=1)return false;
        s->map.scale=real(p);
        return true;
    default:return false;
    }
    if(kind!=0x402a)t=flags&0x2000?q->CGAffineTransformConcat(s->map.world,t):
                                  q->CGAffineTransformConcat(t,s->map.world);
    if(!plus_valid_transform(t) ||
       (s->map.nested && !plus_valid_transform(q->CGAffineTransformConcat(t,s->map.parent))))return false;
    s->map.world=t;
    return true;
}

static double plus_value(Bytes p,unsigned step){
    return step==2?(int16_t)word(p):real(p);
}

// [MS-EMFPLUS] EmfPlusPath、EmfPlusPathPointType。点列之后才是类型表。
// 三次曲线须有两个控制点和一个终点。CGPath 留在世界坐标，复用时再变换。
static bool plus_path(struct quartz *q,CGMutablePathRef path,Bytes p,size_t n,unsigned flags,unsigned kind){
    // EmfPlusDrawLines 的 L 位闭合最后一段。DrawBeziers 在起点后每三个点一段。
    bool typed=kind==0,cubic=kind==0x4019;
    if(n<4)return false;
    size_t count=u(p);
    p+=4;n-=4;
    if(typed){
        if(n<4)return false;
        flags=u(p);p+=4;n-=4;
        if(flags&0x800)return false; // 路径的 R 位还要求解开类型游程。
    }
    bool relative=!typed && (flags&0x800);
    unsigned step=relative?1:flags&0x4000?2:4;
    size_t stride=2*step+(typed?1:0);
    // Quartz 要把压紧的短坐标展开成双精度路径。本地限制单条路径的点数。
    size_t minimum=typed?1:cubic?4:kind==0x400d?2:3;
    if(count>1000000 || count<minimum || (cubic && (count-1)%3) ||
       !fits(n,0,count,stride) || n!=((count*stride+3)&~(size_t)3))return false;
    Bytes types=p+count*2*step;
    CGPoint pt={0},controls[2];
    unsigned pending=0;
    bool open=false;
    for(size_t j=0;j<count;j++,p+=2*step){
        if(relative){
            // EmfPlusPointR：从原点累加有符号 Integer7。长坐标暂不接。
            if((p[0]|p[1])&0x80)return false;
            pt.x+=(p[0]^64)-64;pt.y+=(p[1]^64)-64;
        }else{
            pt=CGPointMake(plus_value(p,step),plus_value(p+step,step));
            if(!isfinite(pt.x+pt.y) || fabs(pt.x)>1e9 || fabs(pt.y)>1e9)return false;
        }
        unsigned type=typed?types[j]:!j?0:cubic?3:1;
        if(pending && (type&15)!=3)return false;
        if((type&15)==0){
            q->CGPathMoveToPoint(path,NULL,pt.x,pt.y);
            open=true;
        }else if(!open)return false;
        else if((type&15)==1)q->CGPathAddLineToPoint(path,NULL,pt.x,pt.y);
        else if((type&15)==3){
            if(pending<2)controls[pending++]=pt;
            else{
                q->CGPathAddCurveToPoint(path,NULL,controls[0].x,controls[0].y,controls[1].x,controls[1].y,pt.x,pt.y);
                pending=0;
            }
        }else return false;
        if(type&0x80){
            if(pending)return false;
            q->CGPathCloseSubpath(path);
            open=false;
        }
    }
    if(kind==0x400d && (flags&0x2000))q->CGPathCloseSubpath(path);
    return !pending;
}

// [MS-EMFPLUS] EmfPlusPen、EmfPlusPenOptionalData、EmfPlusDashedLineData。
// 先给笔内的画刷至少留 12 字节，再按标志依次取字段。图元文件在整页回放期间只读，
// 长度表留在原记录里，落笔时才换算为 Quartz 用户坐标。
static bool plus_read_pen(struct plus_object *obj,Bytes p,size_t n,size_t *prefix){
    if(n<32 || u(p+4))return false;
    unsigned flags=u(p+8),unit=u(p+12);
    struct plus_pen pen={.width=real(p+16),.pixel=unit==2,.miter=10};
    if((unit!=0 && unit!=2) || !isfinite(pen.width) || pen.width<=0 || pen.width>1e6 ||
       (flags&~0x1feu))return false;
    Bytes begin=p,end=p+n-12;
    p+=20;
    unsigned start=0,finish=0,join=0;
    for(unsigned bit=2;bit<=0x100;bit<<=1){
        if(!(flags&bit))continue;
        if(end-p<4)return false;
        unsigned value=u(p);
        switch(bit){
        case 2:start=value;break;
        case 4:finish=value;break;
        case 8:join=value;break;
        case 0x10:pen.miter=real(p);break;
        case 0x20:pen.style=value;break;
        case 0x40:if(value)return false;break;
        case 0x80:if(real(p)!=0)return false;break;
        case 0x100:
            // 本地限制。只接成对的实段和空段，拒绝非正数和过密的虚线。
            if(!value || value>256 || value%2 || end-p-4<4*value)return false;
            pen.dashes=p+4;pen.count=value;
            for(unsigned j=0;j<value;j++){
                double length=real(pen.dashes+4*j)*pen.width;
                if(!isfinite(length) || length<.01 || length>1e9)return false;
            }
            p+=4*value;
            break;
        }
        p+=4;
    }
    // Quartz 只有一种线帽，同时用于首尾和每段虚线。不能表示的组合不交页。
    if(start!=finish || start>2 || join>2 || !isfinite(pen.miter) ||
       pen.miter<1 || pen.miter>100000 || pen.style>5 || (pen.style==5)!=(pen.count!=0) ||
       (pen.style && (start || pen.width<.01)))return false;
    pen.cap=start==2?kCGLineCapRound:start?kCGLineCapSquare:kCGLineCapButt;
    pen.join=join==2?kCGLineJoinRound:join?kCGLineJoinBevel:kCGLineJoinMiter;
    obj->pen=pen;*prefix=p-begin;
    return true;
}

// 微软 Pen::SetDashPattern、DashStyle。实段和空段的长度都是笔宽的倍数。
// Apple Quartz 2D Programming Guide「Paths」：先设线宽、接角、虚线，再一次描完路径。
static void plus_set_pen(struct quartz *q,CGContextRef c,const struct plus_pen *pen){
    CGFloat lengths[256];
    unsigned count=pen->count;
    if(count){
        for(unsigned j=0;j<count;j++)lengths[j]=real(pen->dashes+4*j)*pen->width;
    }else if(pen->style){
        count=pen->style<=2?2:pen->style==3?4:6;
        for(unsigned j=0;j<count;j++)lengths[j]=pen->width;
        if(pen->style!=2)lengths[0]*=3;
    }
    q->CGContextSetLineWidth(c,pen->width);
    q->CGContextSetMiterLimit(c,pen->miter);
    q->CGContextSetLineCap(c,pen->cap);
    q->CGContextSetLineJoin(c,pen->join);
    q->CGContextSetLineDash(c,0,count?lengths:NULL,count);
}

// 沿用原回放器的坐标上限。先量变换后的外框，避免多次缩放把合规的点放到纸外极远处。
static bool plus_bounds(struct quartz *q,CGRect box,CGAffineTransform map){
    CGRect a=q->CGRectApplyAffineTransform(box,map);
    double x=a.origin.x,y=a.origin.y,w=a.size.width,h=a.size.height;
    return isfinite(x+y+w+h) && fabs(x)<=1e9 && fabs(y)<=1e9 && fabs(x+w)<=1e9 && fabs(y+h)<=1e9;
}

#include "pdf-plus-clip.inc"
#include "pdf-plus-image.inc"

// [MS-EMFPLUS] 2.3.7 和微软 Graphics::Save、Nested Graphics Containers。
// 两种保存共用一个栈。容器内的变换先做，裁剪和外层取交集。分开存父层和
// 本层的状态，让 ResetTransform、ResetClip 和替换操作都只改本层。
static bool plus_state_record(struct quartz *q,struct plus_state *s,unsigned kind,Bytes p,size_t n){
    // 带矩形的 4027 映射方向待真机核对。其余四种都只有一个 StackIndex。
    if(kind==0x4027 || n!=4)return false;
    unsigned index=u(p);
    bool container=kind==0x4028 || kind==0x4029;
    if(kind==0x4025 || kind==0x4028){
        if(s->depth>=128)return false;
        struct plus_map next=s->map;
        if(container){
            // 只接已指定像素、页面比例为一的图。合并外层裁剪也计入本页限额。
            if(s->map.scale!=1 || ++s->changes>=65536)return false;
            next.parent=plus_matrix(q,&s->map);
            next.world=identity;
            next.nested=true;
            if(!plus_combine(q,&next.outer,s->map.outer,s->map.clip,1))return false;
            next.clip=(struct plus_area){.inverse=true};
        }
        s->stack[s->depth++]=(struct plus_saved){.map=s->map,.container=container,.index=index};
        s->map=next;
        return true;
    }
    // EndContainer 和 Restore 连同上方的层一起弹出，先核编号和类型。
    unsigned at=s->depth;
    while(at && (s->stack[at-1].index!=index || s->stack[at-1].container!=container))at--;
    if(!at)return false;
    s->map=s->stack[at-1].map;
    while(s->depth>=at)s->stack[--s->depth]=(struct plus_saved){0};
    return true;
}

// [MS-EMFPLUS] BrushDataTransform。纹理和线性渐变的可选字段都从局部矩阵开始。
static bool plus_brush_matrix(struct plus_object *obj,unsigned flags,Bytes *data,size_t *size){
    Bytes p=*data;
    size_t n=*size;
    CGAffineTransform t=identity;
    if(flags&2){
        if(n<24)return false;
        t=(CGAffineTransform){real(p),real(p+4),real(p+8),real(p+12),real(p+16),real(p+20)};
        if(!isfinite(t.a+t.b+t.c+t.d+t.tx+t.ty) || fabs(t.a)+fabs(t.b)+fabs(t.c)+fabs(t.d)>1e7 ||
           fabs(t.tx)+fabs(t.ty)>1e12 || fabs(t.a*t.d-t.b*t.c)<1e-15)return false;
        p+=24;n-=24;
    }
    obj->brush=t;
    *data=p;*size=n;
    return true;
}

#include "pdf-plus-gradient.inc"

// [MS-EMFPLUS] EmfPlusBrush、EmfPlusTextureBrushData 和 EmfPlusTextureBrushOptionalData。
// 独立画刷和笔的末尾共用格式。BrushDataTransform 后接内嵌的 EmfPlusImage。
static bool plus_brush_data(struct quartz *q,struct plus_state *s,struct plus_object *obj,Bytes p,size_t n,bool color){
    if(n<12)return false;
    if(!u(p+4)){
        obj->argb=u(p+8);
        return n==12;
    }
    if(u(p+4)==4)return plus_gradient(q,obj,p,n,color);
    if(n<16 || u(p+4)!=2 || (u(p+8)&~2u) || u(p+12)>3)return false;
    unsigned flip=u(p+12);
    unsigned flags=u(p+8);
    p+=16;n-=16;
    if(!plus_brush_matrix(obj,flags,&p,&n))return false;
    return plus_bitmap(q,s,obj,p,n,color,flip);
}

// 微软 TextureBrush::SetTransform。先把图案变到世界坐标，再随图形变到纸面。
// Apple Quartz 2D 的 Paths：把描边扩成可裁剪的轮廓之后才换画刷坐标，笔宽不跟着变。
static bool plus_tile(struct quartz *q,CGContextRef c,const struct plus_object *obj,CGAffineTransform map){
    CGImageRef img=(__bridge CGImageRef)obj->picture;
    CGRect box=CGRectMake(0,0,q->CGImageGetWidth(img),q->CGImageGetHeight(img));
    CGAffineTransform m=q->CGAffineTransformConcat(obj->brush,map);
    // 本地限制。两个方向相邻图块之间至少留 1/16 个设备点。
    double det=fabs(m.a*m.d-m.b*m.c);
    if(!plus_bounds(q,box,m) || !isfinite(det) || !det ||
       det*box.size.width*16<hypot(m.c,m.d) || det*box.size.height*16<hypot(m.a,m.b))return false;
    q->CGContextConcatCTM(c,obj->brush);
    // Apple CGContextGetClipBoundingBox 按当前用户坐标给外框。原点在剪区右下也要
    // 向负方向取整。实测 CGContextDrawTiledImage 输出 PDF 后有错行，逐块放置。
    CGRect clip=q->CGContextGetClipBoundingBox(c);
    if(q->CGRectIsEmpty(clip))return true;
    if(!plus_bounds(q,clip,identity))return false;
    double w=box.size.width,h=box.size.height;
    int left=floor(clip.origin.x/w),top=floor(clip.origin.y/h);
    int right=ceil((clip.origin.x+clip.size.width)/w),bottom=ceil((clip.origin.y+clip.size.height)/h);
    // 本地限制含重画异或底图。窄长或几乎奇异的变换也不能让循环无界。
    if(left>=right || top>=bottom)return true;
    size_t count=(size_t)(right-left)*(bottom-top);
    if(count>65536-q->placements)return false;
    q->placements+=count;
    // 倾斜边缘分块画会把接缝也抗锯齿，透出纸色。先在原图分辨率下拼出剪区，
    // 一次变换整张。Apple Quartz 2D 的 Bitmap Graphics Context，沿用局部回贴的额度。
    CGContextRef target=c;
    CGRect area=q->CGRectIntegral(clip);
    if(count>1 && ((m.a && m.b) || (m.c && m.d))){
        if(area.size.width>65536 || area.size.height>65536)return false;
        size_t width=area.size.width,height=area.size.height;
        if(!width || !height || width*height>32000000 || (q->pixels+=width*height)>64000000)return false;
        target=canvas(q,NULL,width,height);
        if(!target)return false;
        q->CGContextTranslateCTM(target,-area.origin.x,height+area.origin.y);
        q->CGContextScaleCTM(target,1,-1);
    }
    for(int y=top;y<bottom;y++)for(int x=left;x<right;x++)
        place(q,target,CGRectMake(x*w,y*h,w,h),img,false);
    if(target!=c){
        CGImageRef whole=q->CGBitmapContextCreateImage(target);
        q->CGContextRelease(target);
        if(!whole)return false;
        place(q,c,area,whole,false);
        q->CGImageRelease(whole);
    }
    return true;
}

static bool plus_paint_brush(struct quartz *q,CGContextRef c,const struct plus_object *obj,CGAffineTransform map){
    return obj->gradient?plus_shade(q,c,obj,map):plus_tile(q,c,obj,map);
}

static bool plus_paint_path(struct quartz *q,CGContextRef c,bool stroke,const struct plus_object *brush,CGAffineTransform map){
    if(!brush){
        q->CGContextDrawPath(c,stroke?kCGPathStroke:kCGPathEOFill);
        return true;
    }
    q->CGContextSaveGState(c);
    if(stroke){
        q->CGContextReplacePathWithStrokedPath(c);
        q->CGContextClip(c);
    }else q->CGContextEOClip(c);
    bool ok=plus_paint_brush(q,c,brush,map);
    q->CGContextRestoreGState(c);
    return ok;
}

#include "pdf-plus-text.inc"

static bool plus_object(struct quartz *q,struct plus_state *s,unsigned flags,Bytes p,size_t n,bool color){
    unsigned slot=flags&255;
    if(slot>=64 || n<4)return false;
    struct plus_object *obj=&s->objects[slot];
    obj->region.path=nil;obj->picture=nil;obj->gradient=nil;obj->mirror=nil;obj->path=nil;
    switch(flags>>8){
    case 1:case 2:{
        size_t prefix=0;
        bool pen=(flags>>8)==2;
        if(pen && !plus_read_pen(obj,p,n,&prefix))return false;
        obj->kind=pen?PLUS_PEN:PLUS_BRUSH;
        return plus_brush_data(q,s,obj,p+prefix,n-prefix,color);
    }
    case 3:{
        CGMutablePathRef path=q->CGPathCreateMutable();
        if(!path)return false;
        bool ok=plus_path(q,path,p+4,n-4,0,0);
        if(ok){obj->path=(__bridge id)path;obj->kind=PLUS_PATH;obj->points=u(p+4);}
        q->CGPathRelease(path);
        return ok;
    }
    case 4:{
        if(n<12)return false;
        struct plus_reader r={.p=p+8,.end=p+n};
        struct plus_area area={0};
        if(!plus_node(q,&r,0,&area) || r.p!=r.end)return false;
        obj->kind=PLUS_REGION;obj->region=area;
        return true;
    }
    case 5:
        obj->kind=PLUS_IMAGE;
        return plus_bitmap(q,s,obj,p,n,color,0);
    case 6:case 7:
        return plus_text_object(obj,flags>>8,p,n);
    case 8: // EmfPlusImageAttributes。只取图内像素，不需要在边界外平铺或补色。
        if(n!=24 || u(p+8)>4 || u(p+16)>1)return false;
        obj->kind=PLUS_ATTRIBUTES;
        return true;
    default:return false; // 含跨记录的分段对象。
    }
}

static bool plus_rects(struct quartz *q,CGContextRef c,CGAffineTransform map,bool ellipse,bool stroke,
                       unsigned flags,Bytes p,size_t n,const struct plus_object *brush){
    size_t count=1,step=flags&0x4000?2:4;
    if(!ellipse){
        if(n<4)return false;
        count=u(p);p+=4;n-=4;
    }
    if(!count || n!=count*4*step)return false;
    for(size_t j=0;j<count;j++){
        double v[4];
        for(int k=0;k<4;k++,p+=step){
            v[k]=plus_value(p,step);
            if(!isfinite(v[k]))return false;
        }
        CGRect box=CGRectMake(v[0],v[1],v[2],v[3]);
        if(!plus_bounds(q,box,map))return false;
        if(stroke || brush){
            if(ellipse)q->CGContextAddEllipseInRect(c,box);
            else q->CGContextAddRect(c,box);
            if(!plus_paint_path(q,c,stroke,brush,map))return false;
        }else if(ellipse)q->CGContextFillEllipseInRect(c,box);
        else q->CGContextFillRect(c,box);
    }
    return true;
}

// [MS-EMFPLUS] EmfPlusDrawArc、DrawPie、FillPie 和微软 Graphics.DrawPie。
// 角度给的是从中心射出的方向。把两根射线逆缩放到单位圆，不能把角度直接当椭圆参数。
// Apple CGPathAddRelativeArc 只变换路径本身，笔宽、虚线和画刷仍按世界坐标算。
static bool plus_arc(struct quartz *q,CGMutablePathRef path,CGAffineTransform map,unsigned kind,
                     unsigned flags,Bytes p,size_t n){
    unsigned step=flags&0x4000?2:4;
    if(n!=8+4*step)return false;
    double start=real(p),sweep=real(p+4);
    double x=plus_value(p+8,step),y=plus_value(p+8+step,step);
    double w=plus_value(p+8+2*step,step),h=plus_value(p+8+3*step,step);
    if(!isfinite(start+sweep+x+y+w+h) || w<=0 || h<=0 ||
       !plus_bounds(q,CGRectMake(x,y,w,h),map))return false;
    start=fmod(start,360);
    if(start<0)start+=360;
    sweep=fmax(-360,fmin(360,sweep));
    // 零扫角、整圈 DrawPie 的重合半径等真机答卷。
    if(!sweep || (kind==0x4011 && fabs(sweep)==360))return false;
    double a=start*(M_PI/180),b=(start+sweep)*(M_PI/180);
    double first=atan2(w*sin(a),h*cos(a));
    // 用两根射线的叉积和点积求夹角，避免相近的两个角相减。过半圈时取另一段。
    double cross=w*h*sin(sweep*(M_PI/180));
    double dot=h*h*cos(a)*cos(b)+w*w*sin(a)*sin(b);
    double delta=atan2(cross,dot);
    if(fabs(sweep)==360 || fabs(sweep)==180)delta=sweep*(M_PI/180);
    else if(fabs(sweep)>180)delta+=copysign(2*M_PI,sweep);
    if(!delta)return false;
    CGAffineTransform ellipse={w/2,0,0,h/2,x+w/2,y+h/2};
    bool pie=kind!=0x4012 && fabs(sweep)<360;
    if(pie)q->CGPathMoveToPoint(path,NULL,ellipse.tx,ellipse.ty);
    q->CGPathAddRelativeArc(path,&ellipse,0,0,1,first,delta);
    if(pie)q->CGPathCloseSubpath(path);
    return true;
}

// [MS-EMFPLUS] Drawing Record Types。填色从数据头取 ARGB 或画刷号；描边从标记
// 低字节取笔号，只有 DrawPath 在这里放路径号，笔号另占数据头的四字节。
// Apple Quartz 2D Programming Guide：当前路径不随图形状态保存。要单独保住 GDI 的路径。
static bool plus_draw(struct quartz *q,CGContextRef c,struct plus_state *s,unsigned kind,unsigned flags,
                      Bytes p,size_t n,const struct style *style){
    if(n<4)return false;
    unsigned slot=flags&255;
    bool stroke=kind==0x400b || kind==0x400d || kind==0x400f || kind==0x4011 ||
                kind==0x4012 || kind==0x4015 || kind==0x4019;
    bool picture=kind==0x401a || kind==0x401b;
    unsigned value=slot;
    if((!stroke && !picture) || kind==0x4015){value=u(p);p+=4;n-=4;}
    const struct plus_pen *pen=NULL;
    const struct plus_object *brush=NULL;
    CGAffineTransform map=identity;
    if(kind!=0x4009){
        if(!s->map.scale)return false;
        map=plus_matrix(q,&s->map);
        if(stroke){
            if(value>=64 || s->objects[value].kind!=PLUS_PEN)return false;
            pen=&s->objects[value].pen;
            // 闭合扇形从哪一边开始数虚线，等 gdipprintpie 的真机答案。
            if(kind==0x4011 && pen->style)return false;
            // UnitWorld 随世界坐标变换。UnitPixel 先只接原大和平移。
            if(pen->pixel && (map.a!=1 || map.b || map.c || map.d!=1))return false;
            double extent=pen->width*(fabs(map.a)+fabs(map.b)+fabs(map.c)+fabs(map.d));
            if(extent*pen->miter>1e9)return false;
            if(s->objects[value].picture || s->objects[value].gradient)brush=&s->objects[value];
            value=s->objects[value].argb;
        }else if(!picture && !(flags&0x8000)){
            if(value>=64 || s->objects[value].kind!=PLUS_BRUSH)return false;
            if(s->objects[value].picture || s->objects[value].gradient)brush=&s->objects[value];
            value=s->objects[value].argb;
        }
    }
    CGPathRef path=NULL;
    CGMutablePathRef points=NULL;
    struct plus_area fill={0};
    switch(kind){
    case 0x4009:
        // 剪过以后 Clear 的范围待 gdipprintarea 的真机答卷，仍只接整页。
        if(n || s->map.nested || s->map.clip.path || !s->map.clip.inverse)return false;
        break;
    case 0x401a:case 0x401b:
    case 0x400a:case 0x400b:case 0x400e:case 0x400f:break;
    case 0x401c:case 0x4036:
        if(slot>=64 || s->objects[slot].kind!=PLUS_FONT)return false;
        break;
    case 0x400c:case 0x400d:case 0x4019:
    case 0x4010:case 0x4011:case 0x4012:{
        points=q->CGPathCreateMutable();
        if(!points)return false;
        bool ok=kind>=0x4010 && kind<=0x4012?plus_arc(q,points,map,kind,flags,p,n):
                                             plus_path(q,points,p,n,flags,kind);
        if(!ok){q->CGPathRelease(points);return false;}
        path=points;
        break;
    }
    case 0x4013: // EmfPlusFillRegion：按当次变换把区域当成额外的裁剪，填满纸面。
        if(n || slot>=64 || s->objects[slot].kind!=PLUS_REGION)return false;
        fill=s->objects[slot].region;
        if(!plus_move_area(q,&fill,map))return false;
        if(!brush)map=identity;
        break;
    case 0x4014:case 0x4015:
        if(n || slot>=64 || s->objects[slot].kind!=PLUS_PATH)return false;
        path=(__bridge CGPathRef)s->objects[slot].path;
        break;
    default:return false;
    }
    double r=((value>>16)&255)/255.,g=((value>>8)&255)/255.,b=(value&255)/255.,a=(value>>24)/255.;
    if(!style->color)r=g=b=.299*r+.587*g+.114*b;
    // Apple CGContextClipToRect 也会清掉当前路径。文字的排版框和区域裁剪一样要保护外层路径。
    bool uses_path=kind==0x401c || kind==0x4036 || brush || path || stroke || s->map.outer.path || s->map.clip.path || fill.path;
    CGPathRef saved=uses_path && style->path?q->CGContextCopyPath(c):NULL;
    bool ok=true;
    q->CGContextSaveGState(c);
    if(uses_path)q->CGContextBeginPath(c);
    if(s->map.nested)plus_limit(q,c,&s->map.outer);
    plus_limit(q,c,&s->map.clip);
    if(kind==0x4013)plus_limit(q,c,&fill);
    q->CGContextConcatCTM(c,map);
    if(pen){
        if(!brush)q->CGContextSetRGBStrokeColor(c,r,g,b,a);
        plus_set_pen(q,c,pen);
    }else if(!picture && !brush)q->CGContextSetRGBFillColor(c,r,g,b,a);
    if(kind==0x4013 && brush)ok=plus_paint_brush(q,c,brush,map);
    else if(kind==0x4009 || kind==0x4013)q->CGContextFillRect(c,q->bounds);
    else if(kind==0x4036 || kind==0x401c){
        // 微软 DrawString、DrawDriverString 的 Brush 和 [MS-EMFPLUS] BrushId。
        // Apple Quartz 2D 的 Clipping Paths：逐行、逐批累积轮廓，整笔只剪一次。
        // 字孔按非零环绕，空格没有墨迹。撤掉 Core Text 的纵轴翻转再按世界坐标铺画刷。
        Bytes face=s->objects[slot].text;
        @autoreleasepool {
            ok=kind==0x4036?plus_driver(q,c,face,p,n,map,brush!=NULL):
                            plus_string(q,c,s,face,p,n,map,brush!=NULL);
        }
        if(ok && brush && !q->CGContextIsPathEmpty(c)){
            q->CGContextClip(c);
            q->CGContextScaleCTM(c,1,-1);
            ok=plus_paint_brush(q,c,brush,map);
        }
    }else if(picture)ok=plus_picture(q,c,s,kind,flags,p,n,map);
    else if(path){
        ok=plus_bounds(q,q->CGPathGetPathBoundingBox(path),map);
        if(ok){
            q->CGContextAddPath(c,path);
            ok=plus_paint_path(q,c,stroke,brush,map);
        }
    }else ok=plus_rects(q,c,map,kind==0x400e || kind==0x400f,stroke,flags,p,n,brush);
    q->CGContextRestoreGState(c);
    if(saved){q->CGContextAddPath(c,saved);q->CGPathRelease(saved);}
    if(points)q->CGPathRelease(points);
    return ok;
}

static bool comment(struct quartz *q,CGContextRef c,Bytes r,size_t n,struct plus_state *plus,struct style *style){
    if(n<12 || !fits(n,12,u(r+8),1))return false;
    size_t left=u(r+8);
    if(left<4 || u(r+12)!=0x2b464d45)return true;
    Bytes p=r+16;left-=4;
    if(!left)return false;
    while(left){
        if(left<12 || u(p+4)<12 || u(p+4)>left || u(p+4)%4 || u(p+8)>u(p+4)-12)return false;
        unsigned kind=word(p),flags=word(p+2);
        size_t size=u(p+8);
        Bytes data=p+12;
        // [MS-EMFPLUS] 2.3.4.2、12、18 的两种框都已按四字节对齐，没有尾部填充。
        if(!plus->dual && kind>=0x4010 && kind<=0x4012 && size!=u(p+4)-12)return false;
        // 字体和两种文字记录的四字节补齐已计入正文。
        if(!plus->dual && (kind==0x401c || kind==0x4036 || (kind==0x4008 && ((flags>>8)==6 || (flags>>8)==7))) &&
           size!=u(p+4)-12)return false;
        if(kind==0x4001){
            if(plus->active || size!=16)return false;
            plus->active=true;plus->dual=flags&1;
            plus->map=(struct plus_map){.world=identity,.clip={.inverse=true},.outer={.inverse=true}};
        }else if(!plus->active)return false;
        else if(kind==0x4002){
            if(size || plus->map.nested)return false;
            plus->active=false;
            plus->map=(struct plus_map){0};
            while(plus->depth)plus->stack[--plus->depth]=(struct plus_saved){0};
            for(unsigned j=0;j<64;j++){
                plus->objects[j].region.path=nil;
                plus->objects[j].path=nil;
                plus->objects[j].picture=nil;
                plus->objects[j].gradient=nil;
                plus->objects[j].mirror=nil;
                plus->objects[j].kind=PLUS_EMPTY;
            }
        }else if(!plus->dual && kind!=0x4003 && kind!=0x4004){
            if(kind==0x4008){
                if(!plus_object(q,plus,flags,data,size,style->color))return false;
            }else if(kind>=0x4025 && kind<=0x4029){
                if(size!=u(p+4)-12 || !plus_state_record(q,plus,kind,data,size))return false;
            }else if(kind>=0x402a && kind<=0x4030){
                if(!plus_transform(q,plus,kind,flags,data,size))return false;
            }else if(kind>=0x4031 && kind<=0x4035){
                if(!plus_clip(q,plus,kind,flags,data,size))return false;
            }else if(!plus_draw(q,c,plus,kind,flags,data,size,style))return false;
        }
        left-=u(p+4);p+=u(p+4);
    }
    return true;
}
