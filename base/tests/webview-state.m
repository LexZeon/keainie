// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。用委托替身和临时下载目录，绝不创建 WKWebView、窗口或网络请求。
#import "../crates/host/src/cocoa/webview.m"
#include <stdio.h>

@interface TestPage : NSObject
@property(copy) void (^pdf)(NSData *,NSError *);
@property(copy) NSURLRequest *request;
@property(copy) void (^result)(id,NSError *);
@property(copy) void (^snapshot)(NSImage *,NSError *);
@end
@implementation TestPage
- (id)loadRequest:(NSURLRequest *)r { self.request=r; return self; }
- (void)createPDFWithConfiguration:(id)config completionHandler:(void (^)(NSData *,NSError *))reply { self.pdf=reply; }
- (void)evaluateJavaScript:(NSString *)script completionHandler:(void (^)(id,NSError *))reply { self.result=reply; }
- (void)takeSnapshotWithConfiguration:(id)config completionHandler:(void (^)(NSImage *,NSError *))reply { self.snapshot=reply; }
@end

// WKURLSchemeTask 替身。记录实际交给 WebKit 的响应、正文和终止次数。
@interface TestTask : NSObject
@property(copy) NSURLRequest *request;
@property(strong) NSHTTPURLResponse *response;
@property(copy) NSData *data;
@property int success, failed;
@end
@implementation TestTask
- (void)didReceiveResponse:(NSHTTPURLResponse *)r { self.response=r; }
- (void)didReceiveData:(NSData *)data { self.data=data; }
- (void)didFinish { self.success++; }
- (void)didFailWithError:(NSError *)error { self.failed++; }
@end

// WKHTTPCookieStore.getAllCookies 的异步替身。
@interface TestStore : NSObject
@property(copy) void (^result)(NSArray *);
@end
@implementation TestStore
- (id)httpCookieStore { return self; }
- (void)getAllCookies:(void (^)(NSArray *))reply { self.result=reply; }
@end

// WKScriptMessage、WKFrameInfo 的替身。直接交给真正的消息委托。
@interface TestMessage : NSObject
@property(strong) id body;
@property(getter=isMainFrame) BOOL mainFrame;
@end
@implementation TestMessage
- (id)world { return nil; }
- (id)frameInfo { return self; }
- (id)request { return [NSURLRequest requestWithURL:[NSURL URLWithString:@"about:blank"]]; }
@end

