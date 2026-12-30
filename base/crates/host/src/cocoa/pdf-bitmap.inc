// SPDX-License-Identifier: LGPL-2.1-or-later
// [MS-EMF] Bitmap Records、[MS-WMF] DeviceIndependentBitmap、微软 Bitmap Compression。
// 行号按图像左上角计。先验各段和解开后的上限，再把位域、索引、压缩行统一成 RGBA。
struct dib {
    size_t w,h;
    bool bottom;
    unsigned depth;
    NSMutableData *__strong data;
};
static NSMutableData *buffer(size_t n){
    return [(Class)objc_getClass("NSMutableData") dataWithLength:n];
}
static CGContextRef canvas(struct quartz *q,void *mem,size_t w,size_t h){
    return q->CGBitmapContextCreate(mem,w,h,8,w*4,q->rgb,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
}
static void rgb(unsigned char *p,unsigned color){
    p[0]=color;p[1]=color>>8;p[2]=color>>16;p[3]=255;
}
static unsigned component(unsigned v,unsigned mask){
    unsigned shift=__builtin_ctz(mask);
    return (uint64_t)((v&mask)>>shift)*255/(mask>>shift);
}
// 微软 Bitmap Compression。编码段的奇偶从本段起算，原样段的字节数补到偶数。
// 大图只存选区，按左上角排。跳点怎样影响底色待真机，故要求逐行写满，
// 末行可以直接接图尾。小图仍按存储次序整幅解开。
struct rle_crop {size_t x,y,w,h,colors;};
static unsigned run_index(Bytes p,unsigned run,unsigned v,size_t j,bool four){
    unsigned b=run?v:p[four?j/2:j];
    return four?(b>>(j%2?0:4))&15:b;
}
static bool unpack(Bytes p,size_t n,unsigned char *dst,size_t w,size_t h,bool four,const struct rle_crop *crop){
    size_t x=0,y=0;
    while(n>=2){
        unsigned run=p[0],v=p[1];
        p+=2;n-=2;
        if(!run && v<3){
            if(v==1)return !crop || (y==h && !x) || (y==h-1 && x==w);
            if(crop && (v || x!=w))return false;
            if(!v){if(++y>h)return false;x=0;continue;}
            if(n<2 || (x+=p[0])>w || (y+=p[1])>=h)return false;
            p+=2;n-=2;continue;
        }
        size_t count=run?run:v, bytes=run?0:four?(count+1)/2:count;
        bytes+=bytes%2;
        if(bytes>n || y>=h || count>w-x)return false;
        size_t start=0,end=count;
        unsigned char *line;
        if(crop){
            // 和小图一样，短表也核选区外的色号。编码段至多两色，不读末尾的填充位。
            if(crop->colors<(four?16:256)){
                size_t used=run?MIN(count,four?2:1):count;
                for(size_t j=0;j<used;j++)if(run_index(p,run,v,j,four)>=crop->colors)return false;
            }
            size_t row=h-1-y;
            if(row<crop->y || row>=crop->y+crop->h || x>=crop->x+crop->w || x+count<=crop->x){
                x+=count;p+=bytes;n-=bytes;continue;
            }
            start=MAX(x,crop->x)-x;
            end=MIN(x+count,crop->x+crop->w)-x;
            line=dst+(row-crop->y)*crop->w+(x+start-crop->x);
        }else line=dst+y*w+x;
        for(size_t j=start;j<end;j++)*line++=run_index(p,run,v,j,four);
        x+=count;p+=bytes;n-=bytes;
    }
    return false;
}
// 直接画到 DC 和 PDF 大图共用。只读调用方已截好的字节，不接触程序地址。
// 本地上限和页内额度相同。先核选区与输出大小，再按行展开。
bool keainie_dib_rle(Bytes p,size_t n,unsigned char *dst,size_t capacity,size_t w,size_t h,bool four,
                     const struct rle_crop *crop){
    if(!w || !h || w>65536 || h>65536 || w*h>64000000 ||
       !crop->w || !crop->h || crop->w>w || crop->h>h || crop->x>w-crop->w || crop->y>h-crop->h ||
       capacity<crop->w*crop->h || !crop->colors || crop->colors>(four?16:256))return false;
    return unpack(p,n,dst,w,h,four,crop);
}
// Apple Quartz 2D Programming Guide「Bitmap Images and Image Masks」。
// 普通 EMF 和 EMF+ 共用 PNG、JPEG 的起止标记检查和数据提供者。调用方核尺寸后才展开。
static CGImageRef encoded_image(struct quartz *q,Bytes src,size_t len,unsigned format){
    if(format==4 && (len<4 || src[0]!=255 || src[1]!=216 || src[len-2]!=255 || src[len-1]!=217))return NULL;
    if(format==5 && (len<20 || memcmp(src,"\x89PNG\r\n\032\n",8) ||
                     memcmp(src+len-8,"IEND\xae\x42\x60\x82",8)))return NULL;
    NSData *blob=[(Class)objc_getClass("NSData") dataWithBytes:src length:len];
    if(!blob)return NULL;
    CGDataProviderRef provider=q->CGDataProviderCreateWithCFData((__bridge CFDataRef)blob);
    if(!provider)return NULL;
    CGImageRef img=format==4?q->CGImageCreateWithJPEGDataProvider(provider,NULL,false,kCGRenderingIntentDefault):
                             q->CGImageCreateWithPNGDataProvider(provider,NULL,false,kCGRenderingIntentDefault);
    q->CGDataProviderRelease(provider);
    return img;
}
struct photo {
    struct quartz *q;
    id image;
    NSMutableData *strip,*sums;
    size_t first,end;
};
// Apple Quartz 2D「Bitmap Images and Image Masks」「Transforms」。沿用小图的
// RGBA 画布，平移整图只取一个矩形。输入从左上数，Quartz 的原点在左下。
// 不再另开一张整图。每次重用缓冲前清零，透明处不能混入上一带的底色。
static bool photo_crop(struct photo *p,size_t x,size_t y,size_t w,size_t h,NSMutableData *data){
    struct quartz *q=p->q;
    CGImageRef img=(__bridge CGImageRef)p->image;
    size_t width=q->CGImageGetWidth(img),height=q->CGImageGetHeight(img);
    if(!w || !h || w>width || h>height || x>width-w || y>height-h || w*h>4000000 || data.length<4*w*h)return false;
    CGContextRef b=canvas(q,data.mutableBytes,w,h);
    if(!b)return false;
    memset(data.mutableBytes,0,w*h*4);
    q->CGContextDrawImage(b,CGRectMake(-(double)x,(double)(y+h)-height,width,height),img);
    q->CGContextRelease(b);
    return true;
}
// [MS-WMF] DeviceIndependentBitmap。行和色表借用本条记录，位域与逻辑色表
// 在核完长度后只准备一次。小图顺序展开，大图按缩放所需的位置读。
struct dib_bits {
    Bytes src,table;
    size_t stride,colors,rle;
    unsigned depth,masks[3];
    uint32_t mapped[256];
    bool usage,mono,fields,alpha,indices;
    struct photo photo;
};
static bool dib_pixel(const struct dib_bits *bits,Bytes line,size_t x,unsigned char *dest){
    unsigned depth=bits->depth;
    Bytes p=line+(bits->indices?x:x*depth/8);
    if(depth<=8){
        unsigned index=bits->indices?*p:(*p>>(8-depth-x*depth%8))&((1u<<depth)-1);
        if(bits->mono){rgb(dest,index?0xffffff:0);return true;}
        if(index>=bits->colors)return false;
        if(bits->usage){rgb(dest,bits->mapped[index]);return true;}
        p=bits->table+index*4;
    }
    if(depth==16 || bits->fields){
        unsigned v=depth==16?word(p):u(p);
        for(unsigned j=0;j<3;j++)dest[j]=component(v,bits->masks[j]);
    }else {dest[0]=p[2];dest[1]=p[1];dest[2]=p[0];}
    dest[3]=bits->alpha && depth==32?p[3]:255;
    return true;
}
// [MS-EMF] EMR_SETDIBITSTODEVICE。full 非空时另报图高，out 只放交来的行中
// 从上往下数 offset 起的一带。large 非空时也可交还原始行、游程或尚未展开的图片。
static bool decode_band(struct quartz *q,Bytes r,size_t n,size_t k,size_t floor,bool alpha,bool mono,
                        NSData *palette,struct dib *out,size_t offset,size_t *full,struct dib_bits *large){
    if(!fits(n,k,4,4))return false;
    size_t bmi=u(r+k),info=u(r+k+4),bits=u(r+k+8),len=u(r+k+12);
    if(bmi<floor || bits<floor || info<40 || !fits(n,bmi,info,1) || !fits(n,bits,len,1) ||
       !len || (bits<bmi+info && bmi<bits+len))return false;
    Bytes b=r+bmi,src=r+bits;
    size_t header=u(b),w=i(b+4),h=llabs((long long)i(b+8));
    unsigned depth=word(b+14),format=u(b+16);
    if(header<40 || header>info || word(b+12)!=1 || !w || !h || w>65536 || h>65536)return false;
    bool scans=full && (format==0 || format==3);
    // Print/sample_stretchRLE4、stretchRLE8 能交页，setRLE4 在页尾失败。只扩展前者。
    bool rle=large && u(r)==81 && (format==1 || format==2);
    // [MS-EMF] 两条 DIB 记录的内嵌图必须给齐。先核整图额度和尺寸，取样时才展开。
    bool photo=large && w*h>32000000 && (format==4 || format==5) &&
               (full || (u(r)==81 && u(r+68)==0xcc0020));
    bool direct=large && !full && w*h>32000000 && (format==0 || format==3 || rle);
    // StretchDIBits 的来源或目标可能全被裁掉，重放时没有缓存。和大图原始行一样，
    // 在 large_bitmap 或 mapped_bitmap 确认有交集后再扣额度，重放不许再次展开。
    if(photo && (w*h>64000000 || (full && q->stop)))return false;
    if(!scans && !direct && !photo && w*h>32000000)return false;
    if(full){
        *full=h;
        size_t start=u(r+68),lines=u(r+72);
        if(start>=h || !lines || lines>h-start || offset>=lines)return false;
        if(!scans && (start || lines!=h))return false;
        // 本地限制。新接的大图按实际交来的行扣一次额度。底图重放用缓存。
        if(!offset && w*h>32000000 && !q->stop && (q->pixels+=w*lines)>64000000)return false;
    }
    if(mono && depth!=1)return false;
    // [MS-EMF] ColorUsage：两条 DIB 记录的用法在偏移组后，其他来源和图案在组前。
    unsigned usage=mono?0:u(r+(k==48?64:k-4));
    if(usage>1 || (usage && (!depth || depth>8)))return false;
    out->w=w;out->h=h;out->bottom=i(b+8)>0;out->depth=depth;
    if(format==4 || format==5){
        // BI_JPEG、BI_PNG 自带尺寸。核对后才让 Quartz 解到指定大小的缓冲区。
        if(!out->bottom || depth || !u(b+20) || u(b+20)>len)return false;
        len=u(b+20);
        CGImageRef img=encoded_image(q,src,len,format);
        if(!img)return false;
        if(q->CGImageGetWidth(img)!=w || q->CGImageGetHeight(img)!=h){
            q->CGImageRelease(img);
            return false;
        }
        if(photo){
            large->photo.q=q;
            large->photo.image=(__bridge_transfer id)img;
            return true;
        }
        out->data=buffer(w*h*4);
        CGContextRef c=out->data?canvas(q,out->data.mutableBytes,w,h):NULL;
        if(c){q->CGContextDrawImage(c,CGRectMake(0,0,w,h),img);q->CGContextRelease(c);}
        q->CGImageRelease(img);
        return c!=NULL;
    }
    if(depth!=1 && depth!=4 && depth!=8 && depth!=16 && depth!=24 && depth!=32)return false;
    size_t stride=((w*depth+31)/32)*4,colors=0;
    // 微软 SetDIBitsToDevice、Window/dib_to_device。先核整个输入范围，再按存储方向
    // 定位带首。正高度的首带在尾部，带内仍倒序读。每次最多展开 400 万点。
    if(scans){
        size_t lines=u(r+72);
        if(!fits(len,0,lines,stride))return false;
        out->h=h=MIN(lines-offset,4000000/w);
        src+=(out->bottom?lines-offset-h:offset)*stride;
        len=h*stride;
    }
    struct dib_bits bitsrc={.src=src,.table=b+header,.stride=stride,.depth=depth,.masks={0x7c00,0x3e0,31},
                             .usage=usage,.mono=mono,.fields=format==3,.alpha=alpha};
    if(format==3){
        if((depth!=16 && depth!=32) || info<52 || (header!=40 && header<52))return false;
        unsigned used=0;
        for(unsigned j=0;j<3;j++){
            unsigned mask=bitsrc.masks[j]=u(b+40+j*4);
            if(!mask || (mask&used) || (depth==16 && mask>65535))return false;
            unsigned m=mask>>__builtin_ctz(mask);
            if(m&(m+1))return false;
            used|=mask;
        }
    }
    if(depth<=8 && !mono){
        colors=u(b+32)?u(b+32):1u<<depth;
        if(colors>(1u<<depth) || !fits(info,header,colors,usage?2:4))return false;
        if(usage)for(size_t j=0;j<colors;j++)bitsrc.mapped[j]=palette_entry(palette,word(b+header+2*j),true);
    }
    NSMutableData *indices=nil;
    if(format==1 || format==2){
        if(!out->bottom || depth!=(format==1?8:4) || !u(b+20) || u(b+20)>len)return false;
        len=u(b+20);
        if(direct)bitsrc.rle=len;
        else{
            indices=buffer(w*h);
            if(!indices || !unpack(src,len,indices.mutableBytes,w,h,format==2,NULL))return false;
        }
    }else if((format && format!=3) || !fits(len,0,h,stride))return false;
    bitsrc.colors=colors;
    if(direct){
        *large=bitsrc;
        return true;
    }
    bitsrc.indices=indices!=nil;
    out->data=buffer(w*h*4);
    unsigned char *dest=out->data.mutableBytes;
    if(!dest)return false;
    for(size_t row=0;row<h;row++){
        size_t y=out->bottom?h-1-row:row;
        Bytes line=indices?(Bytes)indices.bytes+w*y:src+stride*y;
        for(size_t x=0;x<w;x++,dest+=4)if(!dib_pixel(&bitsrc,line,x,dest))return false;
    }
    return true;
}
static bool decode(struct quartz *q,Bytes r,size_t n,size_t k,size_t floor,bool alpha,bool mono,NSData *palette,struct dib *out){
    return decode_band(q,r,n,k,floor,alpha,mono,palette,out,0,NULL,NULL);
}
static CGImageRef image(struct quartz *q,struct dib *d){
    CGDataProviderRef provider=q->CGDataProviderCreateWithCFData((__bridge CFDataRef)d->data);
    if(!provider)return NULL;
    CGImageRef img=q->CGImageCreate(d->w,d->h,8,32,d->w*4,q->rgb,(CGBitmapInfo)kCGImageAlphaPremultipliedLast,
                                  provider,NULL,false,kCGRenderingIntentDefault);
    q->CGDataProviderRelease(provider);
    return img;
}
static void place(struct quartz *q,CGContextRef c,CGRect box,CGImageRef img,bool tile){
    q->CGContextSaveGState(c);
    q->CGContextSetInterpolationQuality(c,kCGInterpolationNone);
    q->CGContextTranslateCTM(c,box.origin.x,box.origin.y+box.size.height);
    q->CGContextScaleCTM(c,1,-1);
    box.origin=CGPointMake(0,0);
    if(tile)q->CGContextDrawTiledImage(c,box,img);else q->CGContextDrawImage(c,box,img);
    q->CGContextRestoreGState(c);
}
// [MS-EMF] CreateMonoBrush、CreateDIBPatternBrushPt、HatchStyle。单色图用当前文字色和背景色。
static bool brush(struct quartz *q,struct style *s,struct dib *d){
    Bytes r=s->pattern;
    if(!r)return false;
    if(u(r)==39){
        unsigned hatch=u(r+20);
        if(hatch>5)return false;
        d->w=d->h=8;d->data=buffer(256);
        if(!d->data)return false;
        for(int y=0;y<8;y++)for(int x=0;x<8;x++){
            // 真机 Window/be_hatch_0～5，同 base_nt::gdi::hatch_dot。
            bool on[]={y==3,x==4,x==y,x+y==7,y==3||x==4,x==y||x+y==7};
            unsigned char *p=(unsigned char *)d->data.mutableBytes+4*(8*y+x);
            if(on[hatch] || s->bk==2)rgb(p,on[hatch]?s->brush:s->background);
        }
        return true;
    }
    if(!decode(q,r,u(r+4),16,32,false,u(r)==93,s->palette,d))return false;
    if(u(r)==93){
        unsigned char *p=d->data.mutableBytes;
        for(size_t j=0;j<d->w*d->h;j++,p+=4)rgb(p,*p?s->background:s->text);
    }
    return true;
}
// 微软 DEVMODE.dmColor。直接铺图案没有经过 bitmap 的逐点运算，也要按作业转灰。
static void gray_picture(struct dib *d){
    unsigned char *v=d->data.mutableBytes;
    for(size_t j=0;j<d->w*d->h;j++,v+=4)v[0]=v[1]=v[2]=(299*v[0]+587*v[1]+114*v[2]+500)/1000;
}
// 微软 SetMetaRgn、SelectClipPath。按设备格取元区域、程序剪区和可选路径的交集。
// 前两层已经归一化，最后一层才用当前填充规则。调用方提供清零的单通道图。
static bool coverage(struct quartz *q,unsigned char *pixels,CGRect box,CGPathRef layers[3],bool odd){
    size_t cols=box.size.width,rows=box.size.height;
    CGContextRef b=q->CGBitmapContextCreate(pixels,cols,rows,8,cols,NULL,(CGBitmapInfo)kCGImageAlphaOnly);
    if(!b)return false;
    q->CGContextSetShouldAntialias(b,false);
    q->CGContextTranslateCTM(b,-box.origin.x,rows+box.origin.y);
    q->CGContextScaleCTM(b,1,-1);
    for(int j=0;j<3;j++)if(layers[j]){
        q->CGContextAddPath(b,layers[j]);
        if(j==2 && odd)q->CGContextEOClip(b);else q->CGContextClip(b);
    }
    q->CGContextFillRect(b,box);
    q->CGContextRelease(b);
    return true;
}
// 微软 SetBrushOrgEx 和 Window/dibdraw_tile_*：横向从每个可见段的左端做
// 32 位无符号减法，再按图案宽取余。纵向一直连续。见 base_nt::paint::Surface::brush。
// 宽度整除 2^32 时两种起点等价。否则每行至多有一段跨过原点，
// 第一处空白以前用回绕的起点，之后的各段都用普通起点。
struct brush_grid {
    int64_t x,wrapped,y,top;
    NSData *ends;
};
static bool brush_grid(struct quartz *q,const struct style *s,struct dib *d,CGPathRef path,bool odd,
                       struct brush_grid *grid){
    int64_t w=d->w,h=d->h,ox=s->origin.x,oy=s->origin.y;
    grid->x=ox%w;grid->y=oy%h;
    if(ox<=0 || !(w&(w-1)))return true;
    CGRect box=q->bounds;
    CGPathRef layers[]={(__bridge CGPathRef)s->meta,(__bridge CGPathRef)s->clip,path};
    for(int j=0;j<3;j++)if(layers[j])
        box=q->CGRectIntersection(box,q->CGPathGetPathBoundingBox(layers[j]));
    if(q->CGRectIsEmpty(box))return true;
    bool aligned=trunc(box.origin.x)==box.origin.x;
    box=q->CGRectIntegral(box);
    if(ox<=box.origin.x)return true;
    grid->wrapped=(ox-(1LL<<32))%w;
    if(ox>=box.origin.x+box.size.width || (aligned && !s->meta && !s->clip && q->CGPathIsRect(path,NULL))){
        grid->x=grid->wrapped;return true;
    }

    // 只需原点前一列和右边的覆盖范围。局部异或会重放此前的记录，不能
    // 从局部画布的左边重新起算。按整页裁剪和原路径画一张临时单通道图。
    box.size.width+=box.origin.x-(ox-1);
    box.origin.x=ox-1;
    // 逐行剪区另限 65536 行，像素沿用本页局部回贴的额度。
    if(!(box.size.width>=2 && box.size.height>=1 && box.size.height<=65536 &&
         box.size.width*box.size.height<=32000000))return false;
    size_t cols=box.size.width,rows=box.size.height;
    if((q->pixels+=cols*rows)>64000000)return false;
    NSMutableData *mask=buffer(cols*rows),*ends=buffer(rows*sizeof(int64_t));
    if(!mask || !ends)return false;
    if(!coverage(q,mask.mutableBytes,box,layers,odd))return false;
    int64_t *edge=ends.mutableBytes;
    Bytes line=mask.bytes;
    for(size_t j=0;j<rows;j++,line+=cols){
        size_t k=0;
        while(k<cols && line[k])k++;
        edge[j]=ox+(int64_t)k-1;
    }
    grid->ends=ends;grid->top=box.origin.y;
    return true;
}
// Apple Quartz 2D Programming Guide「Transforms」。路径先落到设备格，
// 图案的每个像素都占一个设备点。描边由调用方在原变换下另外画。
static bool pattern(struct quartz *q,CGContextRef c,struct style *s){
    struct dib d={0};
    if(!brush(q,s,&d))return false;
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    if(q->CGContextIsPathEmpty(c))return true;
    CGPathRef path=q->CGContextCopyPath(c);
    if(!path)return false;
    struct brush_grid grid={0};
    bool ok=brush_grid(q,s,&d,path,s->fill==1,&grid);
    q->CGPathRelease(path);
    if(!ok)return false;
    if(s->fill==1)q->CGContextEOClip(c);else q->CGContextClip(c);
    if(!s->color)gray_picture(&d);
    CGImageRef img=image(q,&d);
    if(!img)return false;
    if(!grid.ends)place(q,c,CGRectMake(grid.x,grid.y,d.w,d.h),img,true);
    else{
        // 两种起点各铺一次。分界线相同的相邻行共用一个裁剪矩形。
        const int64_t *edge=grid.ends.bytes;
        size_t rows=grid.ends.length/sizeof(*edge);
        for(int left=0;left<=1;left++){
            q->CGContextSaveGState(c);
            for(size_t j=0;j<rows;){
                size_t end=j+1;
                while(end<rows && edge[end]==edge[j])end++;
                double x=left?0:edge[j],width=left?edge[j]:q->bounds.size.width-x;
                if(width>0)q->CGContextAddRect(c,CGRectMake(x,grid.top+j,width,end-j));
                j=end;
            }
            if(!q->CGContextIsPathEmpty(c)){
                q->CGContextClip(c);
                place(q,c,CGRectMake(left?grid.wrapped:grid.x,grid.y,d.w,d.h),img,true);
            }
            q->CGContextRestoreGState(c);
        }
    }
    q->CGImageRelease(img);
    return true;
}

// 微软 Ternary Raster Operations：高字节是真值表，索引是图案、源、目标的各一位。
static unsigned char combine(unsigned code,unsigned char p,unsigned char src,unsigned char dst){
    unsigned result=0;
    for(unsigned j=0;j<8;j++)if(code&(1<<j))
        result|=(j&4?p:~p)&(j&2?src:~src)&(j&1?dst:~dst);
    return result;
}
static bool records(struct quartz *,CGContextRef,Bytes,size_t,bool,int,CGRect,Bytes *);
// Apple CGContextGetClipBoundingBox 按当前用户坐标返回外框。先回设备坐标再取，
// 否则斜切时把外框来回变换会变大。填色种子、连通性检查和回贴必须用同一个原点。
static CGRect tile_box(struct quartz *q,CGContextRef c,CGRect area){
    q->CGContextSaveGState(c);
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    CGRect clip=q->CGContextGetClipBoundingBox(c);
    q->CGContextRestoreGState(c);
    return q->CGRectIntegral(q->CGRectIntersection(q->bounds,q->CGRectIntersection(clip,area)));
}
// 重放到当前记录为止。只在设备坐标的交集内分配像素，前面算过的局部图直接用，不能递归重画。
typedef bool (^RasterOp)(CGContextRef,unsigned char *,CGRect);
static bool read_paper(struct quartz *q,struct style *s,CGRect box,RasterOp apply){
    if(q->CGRectIsEmpty(box))return true;
    if(q->stop || !isfinite(box.size.width+box.size.height) || box.size.width*box.size.height>32000000)return false;
    size_t w=box.size.width,h=box.size.height;
    if(!w || !h || (q->pixels+=w*h)>64000000)return false;
    NSMutableData *data=buffer(w*h*4);
    CGContextRef b=data?canvas(q,data.mutableBytes,w,h):NULL;
    if(!b)return false;
    memset(data.mutableBytes,255,w*h*4);
    q->CGContextTranslateCTM(b,-box.origin.x,h+box.origin.y);
    q->CGContextScaleCTM(b,1,-1);
    q->CGContextSaveGState(b);
    struct quartz copy=*q;
    copy.stop=q->current;copy.pending=NULL;
    Bytes *objects=calloc(65536,sizeof(Bytes));
    bool ok=objects && records(&copy,b,q->start,u(q->start+48),s->color,q->dpi,q->bounds,objects);
    q->placements=copy.placements;q->pixels=copy.pixels;q->mesh_work=copy.mesh_work;
    q->dash_work=copy.dash_work;q->thin_work=copy.thin_work;q->outline_work=copy.outline_work;
    free(objects);
    if(copy.pending)q->CGPathRelease(copy.pending);
    q->CGContextRestoreGState(b);
    q->CGContextBeginPath(b);
    q->CGContextConcatCTM(b,q->map);
    if(ok)ok=apply(b,data.mutableBytes,box);
    q->CGContextRelease(b);
    return ok;
}
// 接管图像。一次位块运算或填色可以有多带，在同一条记录下连续存放，页尾一起释放。
static bool cache_tile(struct quartz *q,CGContextRef c,CGRect box,CGImageRef img){
    if(!img)return false;
    struct tile *tile=malloc(sizeof(*tile));
    if(!tile){q->CGImageRelease(img);return false;}
    *tile=(struct tile){q->current,box,img,q->tiles};
    q->tiles=tile;
    place(q,c,box,img,false);
    return true;
}
// 本地限制。按整行分带，临时底图每带至多 400 万点。先按整个可见外框
// 验页内余量，前文重画也会消耗额度，read_paper 每次分配前再验。
static size_t band_rows(struct quartz *q,CGRect box){
    double w=box.size.width,h=box.size.height;
    if(!(w>=1 && h>=1 && w<=65536 && h<=65536 && w*h+q->pixels<=64000000))return 0;
    return 4000000/(size_t)w;
}
// 微软 SetROP2、Ternary Raster Operations 和 Apple Quartz 2D「Transforms」。
// 目标在纸面坐标中切开，底图和笔迹仍用原映射。各带只读当前记录以前的
// 纸面，贴图只撤一次映射。后面的操作可按同一条记录找到全部带。
static bool raster_bands(struct quartz *q,CGContextRef c,struct style *s,CGRect box,size_t rows,RasterOp apply){
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    for(size_t y=0;y<box.size.height;y+=rows)@autoreleasepool {
        CGRect band=CGRectMake(box.origin.x,box.origin.y+y,box.size.width,MIN(rows,box.size.height-y));
        if(!read_paper(q,s,band,^bool(CGContextRef b,unsigned char *pixels,CGRect part){
            if(!apply(b,pixels,part))return false;
            return cache_tile(q,c,part,q->CGBitmapContextCreateImage(b));
        }))return false;
    }
    return true;
}
static bool raster(struct quartz *q,CGContextRef c,struct style *s,CGRect box,RasterOp apply){
    if(q->CGRectIsEmpty(box))return true;
    // 原来一块能画完的仍只回放一次。否则重复画前面的渐变等会消耗
    // 额外的页内额度，原本能打印的复杂页面反而可能失败。
    double area=box.size.width*box.size.height;
    size_t rows=area<=32000000?box.size.height:band_rows(q,box);
    if(!rows)return false;
    return raster_bands(q,c,s,box,rows,apply);
}
// 微软 SetROP2，低四位按笔色和目标查表。单独画一份覆盖范围，避免把路径外的像素反色。
static bool raster_pen(struct quartz *q,CGContextRef c,struct style *s,bool fill,bool line){
    CGPathRef path=q->CGContextCopyPath(c);
    q->CGContextBeginPath(c);
    if(!path)return true;
    CGRect box=q->CGPathGetPathBoundingBox(path);
    double pad=line?s->width*s->miter+1:1;
    box.origin.x-=pad;box.origin.y-=pad;box.size.width+=2*pad;box.size.height+=2*pad;
    unsigned code=(s->rop-1)*17;
    box=tile_box(q,c,q->CGRectApplyAffineTransform(box,q->map));
    bool ok=raster(q,c,s,box,^bool(CGContextRef b,unsigned char *dst,CGRect band){
        size_t w=band.size.width,h=band.size.height;
        NSMutableData *mask=buffer(w*h*4);
        CGContextRef src=mask?canvas(q,mask.mutableBytes,w,h):NULL;
        if(!src)return false;
        q->CGContextConcatCTM(src,q->CGContextGetCTM(b));
        q->CGContextSetShouldAntialias(src,false);
        q->CGContextAddPath(src,path);
        struct style tmp=*s;tmp.rop=13;
        paint(q,src,&tmp,fill,line);
        q->CGContextRelease(src);
        Bytes pixels=mask.bytes;
        for(size_t j=0;j<w*h;j++,pixels+=4,dst+=4)if(pixels[3])
            for(int k=0;k<3;k++)dst[k]=combine(code,0,pixels[k],dst[k]);
        return !q->failed;
    });
    q->CGPathRelease(path);
    return ok;
}
// 微软 StretchBlt、StretchDIBits 和真机 Window/stretch_mirror、stretch_tall、stretch_dibits。
// 只有一边反向时包含起点。两边反向时把两个起点都平移到左端，不再翻转。
// 和 base_nt::stretch::Mapping 一样，用有符号宽整数算完端点和截去的长度。
struct stretch_span {
    int64_t src,from,dst,to;
    bool flip;
};
static struct stretch_span stretch_span(int64_t src,int64_t from,int64_t dst,int64_t to){
    bool flip=(from<0)!=(to<0);
    if(from<0){src+=from+flip;from=-from;}
    if(to<0){dst+=to+flip;to=-to;}
    return (struct stretch_span){src,from,dst,to,flip};
}
// Window/stretch_rop past、stretch_mirror src：先按未翻转的坐标从同一侧裁掉目标，
// 再翻剩下的图。DIB 两种行序都从下边量，解码后按左上角取像素。
static bool stretch_cut(struct stretch_span *a,int64_t limit,bool bottom){
    if(bottom)a->src=limit-a->src-a->from;
    int64_t left=MAX(0,-a->src),right=MAX(0,a->src+a->from-limit);
    if(left+right>=a->from)return false;
    int64_t skip=left*a->to/a->from;
    a->dst+=skip;a->to-=skip+right*a->to/a->from;
    a->src+=left;a->from-=left+right;
    return true;
}
struct stretch_group {size_t start,end;};
// Window/stretch_pick、stretch_combine_1、_2、sc_draw_half。缩小取中点，唯独
// StretchBlt 只少一点时去尾。与、或从上一组之后合到选中的点，翻转时整组翻。
static struct stretch_group stretch_group(size_t at,size_t from,size_t to,unsigned mode,bool dib,bool flip){
    size_t lo,hi;
    if(mode==4){
        lo=at*from/to;hi=(at+1)*from/to;
    }else{
        size_t bias=!dib && from==to+1?0:from;
        hi=(2*at*from+bias)/(2*to)+1;
        lo=mode==3?hi-1:at?((2*at-2)*from+bias)/(2*to)+1:0;
    }
    return flip?(struct stretch_group){from-hi,from-lo}:(struct stretch_group){lo,hi};
}
// 微软 StretchDIBits 的 BI_JPEG、BI_PNG 只接 SRCCOPY。沿用 stretch_group
// 的整图分组，但按来源行走完所有列，避免缩成一行时每列重新解一遍整幅图。
// 纵向镜像从下带往上取，组内也倒着走，哪怕一组合并多带也只留一行累加值。
static bool photo_rows(struct photo *p,struct stretch_span x,struct stretch_span y,size_t w,size_t h,
                       unsigned mode,size_t first,const struct dib *out){
    size_t rows=MIN(4000000/(size_t)x.from,(size_t)y.from);
    if(!p->strip){
        p->strip=buffer(4*rows*x.from);
        p->sums=buffer(3*w*sizeof(uint64_t));
    }
    uint64_t *sum=p->sums.mutableBytes;
    unsigned char *dst=out->data.mutableBytes;
    if(!p->strip || !sum || !dst)return false;
    for(size_t j=first;j<first+out->h;j++){
        struct stretch_group g=stretch_group(j,y.from,h,mode,true,y.flip);
        for(size_t k=0;k<3*w;k++)sum[k]=mode==1?255:0;
        for(size_t r=0;r<g.end-g.start;r++){
            size_t row=y.flip?g.end-1-r:g.start+r;
            if(row<p->first || row>=p->end){
                p->first=row/rows*rows;
                p->end=MIN(p->first+rows,(size_t)y.from);
                if(!photo_crop(p,x.src,y.src+p->first,x.from,p->end-p->first,p->strip))return false;
            }
            Bytes line=(Bytes)p->strip.bytes+4*(row-p->first)*x.from;
            for(size_t i=0;i<w;i++){
                struct stretch_group cols=stretch_group(i,x.from,w,mode,true,x.flip);
                for(size_t col=cols.start;col<cols.end;col++)for(int k=0;k<3;k++){
                    unsigned v=line[4*col+k];
                    if(mode==1)sum[3*i+k]&=v;
                    else if(mode==4)sum[3*i+k]+=v;
                    else sum[3*i+k]|=v;
                }
            }
        }
        // 半色调只接整倍缩小。SRCCOPY 和小图一样忽略预乘颜色以外的透明度。
        size_t count=mode==4?(g.end-g.start)*(x.from/w):1;
        for(size_t i=0;i<w;i++,dst+=4){
            for(int k=0;k<3;k++)dst[k]=sum[3*i+k]/count;
            dst[3]=255;
        }
    }
    return true;
}
// 微软 SetStretchBltMode、Window/stretch_shrink、stretch_halftone。先缩小来源，
// 再参与光栅运算。只缩不扩，合点不随目标放大重复做。整倍半色调用各通道平均。
static bool shrink_rows(struct dib *d,struct dib_bits *bits,struct stretch_span x,struct stretch_span y,
                        size_t w,size_t h,unsigned mode,bool dib,size_t first,const struct dib *out){
    if(bits && bits->photo.image)return photo_rows(&bits->photo,x,y,w,h,mode,first,out);
    unsigned char *dst=out->data.mutableBytes;
    if(!dst)return false;
    Bytes src=d->data.bytes;
    for(size_t j=first;j<first+out->h;j++){
        struct stretch_group rows=stretch_group(j,y.from,h,mode,dib,y.flip);
        for(size_t i=0;i<w;i++,dst+=4){
            struct stretch_group cols=stretch_group(i,x.from,w,mode,dib,x.flip);
            uint64_t start=mode==1?255:0,sum[3]={start,start,start};
            for(size_t row=rows.start;row<rows.end;row++){
                size_t sy=y.src+row;
                Bytes line=bits?bits->src+bits->stride*(d->bottom?d->h-1-sy:sy):src+4*d->w*sy;
                for(size_t col=cols.start;col<cols.end;col++){
                    unsigned char pixel[4];
                    size_t sx=x.src+col;
                    if(bits && !dib_pixel(bits,line,sx,pixel))return false;
                    Bytes p=bits?pixel:line+4*sx;
                    for(int k=0;k<3;k++){
                        if(mode==1)sum[k]&=p[k];
                        else if(mode==4)sum[k]+=p[k];
                        else sum[k]|=p[k];
                    }
                }
            }
            size_t count=mode==4?(rows.end-rows.start)*(cols.end-cols.start):1;
            for(int k=0;k<3;k++)dst[k]=sum[k]/count;
            dst[3]=255;
        }
    }
    return true;
}
// 沿用普通位块运算的黑白转换和取整。
static void bitmap_gray(unsigned char *v){
    v[0]=v[1]=v[2]=.299*v[0]+.587*v[1]+.114*v[2];
}
// 微软 AlphaBlend、TransparentBlt 和 Window/be_alpha_stretch、be_transparent_down。
// 与 base_nt::stretch::Axis 的 middle 一样按全图中点取样，半色调也不合点。
// BLENDFUNCTION、Window/be_alpha_pixel：AC_SRC_ALPHA 的颜色已预乘，整图透明度
// 要再乘到四个通道。存进缓存，后面的光栅操作重画前文时不依赖当时的绘图状态。
static bool blend_rows(struct dib *d,const struct dib_bits *bits,struct stretch_span x,struct stretch_span y,
                       size_t h,size_t first,const struct dib *out,bool key,unsigned op){
    unsigned char *dst=out->data.mutableBytes;
    if(!dst)return false;
    unsigned alpha=(op>>16)&255;
    for(size_t j=first;j<first+out->h;j++){
        size_t sy=y.src+(2*j+1)*y.from/(2*h);
        Bytes line=bits->src+bits->stride*(d->bottom?d->h-1-sy:sy);
        for(size_t i=0;i<out->w;i++,dst+=4){
            size_t sx=x.src+(2*i+1)*x.from/(2*out->w);
            if(!dib_pixel(bits,line,sx,dst))return false;
            if(key){
                // Window/be_transparent：按原色比较，忽略最高字节，最后才转灰。
                if((op&0xffffff)==(dst[0]|dst[1]<<8|dst[2]<<16))memset(dst,0,4);
            }else{
                if(dst[0]>dst[3] || dst[1]>dst[3] || dst[2]>dst[3])return false;
                for(int k=0;k<4;k++)dst[k]=(dst[k]*alpha+127)/255;
            }
        }
    }
    return true;
}
// Window/dibdraw_tile_*。图案以纸面为准，剪区可能让同一行分成几段，
// 缩小来源和分带都不能移动图案原点。小图和按行解的大图共用。
struct pattern_pixels {
    struct brush_grid grid;
    NSData *image;
    Bytes data;
    size_t width,height,rows;
    const int64_t *edge;
};
static bool pattern_pixels(struct quartz *q,struct style *s,struct dib *pat,CGRect area,
                           struct pattern_pixels *pixels){
    if(!pat->data)return true;
    CGPathRef path=q->CGPathCreateWithRect(area,&q->map);
    if(!path)return false;
    bool ok=brush_grid(q,s,pat,path,false,&pixels->grid);
    q->CGPathRelease(path);
    if(!ok)return false;
    // 保留行分界直到本次运算结束，分带时内层有独立的释放池。
    pixels->image=pat->data;pixels->data=pixels->image.bytes;
    pixels->width=pat->w;pixels->height=pat->h;
    pixels->edge=pixels->grid.ends.bytes;pixels->rows=pixels->grid.ends.length/sizeof(int64_t);
    return true;
}
static void pattern_color(const struct pattern_pixels *p,unsigned brush,int64_t x,int64_t y,unsigned char color[4]){
    if(!p->data){rgb(color,brush);return;}
    size_t row=y-p->grid.top;
    int64_t origin=row<p->rows && x<p->edge[row]?p->grid.wrapped:p->grid.x;
    int64_t a=(x-origin)%(int64_t)p->width,b=(y-p->grid.y)%(int64_t)p->height;
    memcpy(color,p->data+4*((b<0?b+p->height:b)*p->width+(a<0?a+p->width:a)),4);
}
// Window/stretch_wide、stretch_tall、stretch_up_modes、be_alpha_stretch。按目标格的
// 中点取样，恰在分界上取后一点。翻转已在缩行时做过。两轴各不超过 65536。
static size_t zoom_pick(size_t i,size_t from,size_t to){
    return (2*i+1)*from/(2*to);
}
// 微软 StretchBlt、Ternary Raster Operations 和 Window/stretch_rop。先按整幅
// 目标的格子缩小，放大重复的行只合一次。非整倍放大的复制和透明图层也在这里
// 展开到设备点，以免阅读端插值、裁剪或切带改变取样位置。
static bool mapped_bitmap(struct quartz *q,CGContextRef c,struct style *s,struct dib *d,struct dib_bits *bits,
                          struct stretch_span x,struct stretch_span y,size_t w,size_t h,CGRect target,
                          unsigned type,unsigned op,struct dib *pat){
    bool blend=type==114 || type==116;
    unsigned code=(op>>16)&255;
    bool rop=!blend && code!=0xcc;
    CGRect box=tile_box(q,c,target);
    if(q->CGRectIsEmpty(box))return true;
    if(q->stop)return false;
    // 本地限制。先补足来源较大的差额，再扣可见外框（光栅运算由 read_paper 逐带扣），
    // 不另存一张来源。前文的重画和图案分界图仍各扣各的。
    size_t area=box.size.width*box.size.height;
    if(d->w*d->h>area)q->pixels+=d->w*d->h-area;
    size_t rows=band_rows(q,box);
    if(!rows)return false;
    CGRect logical=CGRectMake(x.dst,y.dst,x.to,y.to);
    struct pattern_pixels pattern={0};
    if(!pattern_pixels(q,s,pat,logical,&pattern))return false;
    struct dib line={.w=w,.h=1,.data=buffer(w*4)};
    if(!line.data)return false;
    __block size_t last=SIZE_MAX;
    size_t dw=target.size.width,dh=target.size.height;
    RasterOp draw=^bool(CGContextRef b,unsigned char *dst,CGRect band){
        double x0=band.origin.x-target.origin.x,y0=band.origin.y-target.origin.y;
        if(x0<0 || y0<0 || x0+band.size.width>dw || y0+band.size.height>dh)return false;
        size_t left=x0,top=y0,cols=band.size.width,count=band.size.height;
        for(size_t j=0;j<count;j++){
            size_t at=zoom_pick(top+j,h,dh);
            if(at!=last){
                if(blend){
                    if(!blend_rows(d,bits,x,y,h,at,&line,type==116,op))return false;
                }else if(!shrink_rows(d,bits,x,y,w,h,s->stretch,type==81,at,&line))return false;
                last=at;
            }
            Bytes src=line.data.bytes;
            for(size_t i=0;i<cols;i++,dst+=4){
                Bytes p=src+4*zoom_pick(left+i,w,dw);
                if(!rop){
                    memcpy(dst,p,4);
                    if(!s->color)bitmap_gray(dst);
                    continue;
                }
                unsigned char color[4];
                pattern_color(&pattern,s->brush,band.origin.x+i,band.origin.y+j,color);
                for(int k=0;k<3;k++)dst[k]=combine(code,color[k],p[k],dst[k]);
                if(!s->color)bitmap_gray(dst);
                dst[3]=255;
            }
        }
        return true;
    };
    if(rop)return raster_bands(q,c,s,box,rows,draw);
    // 复制和透明贴图无需读取纸面。band_rows 已核可见面积，缓存仍保留透明度。
    q->pixels+=area;
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    for(size_t j=0;j<box.size.height;j+=rows)@autoreleasepool {
        size_t count=MIN(rows,box.size.height-j),cols=box.size.width;
        CGRect band=CGRectMake(box.origin.x,box.origin.y+j,cols,count);
        struct dib out={.w=cols,.h=count,.data=buffer(4*cols*count)};
        if(!out.data || !draw(NULL,out.data.mutableBytes,band) || !cache_tile(q,c,band,image(q,&out)))return false;
    }
    return true;
}
// 微软 BitBlt、StretchBlt、StretchDIBits 和 Window/stretch_*。整幅来源超过
// 单块上限时，按目标行切带。合点仍按全图编号，避免在接缝上重新取整。
// Apple Quartz 2D「Transforms」：先撤逻辑映射，缓存和后续读回都用设备格。
static bool large_bitmap(struct quartz *q,CGContextRef c,struct style *s,struct dib *d,struct dib_bits *bits,
                       struct stretch_span x,struct stretch_span y,unsigned type,unsigned op,struct dib *pat){
    bool dib=type==81,blend=type==114 || type==116;
    if(x.from<=0 || y.from<=0 || x.from>65536 || y.from>65536)return false;
    // Window/be_alpha_bad、be_alpha_24、be_transparent。透明贴图要求来源整块在图内。
    if(type==114 && ((op&65535) || op>>24>1 || (bits->alpha && d->depth!=32)))return false;
    if(type==76 || blend){
        if(x.src<0 || y.src<0 || x.src+x.from>d->w || y.src+y.from>d->h)return false;
    }else if(!stretch_cut(&x,d->w,false) || !stretch_cut(&y,d->h,dib))return true;
    CGAffineTransform m=q->map;
    double dw=m.a*x.to,dh=m.d*y.to,left=m.a*x.dst+m.tx,top=m.d*y.dst+m.ty;
    if(m.b || m.c || dw<1 || dh<1 || dw>65536 || dh>65536 || trunc(dw)!=dw || trunc(dh)!=dh ||
       trunc(left)!=left || trunc(top)!=top || fabs(left)>1e9 || fabs(top)>1e9)return false;
    // 非整倍半色调缩小及 BitBlt 来源变换待真机。
    if(type==76 && (dw!=x.from || dh!=y.from))return false;
    size_t w=MIN(dw,x.from),h=MIN(dh,y.from);
    if(!blend && s->stretch==4 && (x.from%w || y.from%h))return false;
    // 来源或剪区全在图外时没有缓存，后续反色仍会走到这里。先求交再扣额度。
    bool mapped=(size_t)dw%w || (size_t)dh%h || (!blend && ((op>>16)&255)!=0xcc);
    CGRect target=CGRectMake(left,top,dw,dh);
    if(bits->rle){
        // [MS-EMF] EMR_STRETCHDIBITS。先按整图裁源，再从选区左上角取样。
        // 保留整图宽高供下面两条路径扣额度。选区每点只存一个索引，颜色仍从原表取。
        if(mapped && q->CGRectIsEmpty(tile_box(q,c,target)))return true;
        if(q->stop || q->pixels+d->w*d->h>64000000)return false;
        struct rle_crop crop={x.src,y.src,x.from,y.from,bits->colors};
        d->data=buffer(crop.w*crop.h);
        if(!d->data || !keainie_dib_rle(bits->src,bits->rle,d->data.mutableBytes,d->data.length,
                                      d->w,d->h,bits->depth==4,&crop))
            return false;
        bits->src=d->data.bytes;bits->stride=crop.w;bits->indices=true;
        d->bottom=false;x.src=y.src=0;
    }
    if(mapped)return mapped_bitmap(q,c,s,d,bits,x,y,w,h,target,type,op,pat);
    if(q->stop || (q->pixels+=d->w*d->h)>64000000)return false;
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(m));
    size_t rows=4000000/w;
    for(size_t j=0;j<h;j+=rows)@autoreleasepool {
        size_t count=MIN(rows,h-j);
        struct dib band={.w=w,.h=count,.data=buffer(4*w*count)};
        if(blend){
            if(!blend_rows(d,bits,x,y,h,j,&band,type==116,op))return false;
        }else if(!shrink_rows(d,bits,x,y,w,h,s->stretch,dib,j,&band))return false;
        if(!s->color){
            unsigned char *v=band.data.mutableBytes;
            for(size_t k=0;k<w*count;k++,v+=4)bitmap_gray(v);
        }
        CGRect box=CGRectMake(left,top+j*(dh/h),dw,count*(dh/h));
        if(!cache_tile(q,c,box,image(q,&band)))return false;
    }
    return true;
}
// [MS-EMF] SRCCOPY。保持原先不按 PNG 的透明度与纸面混合的处理。
static void scan_color(struct dib *d,bool color){
    if(color && d->depth)return;
    unsigned char *v=d->data.mutableBytes;
    for(size_t k=0;k<d->w*d->h;k++,v+=4){
        if(!color)bitmap_gray(v);
        v[3]=255;
    }
}
// 微软 SetDIBitsToDevice、Window/sc_draw_* 的 todevice：只有起点随 DC 变换。
// 与宿主 set_dibits_to_device 一样，来源纵坐标从下边量，行号按存储方向数。
// 每带按整图坐标和请求相交，再按设备点放回。裁图不改当前路径或剪区。
static bool draw_scans(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n){
    int64_t x=i(r+32),y=i(r+36),w=i(r+40),h=i(r+44);
    if(x<0 || y<0 || w<=0 || h<=0)return false;
    CGPoint at=q->CGPointApplyAffineTransform(point(r+24),q->map);
    int64_t dx=device_coordinate(at.x),dy=device_coordinate(at.y);
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    size_t offset=0,lines=u(r+72),start=u(r+68);
    struct dib_bits source={0};
    do @autoreleasepool {
        struct dib d={0};
        size_t full;
        if(!decode_band(q,r,n,48,76,false,false,s->palette,&d,offset,&full,&source))return false;
        if(x+w>d.w || y+h>full)return false;
        if(source.photo.image){
            // 微软 SetDIBitsToDevice。整张压缩图只打开一次，直接画所要的行列。
            size_t rows=4000000/w;
            for(size_t j=0;j<h;j+=rows)@autoreleasepool {
                size_t count=MIN(rows,h-j);
                struct dib band={.w=w,.h=count,.data=buffer(4*w*count)};
                if(!photo_crop(&source.photo,x,full-y-h+j,w,count,band.data))return false;
                scan_color(&band,s->color);
                if(!cache_tile(q,c,CGRectMake(dx,dy+(int64_t)j,w,count),image(q,&band)))return false;
            }
            return true;
        }
        int64_t first=(d.bottom?full-start-lines:start)+offset,last=first+d.h;
        int64_t request=(int64_t)full-y-h,top=MAX(first,request),bottom=MIN(last,request+h);
        offset+=d.h;
        if(top>=bottom)continue;
        scan_color(&d,s->color);
        CGImageRef img=image(q,&d);
        if(!img)return false;
        // Apple CGImageCreateWithImageInRect 的原点在左上。
        if(x || w!=d.w || top!=first || bottom!=last){
            CGImageRef part=q->CGImageCreateWithImageInRect(img,CGRectMake(x,top-first,w,bottom-top));
            q->CGImageRelease(img);
            if(!part)return false;
            img=part;
        }
        CGRect box=CGRectMake(dx,dy+top-request,w,bottom-top);
        if(!q->stop && d.w*full>32000000){
            if(!cache_tile(q,c,box,img))return false;
        }else{
            place(q,c,box,img,false);
            q->CGImageRelease(img);
        }
    }while(offset<lines);
    return true;
}
// [MS-WMF] DeviceIndependentBitmap。来源和掩码各从自己的左上角取样。
// 小图已经展开，大图借用本条记录的行。两边都在进带前核过完整选区。
struct sample_plane {
    const struct dib_bits *bits;
    Bytes pixels;
    size_t width,height,x,y;
    bool bottom;
};
static struct sample_plane sample_plane(struct dib *d,const struct dib_bits *bits,size_t x,size_t y){
    return (struct sample_plane){bits,d->data.bytes,d->w,d->h,x,y,d->bottom};
}
static bool sample_pixel(const struct sample_plane *p,size_t x,size_t y,unsigned char color[4]){
    x+=p->x;y+=p->y;
    if(p->bits->src){
        size_t row=p->bottom?p->height-1-y:y;
        return dib_pixel(p->bits,p->bits->src+row*p->bits->stride,x,color);
    }
    if(p->pixels)memcpy(color,p->pixels+4*(y*p->width+x),4);
    return true;
}
// 微软 MaskBlt、PlgBlt、Window/be_maskblt、be_plgblt、dibdraw_mask_*。
// 只接一格对一格的平移、直角转向和镜像。按纸面切带，从设备格反推两幅图的
// 同一个相对位置。掩码 1 用前景，0 用背景，平行四边形的背景保留纸面。
static bool large_mask(struct quartz *q,CGContextRef c,struct style *s,CGRect area,CGAffineTransform map,
                       struct sample_plane src,struct sample_plane mask,unsigned fore,unsigned back,struct dib *pat){
    double a=map.a,b=map.b,u=map.c,v=map.d;
    if(!((fabs(a)==1 && !b && !u && fabs(v)==1) || (!a && fabs(b)==1 && fabs(u)==1 && !v)) ||
       trunc(map.tx)!=map.tx || trunc(map.ty)!=map.ty || fabs(map.tx)>1e9 || fabs(map.ty)>1e9)return false;
    size_t w=area.size.width,h=area.size.height;
    CGRect target=q->CGRectApplyAffineTransform(CGRectMake(0,0,w,h),map);
    CGRect box=tile_box(q,c,target);
    if(q->CGRectIsEmpty(box))return true;
    if(q->stop)return false;
    // 两个输入和读底同步走，按三者中最大的面积扣本地额度。纸面已在 read_paper 扣。
    size_t input=MAX(src.width*src.height,mask.width*mask.height),visible=box.size.width*box.size.height;
    if(input>visible)q->pixels+=input-visible;
    size_t rows=band_rows(q,box);
    struct pattern_pixels pattern={0};
    if(!rows || !pattern_pixels(q,s,pat,area,&pattern))return false;
    return raster_bands(q,c,s,box,rows,^bool(CGContextRef unused,unsigned char *dst,CGRect band){
        double x0=band.origin.x-target.origin.x,y0=band.origin.y-target.origin.y;
        if(x0<0 || y0<0 || x0+band.size.width>target.size.width || y0+band.size.height>target.size.height)return false;
        size_t left=x0,top=y0,cols=band.size.width,count=band.size.height;
        for(size_t j=0;j<count;j++)for(size_t i=0;i<cols;i++,dst+=4){
            size_t x=a?left+i:top+j,y=a?top+j:left+i;
            if(a<0 || b<0)x=w-1-x;
            if(u<0 || v<0)y=h-1-y;
            unsigned char bit[4]={255},pixel[4]={0},color[4];
            if(!sample_pixel(&mask,x,y,bit) || !sample_pixel(&src,x,y,pixel))return false;
            unsigned code=bit[0]?fore:back;
            if(code==0xaa)continue;
            pattern_color(&pattern,s->brush,band.origin.x+i,band.origin.y+j,color);
            for(int k=0;k<3;k++)dst[k]=combine(code,color[k],pixel[k],dst[k]);
            if(!s->color)bitmap_gray(dst);
            dst[3]=255;
        }
        return true;
    });
}

