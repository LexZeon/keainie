// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMFSPOOL]、[MS-EMF]。输入是程序能改的字节，不能当成本机结构或指针。
// Apple Quartz 2D Programming Guide「PDF Document Creation」、Core Text Programming Guide。
// 每个作业一份上下文，不链接框架。只有画到纸上才查这些入口。
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <objc/runtime.h>
#include <stdlib.h>
#include <dlfcn.h>
#include <math.h>

#define QUARTZ(X) \
    X(CGPathCreateCopyByUnioningPath) X(CGPathCreateCopyByIntersectingPath) \
    X(CGPathCreateCopyBySubtractingPath) X(CGPathCreateCopyBySymmetricDifferenceOfPath) \
    X(CGPathApplyWithBlock) X(CGPathCreateCopyByFlattening) X(CGPathCreateCopyByNormalizing) \
    X(CGPathCreateCopyByTransformingPath) X(CGPathIsEmpty) X(CGPathIsRect) \
    X(CGContextFillEllipseInRect) X(CGPathCreateMutable) X(CGPathAddRect) \
    X(CGPathCreateWithRect) X(CGPathCreateWithRoundedRect) X(CGPathRelease) X(CGPathGetPathBoundingBox) \
    X(CGPathMoveToPoint) X(CGPathAddLineToPoint) X(CGPathAddCurveToPoint) X(CGPathAddRelativeArc) X(CGPathCloseSubpath) \
    X(CGContextAddPath) X(CGContextCopyPath) X(CGContextIsPathEmpty) X(CGContextReplacePathWithStrokedPath) \
    X(CGContextSetLineCap) X(CGContextSetLineJoin) X(CGContextSetMiterLimit) X(CGContextAddArc) \
    X(CGContextGetCTM) X(CGContextGetClipBoundingBox) X(CGContextDrawTiledImage) X(CGContextSetInterpolationQuality) \
    X(CGBitmapContextCreate) X(CGBitmapContextCreateImage) X(CGImageGetWidth) X(CGImageGetHeight) \
    X(CGImageCreateWithJPEGDataProvider) X(CGImageCreateWithPNGDataProvider) \
    X(CGRectApplyAffineTransform) X(CGRectIntersection) X(CGRectIntegral) X(CGRectIsEmpty) \
    X(CGPointApplyAffineTransform) X(CGContextSetShouldAntialias) \
    X(CGDataConsumerCreateWithCFData) X(CGDataConsumerRelease) X(CGPDFContextCreate) \
    X(CGPDFContextClose) X(CGContextBeginPage) X(CGContextEndPage) X(CGContextRelease) \
    X(CGContextSaveGState) X(CGContextRestoreGState) X(CGContextScaleCTM) X(CGContextTranslateCTM) \
    X(CGContextRotateCTM) X(CGContextConcatCTM) X(CGContextBeginPath) X(CGContextClosePath) \
    X(CGContextMoveToPoint) X(CGContextAddLineToPoint) X(CGContextAddCurveToPoint) X(CGContextDrawPath) \
    X(CGContextAddRect) X(CGContextAddEllipseInRect) X(CGContextClip) X(CGContextEOClip) \
    X(CGContextClipToRect) X(CGContextResetClip) X(CGContextSetLineWidth) X(CGContextSetLineDash) \
    X(CGContextSetRGBFillColor) X(CGContextSetRGBStrokeColor) X(CGContextFillRect) \
    X(CGContextSetTextMatrix) X(CGContextSetTextPosition) X(CGContextDrawLinearGradient) \
    X(CGColorSpaceCreateDeviceRGB) X(CGColorSpaceRelease) X(CGGradientCreateWithColorComponents) \
    X(CGGradientRelease) X(CGContextDrawImage) X(CGDataProviderCreateWithCFData) X(CGDataProviderRelease) \
    X(CGImageCreate) X(CGImageCreateWithImageInRect) X(CGImageRelease) X(CGContextSetAlpha) X(CGAffineTransformConcat) X(CGAffineTransformInvert)
#define TEXT(X) X(CTFontCreateWithName) X(CTLineCreateWithAttributedString) X(CTLineDraw) \
    X(CTFontGetGlyphCount) X(CTFontGetGlyphsForCharacters) X(CTFontGetAdvancesForGlyphs) \
    X(CTFontCreatePathForGlyph) X(CTFontGetBoundingRectsForGlyphs) X(CTLineGetGlyphRuns) \
    X(CTRunGetAttributes) X(CTRunGetGlyphCount) X(CTRunGetGlyphs) X(CTRunGetPositions) \
    X(CTFontGetAscent) X(CTFontGetDescent) X(CTFontGetLeading) X(CTLineGetTrailingWhitespaceWidth) \
    X(CTTypesetterCreateWithAttributedString) X(CTTypesetterSuggestLineBreak) X(CTTypesetterSuggestClusterBreak) X(CTTypesetterCreateLine) \
    X(CTLineGetOffsetForStringIndex) X(CTLineGetTypographicBounds) X(CTFontCreateCopyWithSymbolicTraits) X(CTFontDrawGlyphs) X(CFRelease)
struct tile {
    const unsigned char *record;
    CGRect box;
    CGImageRef image;
    struct tile *next;
};
struct quartz {
    const unsigned char *start, *stop, *current;
    CGRect bounds;
    CGSize resolution;
    int dpi;
    CGAffineTransform map;
    struct tile *tiles;
    size_t pixels,placements,mesh_work,dash_work,thin_work,outline_work;
    bool failed, blank;
    CGPathRef pending;
#define ENTRY(f) __typeof__(&f) f;
    QUARTZ(ENTRY)
    TEXT(ENTRY)
    CFStringRef font, foreground;
    CGColorSpaceRef rgb;
};
static bool load(struct quartz *q, void *cg, void *ct) {
#define LOOKUP(f) if (!(q->f = dlsym(cg,#f))) return false;
    QUARTZ(LOOKUP)
#define TYPE(f) if (!(q->f = dlsym(ct,#f))) return false;
    TEXT(TYPE)
    CFStringRef *font = dlsym(ct,"kCTFontAttributeName");
    CFStringRef *foreground = dlsym(ct,"kCTForegroundColorFromContextAttributeName");
    if (!font || !foreground) return false;
    q->font = *font; q->foreground = *foreground;
    q->rgb = q->CGColorSpaceCreateDeviceRGB();
    return q->rgb != NULL;
}

