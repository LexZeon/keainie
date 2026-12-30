// SPDX-License-Identifier: LGPL-2.1-or-later
// [MS-EMF] LogPen、LogPenEx，微软 ExtCreatePen。表就在本页记录里，选笔时
// 保留原记录的地址，SaveDC 后同号换笔也不改旧表。长度由 records 先核过。
static bool pen_table(Bytes r){
    unsigned style=u(r+28),kind=style&0xf0000,line=style&15,count=u(r+48);
    // Window/extpen_user_none、user_seventeen、entries_not_user、alternate_geometric。
    if((line==7)!=(count!=0) || count>16 || (line==8 && kind))return false;
    if(line==7 || line==8){
        if(kind!=0 && kind!=0x10000)return false;
        if((!kind && u(r+32)!=1) || u(r+36)!=0)return false;
    }
    return true;
}

// Window/line_styles、line_styles_more、extpen_draw_*、dc_path_widen_3。
// 同 base_nt::line::Pen::dashes，几何笔自定表是逻辑长度，不再乘笔宽。
// 段数是奇数的第二遍画和空对调，同 base_nt::widen 和 Quartz，这里抄两遍成一对对的。
struct beat { CGFloat d[32]; unsigned count; };
static struct beat pen_beat(const struct style *s){
    bool geometric=(s->penStyle&0xf0000)==0x10000;
    if(!geometric && s->width>1)return (struct beat){0};
    double unit=geometric?s->width:3;
    switch(s->dash){
    case 1:return geometric?(struct beat){{3*unit,unit},2}:(struct beat){{18,6},2};
    case 2:return (struct beat){{unit,unit},2};
    case 3:return (struct beat){{3*unit,2*unit,unit,2*unit},4};
    case 4:return (struct beat){{3*unit,unit,unit,unit,unit,unit},6};
    case 7:{
        unsigned count=u(s->extended+48);
        struct beat b={.count=count%2?2*count:count};
        double total=0;
        for(unsigned k=0;k<b.count;k++)total+=b.d[k]=u(s->extended+52+k%count*4)*(geometric?1.:3.);
        // 同 Dashes::of：一段都没有长度的当实线。
        return total?b:(struct beat){0};
    }
    case 8:return (struct beat){{1,1},2};
    default:return (struct beat){0};
    }
}

// Apple CGPathApplyWithBlock。按控制多边形长度给展开的虚线设上限，
// 避免极长的纸外线在加宽或局部重画时先生成数亿段。每页累计，含局部回放。
static bool dash_limit(struct quartz *q,CGPathRef path,double least){
    __block CGPoint at={0},start={0};
    __block double cost=0;
    q->CGPathApplyWithBlock(path,^(const CGPathElement *e){
        if(e->type==kCGPathElementMoveToPoint){at=start=e->points[0];return;}
        int n=e->type==kCGPathElementAddCurveToPoint?3:e->type==kCGPathElementAddQuadCurveToPoint?2:1;
        for(int k=0;k<n;k++){
            CGPoint p=e->type==kCGPathElementCloseSubpath?start:e->points[k];
            cost+=1+hypot(at.x-p.x,at.y-p.y)/least;
            at=p;
        }
    });
    if(!isfinite(cost) || cost>524288-q->dash_work)return false;
    q->dash_work+=(size_t)ceil(cost);
    return true;
}

// 路径外扩 pad 以后碰不碰得到能画的地方。读底图的运算每次从页头重画进一小块（read_paper），
// 碰不到这块的虚线什么也画不出来，不展开，也不再算一遍额度。
static bool in_sight(struct quartz *q,CGContextRef c,CGPathRef path,double pad){
    CGRect box=q->CGPathGetPathBoundingBox(path);
    box.origin.x-=pad;box.origin.y-=pad;box.size.width+=2*pad;box.size.height+=2*pad;
    return !q->CGRectIsEmpty(q->CGRectIntersection(box,q->CGContextGetClipBoundingBox(c)));
}