static bool bitmap(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n){
    unsigned t=u(r);
    bool dib=t==81,plg=t==79,alpha=t==114,transparent=t==116;
    size_t floor=t==80?76:t==81?80:t==76?100:t==78?128:plg?140:108;
    if(n<floor)return false;
    if(t==80)return draw_scans(q,c,s,r,n);
    unsigned op=dib?u(r+68):plg?0xcc0020:u(r+40);
    unsigned fore=alpha||transparent?0xcc:(op>>16)&255,back=t==78?op>>24:fore;
    CGPoint at=point(r+24),size=point(r+(t==81?72:32));
    CGPoint src=point(r+(dib?32:plg?48:44)),extent=t==76||t==78?size:point(r+(dib?40:plg?56:100));
    if(plg)size=extent;
    if(!size.x||!size.y)return false;
    bool stretch=t==77 || t==81;
    struct stretch_span ax=stretch_span(src.x,extent.x,at.x,size.x),ay=stretch_span(src.y,extent.y,at.y,size.y);
    if(stretch){
        at=CGPointMake(ax.dst,ay.dst);size=CGPointMake(ax.to,ay.to);
    }
    CGRect area=CGRectMake(at.x,at.y,size.x,size.y);
    size_t k=dib?48:plg?96:84;
    struct dib d={0},mask={0},pat={0};
    struct dib_bits large={0},largeMask={0};
    bool masked=(plg||t==78) && (u(r+k+32)||u(r+k+40));
    if(masked){
        if(!decode_band(q,r,n,k+28,floor,false,true,nil,&mask,0,NULL,&largeMask))return false;
    }else back=fore;
    bool needSrc=((fore^(fore>>2))|(back^(back>>2)))&51;
    bool needDst=((fore^(fore>>1))|(back^(back>>1)))&85;
    bool needPat=((fore^(fore>>4))|(back^(back>>4)))&15;
    if(fore==0xaa && back==0xaa)return true;
    if(needPat && s->pattern){
        // 真机 Window/sh_hatch 的 tpat、tnull、trgn：位块运算用背景色填阴影线
        // 的空隙。只改这一次，后面的形状、区域仍按 DC 的背景模式画。
        struct style opaque=*s;
        opaque.bk=2;
        // 微软 PatBlt 的 PATCOPY 只用画刷。直接铺到剪区，整张纸不必读回。
        // 路径录制期间不能拿走当前路径，仍走下方的位块运算。
        if(t==76 && fore==0xf0 && !s->path && size.x>0 && size.y>0){
            q->CGContextAddRect(c,area);
            return pattern(q,c,&opaque);
        }
        if(!brush(q,&opaque,&pat))return false;
    }
    if(!needSrc && !needDst && !masked && !pat.data){
        unsigned color=0;
        for(int j=0;j<3;j++)color|=(unsigned)combine(fore,s->brush>>(8*j),0,0)<<(8*j);
        ink(q,c,color,false,s->color);
        q->CGContextFillRect(c,area);
        return true;
    }
    if(needSrc){
        if(!decode_band(q,r,n,k,floor,alpha && (op>>24)&1,false,s->palette,&d,0,NULL,&large))return false;
        if((large.src || large.photo.image) && t!=78 && !plg){
            // [MS-EMF] XformSrc。只接来源 DC 没有变换的大图。
            if(!stretch && (size.x<0 || size.y<0 || extent.x<0 || extent.y<0))return false;
            if(!dib && (real(r+52)!=1 || real(r+56) || real(r+60) || real(r+64)!=1 ||
                        real(r+68) || real(r+72)))return false;
            return large_bitmap(q,c,s,&d,&large,ax,ay,t,op,&pat);
        }
    }
    int64_t x=src.x,y=src.y;
    bool flipX=false,flipY=false;
    if(stretch && needSrc){
        // 本地上限仍按原来源检查，不因只看得见一角而放宽。
        if(!ax.from || !ay.from || ax.from>65536 || ay.from>65536 || ax.from*ay.from>32000000)return false;
        if(!stretch_cut(&ax,d.w,false) || !stretch_cut(&ay,d.h,dib))return true;
        at=CGPointMake(ax.dst,ay.dst);size=CGPointMake(ax.to,ay.to);
        area=CGRectMake(at.x,at.y,size.x,size.y);
        x=ax.src;y=ay.src;extent=CGPointMake(ax.from,ay.from);
        flipX=ax.flip;flipY=ay.flip;
        // 只在轴对齐且正好落在设备格上时预合点。斜放、非整数半色调仍交原贴图路径。
        CGAffineTransform m=q->map;
        double dw=m.a*size.x,dh=m.d*size.y,left=m.a*at.x+m.tx,top=m.d*at.y+m.ty;
        if(!m.b && !m.c && dw>0 && dh>0 && trunc(dw)==dw && trunc(dh)==dh &&
           trunc(left)==left && trunc(top)==top){
            size_t cols=MIN(dw,ax.from),rows=MIN(dh,ay.from);
            if((cols<ax.from || rows<ay.from) && (s->stretch!=4 || (!(ax.from%cols) && !(ay.from%rows)))){
                struct dib reduced={.w=cols,.h=rows,.data=buffer(4*cols*rows)};
                if(!shrink_rows(&d,NULL,ax,ay,cols,rows,s->stretch,dib,0,&reduced))return false;
                d=reduced;
                x=y=0;extent=CGPointMake(cols,rows);flipX=flipY=false;
            }
        }
    }
    // [MS-EMF] 来源宽高有符号。此处只接正向取样，不能先把负浮点数转成 size_t。
    if(extent.x<=0 || extent.y<=0 || extent.x>65536 || extent.y>65536)return false;
    size_t w=extent.x,h=extent.y;
    // 微软 MaskBlt 和 Window/be_maskblt 的 small：掩码须覆盖整个取样范围。
    if(needSrc && (x<0 || y<0 || x+w>d.w || y+h>d.h))return false;
    int64_t mx=0,my=0;
    if(masked){
        mx=i(r+k+16);my=i(r+k+20);
        if(mx<0 || my<0 || mx+w>mask.w || my+h>mask.h)return false;
    }
    CGAffineTransform placement={1,0,0,1,at.x,at.y};
    if(plg){
        CGPoint b=point(r+32),e=point(r+40);
        placement=(CGAffineTransform){(b.x-at.x)/w,(b.y-at.y)/w,(e.x-at.x)/h,(e.y-at.y)/h,at.x,at.y};
        double det=placement.a*placement.d-placement.b*placement.c;
        if(!isfinite(det) || !det)return false;
    }
    if(large.src || largeMask.src){
        // [MS-EMF] XformSrc 在两种记录中的位置不同。只接单位来源变换。
        if(needSrc && (real(r+k-32)!=1 || real(r+k-28) || real(r+k-24) || real(r+k-20)!=1 ||
                       real(r+k-16) || real(r+k-12)))return false;
        return large_mask(q,c,s,area,q->CGAffineTransformConcat(placement,q->map),
                          sample_plane(&d,&large,needSrc?x:0,needSrc?y:0),
                          sample_plane(&mask,&largeMask,mx,my),fore,plg?0xaa:back,&pat);
    }
    // 微软 PatBlt：DSTINVERT、PATINVERT 等没有来源图，目标面积不受单块来源上限约束。
    if((needSrc || masked) && w*h>32000000)return false;
    if(alpha && ((op&65535) || op>>24>1))return false;
    if(plg){
        q->CGContextConcatCTM(c,placement);area.origin=CGPointMake(0,0);
    }
    // [MS-EMF] MaskBlt 的两张真值表按掩码选。PlgBlt 的零位保留底图。
    struct pattern_pixels pattern={0};
    if(!pattern_pixels(q,s,&pat,area,&pattern))return false;
    Bytes source=d.data.bytes,maskBits=mask.data.bytes;
    size_t stride=d.w,mw=mask.w;
    void (^pixel)(unsigned char *,size_t,size_t,int64_t,int64_t)=
    ^(unsigned char *dst,size_t sx,size_t sy,int64_t px,int64_t py){
        if(flipX)sx=w-1-sx;
        if(flipY)sy=h-1-sy;
        Bytes p=source?source+4*((y+sy)*stride+x+sx):NULL;
        bool front=!maskBits || maskBits[4*((my+sy)*mw+mx+sx)];
        if((!front && plg) || (transparent && p && (op&0xffffff)==(p[0]|p[1]<<8|p[2]<<16))){
            memset(dst,0,4);return;
        }
        unsigned char color[4];
        pattern_color(&pattern,s->brush,px,py,color);
        for(int j=0;j<3;j++)dst[j]=combine(front?fore:back,color[j],p?p[j]:0,dst[j]);
        if(!s->color)bitmap_gray(dst);
        dst[3]=alpha && p?p[3]:255;
    };
    if(needDst || pat.data){
        CGRect box=tile_box(q,c,q->CGRectApplyAffineTransform(area,q->map));
        return raster(q,c,s,box,^bool(CGContextRef b,unsigned char *dst,CGRect band){
            size_t width=band.size.width,height=band.size.height;
            CGAffineTransform inv=q->CGAffineTransformInvert(q->CGContextGetCTM(b));
            for(size_t row=0;row<height;row++)for(size_t col=0;col<width;col++,dst+=4){
                CGPoint pt=q->CGPointApplyAffineTransform(CGPointMake(col+.5,height-row-.5),inv);
                double a=(pt.x-at.x)/size.x,z=(pt.y-at.y)/size.y;
                if(a>=0 && a<1 && z>=0 && z<1)pixel(dst,a*w,z*h,band.origin.x+col,band.origin.y+row);
            }
            return true;
        });
    }
    struct dib out={.w=w,.h=h,.data=buffer(4*w*h)};
    unsigned char *dst=out.data.mutableBytes;
    if(!dst)return false;
    for(size_t row=0;row<h;row++)for(size_t col=0;col<w;col++,dst+=4)pixel(dst,col,row,0,0);
    CGImageRef img=image(q,&out);
    if(!img)return false;
    if(alpha)q->CGContextSetAlpha(c,((op>>16)&255)/255.);
    place(q,c,area,img,false);
    q->CGImageRelease(img);
    return true;
}
// 微软 ExtFloodFill、SetMetaRgn。先把两层剪区画到单通道图上，再按底色
// 标出能走的点。等落色时才裁会从孔洞穿到另一侧。每带只保留这一个字节。
static bool flood_band(struct quartz *q,struct style *s,CGRect box,unsigned target,bool surface,
                       unsigned char *open){
    size_t w=box.size.width,h=box.size.height;
    if(s->meta || s->clip){
        CGPathRef layers[]={(__bridge CGPathRef)s->meta,(__bridge CGPathRef)s->clip,NULL};
        if(!coverage(q,open,box,layers,false))return false;
    }else memset(open,1,w*h);
    return read_paper(q,s,box,^bool(CGContextRef b,unsigned char *p,CGRect band){
        for(size_t k=0;k<w*h;k++,p+=4){
            unsigned color=p[0]|p[1]<<8|p[2]<<16;
            open[k]=open[k] && ((color==target)==surface);
        }
        return true;
    });
}

