// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。苹果 WKWebViewConfiguration、WKNavigationDelegate、WKUIDelegate、
// WKUserContentController、WKWebsiteDataStore、WKURLSchemeHandler。所有状态都在主线程。
// 没有默认数据存储、认证挑战委托、系统代理或本地监听端口。
#import <WebKit/WebKit.h>
#import <AppKit/AppKit.h>
#import <errno.h>
#import <fcntl.h>
#import <limits.h>
#import <sys/stat.h>
#import <unistd.h>
#import "../../../../dlls/webview/wire.h"

// ADR 0374。主线程从宿主取得按钮译文，ARC 保留副本。旧宿主没有传入译文时取消表单。
static NSString *acceptTitle, *cancelTitle;
static bool dialogRTL;
void keainie_web_language(const char *accept, const char *cancel, bool rtl) {
    acceptTitle=[NSString stringWithUTF8String:accept];
    cancelTitle=[NSString stringWithUTF8String:cancel];
    dialogRTL=rtl;
}

typedef void (^Decision)(BOOL);
typedef void (^Response)(id, NSString *);
// WKHTTPCookieStore 的操作异步完成。同一份 WKWebsiteDataStore 共用一条主线程队列，
// 不能把 setCookie 返回当成写完，也不能让下一次查询越过批量删除。
typedef void (^CookieWork)(dispatch_block_t);
@interface KJar : NSObject
@property(nonatomic,strong) WKWebsiteDataStore *store;
@property(nonatomic,strong) NSMutableArray<CookieWork> *queue;
@end
@implementation KJar
- (void)start {
    CookieWork work=self.queue.firstObject;
    if (!work) return;
    work(^{
        [self.queue removeObjectAtIndex:0];
        [self start];
    });
}
- (BOOL)enqueue:(CookieWork)work {
    if (self.queue.count>=512) return NO;
    [self.queue addObject:[work copy]];
    if (self.queue.count==1) [self start];
    return YES;
}
@end

@interface KWeb : NSObject <WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate, WKScriptMessageHandlerWithReply, WKURLSchemeHandler>
@property(nonatomic,strong) WKWebView *page;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSURLRequest *> *requests;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,WKDownload *> *downloads;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Decision> *destinations;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSFileHandle *> *downloadDirs;
@property(nonatomic,strong) NSURL *replacement;
@property(nonatomic,strong) NSHTTPURLResponse *synthetic;
@property(nonatomic,strong) NSData *payload;
@property(nonatomic,strong) NSString *displayURL, *activeMethod, *responseReason;
@property(nonatomic) BOOL watchMenu;
@property(nonatomic,strong) KJar *jar;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Response> *dialogs;
@property(nonatomic,strong) NSAlert *sheet;
@property(nonatomic) BOOL defaultDialogs;
@property(nonatomic,strong) NSMutableArray<NSData *> *events;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Decision> *choices;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Response> *replies;
@property(nonatomic,strong) NSMutableDictionary<NSString *,NSString *> *folders;
@property(nonatomic,strong) NSMutableDictionary<NSString *,NSString *> *scripts;
@property(nonatomic,strong) NSMutableArray<NSString *> *order;
@property(nonatomic,strong) NSMutableSet<NSString *> *hosts;
@property(nonatomic,strong) NSString *origin;
@property(nonatomic,strong) NSURL *requestedLocal, *requestedByHost;
@property(nonatomic,strong) NSURL *allowedLocal;
@property(nonatomic,strong) NSMapTable<WKNavigation *,NSNumber *> *navigations;
@property(nonatomic) unsigned serial, active, flags, reserved;
@property(nonatomic) uint64_t tid;
@property(nonatomic) double scale;
@property(nonatomic) BOOL closed, focused;
@property(nonatomic) unsigned hwnd;
@property(nonatomic) NSRect pixels;
@end
static NSMutableDictionary<NSNumber *,KWeb *> *views;
static NSMutableDictionary<NSString *,KJar *> *stores;

static NSString *json(id v) {
    if (!v || ![NSJSONSerialization isValidJSONObject:@[v]]) return @"null";
    NSData *d=[NSJSONSerialization dataWithJSONObject:v options:NSJSONWritingFragmentsAllowed error:nil];
    return d ? [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] : @"null";
}
static NSString *external(NSURL *url) {
    if ([url.scheme isEqual:@"keainie-file"]) {
        NSURLComponents *c=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:NO];
        c.scheme=@"file"; c.host=@""; c.percentEncodedPath=[@"/C:" stringByAppendingString:c.percentEncodedPath];
        return c.string;
    }
    if ([url.scheme isEqual:@"keainie-local"]) {
        NSURLComponents *c=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:NO];
        c.scheme=@"https";
        return c.string;
    }
    return url.absoluteString ?: @"about:blank";
}
static BOOL local(NSURL *url) {
    return [url.scheme isEqual:@"keainie-local"] || [url.scheme isEqual:@"keainie-file"];
}
static BOOL permitted(NSURL *url) {
    return [url.scheme isEqual:@"http"] || [url.scheme isEqual:@"https"] ||
        local(url) || [url.absoluteString isEqual:@"about:blank"];
}

// WKURLSchemeHandler 只答改写过的本地页和它自己的相对资源。每一级都从环境的 C 盘往下开。
// 不跟符号链接，不接受设备、目录、反斜线、编码出来的 NUL 或越过根的路径。
static NSData *fileData(NSString *folder, NSURL *url) {
    if (!folder || !url.path.length || [url.absoluteString containsString:@"%00"] || [url.path containsString:@"\\"]) return nil;
    NSDictionary *env=NSProcessInfo.processInfo.environment;
    NSString *root=env[@"KEAINIE_BASE_HOME"] ?: [env[@"KEAINIE_HOME"] stringByAppendingPathComponent:@"base"];
    if (![root isAbsolutePath] || ![url.path hasPrefix:@"/"]) return nil;
    int fd=open([root stringByAppendingPathComponent:@"drive_c"].fileSystemRepresentation,O_RDONLY|O_NOFOLLOW|O_DIRECTORY);
    if (fd<0) return nil;
    NSString *relative=[[folder stringByReplacingOccurrencesOfString:@"\\" withString:@"/"] stringByAppendingString:url.path ?: @""];
    if (!folder.length) relative=[relative substringFromIndex:1];
    NSArray *parts=[relative componentsSeparatedByString:@"/"];
    for (NSUInteger i=0;i<parts.count;i++) {
        NSString *name=parts[i];
        if (![name length] || [name isEqual:@"."] || [name isEqual:@".."] || [name containsString:@":"]) {
            close(fd); return nil;
        }
        int child=openat(fd,name.fileSystemRepresentation,O_RDONLY|O_NONBLOCK|O_NOFOLLOW|(i+1<parts.count?O_DIRECTORY:0));
        close(fd);
        if (child<0) return nil;
        fd=child;
    }
    struct stat st;
    if (fstat(fd,&st) || !S_ISREG(st.st_mode) || st.st_size>16*1024*1024) { close(fd); return nil; }
    NSFileHandle *file=[[NSFileHandle alloc] initWithFileDescriptor:fd closeOnDealloc:YES];
    NSData *data=[file readDataUpToLength:(NSUInteger)st.st_size error:nil];
    [file closeFile];
    return data;
}

// ADR 0366、macOS openat(2)、fstat(2)。WKDownload 拿路径，读回和清理只认当时打开的目录。
// 下载完成前不知道实际大小。只从同一份普通文件读，短读或超过回传上限都不给成功。
static const off_t downloadLimit=32*1024*1024;
// Apple openat(2)、fstatat(2)、link(2)。拿到的稿子须是本人的单名普通文件。
// 句柄一直留到清理，取消完成以前文件号不能被后来另存的文件复用。
static BOOL downloadFile(const struct stat *st) {
    return S_ISREG(st->st_mode) && st->st_uid==geteuid() && st->st_nlink==1;
}
// Apple stat(2)：同一文件也会被原地改写，等长写回并恢复修改时间仍会改变状态时间。
static BOOL sameDownload(NSFileHandle *dir,NSFileHandle *file,const struct stat *before) {
    struct stat own,now;
    return dir && file && !fstat(file.fileDescriptor,&own) && downloadFile(&own) &&
        !fstatat(dir.fileDescriptor,"data",&now,AT_SYMLINK_NOFOLLOW) && downloadFile(&now) &&
        own.st_dev==now.st_dev && own.st_ino==now.st_ino && now.st_size==before->st_size &&
        now.st_ctimespec.tv_sec==before->st_ctimespec.tv_sec &&
        now.st_ctimespec.tv_nsec==before->st_ctimespec.tv_nsec;
}
static NSFileHandle *openDownload(NSFileHandle *dir,BOOL *absent,struct stat *before) {
    struct stat st;
    if (!dir) return nil;
    if (fstatat(dir.fileDescriptor,"data",&st,AT_SYMLINK_NOFOLLOW)) {
        if (absent && errno==ENOENT) *absent=YES;
        return nil;
    }
    if (!downloadFile(&st)) return nil;
    int fd=openat(dir.fileDescriptor,"data",O_RDONLY|O_NONBLOCK|O_NOFOLLOW|O_CLOEXEC);
    if (fd<0) return nil;
    NSFileHandle *file=[[NSFileHandle alloc] initWithFileDescriptor:fd closeOnDealloc:YES];
    struct stat opened;
    if (fstat(fd,&opened) || !downloadFile(&opened) ||
        st.st_dev!=opened.st_dev || st.st_ino!=opened.st_ino) return nil;
    *before=opened;
    return file;
}
static NSData *downloadBytes(NSFileHandle *file) {
    if (!file) return nil;
    int fd=file.fileDescriptor;
    struct stat st;
    NSMutableData *data=nil;
    if (!fstat(fd,&st) && downloadFile(&st) && st.st_size>=0 && st.st_size<=downloadLimit) {
        data=[NSMutableData dataWithLength:(NSUInteger)st.st_size];
        for (NSUInteger at=0;at<data.length;) {
            ssize_t n=read(fd,(char *)data.mutableBytes+at,data.length-at);
            if (n<0 && errno==EINTR) continue;
            if (n<=0) { data=nil; break; }
            at+=n;
        }
        if (fstat(fd,&st) || st.st_size!=(off_t)data.length) data=nil;
    }
    return data;
}
// macOS unlinkat(2)、fcntl(2) F_GETPATH。目录移了位置就按现在的名字核对，只收空目录。
static void discardDownload(NSFileHandle *dir,NSFileHandle *file,const struct stat *before) {
    if (!dir) return;
    int fd=dir.fileDescriptor;
    if (sameDownload(dir,file,before)) unlinkat(fd,"data",0);
    [file closeAndReturnError:nil];
    char path[PATH_MAX];
    struct stat own,now;
    if (!fcntl(fd,F_GETPATH,path) && !fstat(fd,&own) && !lstat(path,&now) &&
        own.st_dev==now.st_dev && own.st_ino==now.st_ino) rmdir(path);
    [dir closeAndReturnError:nil];
}

