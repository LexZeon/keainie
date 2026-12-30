// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMFPLUS] EmfPlusRegionNode、CombineMode、Clipping Record Types。
// 区域的有限部分用 Quartz 的非零环绕规则表示，nil 表示空。无限区域是空的补集。
// 不在合并时扣掉纸外部分，OffsetClip 还可能把它移回来。
static CGAffineTransform plus_matrix(struct quartz *q,const struct plus_map *map){
    if(map->nested)return q->CGAffineTransformConcat(map->world,map->parent);
    double k=map->scale;
    return q->CGAffineTransformConcat(map->world,(CGAffineTransform){k,0,0,k,0,0});
}

static bool plus_combine(struct quartz *q,struct plus_area *out,struct plus_area a,
                         struct plus_area b,unsigned mode){
    if(!mode){*out=b;return true;}
    // Exclude 是左减右，Complement 是右减左。并集用两边补集的交集再取反。
    if(mode==2 || mode==5)a.inverse=!a.inverse;
    if(mode==2 || mode==4)b.inverse=!b.inverse;
    CGPathRef left=(__bridge CGPathRef)a.path,right=(__bridge CGPathRef)b.path,result=NULL;
    struct plus_area area={0};
    if(mode==3){
        area.inverse=a.inverse!=b.inverse;
        if(left && right)result=q->CGPathCreateCopyBySymmetricDifferenceOfPath(left,right,false);
        else area.path=left?a.path:b.path;
    }else if(!left || !right){
        if(!left && a.inverse)area=b;
        else if(!right && b.inverse)area=a;
    }else if(a.inverse && b.inverse){
        area.inverse=true;
        result=q->CGPathCreateCopyByUnioningPath(left,right,false);
    }else if(a.inverse)result=q->CGPathCreateCopyBySubtractingPath(right,left,false);
    else if(b.inverse)result=q->CGPathCreateCopyBySubtractingPath(left,right,false);
    else result=q->CGPathCreateCopyByIntersectingPath(left,right,false);
    if(left && right){
        if(!result)return false;
        area.path=(__bridge_transfer id)result;
        if(q->CGPathIsEmpty(result))area.path=nil;
    }
    if(mode==2)area.inverse=!area.inverse;
    *out=area;
    return true;
}

static bool plus_area_rect(struct quartz *q,struct plus_area *out,Bytes p){
    CGRect rect=CGRectMake(real(p),real(p+4),real(p+8),real(p+12));
    // CGRectApplyAffineTransform 取外框时可能忽略一个 NaN 端点，先查输入。
    if(!isfinite(rect.origin.x+rect.origin.y+rect.size.width+rect.size.height) ||
       rect.size.width<0 || rect.size.height<0 || !plus_bounds(q,rect,identity))return false;
    if(q->CGRectIsEmpty(rect))return true;
    out->path=(__bridge_transfer id)q->CGPathCreateWithRect(rect,NULL);
    return out->path!=nil;
}

// Apple CGPathCreateCopyByNormalizing。和 FillPath 一样按奇偶规则处理嵌套轮廓。
static bool plus_area_path(struct quartz *q,struct plus_area *out,CGPathRef path){
    CGPathRef shape=q->CGPathCreateCopyByNormalizing(path,true);
    if(!shape)return false;
    out->path=(__bridge_transfer id)shape;
    if(q->CGPathIsEmpty(shape))out->path=nil;
    return true;
}