// [MS-EMF] 的记录可以紧接在奇数个 UTF-16 字符后面，不能假设 4 字节对齐。
typedef const unsigned char *Bytes;
static uint32_t u(Bytes p) { uint32_t v; memcpy(&v,p,4); return v; }
static int32_t i(Bytes p) { return (int32_t)u(p); }
static uint16_t word(Bytes p) { uint16_t v; memcpy(&v,p,2); return v; }
static double real(Bytes p) { float v; memcpy(&v,p,4); return v; }
static CGPoint point(Bytes p) { return CGPointMake(i(p),i(p+4)); }
static CGRect rect(Bytes p) {
    CGPoint a = point(p), b = point(p+8);
    return CGRectMake(a.x,a.y,b.x-a.x,b.y-a.y);
}
static bool fits(size_t n, size_t off, size_t count, size_t width) {
    return off <= n && count <= (n-off)/width;
}
// Window/dc_world、dc_map_4：同 base_nt::xform::round，先取到 1/16，再取设备整数。
static int64_t device_coordinate(double v){
    double pixel=floor(floor(v*16+.5)/16+.5);
    return MAX(INT32_MIN,MIN(INT32_MAX,pixel));
}
struct style {
    uint32_t pen, brush, text, background, align, bk, fill, dash;
    double width;
    Bytes font, pattern, extended;
    uint64_t phase;
    CGPoint origin;
    // 微软 SaveDC、RestoreDC：两层裁剪都随 DC 保存。ARC 只保留当前和栈上的路径，
    // 连续平移复杂区域时不用把每份副本都留到页尾。
    id clip,meta;
    NSMutableData *palette;
    int extra, breaks;
    unsigned direction, penStyle, rop, mode, stretch;
    double miter;
    CGPoint at, window, viewport, extent, scale;
    CGAffineTransform world;
    bool color, path, lift, system_font;
};
#include "pdf-palette.inc"
static const CGAffineTransform identity = {1,0,0,1,0,0};
static void ink(struct quartz *q, CGContextRef c, uint32_t v, bool pen, bool color) {
    double r=(v&255)/255., g=((v>>8)&255)/255., b=((v>>16)&255)/255.;
    if (!color) r=g=b=.299*r+.587*g+.114*b;
    if (pen) q->CGContextSetRGBStrokeColor(c,r,g,b,1);
    else q->CGContextSetRGBFillColor(c,r,g,b,1);
}
static void paint(struct quartz *,CGContextRef,struct style *,bool,bool);
#include "pdf-dash.inc"
static bool pattern(struct quartz *, CGContextRef, struct style *);
static bool raster_pen(struct quartz *, CGContextRef, struct style *, bool, bool);
static void paint(struct quartz *q, CGContextRef c, struct style *s, bool fill, bool line) {
    if (s->path) return;
    line &= s->pen != UINT32_MAX;
    fill &= s->brush != UINT32_MAX;
    if (!line && !fill) {q->CGContextBeginPath(c); return;}
    if(s->rop==11){q->CGContextBeginPath(c);return;}
    // 微软 SetROP2 的 BLACK、NOTCOPYPEN、WHITE 与底图无关，保留为 PDF 路径。
    if(s->rop==1 || s->rop==16 || (s->rop==4 && !s->pattern)){
        struct style solid=*s;
        solid.rop=13;solid.pattern=NULL;
        solid.pen=s->rop==4?s->pen^0xffffff:s->rop==16?0xffffff:0;
        solid.background=s->rop==4?s->background^0xffffff:s->rop==16?0xffffff:0;
        solid.brush=s->rop==4?s->brush^0xffffff:s->rop==16?0xffffff:0;
        paint(q,c,&solid,fill,line);
        return;
    }
    if (s->rop!=13) {
        if(!raster_pen(q,c,s,fill,line))q->failed=true;
        return;
    }
    if(line){
        struct beat b=pen_beat(s);
        if(b.count && !(s->penStyle&0x10000)){
            if(!thin_path(q,c,s,b,fill))q->failed=true;
            return;
        }
        if(b.count){
            CGPathRef path=q->CGContextCopyPath(c);
            if(path && !in_sight(q,c,path,s->width*s->miter+1))b.count=0;
            if(path)q->CGPathRelease(path);
        }
        if(!stroke_settings(q,c,s,b)){q->failed=true;return;}
        ink(q,c,s->pen,true,s->color);
    }
    if(fill && s->pattern){
        CGPathRef path=line?q->CGContextCopyPath(c):NULL;
        q->CGContextSaveGState(c);
        if(!pattern(q,c,s))q->failed=true;
        q->CGContextRestoreGState(c);
        if(!path){if(line)q->failed=true;return;}
        q->CGContextAddPath(c,path);q->CGPathRelease(path);
        fill=false;
    }
    if (fill) ink(q,c,s->brush,false,s->color);
    q->CGContextDrawPath(c,!fill?kCGPathStroke:line?(s->fill==1?kCGPathEOFillStroke:kCGPathFillStroke):
                         (s->fill==1?kCGPathEOFill:kCGPathFill));
}

// Apple Core Text Programming Guide。普通 EMF 和 EMF+ 共用选字、字体回退和画刷颜色。
static CTFontRef pdf_font(struct quartz *q,NSString *family,double height,unsigned traits){
    CTFontRef font=q->CTFontCreateWithName((__bridge CFStringRef)family,height,NULL);
    if(!font)return NULL;
    if (traits) {
        CTFontRef styled=q->CTFontCreateCopyWithSymbolicTraits(font,0,NULL,traits,traits);
        if(styled){q->CFRelease(font); font=styled;}
    }
    return font;
}
static NSAttributedString *pdf_run(struct quartz *q,NSString *str,CTFontRef font){
    NSMutableDictionary *attrs=[(Class)objc_getClass("NSMutableDictionary") dictionary];
    attrs[(__bridge NSString *)q->font]=(__bridge id)font;
    attrs[(__bridge NSString *)q->foreground]=[(Class)objc_getClass("NSNumber") numberWithBool:YES];
    return [[(Class)objc_getClass("NSAttributedString") alloc] initWithString:str attributes:attrs];
}

// 微软 BeginPath 和 Window/path_text_glyph、path_text_o。只把轮廓接到正在记录的
// 路径，颜色、填充规则和笔留给消费路径的那条记录。Apple CTFontCreatePathForGlyph
// 的矩阵只放字形原点，字号已在字体里，基线方向、映射和翻转由当前 CTM 负责。
static bool text_outline(struct quartz *q,CGContextRef c,CTFontRef font,CGGlyph glyph,CGPoint at){
    if(!(fabs(at.x)<=1e9 && fabs(at.y)<=1e9))return false;
    CGAffineTransform t={1,0,0,1,at.x,at.y};
    CGPathRef path=q->CTFontCreatePathForGlyph(font,glyph,&t);
    if(!path){
        // Window/path_text_empty、path_left_space_back：空格有推进量，没有轮廓。
        // 若确有墨迹却取不到路径，就不交缺字页。
        CGRect bounds=q->CTFontGetBoundingRectsForGlyphs(font,kCTFontOrientationHorizontal,&glyph,NULL,1);
        return q->CGRectIsEmpty(bounds);
    }
    // 一条很短的记录也能重复展开复杂字形。本地限制每页展开的元素数，含局部重放。
    q->CGPathApplyWithBlock(path,^(const CGPathElement *e){q->outline_work++;});
    bool ok=q->outline_work<=1000000;
    if(ok)q->CGContextAddPath(c,path);
    q->CGPathRelease(path);
    return ok;
}

// Apple Core Text Programming Guide。按排完的 CTRun 取实际字体、字形和位置，
// 保留替代字体、组合符和连字。用小块取数组，不依赖 Core Text 的内部存储。
static bool text_line(struct quartz *q,CGContextRef c,CTLineRef line,CGPoint at,bool path){
    if(!path){
        q->CGContextSetTextPosition(c,at.x,at.y);
        q->CTLineDraw(line,c);
        return true;
    }
    CGGlyph ids[128];
    CGPoint points[128];
    for(id item in (__bridge NSArray *)q->CTLineGetGlyphRuns(line)){
        CTRunRef run=(__bridge CTRunRef)item;
        NSDictionary *attrs=(__bridge NSDictionary *)q->CTRunGetAttributes(run);
        CTFontRef font=(__bridge CTFontRef)attrs[(__bridge NSString *)q->font];
        if(!font)return false;
        CFIndex count=q->CTRunGetGlyphCount(run);
        for(CFIndex j=0;j<count;){
            CFIndex n=MIN(128,count-j);
            q->CTRunGetGlyphs(run,CFRangeMake(j,n),ids);
            q->CTRunGetPositions(run,CFRangeMake(j,n),points);
            for(CFIndex k=0;k<n;k++){
                CGPoint origin=CGPointMake(at.x+points[k].x,at.y+points[k].y);
                if(!text_outline(q,c,font,ids[k],origin))return false;
            }
            j+=n;
        }
    }
    return true;
}

// Window/path_text_opaque、path_text_lined、path_left_both_backs。字格和装饰线
// 各自走一圈，和字一起参与奇偶填充。字形坐标向上，矩形从纸面左上角向右走。
static void text_rect(struct quartz *q,CGContextRef c,bool path,CGRect box){
    if(!path){q->CGContextFillRect(c,box);return;}
    if(box.size.width<=0)return;
    double x=box.origin.x,y=box.origin.y,w=box.size.width;
    q->CGContextMoveToPoint(c,x,y+box.size.height);
    q->CGContextAddLineToPoint(c,x+w,y+box.size.height);
    q->CGContextAddLineToPoint(c,x+w,y);
    q->CGContextAddLineToPoint(c,x,y);
    q->CGContextClosePath(c);
}

