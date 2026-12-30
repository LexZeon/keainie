// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMFPLUS] EmfPlusImage、EmfPlusBitmap、EmfPlusPalette 和 PixelFormat。
// 正行距从顶行起，调色板在像素前。按 Apple Quartz 2D 的预乘 RGBA 存储。
// 图和局部回贴各自限一张 3200 万点、一页累计 6400 万点，换同号也不退额度。
static bool plus_pixels(struct plus_state *s,struct dib *d,size_t w,size_t h){
    if(!w || !h || w>65536 || h>65536 || w*h>32000000 || s->pixels+w*h>64000000)return false;
    s->pixels+=w*h;
    d->w=w;d->h=h;d->data=buffer(w*h*4);
    return d->data!=nil;
}

static bool plus_raw(struct plus_state *s,struct dib *d,Bytes p,size_t n){
    size_t w=u(p+8),h=u(p+12),stride=u(p+16);
    unsigned format=u(p+20),depth=(format>>8)&255,count=0;
    Bytes palette=NULL;
    bool alpha=format==0x26200a || format==0xe200b;
    p+=28;n-=28;
    switch(format){
    case 0x30101:case 0x30402:case 0x30803:
        if(n<8 || !(count=u(p+4)) || count>1u<<depth || n<8+count*4)return false;
        palette=p+8;p+=8+count*4;n-=8+count*4;
        break;
    case 0x21005:case 0x21006:case 0x61007: // RGB555、RGB565、ARGB1555
    case 0x21808:case 0x22009:case 0x26200a:case 0xe200b:break;
    default:return false;
    }
    if(!stride || stride>INT32_MAX || stride%4 || stride<(w*depth+7)/8 || n!=stride*h ||
       !plus_pixels(s,d,w,h))return false;
    unsigned char *dst=d->data.mutableBytes;
    for(size_t y=0;y<h;y++,p+=stride){
        for(size_t x=0;x<w;x++,dst+=4){
            Bytes pixel=p+x*depth/8;
            if(depth==16){
                // 微软 Pixel Format Constants 和真机 wic2 的 BGR555、BGR565、BGRA5551。
                // 高位补到低端。最高位在 555 忽略，在 565 属于红色，只有 1555 用作透明度。
                unsigned v=word(pixel);
                bool wide=format==0x21006;
                unsigned r=(v>>(wide?11:10))&31,g=(v>>5)&(wide?63:31),b=v&31;
                if(format==0x61007 && !(v&0x8000))memset(dst,0,4);
                else{
                    dst[0]=(r<<3)|(r>>2);
                    dst[1]=wide?(g<<2)|(g>>4):(g<<3)|(g>>2);
                    dst[2]=(b<<3)|(b>>2);
                    dst[3]=255;
                }
                continue;
            }
            if(palette){
                unsigned index=(*pixel>>(8-depth-x*depth%8))&((1u<<depth)-1);
                if(index>=count)return false;
                pixel=palette+4*index;
            }
            unsigned a=palette || alpha?pixel[3]:255;
            dst[3]=a;
            for(unsigned j=0;j<3;j++){
                unsigned v=pixel[2-j];
                if(format==0xe200b){
                    if(v>a)return false;
                    dst[j]=v;
                }else dst[j]=(v*a+127)/255;
            }
        }
    }
    return true;
}

// 微软 WrapModeTileFlipX、Y、XY。把相邻的镜像拼成一个周期。
// 再按整周期凑大很小的图案，避免每个像素都要一条 PDF 绘图命令。
// 先转灰再复制，拼出的图也计入本页额度。
static bool plus_period(struct plus_state *s,struct dib *d,unsigned flip){
    size_t w=flip&1?2*d->w:d->w,h=flip&2?2*d->h:d->h;
    size_t width=w,height=h;
    while(width<64 && width*height<=32768)width*=2;
    while(height<64 && width*height<=32768)height*=2;
    if(width==d->w && height==d->h)return true;
    struct dib tile={0};
    if(!plus_pixels(s,&tile,width,height))return false;
    unsigned char *dst=tile.data.mutableBytes;
    Bytes src=d->data.bytes;
    for(size_t y=0;y<d->h;y++){
        unsigned char *row=dst+4*y*width;
        memcpy(row,src+4*y*d->w,4*d->w);
        if(flip&1)for(size_t x=0;x<d->w;x++)memcpy(row+4*(w-1-x),row+4*x,4);
        for(size_t x=w;x<width;x*=2)memcpy(row+4*x,row,4*x);
        if(flip&2)memcpy(dst+4*(h-1-y)*width,row,4*width);
    }
    for(size_t y=h;y<height;y*=2)memcpy(dst+4*y*width,dst,4*y*width);
    *d=tile;
    return true;
}

