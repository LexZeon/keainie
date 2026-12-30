// SPDX-License-Identifier: MIT
// 看「舞台」（KEAINIE_BASE_STAGE）的 shot 存下来的截图，给里程碑脚本当裁判：上面写着什么字、两张差多少、有几种颜色。
// 字是 Mac 自己认的（公开的 Vision 框架，文档「VNRecognizeTextRequest」），和底座怎么画的没有关系。不开窗口，不联网。
//
//   clang -O2 -fobjc-arc -o screen screen.m -framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO
//   screen text <图> <左> <上> <宽> <高>                         一行一串字
//   screen find <图> <左> <上> <宽> <高> <词…>                  找到的词一行一个：词 横 竖（正中间在图上哪里）
//   screen diff <图> <图> <左> <上> <宽> <高>                   不一样的点有几个
//   screen colors <图> <左> <上> <宽> <高>                      有几种颜色（最多数到 65536）
//   screen save <图> <存成的 .png> <左> <上> <宽> <高>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <Vision/Vision.h>

static CGImageRef load(const char *path)
{
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:@(path)], NULL);
    CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0, NULL) : NULL;
    if (!image) {
        fprintf(stderr, "读不了 %s\n", path);
        exit(2);
    }
    CFRelease(source);
    return image;
}

/// 截一块，放大 `scale` 倍，画成 32 位的
static CGContextRef draw(CGImageRef image, char **rect, int scale)
{
    CGRect r = CGRectMake(atoi(rect[0]), atoi(rect[1]), atoi(rect[2]), atoi(rect[3]));
    CGImageRef part = CGImageCreateWithImageInRect(image, r);
    if (!part) {
        fprintf(stderr, "图上没有这一块\n");
        exit(2);
    }
    size_t width = CGImageGetWidth(part) * scale, height = CGImageGetHeight(part) * scale;
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef c = CGBitmapContextCreate(NULL, width, height, 8, width * 4, space, (CGBitmapInfo)kCGImageAlphaNoneSkipLast);
    CGContextSetInterpolationQuality(c, scale > 1 ? kCGInterpolationHigh : kCGInterpolationNone);
    CGContextDrawImage(c, CGRectMake(0, 0, width, height), part);
    CGColorSpaceRelease(space);
    CGImageRelease(part);
    return c;
}

/// 小字有时认成繁体的同一个字，都换成简体；一个字换一个字，位置不变
static NSString *simple(NSString *text)
{
    NSString *to = [text stringByApplyingTransform:@"Hant-Hans" reverse:NO];
    return to.length == text.length ? to : text;
}

/// 认出来的，一串一串
static NSArray<VNRecognizedText *> *recognize(CGImageRef image)
{
    VNRecognizeTextRequest *ask = [VNRecognizeTextRequest new];
    ask.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    ask.recognitionLanguages = @[ @"zh-Hans", @"en-US" ];
    ask.usesLanguageCorrection = NO;
    // 机器忙时系统的认字偶尔自己出错（不是没认出字），重认几回；一直出错才算认不了
    for (int tries = 1;; tries++) {
        NSError *error = nil;
        if ([[[VNImageRequestHandler alloc] initWithCGImage:image options:@{}] performRequests:@[ ask ] error:&error])
            break;
        if (tries == 4) {
            fprintf(stderr, "认不了字：%s\n", error.localizedDescription.UTF8String);
            exit(2);
        }
        usleep(300000);
    }
    NSMutableArray *all = [NSMutableArray array];
    for (VNRecognizedTextObservation *one in ask.results)
        [all addObjectsFromArray:[one topCandidates:1]];
    return all;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc >= 7 && (!strcmp(argv[1], "text") || !strcmp(argv[1], "find"))) {
            CGImageRef image = CGBitmapContextCreateImage(draw(load(argv[2]), argv + 3, 3));
            NSArray<VNRecognizedText *> *all = recognize(image);
            if (!strcmp(argv[1], "text"))
                for (VNRecognizedText *one in all)
                    puts(simple(one.string).UTF8String);
            for (int i = 7; i < argc; i++) {
                for (VNRecognizedText *one in all) {
                    NSRange range = [simple(one.string) rangeOfString:@(argv[i])];
                    if (range.location == NSNotFound)
                        continue;
                    // 相邻的两个常认成一串，所以要这几个字自己的框。文档「boundingBox」：0～1，原点在左下
                    CGRect box = [one boundingBoxForRange:range error:nil].boundingBox;
                    printf("%s %.0f %.0f\n", argv[i], atoi(argv[3]) + CGRectGetMidX(box) * atoi(argv[5]),
                           atoi(argv[4]) + (1 - CGRectGetMidY(box)) * atoi(argv[6]));
                    break;
                }
            }
            return 0;
        }
        if (argc == 8 && !strcmp(argv[1], "diff")) {
            CGContextRef a = draw(load(argv[2]), argv + 4, 1), b = draw(load(argv[3]), argv + 4, 1);
            size_t count = CGBitmapContextGetWidth(a) * CGBitmapContextGetHeight(a), different = 0;
            if (count != CGBitmapContextGetWidth(b) * CGBitmapContextGetHeight(b))
                return 2;
            const uint32_t *p = CGBitmapContextGetData(a), *q = CGBitmapContextGetData(b);
            for (size_t i = 0; i < count; i++)
                different += p[i] != q[i];
            printf("%zu\n", different);
            return 0;
        }
        if (argc == 7 && !strcmp(argv[1], "colors")) {
            CGContextRef a = draw(load(argv[2]), argv + 3, 1);
            size_t count = CGBitmapContextGetWidth(a) * CGBitmapContextGetHeight(a);
            const uint32_t *p = CGBitmapContextGetData(a);
            NSMutableSet *seen = [NSMutableSet set];
            for (size_t i = 0; i < count && seen.count < 65536; i++)
                [seen addObject:@(p[i])];
            printf("%lu\n", (unsigned long)seen.count);
            return 0;
        }
        if (argc == 8 && !strcmp(argv[1], "save")) {
            CGImageRef image = CGBitmapContextCreateImage(draw(load(argv[2]), argv + 4, 1));
            CFURLRef to = (__bridge CFURLRef)[NSURL fileURLWithPath:@(argv[3])];
            CGImageDestinationRef out = CGImageDestinationCreateWithURL(to, CFSTR("public.png"), 1, NULL);
            if (!out)
                return 2;
            CGImageDestinationAddImage(out, image, NULL);
            return CGImageDestinationFinalize(out) ? 0 : 2;
        }
        fprintf(stderr, "用法见文件头\n");
        return 2;
    }
}