// 微软 SetTextAlign、SetBkMode 和 Window/text_out_align、text_extra。参考点对着
// 字格，字形号与原文用同一条基线。普通 DC 居中时奇数宽多出的半格放在左侧，
// 旋转和缩放时保留小数（tn_place_*）。Quartz 的字形坐标向上为正。
static CGPoint text_cell(struct quartz *q,CGContextRef c,const struct style *s,double angle,
                         double width,double ascent,double descent){
    double x=0,y=(s->align&24)==24?0:(s->align&8)?descent:-ascent;
    if((s->align&6)==6){
        x=-width/2;
        if(!angle && q->map.a==1 && !q->map.b && !q->map.c && q->map.d==1 &&
           width>0 && trunc(width)==width)x=floor(x);
    }else if(s->align&2)x=-width;
    if(s->bk==2){
        ink(q,c,s->background,false,s->color);
        text_rect(q,c,s->path,CGRectMake(x,y-descent,width,ascent+descent));
    }
    ink(q,c,s->text,false,s->color);
    return CGPointMake(x,y);
}

// 微软 LOGFONTW。两种输入沿用同一套打印线宽和位置。Window/text_out_align、
// tn_place_* 的 right_cp 和 @：右对齐往回走，沿基线移动的距离包含最后一字。
static void text_finish(struct quartz *q,CGContextRef c,struct style *s,CGPoint at,double width,
                        double height,double angle,bool glyphs,bool skip){
    if(!skip && s->font && s->font[21])text_rect(q,c,s->path,CGRectMake(at.x,at.y-height*.1,width,height*.05));
    if(!skip && s->font && s->font[22])text_rect(q,c,s->path,CGRectMake(at.x,at.y+height*.3,width,height*.05));
    if(s->align&1){
        // 居中又更新位置的组合待 printglyph 真机答卷，保留各自原有的收笔方式。
        if(glyphs && (s->align&6)==6)return;
        if((s->align&6)==2)width=-width;
        s->at.x+=width*cos(angle);s->at.y-=width*sin(angle);
    }
}

// 微软 ExtTextOutW、[MS-EMF] EmrText 和真机 gdipic_*_glyph_*。输入已经是所选
// 字体的字形号，不再塑形，也不能按空格字符分配额外字距。无表时按 Apple
// CTFontGetAdvancesForGlyphs 取每个字形的水平推进量，分批取，避免再存一整份宽度表。
static bool text_glyphs(struct quartz *q,CGContextRef c,struct style *s,CTFontRef font,
                        Bytes src,size_t count,Bytes dx,unsigned step,double height,double angle,bool skip){
    CGPoint *points=calloc(count,sizeof(*points));
    CGGlyph *glyphs=calloc(count,sizeof(*glyphs));
    bool ok=false;
    if(!points || !glyphs)goto done;
    // Apple CTFontGetGlyphCount。替代字体若没有这个编号，不交缺字的页。
    CFIndex limit=q->CTFontGetGlyphCount(font);
    for(size_t j=0;j<count;j++){
        glyphs[j]=word(src+2*j);
        if(glyphs[j]>=limit)goto done;
    }
    CGSize advances[256];
    double width=0,y=0;
    for(size_t j=0;j<count;j++){
        points[j]=CGPointMake(width,y);
        if(dx){
            width+=i(dx+step*j);
            if(step==8 && j+1<count)y-=i(dx+step*j+4);
        }else{
            if(j%256==0)q->CTFontGetAdvancesForGlyphs(font,kCTFontOrientationHorizontal,
                                                     glyphs+j,advances,MIN(count-j,256));
            width+=advances[j%256].width;
        }
        // 本地限制。多个有符号位移相加也不能把过大的坐标交给 Quartz。
        if(!(fabs(width)<=1e9 && fabs(y)<=1e9))goto done;
    }
    CGPoint at={0};
    if(!skip){
        at=text_cell(q,c,s,angle,width,q->CTFontGetAscent(font),q->CTFontGetDescent(font));
        for(size_t j=0;j<count;j++){
            points[j].x+=at.x;points[j].y+=at.y;
            if(s->path && !text_outline(q,c,font,glyphs[j],points[j]))goto done;
        }
        if(!s->path)q->CTFontDrawGlyphs(font,glyphs,points,count,c);
    }
    text_finish(q,c,s,at,width,height,angle,true,skip);
    ok=true;
done:
    free(points);free(glyphs);
    return ok;
}

// EMR_EXTTEXTOUTW 的文本仍是 Unicode。按 LOGFONT 的十分之一度转基线，翻回 Quartz 的字形坐标。
// CTLine 保留文字和字体回退，ETO_GLYPH_INDEX 本来就没有字符，按字形和推进量画。
static bool text_run(struct quartz *q, CGContextRef c, struct style *s, Bytes r, size_t n,
                     Bytes origin, size_t count, size_t off, unsigned flags, Bytes box, size_t dx, bool narrow) {
    unsigned step=flags&0x2000?8:4;
    if(count>1000000 || !fits(n,off,count,narrow?1:2) || (dx && !fits(n,dx,count,step)))return false;
    if((flags&6) && !box)return false;
    if(narrow && (flags&16))return false;
    if(narrow && u(r)!=108 && s->font && s->font[23]>1)return false;
    // Window/path_text_opaque_rect、path_text_fill、path_left_text_*。空串只涂底。
    // 路径中带裁剪框的非空串既不画也不入路径，不能让 Quartz 的裁剪吃掉已有路径。
    // Window/path_text_raster、path_left_raster_back：显式选入的 SYSTEM_FONT 无轮廓。
    bool skip=s->path && ((flags&4) || s->system_font);
    if(s->path && count){
        s->lift=true;
        if((flags&2) && !skip)q->CGContextAddRect(c,rect(box));
    }else if(flags&2){
        ink(q,c,s->background,false,s->color);
        q->CGContextFillRect(c,rect(box));
    }
    if(!count)return true;
    if(!s->path && (flags&4))q->CGContextClipToRect(c,rect(box));
    Bytes lf=s->font;
    double height=lf?fabs((double)i(lf)):16, angle=lf?i(lf+8)*M_PI/1800.:0;
    if (!height) height=16;
    if (height>100000) return false;
    unsigned length=0;
    if (lf) while(length<32 && word(lf+28+2*length)) length++;
    Class string=objc_getClass("NSString");
    NSString *family=length?[string stringWithCharacters:(const unichar *)(lf+28) length:length]:
                            [string stringWithUTF8String:"Helvetica"];
    unsigned traits=lf?((i(lf+16)>=600?kCTFontBoldTrait:0)|(lf[20]?kCTFontItalicTrait:0)):0;
    CTFontRef font=pdf_font(q,family,height,traits);
    if(!font)return false;
    CGPoint pos=s->align&1?s->at:point(origin);
    q->CGContextTranslateCTM(c,pos.x,pos.y);
    q->CGContextRotateCTM(c,-angle);
    q->CGContextScaleCTM(c,1,-1);
    q->CGContextSetTextMatrix(c,identity);
    bool ok=false;
    if (flags&16) {
        ok=text_glyphs(q,c,s,font,r+off,count,dx?r+dx:NULL,step,height,angle,skip);
    } else {
        // [MS-EMF] SmallChars 只存 UTF-16 的低字节。A 版用西欧代码页，其他字符集不能误读。
        NSString *str=narrow?[[string alloc] initWithBytes:r+off length:count
            encoding:u(r)==108?NSISOLatin1StringEncoding:NSWindowsCP1252StringEncoding]:
            [[string alloc] initWithBytes:r+off length:2*count encoding:NSUTF16LittleEndianStringEncoding];
        if(!str || str.length!=count){q->CFRelease(font);return false;}
        NSAttributedString *run=pdf_run(q,str,font);
        CTLineRef line=q->CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)run);
        if(line){
            CGFloat ascent=0,descent=0;
            double width=q->CTLineGetTypographicBounds(line,&ascent,&descent,NULL);
            // 微软 ExtTextOut 的 lpDx 是相邻字起点之差，ETO_PDY 再给纵向距离。
            double extra=s->breaks>0?(double)s->extra/s->breaks:0;
            if(dx)width=0;
            for(size_t j=0;j<count;j++){
                if(dx)width+=i(r+dx+step*j);
                if([str characterAtIndex:j]==' ')width+=extra;
            }
            if(s->path && !(fabs(width)<=1e9)){q->CFRelease(line);q->CFRelease(font);return false;}
            CGPoint at=skip?(CGPoint){0}:text_cell(q,c,s,angle,width,ascent,descent);
            ok=true;
            if(!skip && !dx && !extra)ok=text_line(q,c,line,at,s->path);
            else if(!skip){
                double px=at.x,py=at.y;
                for(size_t j=0;j<count;){
                    NSRange group=[str rangeOfComposedCharacterSequenceAtIndex:j];
                    size_t end=NSMaxRange(group);
                    if(group.location!=j || end<=j || end>count){q->failed=true;break;}
                    @autoreleasepool {
                        NSAttributedString *part=[run attributedSubstringFromRange:group];
                        CTLineRef piece=q->CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)part);
                        if(!piece){q->failed=true;break;}
                        ok=text_line(q,c,piece,CGPointMake(px,py),s->path);
                        q->CFRelease(piece);
                        if(!ok)break;
                    }
                    if(!dx)px+=q->CTLineGetOffsetForStringIndex(line,end,NULL)-q->CTLineGetOffsetForStringIndex(line,j,NULL);
                    for(;j<end;j++){
                        if(dx)px+=i(r+dx+step*j);
                        if(dx && step==8)py-=i(r+dx+step*j+4);
                        if([str characterAtIndex:j]==' ')px+=extra;
                    }
                }
            }
            if(ok)text_finish(q,c,s,at,width,height,angle,false,skip);
            q->CFRelease(line);
        }
    }
    q->CFRelease(font);
    return ok;
}

