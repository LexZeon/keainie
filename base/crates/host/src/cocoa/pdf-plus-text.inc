// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMFPLUS] EmfPlusFont、EmfPlusStringFormat、EmfPlusStringFormatData。
// 家族名长度按 UTF-16 码元算，不含四字节对齐的尾巴。格式的两张表按项数核全，
// 字符范围只供量字。只接横排标签，未支持的排版不交付缺字的页。
static bool plus_text_object(struct plus_object *obj,unsigned type,Bytes p,size_t n){
    if(type==6){
        if(n<24 || !u(p+20) || u(p+20)>255 || n!=24+4*((u(p+20)+1)/2) ||
           !(real(p+4)>0 && real(p+4)<=100000) || u(p+8)!=2 || u(p+12)>3)return false;
        obj->kind=PLUS_FONT;
    }else{
        if(n<60 || n!=60+4ull*u(p+52)+8ull*u(p+56) || u(p+52) ||
           (u(p+4)&~0x7804u) || u(p+12)>2 || u(p+16)>2 || u(p+20)>1 ||
           u(p+32) || u(p+48)>1)return false;
        // gdiplabel.c 的两种常用记录。留白以 em 为单位，字距用 Core Text 的自然字距。
        if(!(real(p+36)==0 || real(p+36)==1.f/6) || real(p+36)!=real(p+40) ||
           !(real(p+44)==1 || real(p+44)==1.03f))return false;
        obj->kind=PLUS_FORMAT;
    }
    obj->text=p;
    return true;
}

// 微软 StringFormatFlags、StringAlignment、StringTrimming。先断行再按整块高度
// 做纵向对齐，横向对齐逐行算。Apple CTTypesetter 负责断词和字形簇的边界。
// 每行只记范围，空行占高度但不能给 CreateLine 传长度零（它表示一直排到末尾）。
static bool plus_lines(struct quartz *q,CGContextRef c,CTTypesetterRef setter,CTFontRef font,
                       Bytes chars,size_t count,Bytes fmt,CGRect box,double margin,CGAffineTransform map,bool path){
    double ascent=q->CTFontGetAscent(font);
    double height=ascent+q->CTFontGetDescent(font)+q->CTFontGetLeading(font);
    double width=box.size.width-2*margin;
    if(!(height>0 && isfinite(height) && width>0))return false;
    unsigned flags=u(fmt+4);
    bool nowrap=flags&0x1000,full=flags&0x2000;
    size_t rows=0;
    CFRange *lines=calloc(MIN(count,4096),sizeof(*lines));
    if(!lines)return false;
    bool ok=true;
    for(size_t at=0;at<count;){
        size_t end=at;
        while(end<count && word(chars+2*end)!=10 && word(chars+2*end)!=13)end++;
        do{
            if(full?(rows+1)*height>box.size.height:rows*height>=box.size.height)goto draw;
            if(rows>=4096){ok=false;goto done;}
            size_t take=end-at;
            if(take && (!nowrap || u(fmt+48)==1)){
                CFIndex fit=nowrap?q->CTTypesetterSuggestClusterBreak(setter,at,width):
                                   q->CTTypesetterSuggestLineBreak(setter,at,width);
                if(fit<=0){ok=false;goto done;}
                if((size_t)fit<take)take=fit;
            }
            lines[rows++]=CFRangeMake(at,take);
            at+=take;
        }while(!nowrap && at<end);
        at=end;
        if(at<count && word(chars+2*at)==13)at++;
        if(at<count && word(chars+2*at)==10)at++;
    }
draw:
    if(!(flags&0x4000))q->CGContextClipToRect(c,box);
    q->CGContextScaleCTM(c,1,-1);
    q->CGContextSetTextMatrix(c,identity);
    double y=box.origin.y+(box.size.height-rows*height)*u(fmt+16)/2;
    for(size_t j=0;j<rows;j++,y+=height){
        if(!lines[j].length)continue;
        CTLineRef line=q->CTTypesetterCreateLine(setter,lines[j]);
        if(!line){ok=false;break;}
        double advance=q->CTLineGetTypographicBounds(line,NULL,NULL,NULL);
        double align=advance;
        if(!(flags&0x800))align-=q->CTLineGetTrailingWhitespaceWidth(line);
        double x=box.origin.x+margin+(width-align)*u(fmt+12)/2;
        ok=plus_bounds(q,CGRectMake(x,y,advance,height),map);
        if(ok)ok=text_line(q,c,line,CGPointMake(x,-y-ascent),path);
        q->CFRelease(line);
        if(!ok)break;
    }
done:
    free(lines);
    return ok;
}

// Unicode 标准第 3 章 UTF-16。NSString 可能原样接受孤立的代理码元，
// 排版前单独核对。这里只支持横排文字里的回车、换行，不接制表符或内嵌零。
static bool plus_utf16(Bytes p,size_t count,bool multiline){
    for(size_t j=0;j<count;j++){
        unsigned ch=word(p+2*j);
        if(ch<32 && !(multiline && (ch==10 || ch==13)))return false;
        if(ch<0xd800 || ch>0xdfff)continue;
        if(ch>=0xdc00 || ++j==count || (word(p+2*j)&0xfc00)!=0xdc00)return false;
    }
    return true;
}