// BitmapDataTypeCompressed 的宽高从压缩流取，外层字段不用。记录末尾可有对齐的零字节。
// 先展开到同一种色彩空间，再按作业转灰。黑白换算是线性的，能直接用于预乘分量。
static bool plus_bitmap(struct quartz *q,struct plus_state *s,struct plus_object *obj,Bytes p,size_t n,bool color,unsigned flip){
    if(n<28 || u(p+4)!=1)return false;
    struct dib d={0};
    if(!u(p+24)){
        if(!plus_raw(s,&d,p,n))return false;
    }else{
        if(u(p+24)!=1 || n<32)return false;
        p+=28;n-=28;
        for(unsigned j=0;j<3 && !p[n-1];j++)n--;
        CGImageRef src=encoded_image(q,p,n,p[0]==255?4:5);
        if(!src)return false;
        CGContextRef b=NULL;
        if(plus_pixels(s,&d,q->CGImageGetWidth(src),q->CGImageGetHeight(src)))
            b=canvas(q,d.data.mutableBytes,d.w,d.h);
        if(b){q->CGContextDrawImage(b,CGRectMake(0,0,d.w,d.h),src);q->CGContextRelease(b);}
        q->CGImageRelease(src);
        if(!b)return false;
    }
    if(!color)gray_picture(&d);
    if(obj->kind!=PLUS_IMAGE && !plus_period(s,&d,flip))return false;
    obj->picture=(__bridge_transfer id)image(q,&d);
    return obj->picture!=nil;
}

// [MS-EMFPLUS] EmfPlusDrawImage、EmfPlusDrawImagePoints 和 Graphics::DrawImage。
// 左上、右上、左下确定两根轴。源矩形只取整像素，先裁图再把两根轴变到世界坐标。
static bool plus_picture(struct quartz *q,CGContextRef c,struct plus_state *s,unsigned kind,unsigned flags,
                         Bytes p,size_t n,CGAffineTransform map){
    unsigned slot=flags&255;
    if(slot>=64 || s->objects[slot].kind!=PLUS_IMAGE || n<24 || u(p+4)!=2 ||
       (u(p)!=UINT32_MAX && (u(p)>=64 || s->objects[u(p)].kind!=PLUS_ATTRIBUTES)))return false;
    CGImageRef img=(__bridge CGImageRef)s->objects[slot].picture;
    double x=real(p+8),y=real(p+12),w=real(p+16),h=real(p+20);
    if(!isfinite(x+y+w+h) || x<0 || y<0 || w<=0 || h<=0 ||
       x!=floor(x) || y!=floor(y) || w!=floor(w) || h!=floor(h) ||
       x+w>q->CGImageGetWidth(img) || y+h>q->CGImageGetHeight(img))return false;
    p+=24;n-=24;
    unsigned step=flags&0x4000?2:4;
    CGAffineTransform t;
    if(kind==0x401a){
        if((flags&~0x40ff) || n!=4*step)return false;
        t=(CGAffineTransform){plus_value(p+2*step,step)/w,0,0,plus_value(p+3*step,step)/h,
                              plus_value(p,step),plus_value(p+step,step)};
        if(t.a<=0 || t.d<=0)return false;
    }else{
        bool relative=flags&0x800;
        if((flags&~0x48ff) || n!=(relative?12:4+6*step) || u(p)!=3)return false;
        double v[6];
        p+=4;
        for(int j=0;j<6;j++){
            if(relative){
                if(p[j]&0x80)return false;
                v[j]=(j<2?0:v[j-2])+((p[j]^64)-64);
            }else v[j]=plus_value(p+j*step,step);
        }
        t=(CGAffineTransform){(v[2]-v[0])/w,(v[3]-v[1])/w,(v[4]-v[0])/h,(v[5]-v[1])/h,v[0],v[1]};
    }
    CGRect box=CGRectMake(0,0,w,h);
    CGAffineTransform m=q->CGAffineTransformConcat(t,map);
    if(!isfinite(m.a+m.b+m.c+m.d+m.tx+m.ty) || fabs(m.a*m.d-m.b*m.c)<1e-15 ||
       !plus_bounds(q,box,m))return false;
    // Apple CGImageCreateWithImageInRect 的原点在左上。沿用普通 EMF 的上下翻转。
    CGImageRef cut=NULL;
    if(w!=q->CGImageGetWidth(img) || h!=q->CGImageGetHeight(img)){
        cut=q->CGImageCreateWithImageInRect(img,CGRectMake(x,y,w,h));
        if(!cut)return false;
    }
    q->CGContextConcatCTM(c,t);
    place(q,c,box,cut?cut:img,false);
    if(cut)q->CGImageRelease(cut);
    return true;
}
