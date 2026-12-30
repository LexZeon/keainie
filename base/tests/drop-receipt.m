// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSFilePromiseReceiver。用替身按次调用 reader，不碰系统拖放板、文件或窗口。
#import "../crates/host/src/cocoa/drag.m"

@interface TestReceiver : NSObject
@property(copy) NSArray<NSString *> *names;
@end

@implementation TestReceiver
- (NSArray *)readObjectsForClasses:(NSArray *)classes options:(NSDictionary *)options { return @[self]; }
- (NSArray *)fileTypes { return self.names; }
- (void)receivePromisedFilesAtDestination:(NSURL *)dir options:(NSDictionary *)options
                          operationQueue:(NSOperationQueue *)queue reader:(void (^)(NSURL *, NSError *))reader {
    [queue addOperationWithBlock:^{
        for (NSString *name in self.names) {
            if ([name isEqual:@"缺"]) return;
            if ([name isEqual:@"错"]) reader(nil, [NSError errorWithDomain:@"test" code:1 userInfo:nil]);
            else reader([dir URLByAppendingPathComponent:name], nil);
        }
    }];
}
@end

typedef struct {
    const char *expected;
    bool complete;
    int calls;
} Case;

static Case cases[] = {{"甲乙", true}, {"乙", false}, {"甲", false}, {"拒乙", false}};
static int leftToCheck = sizeof(cases) / sizeof(*cases);

static bool note(void *token, const char *path) {
    Case *test = token;
    const char *base = strrchr(path, '/');
    if (!base || !*++base || strncmp(test->expected, base, strlen(base))) exit(2);
    test->expected += strlen(base);
    return strcmp(base, "拒") != 0;
}

static void check(void *token, bool complete) {
    Case *test = token;
    if (++test->calls != 1 || complete != test->complete || *test->expected) exit(3);
    if (!--leftToCheck) {
        puts("承诺回报：接齐、首件失败、回报不足、登记拒绝各收尾一次");
        exit(0);
    }
}

int main(void) {
    @autoreleasepool {
        NSArray *groups = @[@[@"甲", @"乙"], @[@"错", @"乙"], @[@"甲", @"缺"], @[@"拒", @"乙"]];
        for (NSUInteger i = 0; i < groups.count; i++) {
            TestReceiver *r = [TestReceiver new];
            r.names = groups[i];
            if (!keainie_receive((id)r, NSTemporaryDirectory(), &cases[i], note, check)) return 1;
        }
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ exit(4); });
    dispatch_main();
}