// Window/be_flood 和 base_nt::blend::flood：只走上下左右。0 是墙，1 是未到的点，
// 其余记来路。走到头沿来路退回，不递归，也不用另开一张整页的队列表。
static void flood_mark(unsigned char *map,size_t w,size_t h,size_t at){
    enum { fresh=1, start, left, right, up, down };
    map[at]=start;
    for(;;){
        size_t x=at%w;
        if(x+1<w && map[at+1]==fresh)map[++at]=left;
        else if(x && map[at-1]==fresh)map[--at]=right;
        else if(at+w<w*h && map[at+w]==fresh)map[at+=w]=up;
        else if(at>=w && map[at-w]==fresh)map[at-=w]=down;
        else switch(map[at]){
            case left:at--;break;
            case right:at++;break;
            case up:at-=w;break;
            case down:at+=w;break;
            default:return;
        }
    }
}

// Window/be_flood、dibdraw_tile_*、be_hatch_*。只贴到过的点，保留原来的矢量底图。
// 和 Surface::brush 一样，每行每段从左端算横向起点，纵向按纸面连续取模。
static bool flood_paint(struct quartz *q,CGContextRef c,struct style *s,struct dib *pat,CGRect box,Bytes map){
    // 填小孔也可能需要查整张纸。缩到到过的点的外框，再分配彩色图。
    size_t stride=box.size.width,rows=box.size.height,left=stride,right=0,top=rows,bottom=0;
    for(size_t y=0;y<rows;y++){
        Bytes line=map+y*stride;
        size_t x=0,end=stride;
        while(x<end && line[x]<=1)x++;
        if(x==end)continue;
        while(line[end-1]<=1)end--;
        left=MIN(left,x);right=MAX(right,end);
        top=MIN(top,y);bottom=y+1;
    }
    if(!right)return true;
    size_t w=right-left,h=bottom-top;
    map+=top*stride+left;
    box=CGRectMake(box.origin.x+left,box.origin.y+top,w,h);
    struct dib d={.w=w,.h=h,.data=buffer(w*h*4)};
    if(!d.data)return false;
    unsigned char *out=d.data.mutableBytes;
    Bytes pattern=pat->data.bytes;
    int64_t ox=(int64_t)box.origin.x-(int64_t)s->origin.x,oy=(int64_t)box.origin.y-(int64_t)s->origin.y;
    for(size_t y=0;y<h;y++,out+=w*4){
        Bytes line=map+y*stride;
        int64_t row=oy+(int64_t)y;
        if(pattern){
            row%=(int64_t)pat->h;
            if(row<0)row+=(int64_t)pat->h;
        }
        size_t col=0;
        for(size_t x=0;x<w;x++)if(line[x]>1){
            if(pattern){
                if(!x || line[x-1]<=1)col=(uint32_t)(ox+(int64_t)x)%pat->w;
                memcpy(out+4*x,pattern+4*(row*pat->w+col),4);
                if(++col==pat->w)col=0;
            }else rgb(out+4*x,s->brush);
        }
    }
    if(!s->color)gray_picture(&d);
    return cache_tile(q,c,box,image(q,&d));
}

