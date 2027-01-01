// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。用委托替身和临时下载目录，绝不创建 WKWebView、窗口，也不连外面。
#import "../crates/host/src/cocoa/webview.m"
#include <stdio.h>
#include <arpa/inet.h>
#include <sys/socket.h>
#include <unistd.h>

@interface TestPage : NSObject
@property(copy) void (^pdf)(NSData *,NSError *);
@property(copy) NSURLRequest *request;
@property(copy) void (^result)(id,NSError *);
@property(copy) void (^snapshot)(NSImage *,NSError *);
@end
@implementation TestPage
- (id)window { return nil; }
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

static size_t testDrive(uint8_t letter,char *out,size_t room) {
    const char *folder=getenv("KEAINIE_TEST_DRIVE");
    return letter=='Q' && folder?strlcpy(out,folder,room):0;
}
static NSData *utf8(NSString *s) { return [s dataUsingEncoding:NSUTF8StringEncoding]; }
static KWeb *view(KJar *jar) {
    KWeb *s=[KWeb new];
    s.jar=jar ?: [KJar new];
    s.requests=[NSMutableDictionary dictionary]; s.downloads=[NSMutableDictionary dictionary];
    s.downloadDirs=[NSMutableDictionary dictionary]; s.destinations=[NSMutableDictionary dictionary];
    s.events=[NSMutableArray array];
    s.dialogs=[NSMutableDictionary dictionary];
    s.replies=[NSMutableDictionary dictionary];
    s.choices=[NSMutableDictionary dictionary];
    s.asks=[NSMutableDictionary dictionary];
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
    CHECK(act(s,&get,(@[@"",@"",@"",@""])));
    for (int i=0;i<512;i++) [s push:Received tag:0 value:0 fields:@[]];
    store.result(@[]); store.result=nil;
    const Packet *p=s.events.lastObject.bytes;
    CHECK(s.events.count==512 && p->op==JarEnd && p->tag==7 && !p->value);
    CHECK(!act(s,&get,(@[@"",@"",@"",@""])));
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
    CHECK(s.events.count==2 && replies==6);
    m.body=@[@"call",@"calc",@"run",@"a",@1]; post();
    CHECK(s.events.count==3 && s.replies.count==1 && replies==6);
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
    NSString *big=[@"x" stringByPaddingToLength:200001 withString:@"x" startingAtIndex:0];
    // 一次带不下的整包，一片一片交出去再拼回来（ADR 0403）。
    CHECK([s push:Received tag:9 value:0 fields:@[big]]);
    NSData *whole=s.events.firstObject;
    s.tid=3; views=[@{@1:s} mutableCopy];
    NSMutableData *joined=[NSMutableData data], *part=[NSMutableData dataWithLength:WV_REPLY];
    Packet poll={.op=Poll,.view=1};
    for (uint32_t n;(n=keainie_web(&poll,sizeof(poll),part.mutableBytes,WV_REPLY,nil,1,3));) {
        const Packet *q=part.bytes;
        CHECK(q->op==Part && q->tag==whole.length && q->value==joined.length);
        [joined appendBytes:q->text length:n-sizeof(Packet)];
    }
    CHECK([joined isEqual:whole] && !s.events.count);
    // 反过来，切成两片送进来的一条命令。
    NSMutableData *set=[NSMutableData dataWithLength:sizeof(Packet)+8];
    ((Packet *)set.mutableBytes)->op=WatchMenu; ((Packet *)set.mutableBytes)->view=1; ((Packet *)set.mutableBytes)->value=1;
    for (int i=0;i<2;i++) {
        NSMutableData *piece=[NSMutableData dataWithLength:sizeof(Packet)];
        *(Packet *)piece.mutableBytes=(Packet){.op=Piece,.view=1,.tag=(uint32_t)set.length,.value=i?40:0};
        [piece appendData:[set subdataWithRange:i?NSMakeRange(40,set.length-40):NSMakeRange(0,40)]];
        CHECK(!s.watchMenu && keainie_web(piece.bytes,piece.length,NULL,0,nil,1,3)==1);
    }
    CHECK(s.watchMenu);
    views=nil;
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
        CHECK(p->op==Evaluated && p->tag==1 && p->text[0]=='"');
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
    Packet supply={.op=SupplyResponse,.tag=5,.value=201};
    // ADR 0403：放行原来那次导航，回答记着。这里用磁盘文件那条路取，不开监听。
    __block int allowed=0;
    NSURLRequest *disk=[NSURLRequest requestWithURL:[NSURL URLWithString:@"keainie-file://c/test"]];
    s.requests[@5]=disk; s.choices[@5]=^(BOOL allow){ allowed+=allow; };
    s.blob=[NSData dataWithBytes:"a\0b" length:3];
    CHECK(act(s,&supply,(@[@"Created",@"",@"Content-Type: text/plain\r\n",@""])));
    CHECK(allowed==1 && s.given.code==201 && [encoded(s.given.body) isEqual:@"610062"] && [s.given.url isEqual:disk.URL]);
    CHECK(!act(s,&supply,(@[@"Created",@"",@"",@""])));
    s.active=5; s.allowedLocal=disk.URL;
    TestTask *task=[TestTask new]; task.request=disk;
    [s webView:(id)page startURLSchemeTask:(id)task];
    CHECK(task.response.statusCode==201 && [encoded(task.data) isEqual:@"610062"] && task.success==1 && !task.failed);
    const Packet *received=s.events.lastObject.bytes;
    CHECK(received && received->op==ResponseReceived && received->value==201 && received->tag==5);
    TestTask *again=[TestTask new]; again.request=disk;
    [s webView:(id)page startURLSchemeTask:(id)again];
    CHECK(!again.success && again.failed==1 && !again.data);
    NSURLResponse *response=[[NSURLResponse alloc] initWithURL:[NSURL URLWithString:@"https://example.invalid/"]
        MIMEType:@"text/plain" expectedContentLength:73 textEncodingName:nil];
    id download=[NSObject new];
    [s download:download decideDestinationUsingResponse:response suggestedFilename:@"../file.txt"
        completionHandler:^(NSURL *dest){ if (!dest) cancelled++; }];
    CHECK(s.reserved==1 && s.downloads.count==1);
    CHECK([s download:@(s.serial) save:NO]);
    CHECK(!s.reserved && !s.downloads.count && cancelled==2 && ![s download:@(s.serial) save:NO]);
    [s download:download decideDestinationUsingResponse:response suggestedFilename:@"file.txt"
        completionHandler:^(NSURL *dest){ if (!dest) cancelled++; }];
    [s webViewWebContentProcessDidTerminate:(id)page];
    CHECK(!s.reserved && !s.downloads.count && cancelled==3 && !s.given);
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
// WHATWG《URL Standard》4.5「file state」那几节的写法，和本地页能取到哪里。
static void localPages(void) {
    struct { NSString *in,*out; } rows[]={
        {@"file:///C:/site/disk.html",@"file:///C:/site/disk.html"},{@"file:/Z:/a/b.html?x=1#y",@"file:///Z:/a/b.html?x=1#y"},
        {@"FILE:c:/a.html",@"file:///C:/a.html"},{@"file://C:/a.html",@"file:///C:/a.html"},{@"file:////C|/a.html",@"file:///C:/a.html"},
        {@"file:\\\\\\C:\\a b\\c.html?q=\\",@"file:///C:/a%20b/c.html?q=%5C"},{@"file://localhost/D:/a.html",@"file:///D:/a.html"},
        {@"file:///C:/a%20b/%E4%B8%AD.html",@"file:///C:/a%20b/%E4%B8%AD.html"},
        {@"file://server/share/a.html",nil},{@"file:///etc/passwd",nil},{@"file:///C:",nil},{@"file:",nil},{@"https://a/",nil}};
    for (unsigned i=0;i<sizeof(rows)/sizeof(*rows);i++) {
        NSURL *u=localURL(rows[i].in);
        NSString *got=u?external(u):nil;
        if (got!=rows[i].out && ![got isEqual:rows[i].out]) { printf("地址 %s 成了 %s\n",rows[i].in.UTF8String,got.UTF8String ?: "-"); failures++; }
    }
    struct { NSString *page,*want; BOOL ok; } near[]={
        {@"c/Program Files/App/web/guide/0/index.html",@"c/program files/app/web/include/x.js",YES},
        {@"c/Program Files/App/web/index.html",@"c/Program Files/Other/x.js",NO},
        {@"z/Users/me/Downloads/App/ui/a.html",@"z/Users/me/Downloads/App/x.js",YES},
        {@"z/Users/me/Downloads/a.html",@"z/Users/me/Downloads/a_files/x.png",YES},
        {@"z/Users/me/Downloads/b/a.html",@"z/Users/me/Downloads/x.png",NO},
        {@"z/Users/me/Downloads/a.html",@"z/Users/me/Pictures/x.png",NO},{@"z/Users/me/a/a.html",@"z/Users/me/b.png",NO},
        {@"c/users/u/AppData/Local/App/ui/a.html",@"c/users/u/AppData/Local/App/lib/x.js",YES},
        {@"c/users/u/AppData/Local/App/a.html",@"c/users/u/AppData/Local/Mail/x.js",NO},
        {@"z/Volumes/Disk/a/a.html",@"z/Volumes/Disk/x.js",NO},{@"c/site/a.html",@"c/x.js",NO},{@"c/a.html",@"c/site/x.js",YES},
        {@"c/site/a.html",@"d/site/x.js",NO}};
    for (unsigned i=0;i<sizeof(near)/sizeof(*near);i++) {
        NSURL *(^at)(NSString *)=^(NSString *s){ return [NSURLComponents componentsWithString:[@"keainie-file://" stringByAppendingString:s]].URL; };
        if (within(at(near[i].page),at(near[i].want))!=near[i].ok) { printf("范围 %s → %s\n",near[i].page.UTF8String,near[i].want.UTF8String); failures++; }
    }
    // 盘从盘符表来。链接不跟，没有的盘、夹子、越过根的都不给。
    NSString *root=[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
    NSFileManager *files=NSFileManager.defaultManager;
    [files createDirectoryAtPath:[root stringByAppendingPathComponent:@"ui/js"] withIntermediateDirectories:YES attributes:nil error:nil];
    [utf8(@"ok") writeToFile:[root stringByAppendingPathComponent:@"ui/js/a b.js"] atomically:NO];
    symlink("js/a b.js",[root stringByAppendingPathComponent:@"ui/link.js"].fileSystemRepresentation);
    setenv("KEAINIE_TEST_DRIVE",root.fileSystemRepresentation,1);
    keainie_web_drives(testDrive);
    CHECK([fileData(@"q:\\",localURL(@"file:///Q:/ui/js/a b.js")) isEqual:utf8(@"ok")]);
    CHECK([fileData(@"Q:\\ui\\",[NSURL URLWithString:@"https://app.example/js/a%20b.js"]) isEqual:utf8(@"ok")]);
    CHECK([fileData(@"Q:\\ui",[NSURL URLWithString:@"https://app.example/js/a%20b.js"]) isEqual:utf8(@"ok")]);
    CHECK(!fileData(@"q:\\",localURL(@"file:///Q:/ui/link.js")) && !fileData(@"q:\\",localURL(@"file:///Q:/ui/js")) &&
        !fileData(@"r:\\",localURL(@"file:///R:/ui/js/a b.js")) && !fileData(@"q:\\",localURL(@"file:///Q:/ui/%2e%2e/ui/js/a b.js")));
    keainie_web_drives(NULL);
    [files removeItemAtPath:root error:nil];
}
static void names(void) {
    // ADR 0403。认领哪些主机、往代理送哪些域名、IP 地址怎么换名，全是算出来的，不开监听。
    KJar *jar=[KJar new];
    KWeb *s=view(jar);
    views=[@{@1:s} mutableCopy];
    jar.taken=[NSMutableSet setWithObject:@"wails.app"];
    jar.names=[NSSet setWithObjects:@"0.0.0.1",@"localhost",nil];
    s.filters=@[@"https://0.0.0.1/*",@"http://tauri.*",@"https://*.cdn.example.com/x/*",@"https://dev.example:8443/*",@"file:///*",@"*.js"];
    struct { NSString *host; int port; KClaim want; } rows[]={{@"0.0.0.1.localhost",443,ClaimSecure},{@"0.0.0.10.localhost",443,ClaimNone},
        {@"0.0.0.10",443,ClaimNone},{@"tauri.localhost",80,ClaimPlain},{@"tauri.example",80,ClaimNone},{@"a.cdn.example.com",443,ClaimSecure},
        {@"example.com",443,ClaimNone},{@"dev.example",8443,ClaimSecure},{@"dev.example",443,ClaimNone},{@"wails.app",80,ClaimPlain}};
    for (unsigned i=0;i<sizeof(rows)/sizeof(*rows);i++) {
        KClaim got=[jar claim:rows[i].host port:rows[i].port];
        if (got!=rows[i].want) { printf("认领 %s:%d 答 %d\n",rows[i].host.UTF8String,rows[i].port,got); failures++; }
    }
    CHECK([tail(@"*.cdn.example.com") isEqual:@"cdn.example.com"] && [tail(@"tauri.*") isEqual:@"localhost"] && [tail(@"a*.com") isEqual:@"localhost"]);
    CHECK([[jar toPage:@"<a href='https://0.0.0.1/x'>https:\\/\\/0.0.0.1 https://0.0.0.10/ http://localhost:5/"] isEqual:
        @"<a href='https://0.0.0.1.localhost/x'>https:\\/\\/0.0.0.1.localhost https://0.0.0.10/ http://localhost.localhost:5/"]);
    CHECK([[jar toHost:@"[\"https://0.0.0.1.localhost/x\"]"] isEqual:@"[\"https://0.0.0.1/x\"]"]);
    CHECK([[jar pageURL:[NSURL URLWithString:@"https://0.0.0.1/a?b#c"]].absoluteString isEqual:@"https://0.0.0.1.localhost/a?b#c"]);
    localPages();
    CHECK([external([NSURL URLWithString:@"https://0.0.0.1.localhost/a"]) isEqual:@"https://0.0.0.1/a"] &&
        [external([NSURL URLWithString:@"http://tauri.localhost/a"]) isEqual:@"http://tauri.localhost/a"]);
    // 用户代理上的记号：只垫括号外的空格，六十四扇各不相同，压掉多的空格就是原样；没有空格可垫的不动。
    NSMutableSet *marks=[NSMutableSet set];
    for (unsigned i=0;i<64;i++) {
        NSString *sent=marked(@WV_AGENT,i);
        [marks addObject:sent];
        CHECK([sent containsString:@"(Macintosh; Intel Mac OS X 10_15_7)"] && [sent hasSuffix:@"(KHTML, like Gecko)"]);
        CHECK([[sent stringByReplacingOccurrencesOfString:@" +" withString:@" " options:NSRegularExpressionSearch range:NSMakeRange(0,sent.length)] isEqual:@WV_AGENT]);
    }
    CHECK(marks.count==64 && [marks containsObject:@WV_AGENT] && [marked(@"App/1",1) isEqual:@"App/1"]);
    views=nil;
    // 超长的安全策略放进 <meta>，放的位置不能让它失效：注释、引号里的「>」、没有 <head>、前面的 BOM。
    NSString *longest=[@"script-src 'self'" stringByPaddingToLength:16385 withString:@" 'a'" startingAtIndex:0];
    struct { NSString *before,*after; } pages[]={{@"<!doctype html>\n<!-- <head> --><HTML lang=\"a>b\"><head class='x>y'>",@"<script>1</script>"},
        {@"\u00EF\u00BB\u00BF<!DOCTYPE html>",@"<script>1</script><head>"},{@"",@"<header><head>"},{@"<html>",@"<body>"},{@"",@""}};
    for (unsigned i=0;i<sizeof(pages)/sizeof(*pages);i++) {
        NSMutableArray *headers=[@[@[@"X",longest],@[@"content-security-policy",[longest stringByAppendingString:@"; frame-ancestors \"&, img-src *"]]] mutableCopy];
        NSData *page=[[pages[i].before stringByAppendingString:pages[i].after] dataUsingEncoding:NSISOLatin1StringEncoding];
        NSString *made=[[NSString alloc] initWithData:movePolicy(page,headers) encoding:NSISOLatin1StringEncoding];
        NSString *want=[NSString stringWithFormat:@"%@<meta http-equiv=\"Content-Security-Policy\" content=\"%@; frame-ancestors &quot;&amp;\">"
            @"<meta http-equiv=\"Content-Security-Policy\" content=\" img-src *\">%@",pages[i].before,longest,pages[i].after];
        CHECK([made isEqual:want]);
        CHECK([headers[0][1] isEqual:longest] && [headers[1][1] isEqual:@" frame-ancestors \"&"]);
        headers=[@[@[@"Content-Security-Policy",@"script-src 'self'"]] mutableCopy];
        CHECK(movePolicy(page,headers)==page);
    }
    if (!failures) puts("认领主机、换名、安全策略和分片通过");
}
// 往代理送一段，收到 want 或对方关了为止。主线程在这中间照常转。
static NSString *talk(int port,NSString *text,NSString *want) {
    __block NSMutableString *got=[NSMutableString string];
    __block BOOL over=NO;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT,0),^{
        int fd=socket(AF_INET,SOCK_STREAM,0);
        struct sockaddr_in a={.sin_family=AF_INET,.sin_port=htons(port),.sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
        setsockopt(fd,SOL_SOCKET,SO_RCVTIMEO,&(struct timeval){3,0},sizeof(struct timeval));
        if (!connect(fd,(void *)&a,sizeof(a))) {
            write(fd,text.UTF8String,strlen(text.UTF8String));
            char b[2048];
            for (ssize_t n;(n=read(fd,b,sizeof(b)))>0;) {
                [got appendString:[[NSString alloc] initWithBytes:b length:n encoding:NSISOLatin1StringEncoding]];
                if ([got containsString:want]) break;
            }
        }
        close(fd);
        dispatch_async(dispatch_get_main_queue(),^{ over=YES; });
    });
    while (!over) [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
    return got;
}
static void proxy(void) {
    // ADR 0403：只听本机回环，没有口令的一样也问不到宿主。
    KNet *net=[[KNet alloc] initWithStore:nil];
    CHECK(net);
    int port=[[net valueForKey:@"port"] intValue];
    __block int asked=0, claimed=0;
    net.claim=^(NSString *host,int p){ claimed++; return [host isEqual:@"app.localhost"]?ClaimPlain:ClaimNone; };
    net.serve=^(KAsk *ask){
        asked++;
        CHECK([ask.url.absoluteString isEqual:@"http://app.localhost/a?b"] && [[ask header:@"x-one"] isEqual:@"1"] && ![ask header:@"Host"]);
        [ask status:200 reason:@"OK" headers:@[@[@"X-Two",@"2"]] length:2]; [ask write:utf8(@"hi")]; [ask end];
    };
    NSString *(^start)(NSString *,NSString *)=^(NSString *host,NSString *token){
        NSString *pass=[utf8([@"k:" stringByAppendingString:token]) base64EncodedStringWithOptions:0];
        return [NSString stringWithFormat:@"CONNECT %@ HTTP/1.1\r\nProxy-Authorization: Basic %@\r\n\r\n",host,pass];
    };
    NSString *token=[net valueForKey:@"token"], *get=@"GET /a?b HTTP/1.1\r\nHost: app.localhost\r\nX-One: 1\r\n\r\n";
    CHECK([talk(port,@"CONNECT app.localhost:80 HTTP/1.1\r\n\r\n",@"\r\n\r\n") hasPrefix:@"HTTP/1.1 407 "]);
    CHECK([talk(port,start(@"app.localhost:80",NSUUID.UUID.UUIDString),@"\r\n\r\n") hasPrefix:@"HTTP/1.1 407 "]);
    CHECK([talk(port,start(@"app.localhost:80",token.lowercaseString),@"\r\n\r\n") hasPrefix:@"HTTP/1.1 407 "]);
    CHECK([talk(port,get,@"\r\n\r\n") hasPrefix:@"HTTP/1.1 407 "]);
    CHECK(!asked && !claimed);
    NSString *got=talk(port,[start(@"app.localhost:80",token) stringByAppendingString:get],@"\r\n\r\nhi");
    CHECK([got hasPrefix:@"HTTP/1.1 200 "] && [got hasSuffix:@"X-Two: 2\r\nContent-Length: 2\r\n\r\nhi"] && asked==1);
    // 不归宿主答的原样转过去，宿主看不到。对面用另一份代理顶，它回的就是 407。
    KNet *far=[[KNet alloc] initWithStore:nil];
    got=talk(port,[start([NSString stringWithFormat:@"127.0.0.1:%@",[far valueForKey:@"port"]],token) stringByAppendingString:get],@"realm=\"k\"\r\nContent-Length: 0");
    CHECK([got containsString:@"HTTP/1.1 407 "] && asked==1);
    [far close]; [net close];
    if (!failures) puts("代理只认口令，不归宿主答的原样转过去");
}
int main(void) {
    @autoreleasepool {
        names(); proxy();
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