// [MS-EMF] EmrText 的偏移相对整条记录，每个字符串的裁剪和原点独立。
static bool text(struct quartz *q, CGContextRef c, struct style *s, Bytes r, size_t n){
    unsigned t=u(r);
    if(t==108){
        if(n<36)return false;
        unsigned flags=u(r+20);
        if(!(flags&0x100) && n<52)return false;
        bool box=!(flags&0x100);
        return text_run(q,c,s,r,n,r+8,u(r+16),box?52:36,flags,box?r+36:NULL,0,flags&0x200);
    }
    bool poly=t==96||t==97;
    if(n<(poly?40:76))return false;
    size_t count=poly?u(r+36):1,base=poly?40:36;
    if(!fits(n,base,count,40))return false;
    size_t floor=base+40*count,total=0;
    for(size_t j=0;j<count;j++){
        Bytes e=r+base+j*40;
        size_t chars=u(e+8),off=u(e+12),dx=u(e+36);
        if((chars && off<floor) || (dx && dx<floor) || (total+=chars)>1000000)return false;
        q->CGContextSaveGState(c);
        bool ok=text_run(q,c,s,r,n,e,chars,off,u(e+16),e+20,dx,t==83||t==96);
        q->CGContextRestoreGState(c);
        if(!ok)return false;
    }
    return true;
}

#include "pdf-bitmap.inc"
#include "pdf-triangle.inc"

// EMR_GRADIENTFILL：TRIVERTEX 的颜色是 16 位。矩形交给 Quartz 的轴向渐变。
static bool gradient(struct quartz *q, CGContextRef c, struct style *s, Bytes r, size_t n) {
    if(n<36) return false;
    size_t vertices=u(r+24), shapes=u(r+28), mode=u(r+32);
    if(mode>2 || !fits(n,36,vertices,16) || !fits(n,36+16*vertices,shapes,mode==2?12:8))return false;
    if(mode==2)return mesh_gradient(q,c,r+36,vertices,shapes,s->color);
    for(size_t j=0;j<shapes;j++){
        Bytes a=r+36+vertices*16+j*8;
        if(u(a)>=vertices || u(a+4)>=vertices)return false;
        Bytes v[]={r+36+16*u(a),r+36+16*u(a+4)};
        CGFloat colors[8];
        for(int k=0;k<2;k++){
            CGFloat *p=colors+4*k;
            for(int l=0;l<3;l++)p[l]=word(v[k]+8+2*l)/65535.;
            if(!s->color)p[0]=p[1]=p[2]=.299*p[0]+.587*p[1]+.114*p[2];
            p[3]=1;
        }
        CGPoint start=point(v[0]), end=point(v[1]);
        CGGradientRef g=q->CGGradientCreateWithColorComponents(q->rgb,colors,NULL,2);
        if(!g)return false;
        q->CGContextSaveGState(c);
        q->CGContextClipToRect(c,CGRectMake(start.x,start.y,end.x-start.x,end.y-start.y));
        if(mode)end.x=start.x; else end.y=start.y;
        q->CGContextDrawLinearGradient(c,g,start,end,0);
        q->CGContextRestoreGState(c);
        q->CGGradientRelease(g);
    }
    return true;
}

// [MS-EMF] Object Records。只存本页记录的地址，选中后保留属性，删号不改变已经选的对象。
static bool select_object(struct style *s, Bytes *objects, uint32_t id) {
    if(id&0x80000000) {
        unsigned stock=id&0x7fffffff;
        const unsigned gray[]={0xffffff,0xc0c0c0,0x808080,0x404040,0,UINT32_MAX};
        if(stock<=5){s->brush=gray[stock];s->pattern=NULL;}
        else if(stock<=8 || stock==19){
            s->pen=stock==6?0xffffff:stock==8?UINT32_MAX:0;
            s->width=1;s->dash=s->penStyle=0;s->extended=NULL;
        }
        else if(stock<=17){s->font=NULL;s->system_font=stock==13;}
        else if(stock==18){s->brush=0xffffff;s->pattern=NULL;}
        else return false;
        return true;
    }
    if(id>=65536 || !objects[id])return false;
    Bytes obj=objects[id];
    switch(u(obj)){
    case 82:s->font=obj+12;s->system_font=false;break;
    case 93:case 94:s->brush=0;s->pattern=obj;break;
    case 39:
        if(u(obj+12)>2)return false;
        s->brush=u(obj+12)==1?UINT32_MAX:object_color(u(obj+16));
        s->pattern=u(obj+12)==2?obj:NULL;
        break;
    case 38: case 95:{
        Bytes p=obj+(u(obj)==38?12:28);
        s->extended=u(obj)==95?obj:NULL;
        s->penStyle=u(p);s->dash=u(p)&15;
        if(!s->extended && s->dash==7)return false;
        s->width=fmax(1,fabs((double)i(p+4)));
        s->pen=s->dash==5?UINT32_MAX:object_color(u(p+12));
        break;
    }
    default:return false;
    }
    return true;
}

static CGPoint vertex(Bytes p,size_t step){
    return step==8?point(p):CGPointMake((int16_t)word(p),(int16_t)word(p+2));
}
static bool polygon(struct quartz *q, CGContextRef c, struct style *s, Bytes r,size_t n){
    if(n<28)return false;
    size_t step=u(r)>=85?4:8, type=step==4?u(r)-83:u(r);
    bool multi=type>=7,curve=type==2||type==5,closed=type==3||type==8;
    size_t count=multi?u(r+24):1,off=multi?32+4*count:28;
    if(off>n || (multi && !fits(n,off,u(r+28),step)))return false;
    size_t first=off;
    for(size_t j=0;j<count;j++){
        size_t num=u(r+(multi?32+4*j:24));
        if(!num||!fits(n,off,num,step))return false;
        CGPoint a=s->at;
        if(type!=5 && type!=6){a=vertex(r+off,step);off+=step;num--;}
        q->CGContextMoveToPoint(c,a.x,a.y);
        if(curve&&num%3)return false;
        while(num){
            a=vertex(r+off,step); off+=step; num--;
            if(curve){
                CGPoint b=vertex(r+off,step),d=vertex(r+off+step,step);
                q->CGContextAddCurveToPoint(c,a.x,a.y,b.x,b.y,d.x,d.y);
                a=d;off+=step*2;num-=2;
            }else q->CGContextAddLineToPoint(c,a.x,a.y);
        }
        if(type==5||type==6)s->at=a;
        if(closed)q->CGContextClosePath(c);
    }
    if(multi && (off-first)/step!=u(r+28))return false;
    paint(q,c,s,closed,true);
    return true;
}