// 微软 [MS-EMF] EMR_EXTFLOODFILL、ExtFloodFill。600 DPI 的 Letter 纸超过单图上限。
// 按带重放，整页找连通区，再按带落色。只有末行相通的两块也能涂到。
static bool flood(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n){
    if(n<24 || u(r+20)>1 || s->brush==UINT32_MAX || s->rop!=13)return false;
    unsigned target=logical_color(s,u(r+16));
    bool surface=u(r+20)==1;
    CGPoint pt=q->CGPointApplyAffineTransform(point(r+8),q->map);
    int64_t x=device_coordinate(pt.x),y=device_coordinate(pt.y);
    // 真 Windows print.c --fresh 的 Flood：白纸没换过裁剪，实色直接涂满可打印区。
    if(q->blank && !s->pattern){
        if(x<0 || y<0 || x>=q->bounds.size.width || y>=q->bounds.size.height)return false;
        if((target==0xffffff)==surface){
            ink(q,c,s->brush,false,s->color);
            q->CGContextFillRect(c,q->CGContextGetClipBoundingBox(c));
        }
        return true;
    }
    // 重放时有墨的带已由 records 贴过。没有缓存说明原先一笔也没落。
    if(q->stop)return true;
    CGRect box=tile_box(q,c,q->bounds);
    if(q->CGRectIsEmpty(box))return true;
    size_t rows=band_rows(q,box);
    if(!rows)return false;
    size_t w=box.size.width,h=box.size.height;
    x-=(int64_t)box.origin.x;y-=(int64_t)box.origin.y;
    if(x<0 || y<0 || x>=(int64_t)w || y>=(int64_t)h)return false;
    __attribute__((objc_precise_lifetime)) NSMutableData *mask=buffer(w*h);
    unsigned char *map=mask.mutableBytes;
    if(!map)return false;
    for(size_t j=0;j<h;j+=rows)@autoreleasepool {
        CGRect band=CGRectMake(box.origin.x,box.origin.y+j,w,MIN(rows,h-j));
        if(!flood_band(q,s,band,target,surface,map+j*w))return false;
    }
    size_t seed=y*w+x;
    if(!map[seed])return true;
    flood_mark(map,w,h,seed);
    struct dib pat={0};
    if(s->pattern && !brush(q,s,&pat))return false;
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    for(size_t j=0;j<h;j+=rows)@autoreleasepool {
        CGRect band=CGRectMake(box.origin.x,box.origin.y+j,w,MIN(rows,h-j));
        if(!flood_paint(q,c,s,&pat,band,map+j*w))return false;
    }
    return true;
}