static KWeb *view(KJar *jar) {
    KWeb *s=[KWeb new];
    s.jar=jar;
    s.requests=[NSMutableDictionary dictionary]; s.downloads=[NSMutableDictionary dictionary];
    s.downloadDirs=[NSMutableDictionary dictionary]; s.destinations=[NSMutableDictionary dictionary];
    s.events=[NSMutableArray array];
    s.dialogs=[NSMutableDictionary dictionary];
    s.replies=[NSMutableDictionary dictionary];
    s.choices=[NSMutableDictionary dictionary];
    s.flags=127;
    return s;
}
static int failures;
#define CHECK(x) do { if (!(x)) { printf("失败 %d %s\n",__LINE__,#x); failures++; } } while(0)
static void shut(unsigned number) {
    _Alignas(Packet) uint32_t words[(sizeof(Packet)+8)/4]={CloseView,number};
    CHECK(keainie_web((Packet *)words,sizeof(words),NULL,0,nil,1,0)==1);
}
static void sessions(void) {
    // WKWebsiteDataStore.nonPersistent：同目录的最后一个视图退出后，重开不应接回旧会话。
    KJar *a=[KJar new], *b=[KJar new];
    views=[@{@1:view(a),@2:view(a),@3:view(b)} mutableCopy];
    stores=[@{@"a":a,@"b":b} mutableCopy];
    shut(1);
    CHECK(stores[@"a"]==a);
    shut(2);
    CHECK(!stores[@"a"] && stores[@"b"]==b);
    shut(3);
    CHECK(!stores.count);
}
static void terminated(void) {
    // WKNavigationDelegate.webViewWebContentProcessDidTerminate：进程退出时已有决定和脚本答复在等。
    KWeb *s=view(nil);
    __block int cancelled=0;
    [s ask:Starting value:0 url:@"about:blank" decide:^(BOOL allow){ if (!allow) cancelled++; }];
    s.dialogs[@2]=^(id v,NSString *err){ if (!v) cancelled++; };
    s.replies[@3]=^(id v,NSString *err){ if (err) cancelled++; };
    [s push:HostCall tag:3 value:0 fields:@[]];
    [s webViewWebContentProcessDidTerminate:(id)[TestPage new]];
    CHECK(cancelled==3);
    CHECK(s.events.count==1 && ((const Packet *)s.events.firstObject.bytes)->op==RendererGone);
    [s close];
    CHECK(cancelled==3);
}
static void deferrals(void) {
    // SDK GetDeferral：消息已经取走，决定还在等 Complete。不能只数队列。
    KWeb *s=view(nil);
    __block int denied=0;
    for (int i=0;i<513;i++) {
        [s ask:AskPermission value:1 url:@"about:blank" decide:^(BOOL allow){ if (!allow) denied++; }];
        [s.events removeAllObjects];
    }
    CHECK(denied==1 && s.choices.count==512);
    [s close];
    CHECK(denied==513);
}
static void cookies(void) {
    KJar *jar=[KJar new];
    TestStore *store=[TestStore new];
    jar.store=(id)store; jar.queue=[NSMutableArray array];
    KWeb *s=view(jar);
    Packet get={.op=GetJar,.tag=7};
    CHECK(act(s,&get,@[@""]));
    for (int i=0;i<512;i++) [s push:Received tag:0 value:0 fields:@[]];
    store.result(@[]); store.result=nil;
    const Packet *p=s.events.lastObject.bytes;
    CHECK(s.events.count==512 && p->op==JarEnd && p->tag==7 && !p->value);
    CHECK(!act(s,&get,@[@""]));
}
static void messages(void) {
    // SDK IsWebMessageEnabled、AreHostObjectsAllowed 和 WKScriptMessageHandlerWithReply。
    KWeb *s=view(nil);
    TestMessage *m=[TestMessage new];
    m.mainFrame=YES;
    m.body=@[@"message",@{@"ok":@1}];
    __block unsigned replies=0;
    Response reply=^(id value,NSString *error){ replies++; };
    void (^post)(void)=^{
        [s userContentController:(id)m didReceiveScriptMessage:(id)m replyHandler:reply];
    };
    post();
    CHECK(s.events.count==1 && ((const Packet *)s.events.firstObject.bytes)->op==Received);
    m.mainFrame=NO; post();
    m.mainFrame=YES; s.flags=0; post();
    s.hosts=[NSMutableSet setWithObject:@"calc"];
    m.body=@[@"call",@"calc",@"run"]; post();
    s.flags=127;
    m.body=@[@"message",[@"x" stringByPaddingToLength:60001 withString:@"x" startingAtIndex:0]]; post();
    m.body=@[@"message"]; post();
    CHECK(s.events.count==1 && replies==6);
    m.body=@[@"call",@"calc",@"run",@"a",@1]; post();
    CHECK(s.events.count==2 && s.replies.count==1 && replies==6);
    [s close];
    CHECK(replies==7 && !s.replies.count && !s.events.count);
}
static void certificate(void) {
    // Foundation URL Loading System：系统已拒绝的导航要先报失败完成，再通知证书错误。
    KWeb *s=view(nil);
    s.navigations=[NSMapTable strongToStrongObjectsMapTable];
    id nav=[NSObject new];
    [s.navigations setObject:@7 forKey:nav];
    NSURL *url=[NSURL URLWithString:@"https://example.invalid/"];
    NSError *error=[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorServerCertificateUntrusted
        userInfo:@{NSURLErrorFailingURLErrorKey:url}];
    [s webView:(id)[TestPage new] didFailProvisionalNavigation:nav withError:error];
    const Packet *a=s.events.firstObject.bytes,*b=s.events.lastObject.bytes;
    CHECK(s.events.count==2 && a->op==Finished && a->tag==7 && a->value==5 &&
        b->op==BadCertificate && b->tag==7 && b->value==5);
}
static void pressure(void) {
    // SDK ExecuteScript、CapturePreview、GetCookies：接单后要能交回完成通知。
    KWeb *s=view(nil);
    TestPage *page=[TestPage new];
    s.page=(id)page;
    NSString *big=[@"x" stringByPaddingToLength:60001 withString:@"x" startingAtIndex:0];
    CHECK(![s push:Received tag:0 value:0 fields:@[big]]);
    CHECK(![s push:Received tag:0 value:0 fields:@[@"a\0b"]]);
    Packet bad={.op=Json};
    CHECK(!act(s,&bad,@[@"{"]));
    Packet script={.op=Evaluate,.tag=1}, image={.op=Preview,.tag=2};
    CHECK(act(s,&script,@[@"1"]));
    CHECK(act(s,&image,@[@""]));
    for (int i=0;i<600;i++) [s push:Received tag:0 value:0 fields:@[]];
    CHECK(s.events.count==510);
    page.result(big,nil); page.result=nil;
    page.snapshot(nil,nil); page.snapshot=nil;
    CHECK(s.events.count==512);
    if (s.events.count==512) {
        const Packet *p=s.events[510].bytes,*q=s.events[511].bytes;
        CHECK(p->op==Evaluated && p->tag==1 && p->text[0]=='n');
        CHECK(q->op==PreviewEnd && q->tag==2 && !q->value);
    }
    CHECK(!act(s,&script,@[@"1"]));
    s.page=nil;
}
// WKNavigationDelegate、WKDownloadDelegate、WKWebView.createPDF。只保留请求和回调，永不发出请求。
static void transport(void) {
    KWeb *s=view(nil);
    TestPage *page=[TestPage new]; s.page=(id)page;
    Packet pdf={.op=PrintPdf,.tag=9};
    CHECK(act(s,&pdf,@[@""]) && s.reserved==1);
    NSMutableData *data=[NSMutableData dataWithLength:WV_REPLY+3];
    page.pdf(data,nil); page.pdf=nil;
    CHECK(s.events.count==3 && s.reserved==0);
    const Packet *first=s.events.firstObject.bytes,*end=s.events.lastObject.bytes;
    CHECK(first && end && first->op==PdfData && first->value==WV_REPLY-sizeof(Packet) &&
          end->op==PdfEnd && end->value==1 && end->tag==9);
    [s.events removeAllObjects];
    CHECK(act(s,&pdf,@[@""]));
    for (int i=0;i<511;i++) [s push:Received tag:0 value:0 fields:@[]];
    page.pdf(data,nil); page.pdf=nil;
    end=s.events.lastObject.bytes;
    CHECK(end && end->op==PdfEnd && !end->value && s.events.count==512 && !s.reserved);
    [s.events removeAllObjects];
    CHECK([decoded(@"610062") isEqual:[NSData dataWithBytes:"a\0b" length:3]]);
    CHECK(!decoded(@"aa0") && !decoded(@"xy"));
    CHECK(!headerFields(@"bad\r\n") && [headerFields(@"X: one\r\n")[@"X"] isEqual:@"one"]);
    Packet req={.op=SendRequest};
    CHECK(act(s,&req,(@[@"https://example.invalid/a",@"POST",@"X: one\r\n",@"610062"])));
    CHECK([page.request.HTTPMethod isEqual:@"POST"] && [encoded(page.request.HTTPBody) isEqual:@"610062"]);
    __block int cancelled=0;
    s.requests[@3]=page.request;
    s.choices[@3]=^(BOOL allow){ if (!allow) cancelled++; };
    Packet rewrite={.op=RewriteRequest,.tag=3};
    CHECK(!act(s,&rewrite,(@[@"https://elsewhere.invalid/",@"POST",@"",@""])));
    CHECK(!act(s,&rewrite,(@[@"keainie-file://c/test",@"GET",@"",@""])));
    CHECK(!cancelled);
    CHECK(act(s,&rewrite,(@[@"https://example.invalid/b",@"GET",@"X: two\r\n",@""])));
    CHECK(cancelled==1 && [page.request.URL.path isEqual:@"/b"] && !page.request.HTTPBody);
    CHECK([[page.request valueForHTTPHeaderField:@"X"] isEqual:@"two"]);
    s.replacement=nil;
    s.requests[@5]=page.request; s.choices[@5]=^(BOOL allow){ if (!allow) cancelled++; };
    Packet supply={.op=SupplyResponse,.tag=5,.value=201};
    CHECK(act(s,&supply,(@[@"Created",@"",@"Content-Type: text/plain\r\n",@"610062"])));
    CHECK(cancelled==2 && [page.request.URL.scheme isEqual:@"keainie-response"]);
    CHECK(s.synthetic.statusCode==201 && [encoded(s.payload) isEqual:@"610062"]);
    CHECK(!act(s,&supply,(@[@"Created",@"",@"",@""])));
    TestTask *task=[TestTask new]; task.request=page.request;
    [s webView:(id)page startURLSchemeTask:(id)task];
    CHECK(task.response.statusCode==201 && [encoded(task.data) isEqual:@"610062"] && task.success==1 && !task.failed);
    const Packet *received=s.events.lastObject.bytes;
    CHECK(received && received->op==ResponseReceived && received->value==201 && received->tag==5);
    TestTask *again=[TestTask new]; again.request=page.request;
    [s webView:(id)page startURLSchemeTask:(id)again];
    CHECK(!again.success && again.failed==1 && !again.data);
    NSURLResponse *response=[[NSURLResponse alloc] initWithURL:[NSURL URLWithString:@"https://example.invalid/"]
        MIMEType:@"text/plain" expectedContentLength:73 textEncodingName:nil];
    id download=[NSObject new];
    [s download:download decideDestinationUsingResponse:response suggestedFilename:@"../file.txt"
        completionHandler:^(NSURL *dest){ if (!dest) cancelled++; }];
    CHECK(s.reserved==1 && s.downloads.count==1);
    CHECK([s download:@(s.serial) save:NO]);
    CHECK(!s.reserved && !s.downloads.count && cancelled==3 && ![s download:@(s.serial) save:NO]);
    [s download:download decideDestinationUsingResponse:response suggestedFilename:@"file.txt"
        completionHandler:^(NSURL *dest){ if (!dest) cancelled++; }];
    [s webViewWebContentProcessDidTerminate:(id)page];
    CHECK(!s.reserved && !s.downloads.count && cancelled==4 && !s.synthetic);
    s.page=nil; [s close];
    if (!failures) puts("替身通过，POST、同源改写、跨站拒绝、替换响应、下载取消、PDF 分块和满队列");
}
// WKDownload.cancel 的完成块可以迟到。替身也能在 cancel 返回前送来最后一条委托消息。
@interface TestDownload : NSObject
@property(copy) void (^completion)(NSData *);
@property(weak) KWeb *finishDuringCancel;
@property int cancellations;
@end
@implementation TestDownload
- (void)cancel:(void (^)(NSData *))completion {
    self.cancellations++;
    self.completion=completion;
    [self.finishDuringCancel downloadDidFinish:(id)self];
}
@end