// [MS-EMF] Arc、Chord、Pie、ArcTo 的起止点指定从中心出发的射线。先在单位圆上求角，
// 再缩到椭圆。AngleArc 则直接给逆时针角度。只有两种带连线的调用更新当前位置。
static bool arc(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n){
    unsigned t=u(r);
    if(n<(t==41?28:40))return false;
    double x,y,rx,ry,start,end;
    bool clockwise=s->direction==2;
    if(t==41){
        x=i(r+8);y=i(r+12);rx=ry=u(r+16);
        double sweep=real(r+24);
        if(!isfinite(sweep) || !isfinite(real(r+20)) || fabs(sweep)>360*1024)return false;
        start=-fmod(real(r+20),360)*M_PI/180;end=start-sweep*M_PI/180;
        clockwise=sweep<0;
    }else{
        CGRect a=rect(r+8);
        rx=a.size.width/2;ry=a.size.height/2;
        if(rx<=0||ry<=0)return false;
        x=a.origin.x+rx;y=a.origin.y+ry;
        start=atan2((i(r+28)-y)/ry,(i(r+24)-x)/rx);
        end=atan2((i(r+36)-y)/ry,(i(r+32)-x)/rx);
        if(clockwise && end<=start)end+=2*M_PI;
        if(!clockwise && end>=start)end-=2*M_PI;
    }
    if(!rx || !ry)return true;
    if(t==55||t==41){
        if(!s->path)q->CGContextMoveToPoint(c,s->at.x,s->at.y);
        s->at=CGPointMake(x+rx*cos(end),y+ry*sin(end));
    }else if(t==47)q->CGContextMoveToPoint(c,x,y);
    else q->CGContextMoveToPoint(c,x+rx*cos(start),y+ry*sin(start));
    q->CGContextSaveGState(c);
    q->CGContextTranslateCTM(c,x,y);q->CGContextScaleCTM(c,rx,ry);
    q->CGContextAddArc(c,0,0,1,start,end,!clockwise);
    q->CGContextRestoreGState(c);
    if(t==46 || t==47)q->CGContextClosePath(c);
    paint(q,c,s,t==46||t==47,true);
    return true;
}

// 微软 PolyDraw：三点一组的贝塞尔曲线只有最后一点能闭合。
static bool poly_draw(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n){
    if(n<28)return false;
    size_t count=u(r+24),step=u(r)==92?4:8;
    if(!fits(n,28,count,step+1))return false;
    Bytes p=r+28,types=p+count*step;
    CGPoint start=s->at;
    if(!s->path)q->CGContextMoveToPoint(c,start.x,start.y);
    for(size_t j=0;j<count;j++,p+=step){
        CGPoint a=vertex(p,step);
        if(types[j]==6){q->CGContextMoveToPoint(c,a.x,a.y);start=a;}
        else if((types[j]&~1)==2)q->CGContextAddLineToPoint(c,a.x,a.y);
        else if(types[j]==4 && count-j>=3 && types[j+1]==4 && (types[j+2]&~1)==4){
            CGPoint b=vertex(p+step,step),d=vertex(p+2*step,step);
            q->CGContextAddCurveToPoint(c,a.x,a.y,b.x,b.y,d.x,d.y);
            j+=2;p+=2*step;a=d;
        }else return false;
        if(types[j]&1){q->CGContextClosePath(c);a=start;}
        s->at=a;
    }
    paint(q,c,s,false,true);
    return true;
}

// [MS-EMF] RegionData 的矩形紧随 32 字节的头。只在校验完个数和长度之后取矩形。
static CGPathRef region(struct quartz *q,Bytes p,size_t n){
    if(n<32 || u(p)!=32 || u(p+4)!=1 || !fits(n,32,u(p+8),16) ||
       u(p+12)!=16ull*u(p+8) || u(p+8)>100000)return NULL;
    CGMutablePathRef path=q->CGPathCreateMutable();
    if(!path)return NULL;
    for(size_t j=0;j<u(p+8);j++)q->CGPathAddRect(path,NULL,rect(p+32+16*j));
    return path;
}
static bool region_draw(struct quartz *q,CGContextRef c,struct style *s,Bytes r,size_t n,Bytes *objects){
    unsigned t=u(r);
    size_t off=t==71?32:t==72?40:28;
    if(n<off || !fits(n,off,u(r+24),1))return false;
    struct style tmp=*s;
    if(t<=72){
        if(!select_object(&tmp,objects,u(r+28)))return false;
        if(tmp.brush!=UINT32_MAX)tmp.brush=logical_color(&tmp,tmp.brush);
    }
    CGPathRef path=region(q,r+off,u(r+24));
    if(!path)return false;
    if(t==72){
        // FrameRgn 向内画。按横纵厚度归一化，先合并相邻矩形，不能在接缝处画线。
        double x=i(r+32),y=i(r+36);
        CGPathRef outline=q->CGPathCreateCopyByNormalizing(path,false);
        if(!outline || x<=0 || y<=0){
            if(outline)q->CGPathRelease(outline);
            q->CGPathRelease(path);return false;
        }
        q->CGContextAddPath(c,path);q->CGContextClip(c);
        q->CGContextSaveGState(c);
        q->CGContextAddPath(c,outline);
        q->CGContextScaleCTM(c,x,y);
        q->CGContextSetLineJoin(c,kCGLineJoinMiter);
        q->CGContextSetLineWidth(c,2);
        q->CGContextReplacePathWithStrokedPath(c);
        q->CGContextRestoreGState(c);
        q->CGPathRelease(outline);
    }else q->CGContextAddPath(c,path);
    q->CGPathRelease(path);
    if(t==73){tmp.rop=6;tmp.brush=0;tmp.pattern=NULL;}
    tmp.fill=2;
    paint(q,c,&tmp,true,false);
    return !q->failed;
}

// 微软 SetMetaRgn、ExtSelectClipRgn 和 Window/clip_meta_more：清空或替换程序裁剪
// 仍要受元区域和纸边限制。Quartz 的 Clip 会吃掉当前路径，不能丢掉 BeginPath 里已画的部分。
static void apply_clip(struct quartz *q,CGContextRef c,struct style *s){
    CGPathRef saved=s->path?q->CGContextCopyPath(c):NULL;
    q->CGContextResetClip(c);
    q->CGContextClipToRect(c,q->bounds);
    q->CGContextBeginPath(c);
    CGPathRef layers[]={(__bridge CGPathRef)s->meta,(__bridge CGPathRef)s->clip};
    for(int j=0;j<2;j++)if(layers[j]){
        // Window/clip_exclude_all：空区域什么都不能画。PDF 上给 Clip 空路径会漏画到整页。
        if(q->CGPathIsEmpty(layers[j])){
            q->CGContextClipToRect(c,CGRectMake(0,0,0,0));
            break;
        }
        q->CGContextAddPath(c,layers[j]);
        q->CGContextClip(c);
    }
    if(saved){q->CGContextAddPath(c,saved);q->CGPathRelease(saved);}
}
// 微软 SelectClipPath、ExtSelectClipRgn，真 Windows Window/clip_ext_fresh_*、
// clip_intersect_beyond：第一次 AND 和 COPY 都保留纸外部分，之后可能平移回来。
static bool clip(struct quartz *q,CGContextRef c,struct style *s,
                 CGPathRef shape,unsigned how,bool evenOdd){
    if(!shape)return false;
    CGPathRef a=(__bridge CGPathRef)s->clip,b=q->CGPathCreateCopyByNormalizing(shape,evenOdd),result=NULL;
    q->CGPathRelease(shape);
    if(!b)return false;
    CGPathRef whole=NULL;
    if(!a && how>=2 && how<=4){
        a=whole=q->CGPathCreateWithRect(q->bounds,NULL);
        if(!a){q->CGPathRelease(b);return false;}
    }
    if(!a && how==1)how=5;
    switch(how){
    case 1:result=q->CGPathCreateCopyByIntersectingPath(a,b,false);break;
    case 5:result=b;b=NULL;break;
    case 2:result=q->CGPathCreateCopyByUnioningPath(a,b,false);break;
    case 3:result=q->CGPathCreateCopyBySymmetricDifferenceOfPath(a,b,false);break;
    case 4:result=q->CGPathCreateCopyBySubtractingPath(a,b,false);break;
    }
    if(whole)q->CGPathRelease(whole);
    if(b)q->CGPathRelease(b);
    if(!result)return false;
    s->clip=(__bridge_transfer id)result;
    apply_clip(q,c,s);
    return true;
}

