// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple CGPDFDocument、CGContextDrawPDFPage、PDFPage.string。只验 tools/nt-answers/print.c
// 交给「存成 PDF」的文件，不打开窗口、不联系打印机。编法见 docs/research/print.md。
#import <PDFKit/PDFKit.h>
#include <stdio.h>
#include <stdlib.h>

// 每份只回画左上角 300×300 像素，和探针的设备坐标一致。
static int samples(NSString *folder){
    int errors=0;
    for(int j=0;j<61;j++)@autoreleasepool{
        NSString *path=[folder stringByAppendingPathComponent:[NSString stringWithFormat:@"sample-%d.pdf",j]];
        NSURL *url=[NSURL fileURLWithPath:path];
        if(j==34){
            if([[NSFileManager defaultManager] fileExistsAtPath:path])errors++;
            continue;
        }
        CGPDFDocumentRef doc=CGPDFDocumentCreateWithURL((__bridge CFURLRef)url);
        if(!doc || CGPDFDocumentGetNumberOfPages(doc)!=1)return 3;
        CGPDFPageRef page=CGPDFDocumentGetPage(doc,1);
        CGRect box=CGPDFPageGetBoxRect(page,kCGPDFMediaBox);
        CGColorSpaceRef rgb=CGColorSpaceCreateDeviceRGB();
        CGContextRef c=CGBitmapContextCreate(NULL,300,300,8,1200,rgb,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(rgb);
        if(!c)return 4;
        CGContextSetRGBFillColor(c,1,1,1,1);
        CGContextFillRect(c,CGRectMake(0,0,300,300));
        CGContextTranslateCTM(c,0,300-round(box.size.height*600/72));
        CGContextScaleCTM(c,600./72,600./72);
        CGContextDrawPDFPage(c,page);
        const unsigned char *data=CGBitmapContextGetData(c);
        int red=0,blue=0,black=0,cyan=0;
        for(int k=0;k<90000;k++,data+=4){
            if(data[0]>220 && data[1]<35 && data[2]<35)red++;
            if(data[2]>220 && data[0]<35 && data[1]<35)blue++;
            if(data[0]<35 && data[1]<35 && data[2]<35)black++;
            if(data[0]<35 && data[1]>220 && data[2]>220)cyan++;
        }
        printf("sample%d red=%d blue=%d black=%d cyan=%d\n",j,red,blue,black,cyan);
        // 形状用主色计数，单像素、掩码和 DIB 要检查实际面积，不能让空白页过关。
        if(j==11 || j==14 || (j>=37 && j<=58)){
            int want=j==11?1:j==14?32:(j>=46 && j<=54)||j>=57?64:25600;
            if(red!=want)errors++;
        }else if(j==1 || j==4 || j==5 || j==6 || j==28){
            if(blue<100)errors++;
        }else if(j==10 || j==19){
            if(black<100)errors++;
        }else if(j==20 || j==36){
            if(cyan<100)errors++;
        }else if((j<21 || j>24) && j!=60 && red<100)errors++;
        if((j>=21 && j<=24) || j==60){
            PDFDocument *pdf=[[PDFDocument alloc] initWithURL:url];
            NSString *text=[pdf pageAtIndex:0].string;
            printf("text=%s\n",text.UTF8String);
            if(![text containsString:@"A"] || ![text containsString:@"C"])errors++;
        }
        CGContextRelease(c);CGPDFDocumentRelease(doc);
    }
    printf("samples errors=%d\n",errors);
    return errors!=0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if(argc==2)return samples([NSString stringWithUTF8String:argv[1]]);
        if (argc!=3) return 2;
        int errors=0;
        for (int k=1;k<=2;k++) {
            NSURL *url=[NSURL fileURLWithPath:[NSString stringWithUTF8String:argv[k]]];
            CGPDFDocumentRef doc=CGPDFDocumentCreateWithURL((__bridge CFURLRef)url);
            if (!doc || CGPDFDocumentGetNumberOfPages(doc)!=k) return 3;
            PDFDocument *pdf=[[PDFDocument alloc] initWithURL:url];
            for (int j=0;j<k;j++){
                CGPDFPageRef page=CGPDFDocumentGetPage(doc,j+1);
                if (!page) return 4;
                CGRect box=CGPDFPageGetBoxRect(page,kCGPDFMediaBox);
                NSString *text=[pdf pageAtIndex:j].string;
                BOOL found=[text containsString:k==1?@"Keainie PDF 123":j?@"Second":@"First"];
                if (k==1) found=found && [text containsString:@"你好"];
                printf("pdf%d page%d %.1fx%.1f text=%d\n",k,j+1,box.size.width,box.size.height,found);
                BOOL portrait=(fabs(box.size.width-612)<1 && fabs(box.size.height-792)<1) ||
                              (fabs(box.size.width-595)<1 && fabs(box.size.height-842)<1);
                BOOL landscape=fabs(box.size.width-792)<1 && fabs(box.size.height-612)<1;
                if (!found || !(j==1?landscape:portrait)) errors++;
                if (k!=1) continue;
                // 600 dpi 回画，采样坐标从左上角算。白纸背景，RGB 各八位。
                int w=round(box.size.width*600/72),h=round(box.size.height*600/72);
                if(w<1500 || h<1600 || w>7500 || h>7500)return 5;
                CGColorSpaceRef rgb=CGColorSpaceCreateDeviceRGB();
                CGContextRef c=CGBitmapContextCreate(NULL,w,h,8,w*4,rgb,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
                CGColorSpaceRelease(rgb);
                if(!c)return 6;
                CGContextSetRGBFillColor(c,1,1,1,1);
                CGContextFillRect(c,CGRectMake(0,0,w,h));
                CGContextScaleCTM(c,600./72,600./72);
                CGContextDrawPDFPage(c,page);
                const unsigned char *data=CGBitmapContextGetData(c);
                const int points[][5]={{200,300,0,0,255},{300,500,255,0,0},{650,500,255,255,255},
                    {800,500,255,0,0},{950,500,255,255,255},{180,900,229,0,25},{820,900,25,0,229},
                    {200,1160,127,255,127},{200,1440,127,127,255}};
                for(unsigned t=0;t<sizeof(points)/sizeof(*points);t++){
                    const int *p=points[t];
                    const unsigned char *sample=data+4*(w*p[1]+p[0]);
                    printf("%d,%d rgb=%u,%u,%u\n",p[0],p[1],sample[0],sample[1],sample[2]);
                    for(int channel=0;channel<3;channel++) if(abs(sample[channel]-p[2+channel])>18) errors++;
                }
                int ink=0;
                for(int y=300;y<700;y++)for(int x=1150;x<1500;x++)
                    if(data[4*(w*y+x)]<80)ink++;
                printf("rotated ink=%d\n",ink);
                if(ink<100)errors++;
                CGContextRelease(c);
            }
            CGPDFDocumentRelease(doc);
        }
        return errors!=0;
    }
}