static bool stroke_settings(struct quartz *q,CGContextRef c,const struct style *s,struct beat b){
    // 微软 ExtCreatePen、WidenPath。画线和取轮廓得用同一支笔。
    unsigned cap=s->penStyle&0xf00,join=s->penStyle&0xf000;
    q->CGContextSetLineCap(c,cap==0x100?kCGLineCapSquare:cap==0x200?kCGLineCapButt:kCGLineCapRound);
    q->CGContextSetLineJoin(c,join==0x1000?kCGLineJoinBevel:join==0x2000?kCGLineJoinMiter:kCGLineJoinRound);
    q->CGContextSetMiterLimit(c,s->miter);
    q->CGContextSetLineWidth(c,s->width);
    if(b.count){
        CGPathRef path=q->CGContextCopyPath(c);
        if(!path)return false;
        CGFloat least=INFINITY;
        for(unsigned j=0;j<b.count;j++)if(b.d[j])least=fmin(least,b.d[j]);
        bool ok=dash_limit(q,path,least);
        q->CGPathRelease(path);
        if(!ok)return false;
    }
    q->CGContextSetLineDash(c,0,b.d,b.count);
    return true;
}

// Window/line_octants_a、b 和 line_position。同 base_nt::line::walk，主方向
// 每格取一点，不含终点。负方向和半格都要取对，乘法先加宽以容纳两个极端端点。
// 主方向只走能画的那一段 seen（设备坐标）：局部重画一小块时不走整张纸，也不照整张纸算额度。
static bool thin_segment(struct quartz *q,CGContextRef c,const struct style *s,const struct beat *b,
                         CGRect seen,CGPoint from,CGPoint to,uint64_t *phase){
    int64_t x=device_coordinate(from.x),y=device_coordinate(from.y);
    int64_t dx=device_coordinate(to.x)-x,dy=device_coordinate(to.y)-y;
    bool horizontal=llabs(dx)>=llabs(dy);
    int64_t lead=horizontal?dx:dy,side=horizontal?dy:dx,n=llabs(lead);
    int64_t start=horizontal?x:y,step=lead<0?-1:1;
    int64_t limit=horizontal?q->resolution.width:q->resolution.height;
    double least=horizontal?seen.origin.x:seen.origin.y,most=least+(horizontal?seen.size.width:seen.size.height);
    int64_t first=fmax(0,fmin(limit,floor(least)-1)),last=fmax(0,fmin(limit,ceil(most)+1));
    int64_t low=MAX(0,step>0?first-start:start-last+1),high=MIN(n,step>0?last-start:start-first+1);
    uint64_t offset=*phase;
    *phase+=n;
    if(low>=high)return true;
    if((q->thin_work+=high-low)>2000000)return false;
    uint64_t total=0;
    for(unsigned j=0;j<b->count;j++)total+=(uint64_t)b->d[j];
    if(!total)return false;
    int64_t left=(offset+low)%total;
    unsigned part=0;
    while(left>=b->d[part]){left-=(int64_t)b->d[part];part++;}
    left=(int64_t)b->d[part]-left;
    // 微软 SetBkMode：不透明背景只补 CreatePen 的空段。相邻同色点合成一条 PDF 矩形。
    for(int64_t k=low;k<high;){
        __int128 v=(__int128)2*side*k-n;
        int64_t minor=(horizontal?y:x)+(v>0?v+2*n-1:v)/(2*n);
        int64_t run=side?1:MIN(high-k,left);
        if(!(part&1) || (!s->extended && s->bk==2)){
            int64_t a=start+step*k-(step<0?run-1:0);
            ink(q,c,part&1?s->background:s->pen,false,s->color);
            q->CGContextFillRect(c,horizontal?CGRectMake(a,minor,run,1):CGRectMake(minor,a,1,run));
        }
        k+=run;left-=run;
        while(!left){part=(part+1)%b->count;left=(int64_t)b->d[part];}
    }
    return true;
}

