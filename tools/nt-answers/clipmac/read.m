// SPDX-License-Identifier: MIT
// Mac 的程序读剪贴板（clipmac.sh）：read <板名>，把 public.utf8-plain-text 的每个 UTF-16 单元打成十六进制；空的打 empty，没有这一种的打 none。
// read <板名> every：列着的每一种都读一遍，1 秒里读得完打 quick，不然打 slow
#import <AppKit/AppKit.h>

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc < 2) return 2;
        NSPasteboard *board = [NSPasteboard pasteboardWithName:@(argv[1])];
        if (argc > 2) {
            NSDate *start = [NSDate date];
            for (NSPasteboardType type in board.types) [board dataForType:type];
            puts(-start.timeIntervalSinceNow < 1 ? "quick" : "slow");
            return 0;
        }
        NSData *data = [board dataForType:NSPasteboardTypeString];
        BOOL listed = [board.types containsObject:NSPasteboardTypeString];
        NSString *text = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
        if (!text.length) puts(listed ? "empty" : "none");
        for (NSUInteger i = 0; i < text.length; i++) printf("%04x%s", [text characterAtIndex:i], i + 1 < text.length ? " " : "\n");
    }
    return 0;
}