@implementation KWeb
// SDK ExecuteScript、CapturePreview、GetCookies：一旦接单就给完成通知留一格。
// 512 是本地传输上限，普通消息和预览分块都不能占用预留的位置。
- (BOOL)full {
    return self.closed || self.events.count+self.reserved>=512;
}
// SDK GetDeferral：STA 取走事件后，决定函数还要等 Complete，另算在途上限。
- (BOOL)waitingFull {
    return self.choices.count+self.dialogs.count+self.replies.count+self.downloads.count>=512;
}
- (BOOL)reserve {
    if (self.full) return NO;
    self.reserved++;
    return YES;
}
- (BOOL)push:(unsigned)op tag:(unsigned)t value:(unsigned)v fields:(NSArray<NSString *> *)fields {
    if (self.full) return NO;
    NSMutableData *data=[NSMutableData dataWithLength:sizeof(Packet)];
    Packet *p=data.mutableBytes;
    p->op=op; p->tag=t; p->value=v;
    for (int i=0;i<4;i++) {
        NSString *s=i<fields.count?fields[i]:@"";
        if (s.length>60000 || [s rangeOfString:@"\0"].location!=NSNotFound) return NO;
        NSData *bytes=[s dataUsingEncoding:NSUTF16LittleEndianStringEncoding];
        if (!bytes || data.length+bytes.length+2>WV_REPLY) return NO;
        [data appendData:bytes]; [data increaseLengthBy:2];
    }
    [self.events addObject:data];
    return YES;
}
- (void)finish:(unsigned)t code:(unsigned)code {
    if (t) [self push:Finished tag:t value:code fields:@[]];
}
- (void)ask:(unsigned)op value:(unsigned)value url:(NSString *)url decide:(Decision)block {
    unsigned t=++_serial;
    if (self.waitingFull || ![self push:op tag:t value:value fields:@[url ?: @""]]) { block(NO); return; }
    self.choices[@(t)]=[block copy];
}
// WKNavigationAction.request、Foundation URLRequest。只拷贝公开字段，不额外去 Cookie 库取值。
static NSString *headerLines(NSDictionary *headers) {
    NSMutableString *s=[NSMutableString string];
    for (NSString *key in headers) [s appendFormat:@"%@: %@\r\n",key,headers[key]];
    return s;
}
static NSDictionary *headerFields(NSString *lines) {
    NSMutableDictionary *dict=[NSMutableDictionary dictionary];
    for (NSString *line in [lines componentsSeparatedByString:@"\r\n"]) {
        if (!line.length) continue;
        NSRange r=[line rangeOfString:@": "];
        if (r.location==NSNotFound || !r.location || [line rangeOfCharacterFromSet:NSCharacterSet.newlineCharacterSet].length) return nil;
        dict[[line substringToIndex:r.location]]=[line substringFromIndex:NSMaxRange(r)];
    }
    return dict;
}
static NSString *encoded(NSData *data) {
    if (data.length>30000) return @"";
    NSMutableData *bytes=[NSMutableData dataWithLength:data.length*2];
    char *out=bytes.mutableBytes;
    const unsigned char *in=data.bytes;
    const char *hex="0123456789abcdef";
    for (NSUInteger i=0;i<data.length;i++) { out[2*i]=hex[in[i]>>4]; out[2*i+1]=hex[in[i]&15]; }
    return [[NSString alloc] initWithData:bytes encoding:NSASCIIStringEncoding];
}
static NSData *decoded(NSString *s) {
    if (s.length%2) return nil;
    NSMutableData *data=[NSMutableData dataWithLength:s.length/2];
    unsigned char *p=data.mutableBytes;
    for (NSUInteger i=0;i<s.length;i++) {
        unichar c=[s characterAtIndex:i];
        if (!(('0'<=c && c<='9') || ('a'<=c && c<='f'))) return nil;
        p[i/2]=p[i/2]*16+(c<='9'?c-'0':c-'a'+10);
    }
    return data;
}
// WebResourceRequested 的自定义响应独占一次性方案，不能冒充 HTTPS 或本地文件的来源。
- (BOOL)replaceNavigation:(unsigned)tag response:(BOOL)response code:(unsigned)code fields:(NSArray *)f {
    Decision decide=self.choices[@(tag)];
    NSURLRequest *original=self.requests[@(tag)];
    NSDictionary *headers=headerFields(f[2]);
    NSData *body=decoded(f[3]);
    if (!original || !decide || !headers || !body || self.replacement) return NO;
    NSURL *url;
    NSMutableURLRequest *request;
    if (response) {
        if (code<100 || code>599) return NO;
        url=[NSURL URLWithString:[NSString stringWithFormat:@"keainie-response://%@/",NSUUID.UUID.UUIDString.lowercaseString]];
        request=[NSMutableURLRequest requestWithURL:url];
        self.synthetic=[[NSHTTPURLResponse alloc] initWithURL:url statusCode:code HTTPVersion:@"HTTP/1.1" headerFields:headers];
        if (!self.synthetic) return NO;
        self.payload=body;
        self.displayURL=external(original.URL);
        self.responseReason=f[0];
    } else {
        url=[f[0] isEqual:external(original.URL)]?original.URL:[NSURL URLWithString:f[0]];
        if (![url isEqual:original.URL]) {
            // 不能把原始请求的凭据、来源或正文转到另一站，不能借改写进入私有方案。
            NSURL *from=original.URL;
            if (!([url.scheme isEqual:@"https"] || [url.scheme isEqual:@"http"]) || url.user || url.password ||
                ![url.scheme isEqual:from.scheme] || ![url.host.lowercaseString isEqual:from.host.lowercaseString] ||
                url.port.intValue!=from.port.intValue) return NO;
        }
        if (original.HTTPBodyStream || original.HTTPBody.length>30000 || ![f[1] length] ||
            [f[1] rangeOfCharacterFromSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].length) return NO;
        request=[original mutableCopy]; request.URL=url;
        request.HTTPMethod=f[1]; request.allHTTPHeaderFields=headers;
        request.HTTPBody=body.length?body:nil;
    }
    self.activeMethod=response?original.HTTPMethod:request.HTTPMethod;
    self.replacement=url; self.active=tag;
    [self.choices removeObjectForKey:@(tag)];
    [self.requests removeObjectForKey:@(tag)];
    decide(NO);
    WKNavigation *nav=[self.page loadRequest:request];
    if (!nav) {
        self.replacement=nil; self.synthetic=nil; self.payload=nil; self.displayURL=nil;
        [self finish:tag code:16]; return NO;
    }
    return YES;
}
// WKWebView.createPDF、WKDownloadDelegate。队列满时给失败完成，不能报告半个文件成功。
- (void)transfer:(NSData *)data tag:(unsigned)tag pdf:(BOOL)pdf {
    self.reserved--;
    if (self.closed) return;
    NSUInteger chunk=WV_REPLY-sizeof(Packet);
    BOOL ok=data && (!pdf || data.length) && self.events.count+self.reserved+(data.length+chunk-1)/chunk<512;
    if (ok) for (NSUInteger at=0;at<data.length;at+=chunk) {
        NSUInteger n=MIN(chunk,data.length-at);
        NSMutableData *part=[NSMutableData dataWithLength:sizeof(Packet)+n];
        Packet *head=part.mutableBytes;
        head->op=pdf?PdfData:DownloadData; head->tag=tag; head->value=(unsigned)n;
        [data getBytes:head->text range:NSMakeRange(at,n)];
        [self.events addObject:part];
    }
    [self push:pdf?PdfEnd:DownloadEnd tag:tag value:ok fields:@[]];
}
- (void)webView:(WKWebView *)web navigationAction:(WKNavigationAction *)action didBecomeDownload:(WKDownload *)download {
    download.delegate=self;
}
- (void)webView:(WKWebView *)web navigationResponse:(WKNavigationResponse *)response didBecomeDownload:(WKDownload *)download {
    download.delegate=self;
}
- (void)download:(WKDownload *)download decideDestinationUsingResponse:(NSURLResponse *)response
 suggestedFilename:(NSString *)name completionHandler:(void (^)(NSURL *))answer {
    unsigned tag=++_serial;
    NSHTTPURLResponse *http=[response isKindOfClass:NSHTTPURLResponse.class]?(id)response:nil;
    if (response.expectedContentLength>downloadLimit || self.waitingFull || ![self reserve]) { answer(nil); return; }
    if (![self push:Downloading tag:tag value:0 fields:@[external(response.URL),name.lastPathComponent ?: @"download",
        response.MIMEType ?: @"",[http valueForHTTPHeaderField:@"Content-Disposition"] ?: @""]]) {
        self.reserved--; answer(nil); return;
    }
    NSMutableData *event=(id)self.events.lastObject;
    ((Packet *)event.mutableBytes)->expires=response.expectedContentLength;
    self.downloads[@(tag)]=download;
    __weak KWeb *weak=self;
    self.destinations[@(tag)]=^(BOOL save){
        KWeb *s=weak;
        // WKDownload 要求目的文件不存在，父目录已存在。只用本进程独占的临时子目录。
        NSURL *url=nil;
        if (save && !s.closed) {
            NSURL *dir=[NSFileManager.defaultManager.temporaryDirectory URLByAppendingPathComponent:NSUUID.UUID.UUIDString];
            if (dir && !mkdir(dir.fileSystemRepresentation,0700)) {
                int fd=open(dir.fileSystemRepresentation,O_RDONLY|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC);
                if (fd<0) rmdir(dir.fileSystemRepresentation);
                else {
                    s.downloadDirs[@(tag)]=[[NSFileHandle alloc] initWithFileDescriptor:fd closeOnDealloc:YES];
                    url=[dir URLByAppendingPathComponent:@"data"];
                }
            }
        }
        if (!url) {
            [s.downloads removeObjectForKey:@(tag)];
            if (save) [s transfer:nil tag:tag pdf:NO];
            else s.reserved--;
        }
        answer(url);
    };
}
- (void)endDownload:(WKDownload *)download success:(BOOL)success {
    NSNumber *key=[self.downloads allKeysForObject:download].firstObject;
    if (!key) return;
    [self.downloads removeObjectForKey:key];
    NSFileHandle *dir=self.downloadDirs[key];
    [self.downloadDirs removeObjectForKey:key];
    Decision pending=self.destinations[key];
    if (pending) {
        [self.destinations removeObjectForKey:key];
        pending(NO); return;
    }
    struct stat before={0};
    NSFileHandle *file=openDownload(dir,NULL,&before);
    NSData *data=success?downloadBytes(file):nil;
    if (data && !sameDownload(dir,file,&before)) data=nil;
    discardDownload(dir,file,&before);
    [self transfer:data tag:key.unsignedIntValue pdf:NO];
}
- (void)downloadDidFinish:(WKDownload *)download { [self endDownload:download success:YES]; }
- (void)download:(WKDownload *)download didFailWithError:(NSError *)error resumeData:(NSData *)resumeData {
    [self endDownload:download success:NO];
}
- (BOOL)download:(NSNumber *)tag save:(BOOL)save {
    Decision block=self.destinations[tag];
    if (block) {
        [self.destinations removeObjectForKey:tag]; block(save); return YES;
    }
    WKDownload *download=self.downloads[tag];
    if (!download || save) return NO;
    // WKDownload.cancel：先撤下记录，让同时到的结束通知失效。等取消完成才收走临时文件，
    // 只在取消时尚未建稿的情况下接收迟到的写入。已经看过的稿子不能按名字重认。
    NSFileHandle *dir=self.downloadDirs[tag];
    [self.downloadDirs removeObjectForKey:tag];
    [self.downloads removeObjectForKey:tag];
    [self transfer:nil tag:tag.unsignedIntValue pdf:NO];
    BOOL absent=NO;
    struct stat before={0};
    NSFileHandle *file=openDownload(dir,&absent,&before);
    [download cancel:^(NSData *resumeData){
        struct stat saved=before;
        NSFileHandle *part=absent?openDownload(dir,NULL,&saved):file;
        discardDownload(dir,part,&saved);
    }];
    return YES;
}
// WKUIDelegate.createWebViewWithConfiguration 提供窗口特征。交给宿主指定的新控件，不另开 Mac 窗。
- (WKWebView *)webView:(WKWebView *)page createWebViewWithConfiguration:(WKWebViewConfiguration *)config
 forNavigationAction:(WKNavigationAction *)action windowFeatures:(WKWindowFeatures *)f {
    NSURL *url=action.request.URL;
    if (!permitted(url) || local(url)) return nil;
    unsigned bits=(action.navigationType==WKNavigationTypeLinkActivated) | ((f.x && f.y)<<1) |
        ((f.width && f.height)<<2) | ((!f.menuBarVisibility || f.menuBarVisibility.boolValue)<<3) |
        ((!f.statusBarVisibility || f.statusBarVisibility.boolValue)<<4) |
        ((!f.toolbarsVisibility || f.toolbarsVisibility.boolValue)<<5) | 64;
    if ([self push:NewWindow tag:0 value:bits fields:@[external(url)]]) {
        NSMutableData *event=(id)self.events.lastObject;
        Packet *p=event.mutableBytes;
        p->left=f.x.intValue; p->top=f.y.intValue; p->right=f.width.intValue; p->bottom=f.height.intValue;
    }
    return nil;
}
- (void)webView:(WKWebView *)page decidePolicyForNavigationAction:(WKNavigationAction *)action
 preferences:(WKWebpagePreferences *)prefs decisionHandler:(void (^)(WKNavigationActionPolicy, WKWebpagePreferences *))decide {
    prefs.allowsContentJavaScript=!!(self.flags&1);
    void (^answer)(WKNavigationActionPolicy)=^(WKNavigationActionPolicy policy){ decide(policy,prefs); };
    NSURL *url=action.request.URL;
    // NavigationStartingEventArgs.IsUserInitiated 也包括宿主 API 发起的导航。
    BOOL user=action.navigationType==WKNavigationTypeLinkActivated || [self.requestedByHost isEqual:url];
    if (action.targetFrame.mainFrame) self.requestedByHost=nil;
    if (!action.targetFrame) {
        answer(permitted(url) && !local(url)?WKNavigationActionPolicyAllow:WKNavigationActionPolicyCancel); return;
    }
    if (getenv("KEAINIE_BASE_WEBVIEW_TEST") && ![url isEqual:self.synthetic.URL] && !local(url) && url.host.length && ![url.host isEqual:@"127.0.0.1"]) {
        answer(WKNavigationActionPolicyCancel); return;
    }
    if (action.targetFrame.mainFrame && [url isEqual:self.replacement]) {
        self.replacement=nil;
        self.allowedLocal=local(url)?url:nil;
        answer(WKNavigationActionPolicyAllow); return;
    }
    if (!permitted(url) || !action.targetFrame.mainFrame) { answer(WKNavigationActionPolicyCancel); return; }
    // 只接受宿主发起的映射导航或同源相对跳转。外站不能借私有方案进入本地文件夹。
    if (local(url)) {
        NSURL *from=action.sourceFrame.request.URL;
        BOOL same=[from.scheme isEqual:url.scheme] && [from.host.lowercaseString isEqual:url.host.lowercaseString];
        BOOL trusted=[self.requestedLocal isEqual:url];
        self.requestedLocal=nil;
        BOOL file=[url.scheme isEqual:@"keainie-file"];
        if (!url.host || url.user || url.password || url.port ||
            (file ? !trusted : ((!same && !trusted) || !self.folders[url.host.lowercaseString]))) {
            answer(WKNavigationActionPolicyCancel); return;
        }
    }
    if (action.shouldPerformDownload) { answer(WKNavigationActionPolicyDownload); return; }
    unsigned tag=++_serial;
    NSURLRequest *r=action.request;
    NSString *raw=headerLines(r.allHTTPHeaderFields), *body=encoded(r.HTTPBody);
    // 超过单次答复长度的正文不能截断后重发。原始导航仍可照原样继续。
    unsigned flags=user | ((r.HTTPBodyStream || r.HTTPBody.length>30000)?4:0);
    if (self.waitingFull || (![self push:Starting tag:tag value:flags fields:@[external(url),r.HTTPMethod ?: @"GET",raw,body]] &&
        ![self push:Starting tag:tag value:user|4 fields:@[external(url),r.HTTPMethod ?: @"GET",raw]])) {
        answer(WKNavigationActionPolicyCancel); return;
    }
    self.requests[@(tag)]=r;
    __weak KWeb *weak=self;
    self.choices[@(tag)]=^(BOOL allow){
        KWeb *s=weak;
        BOOL pending=s.requests[@(tag)]!=nil;
        [s.requests removeObjectForKey:@(tag)];
        if (!s || s.closed || !allow) {
            if (pending) [s finish:tag code:14];
            answer(WKNavigationActionPolicyCancel); return;
        }
        s.active=tag; s.activeMethod=r.HTTPMethod;
        s.allowedLocal=local(url)?url:nil;
        answer(WKNavigationActionPolicyAllow);
    };
}
- (void)webView:(WKWebView *)page decidePolicyForNavigationResponse:(WKNavigationResponse *)response
 decisionHandler:(void (^)(WKNavigationResponsePolicy))answer {
    NSHTTPURLResponse *http=[response.response isKindOfClass:NSHTTPURLResponse.class]?(id)response.response:nil;
    NSString *mode=[http valueForHTTPHeaderField:@"Content-Disposition"].lowercaseString;
    if (http && ![http.URL.scheme isEqual:@"keainie-response"])
        [self push:ResponseReceived tag:self.active value:(unsigned)http.statusCode
            fields:@[external(http.URL),self.activeMethod ?: @"GET",headerLines(http.allHeaderFields)]];
    if (!response.canShowMIMEType || [mode hasPrefix:@"attachment"]) answer(WKNavigationResponsePolicyDownload);
    else answer(WKNavigationResponsePolicyAllow);
}
- (void)webView:(WKWebView *)page didStartProvisionalNavigation:(WKNavigation *)nav {
    if (nav) [self.navigations setObject:@(self.active) forKey:nav];
}
- (void)webView:(WKWebView *)page didCommitNavigation:(WKNavigation *)nav {
    unsigned tag=[self.navigations objectForKey:nav].unsignedIntValue;
    self.defaultDialogs=!!(self.flags&64);
    self.origin=[page.URL.scheme isEqual:@"keainie-response"]?(self.displayURL ?: @"about:blank"):external(page.URL);
    [self push:Fullscreen tag:0 value:0 fields:@[]];
    [self push:Committed tag:tag value:page.canGoBack+2*page.canGoForward fields:@[self.origin]];
}
- (void)webView:(WKWebView *)page didFinishNavigation:(WKNavigation *)nav {
    // SDK DocumentTitleChanged 不保证相对完成的次序。WKWebView.title 的 KVO 可能还在
    // 交付上一个值，在隔离世界读当前文档再结束这次导航。晚到的结果不能盖住下一页。
    unsigned tag=[self.navigations objectForKey:nav].unsignedIntValue;
    [page evaluateJavaScript:@"document.title" inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id title,NSError *error){
            if (tag==self.active && !self.closed) {
                NSString *text=[title isKindOfClass:NSString.class] && [title length]?title:page.title;
                [self push:Titled tag:tag value:0 fields:@[text ?: @""]];
            }
            [self finish:tag code:0];
        }];
    [self.navigations removeObjectForKey:nav];
}
- (void)webView:(WKWebView *)page didFailNavigation:(WKNavigation *)nav withError:(NSError *)error {
    // Foundation URL Loading System 错误、ICoreWebView2_14。系统已经拒绝才通知，
    // 不接管信任挑战。坏日期也可能是尚未生效，统一报证书无效，不猜过期原因。
    unsigned tag=[self.navigations objectForKey:nav].unsignedIntValue;
    BOOL network=[error.domain isEqual:NSURLErrorDomain];
    BOOL invalid=network && (error.code==NSURLErrorServerCertificateHasBadDate ||
        error.code==NSURLErrorServerCertificateUntrusted || error.code==NSURLErrorServerCertificateHasUnknownRoot ||
        error.code==NSURLErrorServerCertificateNotYetValid);
    [self finish:tag code:invalid?5:network && error.code==NSURLErrorCancelled?14:16];
    NSURL *url=error.userInfo[NSURLErrorFailingURLErrorKey];
    if (invalid && tag && [url isKindOfClass:NSURL.class])
        [self push:BadCertificate tag:tag value:5 fields:@[external(url)]];
    [self.navigations removeObjectForKey:nav];
}
- (void)webView:(WKWebView *)page didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    [self webView:page didFailNavigation:nav withError:error];
}
// WKUIDelegate 的三个脚本对话框。SDK AreDefaultScriptDialogsEnabled 按文档取值。
// 默认走 NSAlert 的异步表单，离屏时取消。关掉默认界面后等 STA 回答或关闭。
- (void)dialog:(unsigned)kind message:(NSString *)message text:(NSString *)text frame:(WKFrameInfo *)frame
 reply:(Response)reply {
    NSString *url=external(frame.request.URL);
    if (self.closed) { reply(nil,nil); return; }
    if (!self.defaultDialogs) {
        unsigned t=++_serial;
        if (!self.waitingFull && [self push:ShowDialog tag:t value:kind fields:@[url,message,text ?: @""]])
            self.dialogs[@(t)]=[reply copy];
        else reply(nil,nil);
        return;
    }
    NSWindow *parent=self.page.window;
    if (!parent || self.sheet || !acceptTitle || !cancelTitle) { reply(nil,nil); return; }
    NSAlert *alert=[NSAlert new];
    self.sheet=alert;
    alert.messageText=url; alert.informativeText=message;
    [alert addButtonWithTitle:acceptTitle];
    if (kind) [alert addButtonWithTitle:cancelTitle];
    NSTextField *input=nil;
    if (kind==2) {
        input=[[NSTextField alloc] initWithFrame:NSMakeRect(0,0,280,24)];
        input.stringValue=text ?: @""; alert.accessoryView=input;
    }
    // Apple NSView.userInterfaceLayoutDirection、NSAlert.layout。保持按钮编号和输入原文。
    NSUserInterfaceLayoutDirection dir=dialogRTL ? NSUserInterfaceLayoutDirectionRightToLeft : NSUserInterfaceLayoutDirectionLeftToRight;
    alert.window.contentView.userInterfaceLayoutDirection=dir;
    input.userInterfaceLayoutDirection=dir;
    for (NSButton *button in alert.buttons) button.userInterfaceLayoutDirection=dir;
    [alert layout];
    [alert beginSheetModalForWindow:parent completionHandler:^(NSModalResponse status){
        self.sheet=nil;
        reply(!self.closed && status==NSAlertFirstButtonReturn?(input.stringValue ?: @""):nil,nil);
    }];
}
- (void)webView:(WKWebView *)page runJavaScriptAlertPanelWithMessage:(NSString *)msg
 initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(void))answer {
    [self dialog:0 message:msg text:nil frame:frame reply:^(id value,NSString *error){ answer(); }];
}
- (void)webView:(WKWebView *)page runJavaScriptConfirmPanelWithMessage:(NSString *)msg
 initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))answer {
    [self dialog:1 message:msg text:nil frame:frame reply:^(id value,NSString *error){ answer(value!=nil); }];
}
- (void)webView:(WKWebView *)page runJavaScriptTextInputPanelWithPrompt:(NSString *)msg defaultText:(NSString *)text
 initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSString *))answer {
    [self dialog:2 message:msg text:text frame:frame reply:^(id value,NSString *error){ answer(value); }];
}
// WKNavigationDelegate.webViewWebContentProcessDidTerminate 只说明内容进程退出。
// SDK ProcessFailedKind 对应主文档渲染进程退出，不推断崩溃原因。
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)page {
    // WKScriptMessageHandlerWithReply、WKNavigationDelegate：退出的页面不会再等答复。
    // 先撤掉还没交给 STA 的请求，保留宿主已经在等的完成通知。
    NSIndexSet *stale=[self.events indexesOfObjectsPassingTest:^BOOL(NSData *data,NSUInteger i,BOOL *stop){
        switch (((const Packet *)data.bytes)->op) {
        case Starting: case MenuOpening: case NewWindow: case Downloading: case AskPermission: case Accelerator:
        case ShowDialog: case HostCall: case Received: return YES;
        default: return NO;
        }
    }];
    [self.events removeObjectsAtIndexes:stale];
    [self cancelRequests];
    [self push:RendererGone tag:0 value:1 fields:@[]];
}
- (void)webViewDidClose:(WKWebView *)page { [self push:Closing tag:0 value:0 fields:@[]]; }
- (void)webView:(WKWebView *)page requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)origin
 initiatedByFrame:(WKFrameInfo *)frame type:(WKMediaCaptureType)type
 decisionHandler:(void (^)(WKPermissionDecision))answer {
    [self ask:AskPermission value:type==WKMediaCaptureTypeMicrophone?1:2 url:external(frame.request.URL)
        decide:^(BOOL allow){ answer(WKPermissionDecisionDeny); }];
}
- (void)webView:(WKWebView *)page startURLSchemeTask:(id<WKURLSchemeTask>)task {
    NSURL *u=task.request.URL;
    if ([u.scheme isEqual:@"keainie-response"]) {
        NSHTTPURLResponse *response=self.synthetic;
        if (![u isEqual:response.URL]) {
            [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorResourceUnavailable userInfo:nil]];
            return;
        }
        NSData *data=self.payload; self.payload=nil; self.synthetic=nil;
        NSString *method=[NSString stringWithFormat:@"%@\n%@",self.activeMethod ?: @"GET",self.responseReason ?: @""];
        [self push:ResponseReceived tag:self.active value:(unsigned)response.statusCode
            fields:@[self.displayURL,method,headerLines(response.allHeaderFields),encoded(data)]];
        [task didReceiveResponse:response]; [task didReceiveData:data]; [task didFinish]; return;
    }
    NSString *host=u.host.lowercaseString;
    NSURL *main=task.request.mainDocumentURL;
    // 主文档按刚放行的完整 URL 核一次。相对资源另核主文档的方案和主机。
    BOOL first=[u isEqual:self.allowedLocal];
    if (first) self.allowedLocal=nil;
    BOOL same=first || ([main.scheme isEqual:u.scheme] && [main.host.lowercaseString isEqual:host] &&
        !u.port && !u.user && !u.password && !main.port);
    // WebView2《Working with local content》。只让明确导航到的 C 盘文件读取同目录资源。
    // 拒绝编码的路径分隔符，避免目录判定和 openat 看到不同路径。
    BOOL file=[u.scheme isEqual:@"keainie-file"];
    if (file && !first) same=same && [external(main) isEqual:self.origin] &&
        [u.path.stringByDeletingLastPathComponent isEqual:main.path.stringByDeletingLastPathComponent];
    NSString *folder=file?@"":self.folders[host];
    NSData *bytes=(host && same && ![u.absoluteString.lowercaseString containsString:@"%2f"] &&
        [task.request.HTTPMethod isEqual:@"GET"])?fileData(folder,u):nil;
    if (!bytes) { [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorNoPermissionsToReadFile userInfo:nil]]; return; }
    NSDictionary *types=@{@"htm":@"text/html",@"html":@"text/html",@"css":@"text/css",@"js":@"text/javascript",
        @"png":@"image/png",@"jpg":@"image/jpeg",@"json":@"application/json",@"svg":@"image/svg+xml"};
    if (first) [self push:ResponseReceived tag:self.active value:200 fields:@[external(u),@"GET\nOK",
        headerLines(@{@"Content-Type":types[u.pathExtension.lowercaseString] ?: @"application/octet-stream"}),encoded(bytes)]];
    [task didReceiveResponse:[[NSURLResponse alloc] initWithURL:u MIMEType:types[u.pathExtension.lowercaseString] ?: @"application/octet-stream"
        expectedContentLength:bytes.length textEncodingName:nil]];
    [task didReceiveData:bytes]; [task didFinish];
}
- (void)webView:(WKWebView *)page stopURLSchemeTask:(id<WKURLSchemeTask>)task {}