#include "pdf-plus.inc"

// 画一条记录。GDI 的世界变换在窗口到视口的变换之前，裁剪区域用设备坐标保存。
static bool draw(struct quartz *q, CGContextRef c,struct style *s,Bytes r,size_t n,Bytes *objects){
    unsigned t=u(r);
    // Window/path_text_cp：字形自成子路径。下一笔从当时的当前位置起，
    // 不能连到末字轮廓的起点，也不能提前把它变成设备坐标。
    if(s->lift && (t==27 || t==41 || t==54 || t==55 || t==56 || t==92)){
        if(s->path && t!=27)q->CGContextMoveToPoint(c,s->at.x,s->at.y);
        s->lift=false;
    }
    switch(t){
    case 2:case 3:case 4:case 5:case 6:case 7:case 8:
    case 85:case 86:case 87:case 88:case 89:case 90:case 91:return polygon(q,c,s,r,n);
    case 15:
        if(n<20)return false;
        ink(q,c,logical_color(s,u(r+16)),false,s->color);
        q->CGContextFillRect(c,CGRectMake(i(r+8),i(r+12),1,1));break;
    case 27:
        if(n<16)return false;
        s->at=point(r+8);s->phase=0;
        if(s->path)q->CGContextMoveToPoint(c,s->at.x,s->at.y);
        break;
    case 54:
        if(n<16)return false;
        if(!s->path)q->CGContextMoveToPoint(c,s->at.x,s->at.y);
        q->CGContextAddLineToPoint(c,i(r+8),i(r+12));
        paint(q,c,s,false,true);
        advance_line(q,s,point(r+8));break;
    case 41:case 45:case 46:case 47:case 55:return arc(q,c,s,r,n);
    case 44:{
        if(n<32)return false;
        CGRect box=rect(r+8);
        if(box.size.width<=0 || box.size.height<=0)return false;
        CGPathRef path=q->CGPathCreateWithRoundedRect(box,fmin(fabs(i(r+24)*.5),box.size.width/2),
                                                       fmin(fabs(i(r+28)*.5),box.size.height/2),NULL);
        if(!path)return false;
        q->CGContextAddPath(c,path);q->CGPathRelease(path);
        paint(q,c,s,true,true);break;
    }
    case 53:return flood(q,c,s,r,n);
    case 56:case 92:return poly_draw(q,c,s,r,n);
    case 71:case 72:case 73:case 74:return region_draw(q,c,s,r,n,objects);
    case 42:case 43:
        if(n<24)return false;
        if(t==42)q->CGContextAddEllipseInRect(c,rect(r+8));
        else q->CGContextAddRect(c,rect(r+8));
        paint(q,c,s,true,true);break;
    case 61:if(!s->path)return false;q->CGContextClosePath(c);break;
    case 62:case 63:case 64:case 65:case 66:{
        if(!q->pending || (t<=64 && n<24))return false;
        CGPathRef path=q->pending;q->pending=NULL;
        // Window/path_empty：压平、加宽空路径仍成功，描边消费它但没有墨迹。
        if(q->CGPathIsEmpty(path)){
            if(t>=65)q->pending=path;
            else q->CGPathRelease(path);
            return true;
        }
        if(t==65)q->pending=q->CGPathCreateCopyByFlattening(path,.25);
        else{
            q->CGContextBeginPath(c);
            // 保存的是设备坐标，恢复路径后再按当前笔宽描边。
            q->CGContextSaveGState(c);
            q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
            q->CGContextAddPath(c,path);q->CGContextRestoreGState(c);
            if(t==66){
                // Window/dc_path_widen_4：ExtCreatePen 的化妆笔加宽失败，原路径还在。
                if(s->extended && !(s->penStyle&0x10000)){
                    q->pending=path;q->CGContextBeginPath(c);return true;
                }
                if(!stroke_settings(q,c,s,pen_beat(s))){q->CGPathRelease(path);return false;}
                q->CGContextReplacePathWithStrokedPath(c);
                q->CGContextSaveGState(c);q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
                q->pending=q->CGContextCopyPath(c);
                q->CGContextRestoreGState(c);q->CGContextBeginPath(c);
            }else paint(q,c,s,t!=64,t!=62);
        }
        q->CGPathRelease(path);
        return t<=64 || q->pending;
    }
    case 76:case 77:case 78:case 79:case 80:case 81:case 114:case 116:return bitmap(q,c,s,r,n);
    case 83:case 84:case 96:case 97:case 108:return text(q,c,s,r,n);
    case 118:return gradient(q,c,s,r,n);
    default:return false;
    }
    return true;
}

// Window/dc_map_7：窗口 300×200 配视口 100×-150，实际视口 100×-67。
// 与 base_nt::xform::Page::isotropic 一样，缩短比例较大的一轴，保留它的方向。
static void fit_viewport(struct style *s){
    double x=fabs(s->scale.x/s->extent.x),y=fabs(s->scale.y/s->extent.y);
    if(x>y)s->scale.x=copysign(MAX(1,device_coordinate(y*fabs(s->extent.x))),s->scale.x);
    if(y>x)s->scale.y=copysign(MAX(1,device_coordinate(x*fabs(s->extent.y))),s->scale.y);
}

// 微软 SetMapMode、SetWindowExtEx、SetViewportExtEx 和 Window/dc_map_1～8。
// 固定模式按每英寸的单位数绘制。MM_ISOTROPIC 从低精度公制开始，MM_ANISOTROPIC
// 沿用已有范围。进入可变模式后能单独改一端，初值要和打印 DC 一样按可打印区算。
static bool map_mode(struct style *s,unsigned mode,CGSize resolution,int dpi){
    static const int unit[]={0,1,254,2540,100,1000,1440,254};
    if(!mode || mode>8)return false;
    if(mode==1){
        s->extent=s->scale=CGPointMake(1,1);
    }else if(mode<7){
        s->extent=CGPointMake(unit[mode],unit[mode]);
        s->scale=CGPointMake(dpi,-dpi);
    }else if(mode==7 || (s->mode>1 && s->mode<7)){
        // base_nt::xform::extents、Page::cap(8/10)。设备宽高取整后再换算逻辑单位。
        double per=unit[mode==7?7:s->mode];
        double w=resolution.width,h=resolution.height;
        if(w<1 || h<1 || w>INT32_MAX || h>INT32_MAX || dpi<=0 ||
           w*per/dpi>INT32_MAX || h*per/dpi>INT32_MAX)return false;
        s->scale=CGPointMake(w,-h);
        s->extent=CGPointMake(MAX(1,device_coordinate(w*per/dpi)),MAX(1,device_coordinate(h*per/dpi)));
    }
    if(mode==7)fit_viewport(s);
    s->mode=mode;
    return true;
}

