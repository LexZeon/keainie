// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple PDFKit、CGContextDrawPDFPage。按预览题设的目标矩形独立算红块位置，逐页查裁剪和偏移。
#import <PDFKit/PDFKit.h>

static int sample(const unsigned char *bits,int x,int y,int color){
    const unsigned char *p=bits+4*(306*y+x);
    for(int i=0;i<3;i++){
        int want=(color>>(16-8*i))&255;
        if(abs(p[i]-want)>40){
            printf("at=%d,%d rgb=%d,%d,%d want=%06x\n",x,y,p[0],p[1],p[2],color);
            return 1;
        }
    }
    return 0;
}

int main(int argc,char **argv){@autoreleasepool{
    if(argc!=3)return 2;
    NSUInteger count=!strcmp(argv[1],"vector")?500:1;
    NSURL *url=[NSURL fileURLWithPath:@(argv[2])];
    PDFDocument *doc=[[PDFDocument alloc] initWithURL:url];
    if(doc.pageCount!=count)return 3;
    CGColorSpaceRef rgb=CGColorSpaceCreateDeviceRGB();
    CGContextRef c=CGBitmapContextCreate(NULL,306,396,8,306*4,rgb,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(rgb);
    if(!c)return 4;
    CGContextScaleCTM(c,.5,.5);
    int errors=0;
    for(NSUInteger i=0;i<count;i++)@autoreleasepool{
        PDFPage *page=[doc pageAtIndex:i];
        CGRect box=[page boundsForBox:kPDFDisplayBoxMediaBox];
        if(fabs(box.size.width-612)>0.1 || fabs(box.size.height-792)>0.1)return 5;
        CGContextSetRGBFillColor(c,1,1,1,1);
        CGContextFillRect(c,box);
        CGContextDrawPDFPage(c,page.pageRef);
        const unsigned char *bits=CGBitmapContextGetData(c);
        if(count==1){
            errors+=sample(bits,2,2,0xff0000)+sample(bits,303,2,0x00ff00)
                   +sample(bits,2,393,0x0000ff)+sample(bits,303,393,0);
        }else{
            // 半尺寸画布。600 dpi 中的 (600,800) 对应 (36,48)，缩半平移后对应 (54,96)。
            int half=i%2;
            errors+=sample(bits,36,48,half?0xffffff:0xff0000);
            errors+=sample(bits,54,96,half?0xff0000:0xffffff);
            errors+=sample(bits,half?66:60,half?96:48,0xffffff);
            if(![page.string containsString:@"Preview"]){puts("text missing");errors++;}
        }
        if(errors){printf("page=%lu errors=%d\n",(unsigned long)i+1,errors);break;}
    }
    CGContextRelease(c);
    printf("pdf_bytes=%llu pages=%lu errors=%d\n",[[NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil] fileSize],
           (unsigned long)count,errors);
    return errors!=0;
}}