// WKUserScript.atDocumentStart。消息来源取 WebKit 的主框架，不接受 JavaScript 自报的 URL。
// WKUIDelegate 没有定位、通知的通用授权入口，在文档开始处把请求转为拒绝。
- (void)install {
    WKUserContentController *controller=self.page.configuration.userContentController;
    [controller removeAllUserScripts];
    // DOMContentLoaded、Element.requestFullscreen、Controller.MoveFocus。隔离世界只观察主文档，
    // Tab 在页内仍由 WebKit 处理，只有首尾才请 STA 决定焦点下一站。
    NSString *observer=
        @"(()=>{const tell=(...a)=>window.webkit.messageHandlers.keainie.postMessage(a);"
        @"document.addEventListener('DOMContentLoaded',()=>tell('ready'),{once:true});"
        @"document.addEventListener('fullscreenchange',()=>tell('full',!!document.fullscreenElement));"
        @"const stops=()=>Array.from(document.querySelectorAll('a[href],button,input,select,textarea,[tabindex],[contenteditable]'))"
        @".filter(x=>x.tabIndex>=0&&!x.matches(':disabled')&&!x.closest('[inert]')&&x.checkVisibility({visibilityProperty:true}))"
        @".sort((a,b)=>(a.tabIndex||Infinity)-(b.tabIndex||Infinity));"
        @"window.enter=back=>{const a=stops();a.at(back?-1:0)?.focus()};"
        @"window.addEventListener('keydown',e=>{if(!e.isTrusted||e.defaultPrevented||e.isComposing||e.key!=='Tab'||e.altKey||e.ctrlKey||e.metaKey)return;"
        @"const a=stops();if(!a.length||document.activeElement===a.at(e.shiftKey?0:-1)){e.preventDefault();tell('tab',e.shiftKey?2:1)}});"
        @"window.addEventListener('contextmenu',e=>{if(!window.menus)e.preventDefault()});";
    observer=[observer stringByAppendingString:(self.flags&8)?@"window.menus=true})()":@"window.menus=false})()"];
    [controller addUserScript:[[WKUserScript alloc] initWithSource:observer injectionTime:WKUserScriptInjectionTimeAtDocumentStart
        forMainFrameOnly:YES inContentWorld:WKContentWorld.defaultClientWorld]];
    NSMutableString *js=[NSMutableString stringWithString:
        @"(()=>{const send=(...a)=>window.webkit.messageHandlers.keainie.postMessage(a);"
        @"const deny=k=>send('deny',k).then(()=>{throw new DOMException('Denied','NotAllowedError')});"
        @"try{Object.defineProperty(navigator,'geolocation',{value:{getCurrentPosition:(ok,no)=>deny(3).catch(()=>no?.({code:1})),"
        @"watchPosition:(ok,no)=>{deny(3).catch(()=>no?.({code:1}));return 0},clearWatch:()=>{}}})}catch{}"
        @"try{Object.defineProperty(Notification,'requestPermission',{value:cb=>deny(4).catch(()=>{cb?.('denied');return 'denied'})})}catch{}"
        @"const w=new EventTarget(); if(!window.chrome)window.chrome={}; window.chrome.webview=w;"];
    if (self.flags&2) [js appendString:@"w.postMessage=x=>{send('message',x)};"];
    if (self.flags&4) {
        [js appendString:@"w.hostObjects=Object.create(null);"];
        for (NSString *name in self.hosts)
            [js appendFormat:@"{const n=%@;w.hostObjects[n]=new Proxy({},{get:(_,m)=>m==='then'?undefined:(...a)=>send('call',n,m,...a)})}",json(name)];
    }
    [js appendString:@"})();"];
    [controller addUserScript:[[WKUserScript alloc] initWithSource:js injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
    for (NSString *key in self.order)
        [controller addUserScript:[[WKUserScript alloc] initWithSource:self.scripts[key] injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
}
- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)msg
 replyHandler:(Response)reply {
    NSArray *a=[msg.body isKindOfClass:NSArray.class]?msg.body:nil;
    if (self.closed || !msg.frameInfo.mainFrame || !a.count) { reply(nil,@"denied"); return; }
    if (msg.world==WKContentWorld.defaultClientWorld) {
        if ([a[0] isEqual:@"ready"]) [self push:Ready tag:self.active value:0 fields:@[]];
        else if ([a[0] isEqual:@"full"] && a.count==2) [self push:Fullscreen tag:0 value:[a[1] boolValue] fields:@[]];
        else if ([a[0] isEqual:@"tab"] && a.count==2) [self push:TabOut tag:0 value:[a[1] unsignedIntValue] fields:@[]];
        reply(nil,nil); return;
    }
    NSString *url=external(msg.frameInfo.request.URL);
    if ([a[0] isEqual:@"message"] && a.count==2 && (self.flags&2)) {
        BOOL str=[a[1] isKindOfClass:NSString.class];
        // ADR 0351：已知放不下的消息不再复制成 JSON。
        if (self.full || (str && [a[1] length]>60000)) { reply(nil,nil); return; }
        [self push:Received tag:0 value:str fields:@[url,json(a[1]),str?a[1]:@""]];
        reply(nil,nil); return;
    }
    if ([a[0] isEqual:@"deny"] && a.count==2 && [a[1] isKindOfClass:NSNumber.class]) {
        [self ask:AskPermission value:[a[1] unsignedIntValue] url:url decide:^(BOOL allow){ reply(nil,nil); }];
        return;
    }
    if ([a[0] isEqual:@"call"] && (self.flags&4) && a.count>=3 && a.count<=5 &&
        [a[1] isKindOfClass:NSString.class] && [a[2] isKindOfClass:NSString.class] && [self.hosts containsObject:a[1]]) {
        NSMutableArray *args=[NSMutableArray arrayWithObjects:a[1],a[2],nil];
        for (NSUInteger i=3;i<a.count;i++) {
            if ([a[i] isKindOfClass:NSString.class]) [args addObject:[@"s" stringByAppendingString:a[i]]];
            else if ([a[i] isKindOfClass:NSNumber.class]) [args addObject:[@"n" stringByAppendingString:[a[i] stringValue]]];
            else { reply(nil,@"type"); return; }
        }
        unsigned t=++_serial;
        if (!self.waitingFull && [self push:HostCall tag:t value:(unsigned)a.count-3 fields:args]) {
            self.replies[@(t)]=[reply copy]; return;
        }
    }
    reply(nil,@"denied");
}
- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)obj change:(NSDictionary *)change context:(void *)ctx {
    if (obj==self.page && [path isEqual:@"title"])
        [self push:Titled tag:0 value:0 fields:@[self.page.title ?: @""]];
}
- (void)cancelRequests {
    NSWindow *sheet=self.sheet.window;
    [sheet.sheetParent endSheet:sheet returnCode:NSModalResponseCancel];
    [self.requests removeAllObjects];
    self.replacement=nil; self.synthetic=nil; self.payload=nil; self.displayURL=nil;
    for (NSNumber *tag in self.downloads.allKeys) [self download:tag save:NO];
    NSArray *dialogs=self.dialogs.allValues;
    [self.dialogs removeAllObjects];
    NSArray *choices=self.choices.allValues, *replies=self.replies.allValues;
    [self.choices removeAllObjects]; [self.replies removeAllObjects];
    for (Response reply in dialogs) reply(nil,nil);
    for (Decision decide in choices) decide(NO);
    for (Response reply in replies) reply(nil,@"closed");
}
- (void)close {
    [self.page removeObserver:self forKeyPath:@"title"];
    self.closed=YES;
    [self cancelRequests];
    [self.events removeAllObjects];
    [self.page.configuration.userContentController removeScriptMessageHandlerForName:@"keainie" contentWorld:WKContentWorld.pageWorld];
    [self.page.configuration.userContentController removeScriptMessageHandlerForName:@"keainie" contentWorld:WKContentWorld.defaultClientWorld];
    self.page.navigationDelegate=nil; self.page.UIDelegate=nil;
    [self.page stopLoading]; [self.page removeFromSuperview]; self.page=nil;
}
@end

static BOOL focused(WKWebView *page) {
    NSResponder *r=page.window.firstResponder;
    return page.window.keyWindow && [r isKindOfClass:NSView.class] && [(NSView *)r isDescendantOf:page];
}
// Controller.ZoomFactorChanged 只报用户的缩放。WKWebView.pageZoom 不影响外框。
static void zoom(KWeb *s,int direction) {
    if (!(s.flags&32) || s.full) return;
    if (!direction) { [s push:UserZoom tag:0 value:1 fields:@[]]; return; }
    // 本地按键每步调一成，范围只作本控件的保护。真 Windows 的步长和范围另问。
    double value=s.page.pageZoom*(direction>0?1.1:1/1.1);
    s.page.pageZoom=fmin(5,fmax(0.25,value));
    if ([s push:UserZoom tag:0 value:0 fields:@[]]) {
        NSMutableData *event=[s.events.lastObject mutableCopy];
        ((Packet *)event.mutableBytes)->zoom=s.page.pageZoom;
        s.events[s.events.count-1]=event;
    }
}
// NSView.convertPoint、WKContentWorld.defaultClientWorld。在原始右击交给 WebKit 前询问宿主。
// 只从当前主文档取目标，宿主接手或文档已经更换就不重放点击。
static void contextMenu(KWeb *s,NSEvent *event) {
    NSPoint at=[s.page convertPoint:event.locationInWindow fromView:nil];
    if (!s.page.flipped) at.y=s.page.bounds.size.height-at.y;
    unsigned document=s.active;
    double z=s.page.pageZoom;
    if (z<=0 || s.waitingFull) return;
    NSString *script=[NSString stringWithFormat:
        @"(()=>{const e=document.elementFromPoint(%f,%f),a=e?.closest('a[href]'),t=e?.tagName,"
        @"sel=String(window.getSelection()||'');return [a?.href||'',a?.innerText||'',e?.currentSrc||'',sel,"
        @"!!(e?.isContentEditable||e?.matches('input,textarea')),t==='IMG'?1:sel?2:t==='AUDIO'?3:t==='VIDEO'?4:0]})()",
        at.x/z,at.y/z];
    [s.page evaluateJavaScript:script inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id value,NSError *error){
            if (s.closed || s.active!=document || s.waitingFull) return;
            NSArray *a=[value isKindOfClass:NSArray.class] && [value count]==6?value:@[@"",@"",@"",@"",@0,@0];
            unsigned tag=++s.serial;
            NSString *link=[NSString stringWithFormat:@"%@\n%@",a[0],a[1]];
            if (![s push:MenuOpening tag:tag value:[a[4] boolValue]+2*[a[5] unsignedIntValue]
                fields:@[s.origin ?: @"about:blank",link,a[2],a[3]]]) return;
            NSMutableData *data=(id)s.events.lastObject;
            Packet *p=data.mutableBytes;
            p->left=(int32_t)(at.x*s.scale); p->top=(int32_t)(at.y*s.scale);
            __weak KWeb *weak=s;
            s.choices[@(tag)]=^(BOOL show){
                KWeb *view=weak;
                if (!show || !view || view.closed || view.active!=document || !(view.flags&8)) return;
                dispatch_async(dispatch_get_main_queue(),^{
                    if (!view.closed && view.active==document && view.page.window==event.window) [NSApp sendEvent:event];
                });
            };
        }];
}
// AppKit「NSResponder」「performKeyEquivalent:」。只有焦点确实在网页里才接键。
// 能表示为 Win32 字母、数字的组合键交给 STA，未处理的再交回原来的视图。
int keainie_web_key(NSEvent *e) {
    if (e.type!=NSEventTypeKeyDown && e.type!=NSEventTypeKeyUp && e.type!=NSEventTypeFlagsChanged) {
        NSView *root=e.window.contentView;
        NSPoint point=root.superview?[root.superview convertPoint:e.locationInWindow fromView:nil]:e.locationInWindow;
        NSView *hit=[root hitTest:point];
        for (KWeb *s in views.allValues) {
            if ([hit isDescendantOf:s.page]) {
                if (s.watchMenu && (s.flags&8) && (e.type==NSEventTypeRightMouseDown ||
                    (e.type==NSEventTypeLeftMouseDown && (e.modifierFlags&NSEventModifierFlagControl)))) {
                    contextMenu(s,e); return 0;
                }
                if (e.type==NSEventTypeScrollWheel && (e.modifierFlags&NSEventModifierFlagControl)) {
                    if (e.scrollingDeltaY) zoom(s,e.scrollingDeltaY>0?1:-1);
                    return 0;
                }
                return 1;
            }
            if (e.type==NSEventTypeLeftMouseDown && focused(s.page)) [s.page.window makeFirstResponder:nil];
        }
        return -1;
    }
    NSResponder *responder=e.window.firstResponder;
    if (![responder isKindOfClass:NSView.class]) return -1;
    for (KWeb *s in views.allValues) {
        if (![(NSView *)responder isDescendantOf:s.page]) continue;
        if (e.type==NSEventTypeFlagsChanged) return 1;
        NSString *key=e.charactersIgnoringModifiers.uppercaseString;
        if (key.length==1 && [@"+=-0" containsString:key] &&
            (e.modifierFlags&(NSEventModifierFlagControl|NSEventModifierFlagCommand))) {
            if (e.type==NSEventTypeKeyDown) zoom(s,[key isEqual:@"0"]?0:[key isEqual:@"-"]?-1:1);
            return 0;
        }
        if (key.length!=1 || !(e.modifierFlags&(NSEventModifierFlagControl|NSEventModifierFlagOption|NSEventModifierFlagCommand))) return 1;
        unichar vk=[key characterAtIndex:0];
        if (!(('A'<=vk && vk<='Z') || ('0'<=vk && vk<='9'))) return 1;
        BOOL up=e.type==NSEventTypeKeyUp;
        unsigned kind=(up?1:0)+(e.modifierFlags&NSEventModifierFlagOption?2:0);
        __weak WKWebView *page=s.page;
        [s ask:Accelerator value:vk|(kind<<16) url:@"" decide:^(BOOL forward){
            if (!forward || !page || e.window.firstResponder!=responder) return;
            // NSApplication.sendAction: 走网页自己的响应链和选区，输入法和普通按键仍走 sendEvent:。
            if (!up && (e.modifierFlags&(NSEventModifierFlagCommand|NSEventModifierFlagControl))) {
                SEL edit=vk=='C'?@selector(copy:):vk=='V'?@selector(paste:):vk=='X'?@selector(cut:):vk=='A'?@selector(selectAll:):NULL;
                if (edit && [NSApp sendAction:edit to:nil from:page]) return;
            }
            [NSApp sendEvent:e];
        }];
        return 0;
    }
    return -1;
}

static KWeb *openView(NSView *parent,NSString *folder,uint64_t tid,int scale) {
    if (!folder.length) return nil;
    [NSApplication sharedApplication];
    KWeb *s=[KWeb new];
    s.requests=[NSMutableDictionary dictionary]; s.downloads=[NSMutableDictionary dictionary];
    s.downloadDirs=[NSMutableDictionary dictionary]; s.destinations=[NSMutableDictionary dictionary];
    s.events=[NSMutableArray array]; s.choices=[NSMutableDictionary dictionary];
    s.replies=[NSMutableDictionary dictionary]; s.folders=[NSMutableDictionary dictionary];
    s.scripts=[NSMutableDictionary dictionary]; s.order=[NSMutableArray array]; s.hosts=[NSMutableSet set];
    s.navigations=[NSMapTable strongToStrongObjectsMapTable];
    s.scale=scale; s.tid=tid; s.flags=127; s.defaultDialogs=YES; s.dialogs=[NSMutableDictionary dictionary];
    WKWebViewConfiguration *config=[WKWebViewConfiguration new];
    NSString *key=folder.lowercaseString;
    if (!stores[key]) {
        KJar *jar=[KJar new];
        jar.store=[WKWebsiteDataStore nonPersistentDataStore];
        jar.queue=[NSMutableArray array];
        s.jar=jar;
    } else s.jar=stores[key];
    WKWebsiteDataStore *store=s.jar.store;
    if (!store || [store isPersistent]) return nil;
    config.websiteDataStore=store;
    config.mediaTypesRequiringUserActionForPlayback=WKAudiovisualMediaTypeAll;
    [config setURLSchemeHandler:s forURLScheme:@"keainie-local"];
    [config setURLSchemeHandler:s forURLScheme:@"keainie-file"];
    [config setURLSchemeHandler:s forURLScheme:@"keainie-response"];
    config.preferences.elementFullscreenEnabled=YES;
    [config.userContentController addScriptMessageHandlerWithReply:s contentWorld:WKContentWorld.pageWorld name:@"keainie"];
    [config.userContentController addScriptMessageHandlerWithReply:s contentWorld:WKContentWorld.defaultClientWorld name:@"keainie"];
    s.page=[[WKWebView alloc] initWithFrame:NSMakeRect(0,0,1,1) configuration:config];
    if (!s.page) return nil;
    stores[key]=s.jar;
    // WKWebView.title 支持 KVO，文档加载完了还会改。关闭前先撤观察。
    [s.page addObserver:s forKeyPath:@"title" options:0 context:NULL];
    s.page.inspectable=YES;
    s.page.navigationDelegate=s; s.page.UIDelegate=s;
    s.page.autoresizingMask=NSViewMinYMargin;
    [s install];
    [parent addSubview:s.page];
    return s;
}

// SDK CookieManager、RFC 6265 第 5 节。按 URI 查和删共用域名、路径与安全连接检查。
// DeleteCookiesWithDomainAndPath 给了哪一项就精确比哪一项。
static BOOL matchesCookie(NSHTTPCookie *item,NSURL *url) {
    NSString *domain=item.domain.lowercaseString,*host=url.host.lowercaseString;
    BOOL match=[domain isEqual:host] || ([domain hasPrefix:@"."] &&
        ([host hasSuffix:domain] || [host isEqual:[domain substringFromIndex:1]]));
    NSString *path=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:YES].percentEncodedPath;
    if (!path.length) path=@"/";
    return match && (!item.secure || [url.scheme.lowercaseString isEqual:@"https"]) &&
        [path hasPrefix:item.path] && (path.length==item.path.length || [item.path hasSuffix:@"/"] ||
        [path characterAtIndex:item.path.length]=='/');
}
static BOOL cookie(KWeb *s,const Packet *p,NSArray<NSString *> *f) {
    WKHTTPCookieStore *jar=s.jar.store.httpCookieStore;
    unsigned tag=p->tag, op=p->op;
    if (op==GetJar || op==ClearCookies || op==DeleteUri || op==DeletePair) {
        NSURL *url=f[0].length?[NSURL URLWithString:f[0]]:nil;
        if ((f[0].length || op==DeleteUri) && !url.host) return NO;
        if (op==GetJar && ![s reserve]) return NO;
        BOOL queued=[s.jar enqueue:^(dispatch_block_t done){
            [jar getAllCookies:^(NSArray<NSHTTPCookie *> *items){
                dispatch_group_t group=dispatch_group_create();
                BOOL failed=NO;
                for (NSHTTPCookie *item in items) {
                    if (url && !matchesCookie(item,url)) continue;
                    if (op!=GetJar) {
                        if (op!=ClearCookies && ![f[1] isEqual:item.name]) continue;
                        if (op==DeletePair && ((f[2].length && [f[2] caseInsensitiveCompare:item.domain]!=NSOrderedSame) ||
                            (f[3].length && ![f[3] isEqual:item.path]))) continue;
                        dispatch_group_enter(group);
                        [jar deleteCookie:item completionHandler:^{ dispatch_group_leave(group); }];
                        continue;
                    }
                    unsigned site=[item.sameSitePolicy isEqual:NSHTTPCookieSameSiteStrict]?2:
                        [item.sameSitePolicy isEqual:NSHTTPCookieSameSiteLax]?1:3;
                    if (![s push:CookieItem tag:tag value:item.secure+2*item.HTTPOnly+4*site
                        fields:@[item.name,item.value,item.domain,item.path]]) { failed=YES; break; }
                    NSMutableData *event=(NSMutableData *)s.events.lastObject;
                    ((Packet *)event.mutableBytes)->expires=item.expiresDate?item.expiresDate.timeIntervalSince1970:-1;
                }
                if (op==GetJar) {
                    s.reserved--;
                    [s push:JarEnd tag:tag value:failed fields:@[]];
                }
                dispatch_group_notify(group,dispatch_get_main_queue(),done);
            }];
        }];
        if (!queued && op==GetJar) s.reserved--;
        return queued;
    }
    // Foundation HTTPCookie 的公开属性只有 Lax 和 Strict 可明确写入。
    NSMutableDictionary *props=[@{NSHTTPCookieName:f[0],NSHTTPCookieValue:f[1],
        NSHTTPCookieDomain:f[2],NSHTTPCookiePath:f[3]} mutableCopy];
    if (p->value&1) props[NSHTTPCookieSecure]=@"TRUE";
    if (op==SetCookie) {
        unsigned site=p->value>>2;
        if ((p->value&2) || (site!=1 && site!=2) || !isfinite(p->expires)) return NO;
        props[NSHTTPCookieSameSitePolicy]=site==2?NSHTTPCookieSameSiteStrict:NSHTTPCookieSameSiteLax;
        if (p->expires==-1) props[NSHTTPCookieDiscard]=@"TRUE";
        else props[NSHTTPCookieExpires]=[NSDate dateWithTimeIntervalSince1970:p->expires];
    }
    NSHTTPCookie *item=[NSHTTPCookie cookieWithProperties:props];
    if (!item || (op==SetCookie && ![item.sameSitePolicy isEqual:props[NSHTTPCookieSameSitePolicy]])) return NO;
    return [s.jar enqueue:^(dispatch_block_t done){
        if (op==SetCookie) [jar setCookie:item completionHandler:done];
        else [jar deleteCookie:item completionHandler:done];
    }];
}