// [MS-EMF] EMR_SCALEVIEWPORTEXTEX、EMR_SCALEWINDOWEXTEX，Window/dc_map_8 的
// 100×2/3 得 66。两数都是有符号 LONG，先宽乘再向零取整。零结果和溢出待真机，先不交页。
static bool scale_axis(double *value,Bytes p){
    int32_t num=i(p),den=i(p+4);
    if(!num || !den)return false;
    int64_t result=(int64_t)*value*num/den;
    if(!result || result<INT32_MIN || result>INT32_MAX)return false;
    *value=result;
    return true;
}
static bool map_extent(struct style *s,unsigned kind,Bytes r,size_t n){
    bool scale=kind==31 || kind==32;
    if(n<(scale?24:16))return false;
    if(s->mode<7)return true;
    CGPoint *extent=kind==9 || kind==32?&s->extent:&s->scale;
    CGPoint next=*extent;
    if(scale){
        if(!scale_axis(&next.x,r+8) || !scale_axis(&next.y,r+16))return false;
    }else{
        next=point(r+8);
        if(!next.x || !next.y)return false;
    }
    *extent=next;
    if(s->mode==7)fit_viewport(s);
    return true;
}

// [MS-EMF] State Records、Transform Records。SaveDC 与 Quartz 的栈一一对应，页间不传画刷和裁剪。
static bool records(struct quartz *q, CGContextRef c, Bytes r, size_t n, bool color, int dpi, CGRect bounds, Bytes *objects){
    struct style s={.width=1,.brush=0xffffff,.background=0xffffff,.bk=2,.fill=1,.color=color,
                    .direction=1,.mode=1,.rop=13,.stretch=1,.miter=10,.world=identity,.scale={1,1},.extent={1,1}};
    struct style stack[128];
    size_t depth=0;
    if(n<88 || u(r)!=1 || u(r+40)!=0x464d4520 || u(r+48)!=n)return false;
    // [MS-EMF] Header 对整份图计数，包含头和 EOF。局部重放可在当前记录前停。
    size_t remaining=u(r+52);
    if(remaining<2 || remaining>n/8)return false;
    q->start=r;q->bounds=bounds;q->dpi=dpi;q->blank=true;
    struct plus_state plus={0};
    struct palettes palettes={0};
    size_t changes=0;
    q->CGContextClipToRect(c,bounds);
    while(n>=8){
        if(r==q->stop){
            // 局部回放停在一对 SaveDC/RestoreDC 之间时，也要还原临时画布的栈。
            while(depth){q->CGContextRestoreGState(c);depth--;}
            return true;
        }
        if(!remaining)return false;
        remaining--;
        q->current=r;
        unsigned t=u(r),v=0;
        size_t len=u(r+4);
        if(len<8 || len>n || len%4)return false;
        if(len>=12)v=u(r+8);
        else if(t!=28 && t!=33 && !(t>=59&&t<=68) && t!=52)return false;
        if((t==26 || t==28 || t==29 || t==30 || t==67 || t==75) && ++changes>=65536)return false;
        // [MS-EMF]：换裁剪后可能有几块互不连通的白地，注释也可能带图。之后都不能整面填色。
        if(t==29 || t==30 || t==67 || t==70 || t==75)q->blank=false;
        switch(t){
        case 1:
            if(r!=q->start || len<88 || (u(r+60) && (u(r+64)<88 || !fits(len,u(r+64),u(r+60),2))))return false;
            break;
        case 13:if(len<16)return false;s.origin=point(r+8);break;
        // [MS-EMF] EMR_SETSTRETCHBLTMODE、Window/stretch_mode。默认 BLACKONWHITE，随 DC 保存。
        case 21:if(v<1 || v>4)return false;s.stretch=v;break;
        case 16:case 52:case 98:break; // Palette/caps：真彩目标 RealizePalette 不改硬件色
        case 48:case 49:case 50:case 51:
            if(!palette_record(&palettes,&s,objects,r,len))return false;
            break;
        case 57:if(v!=1 && v!=2)return false;s.direction=v;break;
        case 58:s.miter=real(r+8);if(!isfinite(s.miter)||s.miter<1||s.miter>100000)return false;break;
        case 70:if(!comment(q,c,r,len,&plus,&s))return false;break;
        case 120:if(len<16)return false;s.extra=i(r+8);s.breaks=i(r+12);break;
        // [MS-EMF] EMR_EOF：调色板不得覆盖头和末尾的 SizeLast。
        case 14:return !remaining && len==n && len>=20 && u(r+len-4)==len && !s.path && !plus.active &&
                       (!v || (u(r+12)>=16 && fits(len-4,u(r+12),v,4)));
        case 9:case 11:case 31:case 32:
            if(!map_extent(&s,t,r,len))return false;
            break;
        case 10:case 12:
            if(len<16)return false;
            if(t==10)s.window=point(r+8);
            else s.viewport=point(r+8);
            break;
        case 17:
            if(!map_mode(&s,v,q->resolution,dpi))return false;
            break;
        case 18:s.bk=v;break;
        case 19:s.fill=v;break;
        case 20:if(v<1||v>16)return false;s.rop=v;break;
        case 22:s.align=v;break;
        case 24:s.text=v;break;
        case 25:s.background=v;break;
        // [MS-EMF] EMR_SETMETARGN、Window/clip_meta：两层取交集后清掉程序裁剪。
        // 实际能画的区域没变，不需要改 Quartz 的裁剪。
        case 28:
            if(s.clip && s.meta){
                CGPathRef both=q->CGPathCreateCopyByIntersectingPath((__bridge CGPathRef)s.meta,
                                                                  (__bridge CGPathRef)s.clip,false);
                if(!both)return false;
                s.meta=(__bridge_transfer id)both;
            }else if(s.clip)s.meta=s.clip;
            s.clip=nil;
            break;
        case 33:
            if(depth>=128)return false;
            stack[depth++]=s;q->CGContextSaveGState(c);break;
        case 34:{
            int64_t level=i(r+8);
            level=level<0?(int64_t)depth+level:level-1;
            if(level<0 || level>=(int64_t)depth)return false;
            while(depth>level){q->CGContextRestoreGState(c);s=stack[--depth];}
            break;
        }
        case 35:case 36:{
            if(len<(t==35?32:36))return false;
            CGAffineTransform m={real(r+8),real(r+12),real(r+16),real(r+20),real(r+24),real(r+28)};
            unsigned mode=t==35?4:u(r+32);
            if(mode==1)s.world=identity;
            else if(mode==4)s.world=m;
            else if(mode==2||mode==3) s.world=mode==2?q->CGAffineTransformConcat(m,s.world):q->CGAffineTransformConcat(s.world,m);
            else return false;
            break;
        }
        case 37:if(!select_object(&s,objects,v))return false;break;
        case 38:case 39:case 40:case 82:case 93:case 94:case 95:
            if(v>=65536 || len<(t==38?28:t==39?24:t==82?104:t==95?52:t==93||t==94?32:12))return false;
            if(t==95 && (!fits(len,52,u(r+48),4) || !pen_table(r)))return false;
            if(t==93 || t==94)@autoreleasepool {
                struct dib d={0};
                if(!decode(q,r,len,16,32,false,t==93,s.palette,&d))return false;
            }
            if(objects[v] && u(objects[v])==49){
                if(t!=40)return false;
                [palettes.tables removeObjectForKey:palette_key(v)];
            }
            objects[v]=t==40?NULL:r;break;
        case 59:case 68:
            if(q->pending){q->CGPathRelease(q->pending);q->pending=NULL;}
            q->CGContextBeginPath(c);s.path=t==59;s.lift=false;break;
        case 60:
            if(!s.path || q->pending)return false;
            // Window/path_text_empty、path_left_empty：空格也能结束一条空路径。
            // Quartz 对没有当前路径的上下文返回 NULL，显式留下可消费的空路径。
            q->pending=q->CGContextIsPathEmpty(c)?q->CGPathCreateMutable():q->CGContextCopyPath(c);
            if(!q->pending)return false;
            q->CGContextBeginPath(c);s.path=false;s.lift=false;break;
        case 67:{
            if(len<12)return false;
            CGPathRef path=q->pending;q->pending=NULL;
            // Window/path_left_empty：没有任何点时 SelectClipPath 失败并消费路径。
            if(path && q->CGPathIsEmpty(path)){q->CGPathRelease(path);break;}
            if(!clip(q,c,&s,path,v,s.fill==1))return false;
            break;
        }
        case 75:{
            if(len<16 || !fits(len,16,v,1) || (!v && u(r+12)!=5))return false;
            if(!v){
                // Window/clip_ext_null_copy：无裁剪和整纸大小的裁剪，平移时不同。
                s.clip=nil;
                apply_clip(q,c,&s);
            }else if(!clip(q,c,&s,region(q,r+16,v),u(r+12),false))return false;
            break;
        }
        default:{
            if(!s.extent.x||!s.extent.y)return false;
            double x=s.scale.x/s.extent.x,y=s.scale.y/s.extent.y;
            CGAffineTransform map={x,0,0,y,s.viewport.x-s.window.x*x,s.viewport.y-s.window.y*y};
            CGAffineTransform m=q->CGAffineTransformConcat(s.world,map);
            if(!isfinite(m.a+m.b+m.c+m.d+m.tx+m.ty)||!isfinite(m.a*m.d-m.b*m.c)||fabs(m.a*m.d-m.b*m.c)<1e-15)return false;
            q->map=m;
            if(fabs(m.a)+fabs(m.b)+fabs(m.c)+fabs(m.d)>1e7 || fabs(m.tx)+fabs(m.ty)>1e12)return false;
            if(t==26){
                // [MS-EMF] EMR_OFFSETCLIPRGN、微软 OffsetClipRgn、Window/clip_offset_none。
                // 逻辑位移只乘线性部分。没有程序裁剪时，元区域和纸边都不挪。
                if(len<16)return false;
                if(s.clip){
                    CGPoint d=point(r+8);
                    CGAffineTransform shift={1,0,0,1,m.a*d.x+m.c*d.y,m.b*d.x+m.d*d.y};
                    CGPathRef moved=q->CGPathCreateCopyByTransformingPath((__bridge CGPathRef)s.clip,&shift);
                    if(!moved)return false;
                    s.clip=(__bridge_transfer id)moved;
                    apply_clip(q,c,&s);
                }
            }else if(t==29||t==30){
                if(len<24 || !clip(q,c,&s,q->CGPathCreateWithRect(rect(r+8),&m),t==29?4:1,false))return false;
            }else{
                if(q->stop){
                    struct tile *tile=q->tiles;
                    while(tile && tile->record!=r)tile=tile->next;
                    if(tile){
                        // 重用已贴的图也得消费路径、移动当前位置，后面的记录还会用。
                        if(t>=62 && t<=64 && q->pending){q->CGPathRelease(q->pending);q->pending=NULL;}
                        if(t==54)advance_line(q,&s,point(r+8));
                        // 同一条位块运算或填色记录的各带互不重叠，重放时不能漏掉首带。
                        for(;tile && tile->record==r;tile=tile->next)
                            place(q,c,tile->box,tile->image,false);
                        q->blank=false;
                        break;
                    }
                }
                q->CGContextSaveGState(c);
                q->CGContextConcatCTM(c,m);
                bool ok;
                // PalUse/brush_*：落笔时才查表。保留原始索引，写回这次绘图挪过的笔尖和虚线节拍。
                @autoreleasepool {
                    struct style current=s;
                    if(s.pen!=UINT32_MAX)current.pen=logical_color(&s,s.pen);
                    if(s.brush!=UINT32_MAX)current.brush=logical_color(&s,s.brush);
                    current.text=logical_color(&s,s.text);
                    current.background=logical_color(&s,s.background);
                    ok=draw(q,c,&current,r,len,objects) && !q->failed;
                    s.at=current.at;s.phase=current.phase;s.lift=current.lift;
                }
                if(t!=27)q->blank=false; // MoveToEx 只挪笔，没落墨
                q->CGContextRestoreGState(c);
                if(!ok){if (getenv("KEAINIE_BASE_VERBOSE")) fprintf(stderr,"底座：打印读不出 EMF 第 %u 种记录\n",t);return false;}
            }
        }}
        r+=len;n-=len;
    }
    return false;
}