// EmfPlusRegionNodeChildNodes 左支在前；EmfPlusRegionNodePath 的长度只计内嵌路径。
// 用对象实际的末尾限定读取。额外限制树深、节点总数和参与布尔运算的路径点数。
struct plus_reader {
    Bytes p,end;
    unsigned nodes,points;
};
static bool plus_node(struct quartz *q,struct plus_reader *r,unsigned depth,struct plus_area *out){
    if(depth>128 || ++r->nodes>4095 || r->end-r->p<4)return false;
    unsigned type=u(r->p);
    r->p+=4;
    if(type>=1 && type<=5){
        struct plus_area a={0},b={0};
        return plus_node(q,r,depth+1,&a) && plus_node(q,r,depth+1,&b) && plus_combine(q,out,a,b,type);
    }
    switch(type){
    case 0x10000000:
        if(r->end-r->p<16 || !plus_area_rect(q,out,r->p))return false;
        r->p+=16;
        return true;
    case 0x10000001:{
        if(r->end-r->p<4)return false;
        size_t n=u(r->p);
        r->p+=4;
        if(n<12 || n>(size_t)(r->end-r->p) || u(r->p+4)>16384-r->points)return false;
        r->points+=u(r->p+4);
        CGMutablePathRef path=q->CGPathCreateMutable();
        if(!path)return false;
        bool ok=plus_path(q,path,r->p+4,n-4,0,0) && plus_area_path(q,out,path);
        q->CGPathRelease(path);
        r->p+=n;
        return ok;
    }
    case 0x10000002:return true;
    case 0x10000003:out->inverse=true;return true;
    default:return false;
    }
}

static bool plus_move_area(struct quartz *q,struct plus_area *area,CGAffineTransform m){
    if(!area->path)return true;
    CGPathRef path=(__bridge CGPathRef)area->path;
    if(!plus_bounds(q,q->CGPathGetPathBoundingBox(path),m))return false;
    area->path=(__bridge_transfer id)q->CGPathCreateCopyByTransformingPath(path,&m);
    return area->path!=nil;
}

// Graphics::SetClip、ResetClip 和 TranslateClip。对象留在世界坐标，选入的那一刻
// 把副本转到纸面，之后改变变换、复用对象号都不能带走已选裁剪。
static bool plus_clip(struct quartz *q,struct plus_state *s,unsigned kind,unsigned flags,Bytes p,size_t n){
    if(++s->changes>=65536)return false;
    if(kind==0x4031){
        if(n || flags)return false;
        s->map.clip=(struct plus_area){.inverse=true};
        return true;
    }
    if(!s->map.scale)return false;
    CGAffineTransform m=plus_matrix(q,&s->map);
    if(kind==0x4035){
        // 缩放下位移的单位待 gdipclip 真机答卷。先只接原大、未旋转的坐标。
        if(n!=8 || flags || m.a!=1 || m.b || m.c || m.d!=1)return false;
        m.tx=real(p);m.ty=real(p+4);
        return isfinite(m.tx+m.ty) && fabs(m.tx)<=1e9 && fabs(m.ty)<=1e9 &&
               plus_move_area(q,&s->map.clip,m);
    }
    unsigned mode=flags>>8,slot=flags&255;
    if(mode>5 || slot>=64)return false;
    struct plus_object *obj=&s->objects[slot];
    struct plus_area area={0};
    if(kind==0x4032){
        if(slot || n!=16 || !plus_area_rect(q,&area,p))return false;
    }else if(kind==0x4033){
        if(n || obj->kind!=PLUS_PATH || obj->points>16384 ||
           !plus_area_path(q,&area,(__bridge CGPathRef)obj->path))return false;
    }else{
        if(n || obj->kind!=PLUS_REGION)return false;
        area=obj->region;
    }
    return plus_move_area(q,&area,m) && plus_combine(q,&s->map.clip,s->map.clip,area,mode);
}

// Apple Quartz 2D Programming Guide「Clipping to a Path」。每次在外层 GDI 裁剪内
// 再取交集。补集用纸框和有限区域的奇偶填充，空区域不能交给 Quartz 当空路径。
static void plus_limit(struct quartz *q,CGContextRef c,const struct plus_area *area){
    if(!area->path){
        if(!area->inverse)q->CGContextClipToRect(c,CGRectMake(0,0,0,0));
        return;
    }
    if(area->inverse)q->CGContextAddRect(c,q->bounds);
    q->CGContextAddPath(c,(__bridge CGPathRef)area->path);
    if(area->inverse)q->CGContextEOClip(c);
    else q->CGContextClip(c);
}