// ADR 0366。只在本题临时目录写测试字节，模拟 WebKit 拿到目的地后才开始写。
static NSURL *beginDownload(KWeb *s,TestDownload *task) {
    NSURLResponse *response=[[NSURLResponse alloc] initWithURL:[NSURL URLWithString:@"https://example.invalid/"]
        MIMEType:@"application/octet-stream" expectedContentLength:-1 textEncodingName:nil];
    __block NSURL *file=nil;
    [s download:(id)task decideDestinationUsingResponse:response suggestedFilename:@"test.bin"
        completionHandler:^(NSURL *dest){ file=dest; }];
    CHECK(s.events.count==1 && s.reserved==1);
    [s.events removeAllObjects];
    CHECK([s download:@(s.serial) save:YES]);
    CHECK(file && ![NSFileManager.defaultManager fileExistsAtPath:file.path]);
    return file;
}
static void checkDownload(KWeb *s,NSData *expected) {
    CHECK(!s.reserved && !s.downloads.count && !s.destinations.count && !s.downloadDirs.count);
    const Packet *last=s.events.lastObject.bytes;
    CHECK(last && last->op==DownloadEnd && last->tag==s.serial && last->value==(expected!=nil));
    NSMutableData *body=[NSMutableData data];
    for (NSData *event in s.events) {
        if (event==s.events.lastObject) break;
        const Packet *p=event.bytes;
        CHECK(p->op==DownloadData && p->tag==s.serial && p->value==event.length-sizeof(Packet));
        [body appendBytes:p->text length:event.length-sizeof(Packet)];
    }
    CHECK(expected ? [body isEqual:expected] : !body.length);
}
static void failDownload(KWeb *s,TestDownload *task) {
    NSError *error=[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCancelled userInfo:nil];
    [s download:(id)task didFailWithError:error resumeData:nil];
}
static void movedDownload(BOOL success) {
    KWeb *s=view(nil);
    TestDownload *task=[TestDownload new];
    NSURL *file=beginDownload(s,task);
    if (!file) return;
    NSFileManager *fm=NSFileManager.defaultManager;
    NSURL *dir=file.URLByDeletingLastPathComponent;
    NSURL *moved=[dir URLByAppendingPathExtension:@"moved"];
    NSData *own=[NSData dataWithBytes:"a\0b" length:3], *other=[NSData dataWithBytes:"keep" length:4];
    CHECK([own writeToURL:file options:NSDataWritingWithoutOverwriting error:nil]);
    CHECK([fm moveItemAtURL:dir toURL:moved error:nil]);
    CHECK([fm createDirectoryAtURL:dir withIntermediateDirectories:NO attributes:nil error:nil]);
    CHECK([other writeToURL:file options:NSDataWritingWithoutOverwriting error:nil]);
    if (success) [s downloadDidFinish:(id)task];
    else failDownload(s,task);
    checkDownload(s,success?own:nil);
    CHECK([[NSData dataWithContentsOfURL:file] isEqual:other]);
    CHECK(![fm fileExistsAtPath:moved.path]);
    // 仅清本题创建的两个文件和空目录，失败时也不递归删。
    unlink(file.fileSystemRepresentation); rmdir(dir.fileSystemRepresentation);
    unlink([moved URLByAppendingPathComponent:@"data"].fileSystemRepresentation); rmdir(moved.fileSystemRepresentation);
}
static void cancelDownload(BOOL closing) {
    KWeb *s=view(nil);
    TestDownload *task=[TestDownload new];
    NSURL *file=beginDownload(s,task);
    if (!file) return;
    NSData *part=[NSData dataWithBytes:"part" length:4];
    CHECK([part writeToURL:file options:NSDataWritingWithoutOverwriting error:nil]);
    if (closing) [s close];
    else {
        task.finishDuringCancel=s;
        CHECK([s download:@(s.serial) save:NO]);
        CHECK(![s download:@(s.serial) save:NO]);
    }
    CHECK(task.cancellations==1 && task.completion);
    if (task.completion) { task.completion(nil); task.completion=nil; }
    [s downloadDidFinish:(id)task];
    failDownload(s,task);
    if (closing) CHECK(!s.events.count && !s.reserved && !s.downloads.count && !s.downloadDirs.count);
    else checkDownload(s,nil);
    CHECK(![NSFileManager.defaultManager fileExistsAtPath:file.URLByDeletingLastPathComponent.path]);
}
// Apple WKDownload.cancel、rename(2)。取消完成前，原件另存，目录里已经换成同名新稿。
static void replacedDuringCancel(BOOL inPlace) {
    KWeb *s=view(nil);
    TestDownload *task=[TestDownload new];
    NSURL *file=beginDownload(s,task);
    if (!file) return;
    NSURL *saved=[file URLByAppendingPathExtension:@"saved"];
    NSData *part=[NSData dataWithBytes:"part" length:4], *other=[NSData dataWithBytes:"keep" length:4];
    CHECK([part writeToURL:file options:NSDataWritingWithoutOverwriting error:nil]);
    CHECK([s download:@(s.serial) save:NO]);
    if (inPlace) {
        // Apple pwrite(2)、futimens(2)。保留文件号与长度，写入时间也可以被设回去。
        int fd=open(file.fileSystemRepresentation,O_WRONLY);
        struct stat before;
        CHECK(fd>=0);
        if (fd>=0 && !fstat(fd,&before)) {
            struct timespec times[]={before.st_atimespec,before.st_mtimespec};
            CHECK(pwrite(fd,other.bytes,other.length,0)==(ssize_t)other.length);
            CHECK(!futimens(fd,times));
        }
        if (fd>=0) close(fd);
    } else {
        CHECK([NSFileManager.defaultManager moveItemAtURL:file toURL:saved error:nil]);
        CHECK([other writeToURL:file options:NSDataWritingWithoutOverwriting error:nil]);
    }
    CHECK(task.completion!=nil);
    if (task.completion) { task.completion(nil); task.completion=nil; }
    checkDownload(s,nil);
    CHECK([[NSData dataWithContentsOfURL:file] isEqual:other]);
    if (!inPlace) CHECK([[NSData dataWithContentsOfURL:saved] isEqual:part]);
    unlink(file.fileSystemRepresentation); unlink(saved.fileSystemRepresentation);
    rmdir(file.URLByDeletingLastPathComponent.fileSystemRepresentation);
}