// [MS-EMFSPOOL] EMRI_METAFILE_DATA、EMRI_METAFILE_EXT。只在有页尾时重放，漏掉一页或记录截断都不交。
struct page { int size[6], dpi; bool color; };
static bool spool(struct quartz *q, CGContextRef c, Bytes r,size_t n,const struct page *pages,size_t total){
    if(n<16 || u(r)!=0x10000 || u(r+4)<16 || u(r+4)>n)return false;
    size_t off=u(r+4),count=0,bytes=0;
    Bytes page=NULL;
    while(n-off>=8){
        size_t type=u(r+off),len=u(r+off+4);
        off+=8;
        if(len>n-off)return false;
        if(type==12 && !page){page=r+off;bytes=len;}
        else if(type==13 && page && len==8){
            // [MS-EMFSPOOL] 页尾反向偏移从本记录头算到 DATA 记录头，中间可能有 DEVMODE。
            uint64_t distance;
            memcpy(&distance,r+off,sizeof(distance));
            if(count>=total || distance!=off-(size_t)(page-r))return false;
            const int *size=pages[count].size;
            double dpi=pages[count].dpi;
            bool color=pages[count].color;
            Bytes *objects=calloc(65536,sizeof(Bytes));
            if(!objects)return false;
            double pt=72./2540.;
            CGRect box=CGRectMake(0,0,size[0]*pt,size[1]*pt);
            CGRect bounds=CGRectMake(0,0,(size[0]-size[2]-size[4])*dpi/2540.,(size[1]-size[3]-size[5])*dpi/2540.);
            // GetDeviceCaps 的 HORZRES、VERTRES 和 Page::cap：两边分别取整。
            // PDF 的纸面和裁剪仍按原尺寸。局部重放复制同一页的设备范围。
            q->resolution=CGSizeMake(round((size[0]-size[4])*dpi/2540.)-round(size[2]*dpi/2540.),
                                     round((size[1]-size[5])*dpi/2540.)-round(size[3]*dpi/2540.));
            q->CGContextBeginPage(c,&box);
            q->CGContextTranslateCTM(c,size[2]*pt,(size[1]-size[3])*pt);
            q->CGContextScaleCTM(c,72./dpi,-72./dpi);
            q->CGContextClipToRect(c,bounds);
            bool ok=records(q,c,page,bytes,color,dpi,bounds,objects);
            if(q->pending){q->CGPathRelease(q->pending);q->pending=NULL;}
            while(q->tiles){
                struct tile *tile=q->tiles;q->tiles=tile->next;
                q->CGImageRelease(tile->image);free(tile);
            }
            q->pixels=q->placements=q->mesh_work=q->dash_work=q->thin_work=q->outline_work=0;
            q->CGContextEndPage(c);
            free(objects);
            if(!ok)return false;
            count++;page=NULL;
        }else if(type!=3)return false;
        off+=len;
    }
    return count==total && !page && off==n;
}

size_t keainie_pdf(Bytes bytes,size_t n,const struct page *pages,size_t total,unsigned char **out){
    void *cg=dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics",RTLD_LAZY|RTLD_LOCAL);
    void *ct=dlopen("/System/Library/Frameworks/CoreText.framework/CoreText",RTLD_LAZY|RTLD_LOCAL);
    void *ns=dlopen("/System/Library/Frameworks/Foundation.framework/Foundation",RTLD_LAZY|RTLD_LOCAL);
    size_t result=0;
    @autoreleasepool {
        struct quartz q={0};
        if(cg && ct && ns && load(&q,cg,ct)){
            NSMutableData *data=[(Class)objc_getClass("NSMutableData") data];
            CGDataConsumerRef consumer=q.CGDataConsumerCreateWithCFData((__bridge CFMutableDataRef)data);
            CGContextRef context=consumer?q.CGPDFContextCreate(consumer,NULL,NULL):NULL;
            if(context){
                bool ok=spool(&q,context,bytes,n,pages,total);
                q.CGPDFContextClose(context);
                q.CGContextRelease(context);
                if(ok && data.length && (*out=malloc(data.length))){
                    result=data.length;
                    memcpy(*out,data.bytes,result);
                }
            }
            if(consumer)q.CGDataConsumerRelease(consumer);
            q.CGColorSpaceRelease(q.rgb);
        }
    }
    if(ns)dlclose(ns);
    if(ct)dlclose(ct);
    if(cg)dlclose(cg);
    return result;
}
