// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSPasteboardWriting、NSFilePromiseProvider。只用 Foundation 测选择和字节，不建窗口或读板。
// 倒着放进字典，检查 32 种组合给编辑器的顺序和给访达的名字。
#import "../crates/host/src/cocoa/drag.m"

// 代答文件承诺类型，不接触系统服务。
@interface TestProvider : NSObject
@end
@implementation TestProvider
- (NSArray *)writableTypesForPasteboard:(NSPasteboard *)board { return @[@"promise"]; }
@end

int main(void) {
    @autoreleasepool {
        NSArray *kinds = @[@"public.png", @"public.tiff", @"public.rtf", @"public.utf8-plain-text", @"public.html"];
        NSArray *files = @[@"Image.png", @"Image.tiff", @"Text.rtf", @"Text.txt", @"Text.html"];
        for (int mask=0; mask<32; mask++) {
            NSMutableDictionary *formats=[NSMutableDictionary dictionary];
            NSMutableArray *expected=[NSMutableArray array];
            NSString *file=nil;
            for (int i=4; i>=0; i--) if (mask & (1<<i)) {
                formats[kinds[i]] = [NSData dataWithBytes:&i length:sizeof(i)];
                [expected insertObject:kinds[i] atIndex:0];
                file=files[i];
            }
            NSString *name=nil;
            NSArray *types=ordinaryTypes(formats,&name);
            if (![types isEqual:expected] || (file ? ![file isEqual:name] : name!=nil)) return 1;
            KeainieWriting *writer=[KeainieWriting new];
            writer.types=types;
            writer.formats=formats;
            writer.provider=(id)[TestProvider new];
            NSArray *all=[@[@"promise"] arrayByAddingObjectsFromArray:expected];
            if (![[writer writableTypesForPasteboard:(id)[NSObject new]] isEqual:all]) return 3;
            for (NSString *key in types)
                if (![formats[key] isEqual:[writer pasteboardPropertyListForType:key]]) return 2;
        }
        puts("32/32");
    }
    return 0;
}