// Apple link(2)、fstat(2)。有另一个名字的文件不能当作独占的下载稿交给程序或清理。
static void linkedDownload(void) {
    KWeb *s=view(nil);
    TestDownload *task=[TestDownload new];
    NSURL *file=beginDownload(s,task);
    if (!file) return;
    NSURL *other=[file URLByAppendingPathExtension:@"other"];
    NSData *text=[NSData dataWithBytes:"keep" length:4];
    CHECK([text writeToURL:other options:NSDataWritingWithoutOverwriting error:nil]);
    CHECK(!link(other.fileSystemRepresentation,file.fileSystemRepresentation));
    [s downloadDidFinish:(id)task];
    checkDownload(s,nil);
    CHECK([[NSData dataWithContentsOfURL:file] isEqual:text]);
    CHECK([[NSData dataWithContentsOfURL:other] isEqual:text]);
    unlink(file.fileSystemRepresentation); unlink(other.fileSystemRepresentation);
    rmdir(file.URLByDeletingLastPathComponent.fileSystemRepresentation);
}

// ADR 0366 的回传上限针对实际字节数。稀疏文件只在尾部写一个标记，跨块核对。
static void sizedDownload(NSUInteger length,BOOL full) {
    KWeb *s=view(nil);
    TestDownload *task=[TestDownload new];
    NSURL *file=beginDownload(s,task);
    if (!file) return;
    int fd=open(file.fileSystemRepresentation,O_WRONLY|O_CREAT|O_EXCL,0600);
    CHECK(fd>=0);
    if (fd>=0) {
        if (length) CHECK(pwrite(fd,"!",1,(off_t)length-1)==1);
        close(fd);
    }
    if (full) for (int i=0;i<511;i++) CHECK([s push:Received tag:0 value:0 fields:@[]]);
    [s downloadDidFinish:(id)task];
    if (full) {
        CHECK(s.events.count==512);
        if (s.events.count==512) [s.events removeObjectsInRange:NSMakeRange(0,511)];
    }
    NSMutableData *expected=nil;
    if (!full && length<=32*1024*1024) {
        expected=[NSMutableData dataWithLength:length];
        if (length) ((char *)expected.mutableBytes)[length-1]='!';
    }
    checkDownload(s,expected);
    CHECK(![NSFileManager.defaultManager fileExistsAtPath:file.URLByDeletingLastPathComponent.path]);
}
// 旧任务取消后，下一份已经开始。模拟最后的写入和取消完成交错，不靠睡眠猜时序。
static void nextDownload(void) {
    KWeb *s=view(nil);
    TestDownload *old=[TestDownload new], *next=[TestDownload new];
    NSURL *first=beginDownload(s,old);
    if (!first) return;
    CHECK([s download:@(s.serial) save:NO]);
    checkDownload(s,nil);
    [s.events removeAllObjects];
    NSURL *second=beginDownload(s,next);
    if (!second) return;
    NSData *own=[NSData dataWithBytes:"new" length:3];
    CHECK([own writeToURL:second options:NSDataWritingWithoutOverwriting error:nil]);
    CHECK([[NSData data] writeToURL:first options:NSDataWritingWithoutOverwriting error:nil]);
    CHECK(old.completion!=nil);
    if (old.completion) { old.completion(nil); old.completion=nil; }
    [s downloadDidFinish:(id)old];
    CHECK(s.reserved==1 && !s.events.count && s.downloads.count==1);
    [s downloadDidFinish:(id)next];
    checkDownload(s,own);
    CHECK(![NSFileManager.defaultManager fileExistsAtPath:first.URLByDeletingLastPathComponent.path]);
    CHECK(![NSFileManager.defaultManager fileExistsAtPath:second.URLByDeletingLastPathComponent.path]);
}
int main(void) {
    @autoreleasepool {
        sessions(); messages(); certificate(); terminated(); deferrals(); pressure(); cookies(); transport();
        movedDownload(YES); movedDownload(NO); cancelDownload(NO); cancelDownload(YES);
        replacedDuringCancel(NO); replacedDuringCancel(YES); linkedDownload();
        nextDownload(); sizedDownload(0,NO); sizedDownload(1,YES);
        sizedDownload(32*1024*1024,NO); sizedDownload(32*1024*1024+1,NO);
        if (!failures) puts("下载换目录、取消重入、关闭、迟到通知、空文件、满队列和 32 MiB 边界通过");
        if (!failures) puts("会话、消息开关、证书失败、进程退出、延迟答复、坏 JSON、长度和队列上限通过");
        return failures!=0;
    }
}
