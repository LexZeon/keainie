// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSFilePromiseReceiver、NSOperationQueue。只替代各个来源，不打开系统拖放板。
// 调用宿主交给来源的 reader，再查主队列交回了几次、交回了哪些路径。
#import "../crates/host/src/cocoa/drag.m"

@interface Source : NSObject
@property(nonatomic,copy) NSArray *fileTypes;
@property(nonatomic,copy) void (^reader)(NSURL *, NSError *);
@property(nonatomic,strong) NSOperationQueue *queue;
@end

@implementation Source
- (void)receivePromisedFilesAtDestination:(NSURL *)dir options:(NSDictionary *)options
                          operationQueue:(NSOperationQueue *)queue reader:(void (^)(NSURL *, NSError *))reader {
    self.queue = queue;
    self.reader = reader;
}
@end

static int replies;
static NSArray *answer;
static BOOL wrong;
// 和宿主一样逐件登记，拒收重复路径。完成前不把临时目录交还。
static NSMutableArray *files;
static bool note(void *token, const char *path) {
    NSString *name = [NSString stringWithUTF8String:path];
    if (token != &replies || replies) wrong = YES;
    if ([files containsObject:name]) return false;
    [files addObject:name];
    return true;
}
static void replied(void *token, bool complete) {
    if (token != &replies || ![NSThread isMainThread]) wrong = YES;
    ++replies;
    answer = complete ? files.copy : nil;
}

// 主队列串行。等前面提交的交付和取消做完，不靠睡一段时间猜它们到了没有。
static BOOL drained(void) {
    __block BOOL finished = NO;
    dispatch_async(dispatch_get_main_queue(), ^{ finished = YES; });
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:2];
    while (!finished && limit.timeIntervalSinceNow > 0)
        [[NSRunLoop mainRunLoop] runMode:NSDefaultRunLoopMode beforeDate:limit];
    return finished;
}

// a、c 各一件，b 两件。大写代表回报失败，x 是 a 多报的路径，u 交了非文件地址。
// d、e 分别代表 b、c 把文件写到了第一件的同一个地址。
static BOOL check(const char *order, const char *expected, BOOL interrupted) {
    replies = 0;
    answer = nil;
    files = [NSMutableArray array];
    wrong = NO;
    NSMutableArray *wanted = expected ? [NSMutableArray array] : nil;
    NSString *dir = NSTemporaryDirectory();
    for (const char *p=expected; p && *p; p++)
        [wanted addObject:[dir stringByAppendingPathComponent:[NSString stringWithFormat:@"稿%c",*p]]];
    @autoreleasepool {
        Source *a = [Source new], *b = [Source new], *c = [Source new];
        a.fileTypes = c.fileTypes = @[@"public.data"];
        b.fileTypes = @[@"public.data", @"public.data"];
        if (!receiveFiles(@[a,b,c],dir,&replies,note,replied)) return NO;
        if (!a.reader || !b.reader || !c.reader || a.queue != b.queue || a.queue != c.queue ||
            a.queue.maxConcurrentOperationCount != 1) return NO;
        for (int i=0; order[i]; i++) {
            char ch = order[i];
            Source *source = a;
            if (ch=='b' || ch=='B' || ch=='d') source = b;
            if (ch=='c' || ch=='C' || ch=='e') source = c;
            int index = ch=='d' || ch=='e' ? 0 : i;
            NSString *path = [dir stringByAppendingPathComponent:[NSString stringWithFormat:@"稿%d",index]];
            NSURL *url = ch=='u' ? [NSURL URLWithString:@"https://example.org/"] :
                                   [NSURL fileURLWithPath:path isDirectory:NO];
            NSError *error = ch>='A' && ch<='C' ? [NSError errorWithDomain:@"test" code:1 userInfo:nil] : nil;
            NSBlockOperation *op = [NSBlockOperation blockOperationWithBlock:^{ source.reader(url,error); }];
            [source.queue addOperations:@[op] waitUntilFinished:YES];
        }
        // 已回报的即使有错误也算回报。缺件时不能提前交还目录，来源可能还在写。
        if (!drained() || replies != (interrupted ? 0 : 1)) {
            fprintf(stderr,"%s before release replies=%d\n",order,replies);
            return NO;
        }
        a.reader = b.reader = c.reader = nil;
    }
    if (!drained() || wrong || replies != 1 || (wanted ? ![wanted isEqual:answer] : answer != nil)) {
        fprintf(stderr,"%s replies=%d paths=%lu expected=%s\n",order,replies,(unsigned long)answer.count,
                expected ?: "nil");
        return NO;
    }
    return YES;
}

int main(void) {
    @autoreleasepool {
        if (receiveFiles(@[],NSTemporaryDirectory(),&replies,note,replied) || !drained() || replies) return 1;
        int total=0, passed=0;
        const char *orders[] = {
            "abbc","abcb","acbb","babc","bacb","bbac","bbca","bcab","bcba","cabb","cbab","cbba",NULL
        };
        // 十二种到达顺序。每种再依次让其中一件报错，或在这一件之前中止。
        for (const char **p=orders; *p; p++) {
            passed += check(*p,"0123",NO);
            total++;
            for (int i=0;i<4;i++) {
                char seq[5];
                memcpy(seq,*p,5);
                seq[i] -= 'a'-'A';
                passed += check(seq,NULL,NO);
                seq[i] = 0;
                passed += check(seq,NULL,YES);
                total += 2;
            }
        }
        passed += check("ubbc",NULL,NO);
        passed += check("abbcx","0123",NO);
        passed += check("axbb",NULL,YES);
        passed += check("axbbc","0234",NO);
        passed += check("bbbac","0134",NO);
        passed += check("ccabb","0234",NO);
        passed += check("bdac",NULL,NO);
        passed += check("abbe",NULL,NO);
        total += 8;
        printf("reader %d/%d\n",passed,total);
        return passed != total;
    }
}