static BOOL act(KWeb *s,const Packet *p,NSArray<NSString *> *fields) {
    WKWebView *w=s.page;
    NSString *a=fields[0];
    unsigned tag=p->tag;
    switch (p->op) {
    case Layout: {
        if (!isfinite(p->zoom) || p->zoom<=0 || p->right<p->left || p->bottom<p->top) return NO;
        double k=s.scale, y=w.superview.isFlipped?p->top/k:w.superview.bounds.size.height-p->bottom/k;
        s.pixels=NSMakeRect(p->left,p->top,(double)p->right-p->left,(double)p->bottom-p->top);
        w.frame=NSMakeRect(p->left/k,y,((double)p->right-p->left)/k,((double)p->bottom-p->top)/k);
        w.hidden=!p->value; w.pageZoom=p->zoom;
        w.underPageBackgroundColor=[NSColor colorWithSRGBRed:p->red/255. green:p->green/255. blue:p->blue/255. alpha:p->alpha/255.];
        break;
    }
    case Focus:
        if (!w.window) return NO;
        if (![w.window makeFirstResponder:w]) return NO;
        if (p->value) [w evaluateJavaScript:p->value==2?@"window.enter?.(true)":@"window.enter?.(false)"
            inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld completionHandler:nil];
        break;
    case LeaveFocus:
        if (focused(w)) return [w.window makeFirstResponder:nil];
        break;
    case Html:
        s.requestedByHost=[NSURL URLWithString:@"about:blank"]; s.requestedLocal=nil;
        return [w loadHTMLString:a baseURL:s.requestedByHost]!=nil;
    case WatchMenu: s.watchMenu=!!p->value; break;
    case SupplyResponse: case RewriteRequest:
        return [s replaceNavigation:tag response:p->op==SupplyResponse code:p->value fields:fields];
    case SaveDownload: case CancelDownload: return [s download:@(tag) save:p->op==SaveDownload];
    case PrintPdf: {
        if (![s reserve]) return NO;
        [w createPDFWithConfiguration:nil completionHandler:^(NSData *data,NSError *error){
            [s transfer:error?nil:data tag:tag pdf:YES];
        }];
        break;
    }
    case SendRequest: case Url: {
        NSURLComponents *url=[NSURLComponents componentsWithString:a];
        if ([url.scheme.lowercaseString isEqual:@"file"]) {
            if (url.host.length || url.user || url.password || url.port ||
                ![url.percentEncodedPath.uppercaseString hasPrefix:@"/C:/"]) return NO;
            url.scheme=@"keainie-file"; url.host=@"c";
            url.percentEncodedPath=[url.percentEncodedPath substringFromIndex:3];
            s.requestedByHost=s.requestedLocal=url.URL;
            if (!s.requestedLocal) return NO;
            return [w loadRequest:[NSURLRequest requestWithURL:s.requestedLocal]]!=nil;
        }
        if (!permitted(url.URL) || local(url.URL)) return NO;
        if (url.host && s.folders[url.host.lowercaseString]) {
            if (![url.scheme isEqual:@"https"] || url.port || url.user || url.password) return NO;
            url.scheme=@"keainie-local";
        }
        s.requestedByHost=url.URL;
        s.requestedLocal=[url.scheme isEqual:@"keainie-local"]?url.URL:nil;
        NSMutableURLRequest *request=[NSMutableURLRequest requestWithURL:url.URL];
        if (p->op==SendRequest) {
            NSDictionary *headers=headerFields(fields[2]);
            NSData *body=decoded(fields[3]);
            NSString *method=fields[1].uppercaseString;
            if (!headers || !body || !([method isEqual:@"GET"] || [method isEqual:@"POST"])) return NO;
            request.HTTPMethod=method; request.allHTTPHeaderFields=headers;
            if ([method isEqual:@"POST"]) request.HTTPBody=body;
        }
        return [w loadRequest:request]!=nil;
    }
    case Back: s.requestedByHost=s.requestedLocal=w.backForwardList.backItem.URL; [w goBack]; break;
    case Forward: s.requestedByHost=s.requestedLocal=w.backForwardList.forwardItem.URL; [w goForward]; break;
    case Halt: [w stopLoading]; break;
    case Refresh: s.requestedByHost=s.requestedLocal=w.URL; return [w reload]!=nil;
    case Decide: case AnswerKey: {
        Decision block=s.choices[@(tag)];
        [s.choices removeObjectForKey:@(tag)];
        if (!block) return NO;
        block(p->value!=0);
        break;
    }
    case Preview: {
        // WKWebView.takeSnapshot、NSBitmapImageRep。把字节抄到队列，STA 写入 IStream。
        if (![s reserve]) return NO;
        BOOL jpeg=p->value==1;
        [w takeSnapshotWithConfiguration:nil completionHandler:^(NSImage *image,NSError *error){
            s.reserved--;
            if (s.closed) return;
            CGImageRef cg=[image CGImageForProposedRect:NULL context:nil hints:nil];
            NSBitmapImageRep *rep=cg?[[NSBitmapImageRep alloc] initWithCGImage:cg]:nil;
            NSData *data=[rep representationUsingType:jpeg?NSBitmapImageFileTypeJPEG:NSBitmapImageFileTypePNG properties:@{}];
            NSUInteger chunk=WV_REPLY-sizeof(Packet);
            BOOL ok=data.length && s.events.count+s.reserved+(data.length+chunk-1)/chunk<512;
            if (ok) for (NSUInteger at=0;at<data.length;at+=chunk) {
                NSUInteger n=MIN(chunk,data.length-at);
                NSMutableData *part=[NSMutableData dataWithLength:sizeof(Packet)+n];
                Packet *head=part.mutableBytes;
                head->op=PreviewData; head->tag=tag; head->value=(unsigned)n;
                [data getBytes:head->text range:NSMakeRange(at,n)];
                [s.events addObject:part];
            }
            [s push:PreviewEnd tag:tag value:ok fields:@[]];
        }];
        break;
    }
    case Evaluate: {
        if (tag && ![s reserve]) return NO;
        [w evaluateJavaScript:a completionHandler:^(id value,NSError *err){
            if (!tag) return;
            s.reserved--;
            if (s.closed) return;
            if (![s push:Evaluated tag:tag value:0 fields:@[err?@"null":json(value)]])
                [s push:Evaluated tag:tag value:0 fields:@[@"null"]];
        }];
        break;
    }
    case Configure:
        s.flags=p->flags; w.inspectable=!!(s.flags&16);
        [w evaluateJavaScript:(s.flags&8)?@"window.menus=true":@"window.menus=false" inFrame:nil
            inContentWorld:WKContentWorld.defaultClientWorld completionHandler:nil];
        [s install]; break;
    case Inject: {
        NSString *key=@(tag).stringValue;
        s.scripts[key]=a; [s.order addObject:key]; [s install]; break;
    }
    case Uninject: [s.order removeObject:a]; [s.scripts removeObjectForKey:a]; [s install]; break;
    case Plain: case Json: {
        if (!(s.flags&2)) return NO;
        id message=a;
        if (p->op==Json) message=[NSJSONSerialization JSONObjectWithData:[a dataUsingEncoding:NSUTF8StringEncoding]
            options:NSJSONReadingFragmentsAllowed error:nil];
        if (!message) return NO;
        [w callAsyncJavaScript:@"window.chrome.webview.dispatchEvent(new MessageEvent('message',{data:payload}))"
            arguments:@{@"payload":message} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
        break;
    }
    case MapHost: {
        NSString *name=a.lowercaseString;
        NSCharacterSet *allowed=[NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz0123456789.-"];
        if (!name.length || [name hasSuffix:@"."] || [name rangeOfCharacterFromSet:allowed.invertedSet].location!=NSNotFound ||
            !fields[1].length) return NO;
        s.folders[name]=fields[1]; break;
    }
    case UnmapHost: [s.folders removeObjectForKey:a.lowercaseString]; break;
    case AddHost: [s.hosts addObject:a]; [s install]; break;
    case DropHost: [s.hosts removeObject:a]; [s install]; break;
    case ReplyDialog: {
        Response reply=s.dialogs[@(tag)];
        [s.dialogs removeObjectForKey:@(tag)];
        if (!reply) return NO;
        reply(p->value?a:nil,nil);
        break;
    }
    case ReplyHost: {
        Response reply=s.replies[@(tag)];
        [s.replies removeObjectForKey:@(tag)];
        if (!reply) return NO;
        if (!p->value) reply(nil,@"Invoke");
        else if (p->value==1) reply(a,nil);
        else if (p->value==2) reply(@(a.doubleValue),nil);
        else reply(nil,nil);
        break;
    }
    case DeleteUri: case DeletePair: case GetJar: case SetCookie: case ClearCookies: case DropCookie: return cookie(s,p,fields);
    default: return NO;
    }
    return YES;
}

// 两边都核长度。只在主线程上用这个入口，回答复制出来以后调用方才进 COM。
uint32_t keainie_web(const Packet *p,size_t n,void *out,size_t cap,NSView *parent,int scale,uint64_t tid) {
    if (!NSThread.isMainThread || n<sizeof(*p) || n>WV_LIMIT || n%2 || !p->view) return 0;
    if (!views) { views=[NSMutableDictionary dictionary]; stores=[NSMutableDictionary dictionary]; }
    KWeb *s=views[@(p->view)];
    if (s && s.tid!=tid) return 0;
    if (p->op==Poll) {
        BOOL active=focused(s.page);
        if (s && s.focused!=active && [s push:active?FocusIn:FocusOut tag:0 value:0 fields:@[]]) s.focused=active;
        NSData *data=s.events.firstObject;
        if (!data || data.length>cap) return 0;
        [data getBytes:out length:data.length];
        [s.events removeObjectAtIndex:0];
        return (uint32_t)data.length;
    }
    const uint16_t *at=p->text, *end=(const uint16_t *)((const char *)p+n);
    NSMutableArray *fields=[NSMutableArray array];
    for (int i=0;i<4;i++) {
        const uint16_t *start=at;
        while (at<end && *at) at++;
        if (at==end) return 0;
        NSString *field=[[NSString alloc] initWithCharacters:start length:at-start];
        if (!field) return 0;
        [fields addObject:field]; at++;
    }
    if (p->op==OpenView) {
        if (s) return 0;
        s=openView(parent,fields[0],tid,scale);
        if (s) { s.hwnd=p->value; views[@(p->view)]=s; }
        return s!=nil;
    }
    if (!s) return 0;
    if (p->op==CloseView) {
        [views removeObjectForKey:@(p->view)];
        // WKWebsiteDataStore.nonPersistent：只让同时打开同目录的控件共用。
        // 旧的 Cookie 操作可能还在完成，先断开入口，重开不会接回旧会话。
        BOOL shared=NO;
        for (KWeb *other in views.allValues) if (other.jar==s.jar) { shared=YES; break; }
        if (!shared) [stores removeObjectsForKeys:[stores allKeysForObject:s.jar]];
        [s close];
        return 1;
    }
    if (p->op==Layout) {
        if (s.page.superview!=parent) { [s.page removeFromSuperview]; [parent addSubview:s.page]; }
        s.hwnd=p->tag; s.scale=scale;
    }
    return act(s,p,fields);
}

// ADR 0331、NSView.frame。原始 Bounds 留在窗口像素里，换屏重算，避免来回舍入。
void keainie_web_scale(NSView *parent,int scale) {
    if (!parent || scale<1) return;
    for (KWeb *s in views.allValues) {
        if (s.page.superview!=parent || s.scale==scale) continue;
        s.scale=scale;
        NSRect r=s.pixels;
        double y=parent.flipped?NSMinY(r)/scale:parent.bounds.size.height-NSMaxY(r)/scale;
        s.page.frame=NSMakeRect(NSMinX(r)/scale,y,NSWidth(r)/scale,NSHeight(r)/scale);
    }
}

// WKWebView.takeSnapshot：只在台子要图时取。客户区没盖住的像素透明，合成和裁剪交给
// stage/shot.rs。每轮独立，等齐同一窗口的图再按挂上去的次序画，晚到的绝不挪到下一轮。
typedef void (*ShotReply)(void *,const uint32_t *,size_t);
int keainie_web_shot(unsigned hwnd,unsigned width,unsigned height,void *ctx,ShotReply reply) {
    NSArray *keys=[views.allKeys sortedArrayUsingSelector:@selector(compare:)];
    NSMutableArray<KWeb *> *pages=[NSMutableArray array];
    NSMutableArray<NSValue *> *rects=[NSMutableArray array];
    NSMutableArray *images=[NSMutableArray array];
    for (NSNumber *key in keys) {
        KWeb *s=views[key];
        if (s.hwnd!=hwnd || s.page.hidden || NSIsEmptyRect(s.pixels)) continue;
        [pages addObject:s];
        [rects addObject:[NSValue valueWithRect:s.pixels]];
        [images addObject:NSNull.null];
    }
    if (!pages.count) return 0;
    __block NSUInteger left=pages.count;
    for (NSUInteger i=0;i<pages.count;i++) {
        [pages[i].page takeSnapshotWithConfiguration:nil completionHandler:^(NSImage *image,NSError *err){
            if (image) images[i]=image;
            if (--left) return;
            size_t count=(size_t)width*height;
            NSMutableData *data=[NSMutableData dataWithLength:count*4];
            CGColorSpaceRef space=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            CGContextRef g=CGBitmapContextCreate(data.mutableBytes,width,height,8,(size_t)width*4,space,
                kCGImageAlphaPremultipliedFirst|kCGBitmapByteOrder32Little);
            CGColorSpaceRelease(space);
            if (!g) { reply(ctx,NULL,0); return; }
            for (NSUInteger j=0;j<images.count;j++) {
                NSImage *part=images[j]==NSNull.null?nil:images[j];
                CGImageRef cg=[part CGImageForProposedRect:NULL context:nil hints:nil];
                if (!cg) { count=0; break; }
                NSRect r=rects[j].rectValue;
                r.origin.y=height-NSMaxY(r);
                CGContextDrawImage(g,r,cg);
            }
            CGContextRelease(g);
            reply(ctx,data.bytes,count);
        }];
    }
    return 1;
}