// [MS-EMFPLUS] EmfPlusFont。排版和按字形定位用同一份字号、家族名和样式。
static CTFontRef plus_font(struct quartz *q,Bytes face){
    if(!plus_utf16(face+24,u(face+20),false))return NULL;
    Class string=objc_getClass("NSString");
    NSString *family=[[string alloc] initWithBytes:face+24 length:2*u(face+20) encoding:NSUTF16LittleEndianStringEncoding];
    if(family.length!=u(face+20))return NULL;
    unsigned traits=(u(face+12)&1?kCTFontBoldTrait:0)|(u(face+12)&2?kCTFontItalicTrait:0);
    return pdf_font(q,family,real(face+4),traits);
}

// 微软 [MS-EMFPLUS] EmfPlusDrawDriverString、DriverStringOptions 和 Graphics::DrawDriverString。
// 画刷已取出。字形表后立即跟 PointF 表，即使字形数为奇数也只在记录末尾补齐。
// 只接显式横排原点。CmapLookup 时查所选字体的字符表，不做连字、重排或自动字距。
static bool plus_driver(struct quartz *q,CGContextRef c,Bytes face,Bytes p,size_t n,CGAffineTransform map,bool path){
    if(n<12 || u(p)>1 || u(p+4))return false;
    size_t count=u(p+8);
    if(!count || count>65536 || n!=12+10*count+2*(count%2))return false;
    Bytes src=p+12,positions=src+2*count;
    CTFontRef font=plus_font(q,face);
    if(!font)return false;
    bool ok=false,cmap=u(p)==1;
    CFIndex limit=q->CTFontGetGlyphCount(font);
    // Apple CTFontDrawGlyphs。字形在向上的坐标系里画，反转原点的纵坐标以保留纸面位置。
    q->CGContextScaleCTM(c,1,-1);
    q->CGContextSetTextMatrix(c,identity);
    // 每个字都有独立原点，分批画不续笔。任一批无效和其他记录一样放弃整份 PDF。
    for(size_t at=0;at<count;at+=256){
        size_t take=MIN(256,count-at);
        UniChar chars[256];
        CGGlyph ids[256];
        CGPoint points[256];
        for(size_t j=0;j<take;j++){
            unsigned v=word(src+2*(at+j));
            if(cmap){
                // Apple CTFontGetGlyphsForCharacters。只接一对一映射，代理对的原点数等真机题。
                if(v<32 || (v>=0xd800 && v<=0xdfff))goto done;
                chars[j]=v;
            }else{
                if(v>=limit)goto done;
                ids[j]=v;
            }
            Bytes pos=positions+8*(at+j);
            double x=real(pos),y=real(pos+4);
            if(!(fabs(x)<=1e9 && fabs(y)<=1e9) || !plus_bounds(q,CGRectMake(x,y,0,0),map))goto done;
            points[j]=CGPointMake(x,-y);
        }
        if(cmap && !q->CTFontGetGlyphsForCharacters(font,chars,ids,take))goto done;
        if(path){
            for(size_t j=0;j<take;j++)if(!text_outline(q,c,font,ids[j],points[j]))goto done;
        }else q->CTFontDrawGlyphs(font,ids,points,take,c);
    }
    ok=true;
done:
    q->CFRelease(font);
    return ok;
}

// [MS-EMFPLUS] 2.3.4.14。画刷已在 plus_draw 取出。字体编号在标志低八位，
// 格式编号是独立的四字节，不能截到一字节再查表。实色用 CTLineDraw 保留可搜索的原文。
static bool plus_string(struct quartz *q,CGContextRef c,struct plus_state *s,Bytes face,
                        Bytes p,size_t n,CGAffineTransform map,bool path){
    if(n<24 || u(p)>=64 || s->objects[u(p)].kind!=PLUS_FORMAT)return false;
    Bytes fmt=s->objects[u(p)].text;
    size_t count=u(p+4);
    if(!count || count>65536 || n!=24+4*((count+1)/2))return false;
    CGRect box=CGRectMake(real(p+8),real(p+12),real(p+16),real(p+20));
    if(!(box.size.width>0 && box.size.height>0) || !plus_bounds(q,box,map))return false;
    Bytes chars=p+24;
    if(!plus_utf16(chars,count,true))return false;
    Class string=objc_getClass("NSString");
    NSString *str=[[string alloc] initWithBytes:chars length:2*count encoding:NSUTF16LittleEndianStringEncoding];
    if(str.length!=count)return false;
    CTFontRef font=plus_font(q,face);
    if(!font)return false;
    NSAttributedString *run=pdf_run(q,str,font);
    CTTypesetterRef setter=run?q->CTTypesetterCreateWithAttributedString((__bridge CFAttributedStringRef)run):NULL;
    bool ok=setter && plus_lines(q,c,setter,font,chars,count,fmt,box,real(face+4)*real(fmt+36),map,path);
    if(setter)q->CFRelease(setter);
    q->CFRelease(font);
    return ok;
}