// Window/line_dash_restart 的 rect、extpen_draw_alternate_rect。
// 和 base_nt::line::rectangle 一样，右下各退一点，逆时针，画刷只填内部。
static bool thin_frame(struct quartz *q,CGContextRef c,struct style *s,struct beat b,bool fill){
    CGPoint a=q->CGPointApplyAffineTransform(point(q->current+8),q->map);
    CGPoint z=q->CGPointApplyAffineTransform(point(q->current+16),q->map);
    double l=device_coordinate(fmin(a.x,z.x)),r=device_coordinate(fmax(a.x,z.x))-1;
    double t=device_coordinate(fmin(a.y,z.y)),bottom=device_coordinate(fmax(a.y,z.y))-1;
    q->CGContextBeginPath(c);
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    if(r<l || bottom<t)return true;
    if(fill && r>l+1 && bottom>t+1){
        q->CGContextAddRect(c,CGRectMake(l+1,t+1,r-l-1,bottom-t-1));
        // 已在设备坐标里，图案画刷不用再撤一次世界变换。
        CGAffineTransform map=q->map;
        q->map=identity;
        paint(q,c,s,true,false);
        q->map=map;
    }
    CGPoint corners[]={{r,t},{l,t},{l,bottom},{r,bottom},{r,t}};
    CGRect seen=q->CGContextGetClipBoundingBox(c);
    uint64_t phase=0;
    for(int j=0;j<4;j++)if(!thin_segment(q,c,s,&b,seen,corners[j],corners[j+1],&phase))return false;
    return true;
}

// 微软 Cosmetic Lines、Apple CGPathCreateCopyByFlattening。按设备点数节拍，
// 放大时笔仍是一点宽。只给连续的 LineTo 带上前一笔已经走过的点数。
static bool thin_path(struct quartz *q,CGContextRef c,struct style *s,struct beat b,bool fill){
    if(u(q->current)==43 && !q->map.b && !q->map.c)return thin_frame(q,c,s,b,fill);
    q->CGContextSaveGState(c);
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    CGPathRef path=q->CGContextCopyPath(c);
    CGRect seen=q->CGContextGetClipBoundingBox(c);
    bool hidden=path && !in_sight(q,c,path,2);
    q->CGContextRestoreGState(c);
    if(!path)return false;
    if(hidden){
        q->CGPathRelease(path);
        q->CGContextBeginPath(c);
        return true;
    }
    // 单线裁到纸边后才计数。其余路径在压平前先限路径长度，避免极大曲线。
    CGPathRef flat=NULL;
    if(u(q->current)==54){
        flat=path;
    }else{
        if(dash_limit(q,path,4))flat=q->CGPathCreateCopyByFlattening(path,.25);
        q->CGPathRelease(path);
    }
    if(!flat)return false;
    if(fill)paint(q,c,s,true,false);
    else q->CGContextBeginPath(c);
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    __block CGPoint at={0},start={0};
    __block uint64_t phase=0;
    __block bool ok=true;
    q->CGPathApplyWithBlock(flat,^(const CGPathElement *e){
        if(!ok)return;
        if(e->type==kCGPathElementMoveToPoint){
            at=start=e->points[0];
            phase=u(q->current)==54?s->phase:0;
            return;
        }
        CGPoint p=e->type==kCGPathElementCloseSubpath?start:e->points[0];
        ok=thin_segment(q,c,s,&b,seen,at,p,&phase);
        at=p;
    });
    q->CGPathRelease(flat);
    return ok;
}

// Window/line_styles_more、line_dash_restart。MoveToEx 才重起，重新选笔不重起。
// 跳过已光栅化的记录时也要走完这一段。
static void advance_line(struct quartz *q,struct style *s,CGPoint end){
    if(!s->path && !(s->penStyle&0x10000) && pen_beat(s).count){
        CGPoint a=q->CGPointApplyAffineTransform(s->at,q->map),b=q->CGPointApplyAffineTransform(end,q->map);
        s->phase+=MAX(llabs(device_coordinate(a.x)-device_coordinate(b.x)),
                      llabs(device_coordinate(a.y)-device_coordinate(b.y)));
    }
    s->at=end;
}
