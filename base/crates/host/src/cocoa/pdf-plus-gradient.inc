// SPDX-License-Identifier: LGPL-2.1-or-later
// [MS-EMFPLUS] EmfPlusLinearGradientBrushOptionalData、EmfPlusBlendFactors。
// 只接明确指定 BrushDataBlendFactorsH 的横向渐变。局部矩阵可以把这根轴转到任意方向。
// 据微软 LinearGradientBrush::SetBlend，比例是终色的份额，位置从 0 到 1。
static bool plus_gradient(struct quartz *q,struct plus_object *obj,Bytes p,size_t n,bool color){
    if(n<48 || (u(p+8)&~2u)!=8 || u(p+12)>3)return false;
    unsigned flags=u(p+8);
    bool mirror=u(p+12)&1;
    double x=real(p+16),y=real(p+20),w=real(p+24),h=real(p+28);
    if(!isfinite(x+y+w+h) || w<=0 || h<=0)return false;
    obj->rect=CGRectMake(x,y,w,h);
    if(!plus_bounds(q,obj->rect,identity))return false;
    unsigned start=u(p+32),end=u(p+36);
    // [MS-EMFPLUS] 附录 A 注 13、14。两处保留色都对得上才接，单处不符待真机。
    if(start!=u(p+40) || end!=u(p+44))return false;
    // Apple Quartz 2D Programming Guide「Gradients」。PDF 渐变不保留各点的透明度，
    // 只接整条同一透明度的画刷，留到画的时候一次设置。
    if((start>>24)!=(end>>24))return false;
    obj->argb=start;
    p+=48;n-=48;
    if(!plus_brush_matrix(obj,flags,&p,&n) || n<4)return false;
    // 本地限制。表长先与记录余量核对，再拆位置和比例两列。
    enum {limit=256};
    CGFloat stops[limit*5];
    unsigned count=u(p);p+=4;n-=4;
    if(count<2 || count>limit || n!=8*count)return false;
    obj->stops=count;
    CGFloat *colors=stops+count;
    for(unsigned j=0;j<count;j++){
        double t=real(p+4*j),f=real(p+4*(count+j));
        if(!isfinite(t) || (!j && t!=0) || (j && t<=stops[j-1]) || (j==count-1 && t!=1))return false;
        if(!isfinite(f) || f<0 || f>1)return false;
        stops[j]=t;
        CGFloat *v=colors+4*j;
        for(int k=0;k<3;k++){
            unsigned shift=16-8*k;
            v[k]=(((start>>shift)&255)*(1-f)+((end>>shift)&255)*f)/255.;
        }
        if(!color)v[0]=v[1]=v[2]=.299*v[0]+.587*v[1]+.114*v[2];
        v[3]=1;
    }
    if(mirror){
        obj->mirror=[(Class)objc_getClass("NSData") dataWithBytes:stops length:5*count*sizeof(CGFloat)];
        if(!obj->mirror)return false;
    }
    obj->gradient=(__bridge_transfer id)q->CGGradientCreateWithColorComponents(q->rgb,colors,stops,count);
    return obj->gradient!=nil;
}

// 微软 WrapModeTileFlipX、TileFlipXY 的相邻段共用端点。Quartz 在 PDF 上逐段画时，
// 错切后的接缝会透出纸色。按 Apple CGGradientCreateWithColorComponents 把可见段
// 拼成一条连续渐变，只画一次。调用前已按相邻色标数核过本页额度。
static CGGradientRef plus_mirrored(struct quartz *q,const struct plus_object *obj,int left,int right){
    size_t span=right-left,n=obj->stops,count=span*(n-1)+1;
    CGFloat *at=malloc(count*5*sizeof(*at));
    if(!at)return NULL;
    const CGFloat *src=obj->mirror.bytes;
    CGFloat *colors=at+count;
    size_t next=0;
    for(int j=left;j<right;j++){
        bool reverse=j%2;
        for(size_t k=j==left?0:1;k<n;k++){
            size_t index=reverse?n-1-k:k;
            double t=reverse?1-src[index]:src[index];
            at[next]=((j-left)+t)/span;
            // 极近的色标在翻面或缩放后可能舍入到同一点，仍用原表逐段画。
            if(next && at[next]<=at[next-1]){free(at);return NULL;}
            memcpy(colors+4*next,src+n+4*index,4*sizeof(*colors));
            next++;
        }
    }
    CGGradientRef gradient=q->CGGradientCreateWithColorComponents(q->rgb,colors,at,count);
    free(at);
    return gradient;
}

// 微软 WrapMode。纵向颜色不变，只有 FlipX、FlipXY 在奇数段倒放。
// Apple CGContextDrawLinearGradient 沿垂直于轴线的方向扩展，先换到画刷坐标，
// 使错切后的等色线也跟着变。在这个坐标系里按剪区决定要画哪几段。
static bool plus_shade(struct quartz *q,CGContextRef c,const struct plus_object *obj,CGAffineTransform map){
    CGAffineTransform m=q->CGAffineTransformConcat(obj->brush,map);
    double x=obj->rect.origin.x,w=obj->rect.size.width,det=fabs(m.a*m.d-m.b*m.c);
    if(!plus_bounds(q,obj->rect,m) || !isfinite(det) || !det || det*w*16<hypot(m.c,m.d))return false;
    q->CGContextConcatCTM(c,obj->brush);
    CGRect clip=q->CGContextGetClipBoundingBox(c);
    if(q->CGRectIsEmpty(clip))return true;
    if(!plus_bounds(q,clip,identity))return false;
    double left=floor((clip.origin.x-x)/w),right=ceil((clip.origin.x+clip.size.width-x)/w);
    // 同纹理共用每页上限，含异或时的重画。检查段号以后才能转整数。
    if(!isfinite(left+right) || fabs(left)>1e9 || fabs(right)>1e9)return false;
    if(left>=right)return true;
    // 每对色标间都要插值。长表反复平铺不能按一次放置计。
    size_t cost=(size_t)(right-left)*(obj->stops-1);
    if(cost>65536-q->placements)return false;
    q->placements+=cost;
    q->CGContextSetAlpha(c,(obj->argb>>24)/255.);
    if(obj->mirror && right-left>1){
        CGGradientRef merged=plus_mirrored(q,obj,left,right);
        if(merged){
            q->CGContextDrawLinearGradient(c,merged,CGPointMake(x+left*w,0),CGPointMake(x+right*w,0),0);
            q->CGGradientRelease(merged);
            return true;
        }
    }
    for(int j=(int)left;j<(int)right;j++){
        CGPoint a=CGPointMake(x+j*w,0),b=CGPointMake(x+(j+1)*w,0);
        bool reverse=obj->mirror && j%2;
        q->CGContextDrawLinearGradient(c,(__bridge CGGradientRef)obj->gradient,reverse?b:a,reverse?a:b,0);
    }
    return true;
}
