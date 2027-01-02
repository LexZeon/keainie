// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。苹果 WKWebViewConfiguration、WKNavigationDelegate、WKUIDelegate、
// WKUserContentController、WKWebsiteDataStore、WKURLSchemeHandler。所有状态都在主线程。
// 没有默认数据存储，不改系统代理。宿主自己答的主机走 webview_net.m 那条本机回环（ADR 0403）。
#import <WebKit/WebKit.h>
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <errno.h>
#import <fcntl.h>
#import <limits.h>
#import <sys/stat.h>
#import <unistd.h>
#import "webview_net.h"
#import "../../../../dlls/webview/wire.h"

// ADR 0374。主线程从宿主取得按钮译文，ARC 保留副本。旧宿主没有传入译文时取消表单。
static NSString *acceptTitle, *cancelTitle;
static bool dialogRTL;
void keainie_web_language(const char *accept, const char *cancel, bool rtl) {
    acceptTitle=[NSString stringWithUTF8String:accept];
    cancelTitle=[NSString stringWithUTF8String:cancel];
    dialogRTL=rtl;
}

// Mac 这边有了新事件就叫醒那条 STA，它的消息窗口收 WM_APP。
static void (*wake)(uint32_t hwnd);
void keainie_web_wake(void (*call)(uint32_t)) { wake=call; }
// 盘符对到 Mac 的哪个文件夹（ADR 0157），由底座的盘符表答，写进 out，答长度，0 是没有这个盘。
static size_t (*driveRoot)(uint8_t letter, char *out, size_t room);
void keainie_web_drives(size_t (*call)(uint8_t, char *, size_t)) { driveRoot=call; }
// 开着网页的那个程序自己的 exe，「C:\夹\名.exe」，写成本地页的地址。没有盘符的不记。
static NSURL *programFile;
void keainie_web_program(const char *path) {
    NSString *s=[[NSString stringWithUTF8String:path] stringByReplacingOccurrencesOfString:@"\\" withString:@"/"];
    if (s.length<4 || [s characterAtIndex:1]!=':' || [s characterAtIndex:2]!='/') return;
    NSURLComponents *u=[NSURLComponents new];
    u.scheme=@"keainie-file"; u.host=[s substringToIndex:1].lowercaseString; u.path=[s substringFromIndex:2];
    programFile=u.URL;
}

typedef void (^Decision)(BOOL);
typedef void (^Response)(id, NSString *);
// WKHTTPCookieStore 的操作异步完成。同一份 WKWebsiteDataStore 共用一条主线程队列，
// 不能把 setCookie 返回当成写完，也不能让下一次查询越过批量删除。
typedef void (^CookieWork)(dispatch_block_t);
@interface KJar : NSObject
@property(nonatomic,strong) KNet *net;
@property(nonatomic,strong) NSMutableSet<NSString *> *taken; // 宿主答过主文档的主机，过滤器里没有写明它
@property(nonatomic,copy) NSSet<NSString *> *names;          // 要改名才走得了代理的主机
@property(nonatomic,strong) WKWebsiteDataStore *store;
@property(nonatomic,strong) NSMutableArray<CookieWork> *queue;
@property(nonatomic) unsigned scheme;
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

// 宿主先答好、还没交给网页的主文档。
@interface KGiven : NSObject
@property(nonatomic,strong) NSURL *url;
@property(nonatomic) unsigned code;
@property(nonatomic,copy) NSString *reason;
@property(nonatomic,strong) KHeaders *headers;
@property(nonatomic,strong) NSData *body;
@end
@implementation KGiven
@end

@interface KJar (Names)
- (void)route;
- (NSURL *)pageURL:(NSURL *)url;
- (NSString *)toPage:(NSString *)text;
- (NSString *)toHost:(NSString *)text;
@end

@interface KStage : NSWindow
@property(nonatomic) CGFloat grain; // 台子一个点几个像素，网页的 devicePixelRatio 跟它，不跟这台 Mac 的屏幕
@end
@interface KWeb : NSObject <WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate, WKScriptMessageHandlerWithReply, WKURLSchemeHandler>
@property(nonatomic,strong) WKWebView *page;
@property(nonatomic,strong) KStage *stage; // 不开窗口的台子才有，见 KStage
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSURLRequest *> *requests;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,WKDownload *> *downloads;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Decision> *destinations;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSFileHandle *> *downloadDirs;
@property(nonatomic,strong) NSURL *replacement, *expected; // expected：放行了、还没提交的主文档
@property(nonatomic,strong) KGiven *given, *shown;        // shown：交给网页的主文档，报回应时带上正文
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,KAsk *> *asks;
@property(nonatomic,copy) NSArray<NSString *> *filters;
@property(nonatomic,strong) NSError *lost;                // 替网页去取时的真错误，网页那头只看到坏回答
@property(nonatomic,strong) NSString *activeMethod;
@property(nonatomic) unsigned window;                     // STA 的消息窗口
@property(nonatomic) BOOL signaled;
@property(nonatomic) NSUInteger partAt;
@property(nonatomic,strong) NSMutableData *inbox;
@property(nonatomic,strong) NSData *blob;
@property(nonatomic) BOOL watchMenu;
@property(nonatomic,strong) KJar *jar;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Response> *dialogs;
@property(nonatomic,strong) NSAlert *sheet;
@property(nonatomic) BOOL defaultDialogs;
@property(nonatomic,strong) NSMutableArray<NSData *> *events;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Decision> *choices;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,Response> *replies;
@property(nonatomic,strong) NSMutableDictionary<NSString *,NSArray *> *folders; // 主机 → 夹、跨源怎么办
@property(nonatomic,strong) NSMutableDictionary<NSString *,NSString *> *scripts;
@property(nonatomic,strong) NSMutableArray<NSString *> *order;
@property(nonatomic,strong) NSMutableSet<NSString *> *hosts;
@property(nonatomic,strong) NSString *origin;
// 宿主要去、WebKit 还没来问的，一次一条：网址、算不算它亲手打开的本地页
@property(nonatomic,strong) NSMutableArray<NSArray *> *wanted;
@property(nonatomic,strong) NSURL *allowedLocal;
@property(nonatomic,strong) NSMapTable<WKNavigation *,NSNumber *> *navigations;
@property(nonatomic) unsigned serial, active, flags, reserved;
@property(nonatomic) unsigned allowed;            // 宿主答应了、WebKit 还没真开始取的那次
@property(nonatomic) unsigned failure, failedTag; // 出错页还没显示完，显示完才报这次导航失败
@property(nonatomic,copy) NSString *badSite;      // 证书不对的那个地址，报完失败再说
@property(nonatomic) int status;                  // 主文档的 HTTP 状态码
@property(nonatomic) unsigned slot;               // 同一份存储里的第几扇，关了的号可以再用
@property(nonatomic,copy) NSString *agent, *sent; // 该有的用户代理；垫了记号、真送出去的
@property(nonatomic) uint64_t tid;
@property(nonatomic) double scale;
@property(nonatomic) BOOL closed, focused, keepKey; // keepKey：宿主对这一下按键关掉了浏览器自己的动作
@property(nonatomic,strong) NSArray *dropTypes;
@property(nonatomic) unsigned hwnd;
@property(nonatomic) NSRect pixels;
@end
@interface KWeb ()
- (void)handle:(KAsk *)ask;
- (void)applyAgent;
@end
static NSMutableDictionary<NSNumber *,KWeb *> *views;
static NSMutableDictionary<NSString *,KJar *> *stores;

static NSString *json(id v) {
    if (!v || ![NSJSONSerialization isValidJSONObject:@[v]]) return @"null";
    // 网页自己的 JSON.stringify 不转义斜杠，宿主常拿字符串直接比网址。
    NSData *d=[NSJSONSerialization dataWithJSONObject:v options:NSJSONWritingFragmentsAllowed|NSJSONWritingWithoutEscapingSlashes error:nil];
    return d ? [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] : @"null";
}
// ADR 0403。IP 地址和 localhost，系统不让走代理。给网页用「它.localhost」（RFC 6761，永远指向本机，WebKit 也当安全来源），
// 说给宿主听时换回原来的名字。
static BOOL renamed(NSString *host) {
    static NSRegularExpression *ip;
    if (!ip) ip=[NSRegularExpression regularExpressionWithPattern:@"^\\d{1,3}(\\.\\d{1,3}){3}$" options:0 error:nil];
    return [host isEqual:@"localhost"] || [ip numberOfMatchesInString:host options:0 range:NSMakeRange(0,host.length)];
}
static NSString *trueHost(NSString *host) {
    host=host.lowercaseString;
    NSString *name=[host hasSuffix:@".localhost"]?[host substringToIndex:host.length-10]:nil;
    return name && renamed(name)?name:host;
}
static NSURL *trueURL(NSURL *url) {
    NSString *name=trueHost(url.host);
    if (!name || [name isEqual:url.host.lowercaseString]) return url;
    NSURLComponents *c=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:YES];
    c.host=name;
    return c.URL;
}
static NSString *external(NSURL *url) {
    if ([url.scheme isEqual:@"keainie-file"]) {
        NSURLComponents *c=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:NO];
        NSString *drive=[NSString stringWithFormat:@"/%@:",url.host.uppercaseString];
        c.scheme=@"file"; c.host=@""; c.percentEncodedPath=[drive stringByAppendingString:c.percentEncodedPath];
        return c.string;
    }
    return trueURL(url).absoluteString ?: @"about:blank";
}
static BOOL isLetter(unichar c) { return (c>='a' && c<='z') || (c>='A' && c<='Z'); }
// WHATWG《URL Standard》的 file 一族：斜杠写几条都行，反斜杠当斜杠，「C|」当「C:」，localhost 当没写，盘符算大写。
// 没有盘符的（别的机器上的共享）不开。页面里用「keainie-file://盘符/…」。
static NSURL *localURL(NSString *text) {
    if (text.length<5 || [[text substringToIndex:5] caseInsensitiveCompare:@"file:"]!=NSOrderedSame) return nil;
    NSString *path=[text substringFromIndex:5], *more=@"";
    NSRange cut=[path rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"?#"]];
    if (cut.length) { more=[path substringFromIndex:cut.location]; path=[path substringToIndex:cut.location]; }
    path=[path stringByReplacingOccurrencesOfString:@"\\" withString:@"/"];
    NSString *(^bare)(NSString *)=^(NSString *s){ while ([s hasPrefix:@"/"]) s=[s substringFromIndex:1]; return s; };
    path=bare(path);
    if ([path.lowercaseString hasPrefix:@"localhost/"]) path=bare([path substringFromIndex:10]);
    if (path.length<3 || !isLetter([path characterAtIndex:0]) || !strchr(":|",(char)[path characterAtIndex:1]) ||
        [path characterAtIndex:1]>127 || [path characterAtIndex:2]!='/') return nil;
    return [NSURLComponents componentsWithString:[NSString stringWithFormat:@"keainie-file://%@%@%@",
        [path substringToIndex:1].lowercaseString,[path substringFromIndex:2],more]].URL;
}
static BOOL local(NSURL *url) { return [url.scheme isEqual:@"keainie-file"]; }
// 去掉「#」后面：本地页在自己里头换锚点（单页程序常这么换画面）还是那一页。
static NSString *noHash(NSString *s) { return [s componentsSeparatedByString:@"#"][0]; }
static BOOL web(NSURL *url) { return [url.scheme isEqual:@"http"] || [url.scheme isEqual:@"https"]; }
static BOOL permitted(NSURL *url) {
    return web(url) || local(url) || [url.absoluteString isEqual:@"about:blank"];
}

// 过滤器是对整个网址比的通配，这里只要主机那一段。没写主机的（「*」）只认 .localhost，那下面没有真网站。
typedef struct { NSString *scheme, *host; int port; } KGlob;
static BOOL globOf(NSString *filter,KGlob *g) {
    NSRange at=[filter rangeOfString:@"://"];
    g->scheme=@"*"; g->host=@"*"; g->port=0;
    if (at.location==NSNotFound) return [filter hasPrefix:@"*"] || [filter hasPrefix:@"?"];
    g->scheme=[filter substringToIndex:at.location].lowercaseString;
    if (!([g->scheme isEqual:@"http"] || [g->scheme isEqual:@"https"] ||
        [g->scheme rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"*?"]].length)) return NO;
    NSString *rest=[filter substringFromIndex:NSMaxRange(at)].lowercaseString;
    rest=[rest componentsSeparatedByString:@"/"][0];
    NSRange colon=[rest rangeOfString:@":" options:NSBackwardsSearch];
    if (colon.length) { g->port=[rest substringFromIndex:NSMaxRange(colon)].intValue; rest=[rest substringToIndex:colon.location]; }
    g->host=rest.length?rest:@"*";
    return YES;
}
static BOOL wild(NSString *s) { return [s rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"*?"]].length!=0; }
// 通配后面剩下的那段域名，代理按结尾比。
static NSString *tail(NSString *glob) {
    NSRange last=[glob rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"*?"] options:NSBackwardsSearch];
    NSString *end=[glob substringFromIndex:NSMaxRange(last)];
    NSRange dot=[end rangeOfString:@"."];
    end=dot.length?[end substringFromIndex:NSMaxRange(dot)]:@"";
    return [end containsString:@"."]?end:@"localhost";
}

// 好多软件、好多东西共用的文件夹：盘的根、用户的家和里面那几个大夹、装软件的夹。parts 是小写的每一级。
static BOOL common(NSArray<NSString *> *parts) {
    static NSSet *names;
    if (!names) names=[NSSet setWithArray:@[@"users",@"volumes",@"private",@"tmp",@"temp",@"var",@"opt",@"applications",@"library",
        @"application support",@"desktop",@"documents",@"downloads",@"pictures",@"music",@"movies",@"videos",@"public",@"appdata",
        @"local",@"locallow",@"roaming",@"program files",@"program files (x86)",@"programdata",@"windows",@"system32",@"syswow64"]];
    return !parts.count || [names containsObject:parts.lastObject] ||
        (parts.count==2 && ([parts[0] isEqual:@"users"] || [parts[0] isEqual:@"volumes"]));
}
// 本地页 page 能不能取本地文件 want。真 Windows 上图片、样式、脚本从哪个文件夹取都行，软件的页面也常写「../include/…」。
// 这里收在同一个盘上它自己那套东西里：页面所在的夹往下都行；往上走的，两边共有的那一级不能是大家共用的夹。
static NSArray<NSString *> *split(NSURL *u) {
    NSArray *all=[u.path.lowercaseString componentsSeparatedByString:@"/"];
    return [all subarrayWithRange:NSMakeRange(1,all.count>1?all.count-2:0)]; // 去掉开头的空和最后的文件名
}
static BOOL within(NSURL *page,NSURL *want) {
    if (!page.host || [page.host caseInsensitiveCompare:want.host]!=NSOrderedSame) return NO;
    NSArray *from=split(page), *to=split(want);
    if ([to containsObject:@".."] || [from containsObject:@".."]) return NO;
    NSUInteger n=0;
    while (n<from.count && n<to.count && [from[n] isEqual:to[n]]) n++;
    return n==from.count || !common([from subarrayWithRange:NSMakeRange(0,n)]);
}
// 软件把页面现写在临时夹里、图和样式还在它装着的地方也很常见（SWT 的 Browser 就这样）：它自己那套东西同样算。
// 装在大家共用的夹里的（直接从「下载」里开的）不算。
static BOOL owned(NSURL *page,NSURL *want) {
    return within(page,want) || (programFile && !common(split(programFile)) && within(programFile,want));
}
// 页面里写着的「file:///C:/…」，WebKit 不从别的方案底下取。换成这里的写法，能不能取还是上面说了算。
// 只动标签里那几个属性和样式的 url()，显示出来的字不动。「\」只在认得出编码时换：汉字的第二个字节可能正是它。
static NSString *localRefs(NSString *text,BOOL css,BOOL slashes) {
    if (![text rangeOfString:@"file:" options:NSCaseInsensitiveSearch].length) return text;
    static NSRegularExpression *tags,*refs,*head;
    if (!head) {
        NSRegularExpression *(^make)(NSString *)=^(NSString *s){
            return [NSRegularExpression regularExpressionWithPattern:s options:NSRegularExpressionCaseInsensitive error:nil]; };
        tags=make(@"<style\\b[^>]*>[\\s\\S]*?</style|<[a-z](?:\"[^\"]*\"|'[^']*'|[^>\"'])*>");
        refs=make(@"(?:\\b(?:src|href|poster|data|background)\\s*=|\\burl\\()\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>)]+))");
        head=make(@"^\\s*file:[/\\\\]*(?:localhost[/\\\\]+)?([a-z])[:|][/\\\\]");
    }
    NSMutableString *out=[text mutableCopy];
    NSArray *places=css?@[[NSNull null]]:[tags matchesInString:text options:0 range:NSMakeRange(0,text.length)];
    for (id place in places.reverseObjectEnumerator) {
        NSRange all=css?NSMakeRange(0,text.length):[place range];
        for (NSTextCheckingResult *ref in [refs matchesInString:text options:0 range:all].reverseObjectEnumerator) {
            NSRange at={NSNotFound,0};
            for (int i=1;i<4 && at.location==NSNotFound;i++) at=[ref rangeAtIndex:i];
            if (at.location==NSNotFound) continue;
            NSString *was=[text substringWithRange:at];
            NSTextCheckingResult *m=[head firstMatchInString:was options:0 range:NSMakeRange(0,was.length)];
            if (!m) continue;
            NSString *rest=[was substringFromIndex:NSMaxRange(m.range)];
            if (slashes) rest=[rest stringByReplacingOccurrencesOfString:@"\\" withString:@"/"];
            [out replaceCharactersInRange:at withString:[NSString stringWithFormat:@"keainie-file://%@/%@",
                [was substringWithRange:[m rangeAtIndex:1]].lowercaseString,rest]];
        }
    }
    return out;
}
static NSData *localPage(NSData *bytes,NSString *type) {
    BOOL css=[type isEqual:@"text/css"];
    if (!css && ![type isEqual:@"text/html"] && ![type isEqual:@"application/xhtml+xml"]) return bytes;
    NSStringEncoding code=NSUTF8StringEncoding;
    NSString *text=[[NSString alloc] initWithData:bytes encoding:code];
    // 别的编码逐字节当 Latin-1，原样写得回去
    if (!text) text=[[NSString alloc] initWithData:bytes encoding:code=NSISOLatin1StringEncoding];
    NSString *now=text?localRefs(text,css,code==NSUTF8StringEncoding):nil;
    return now && now!=text?[now dataUsingEncoding:code] ?: bytes:bytes;
}
// 脚本后来写进去的也一样。只在本地页里换。
static NSString *const localScript=
    @"if(location.protocol==='keainie-file:')(()=>{"
    @"const one=s=>typeof s==='string'&&/^\\s*file:/i.test(s)?s.replace(/^\\s*file:[\\/\\\\]*(?:localhost[\\/\\\\]+)?([a-z])[:|][\\/\\\\]([^?#]*)/i,"
    @"(_,d,p)=>'keainie-file://'+d.toLowerCase()+'/'+p.replaceAll('\\\\','/')):s;"
    @"const all=s=>/file:/i.test(s)?String(s).replace(/<style\\b[^>]*>[^]*?<\\/style|<[a-z](?:\"[^\"]*\"|'[^']*'|[^>\"'])*>/gi,t=>"
    @"t.replace(/((?:\\b(?:src|href|poster|data|background)\\s*=|\\burl\\()\\s*)(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>)]+))/gi,(m,a,x,y,z)=>{"
    @"const was=x??y??z,now=one(was);return now===was?m:a+(x!==undefined?'\"'+now+'\"':y!==undefined?\"'\"+now+\"'\":now)})):s;"
    @"const call=(o,n,f)=>{const was=o[n];if(was)o[n]=function(...a){return was.apply(this,f(a))}};"
    @"for(const n of['write','writeln'])call(Document.prototype,n,a=>a.map(all));"
    @"call(Element.prototype,'insertAdjacentHTML',a=>[a[0],all(a[1])]);"
    @"call(Element.prototype,'setAttribute',a=>/^(src|href|poster|data|background)$/i.test(a[0])?[a[0],one(a[1])]:a);"
    @"const put=(o,n,f)=>{const d=o&&Object.getOwnPropertyDescriptor(o.prototype,n);"
    @"if(d?.set)Object.defineProperty(o.prototype,n,{...d,set(v){d.set.call(this,f(v))}})};"
    @"for(const n of['innerHTML','outerHTML'])put(Element,n,all);"
    @"for(const o of['HTMLImageElement','HTMLScriptElement','HTMLMediaElement','HTMLSourceElement','HTMLIFrameElement','HTMLEmbedElement'])put(window[o],'src',one);"
    @"for(const o of['HTMLLinkElement','HTMLAnchorElement','HTMLBaseElement'])put(window[o],'href',one);put(window.HTMLVideoElement,'poster',one)})();";
// 盘符对的 Mac 文件夹。没接上底座时（单测）只有 C 盘。
static NSString *driveFolder(unichar letter) {
    if (!isLetter(letter)) return nil;
    uint8_t upper=(uint8_t)(letter&~0x20);
    if (driveRoot) {
        char path[PATH_MAX];
        size_t n=driveRoot(upper,path,sizeof(path));
        return n && n<sizeof(path)?[NSFileManager.defaultManager stringWithFileSystemRepresentation:path length:n]:nil;
    }
    NSDictionary *env=NSProcessInfo.processInfo.environment;
    NSString *root=env[@"KEAINIE_BASE_HOME"] ?: [env[@"KEAINIE_HOME"] stringByAppendingPathComponent:@"base"];
    return upper=='C' && [root isAbsolutePath]?[root stringByAppendingPathComponent:@"drive_c"]:nil;
}
// WKURLSchemeHandler 只答改写过的本地页和它自己的相对资源，folder 是「C:\」起的全路径。每一级都从那个盘往下开。
// 不跟符号链接，不接受设备、目录、反斜线、编码出来的 NUL 或越过根的路径。
static NSData *fileData(NSString *folder, NSURL *url) {
    if (folder.length<3 || !url.path.length || [url.absoluteString containsString:@"%00"] || [url.path containsString:@"\\"]) return nil;
    NSString *root=driveFolder([folder characterAtIndex:0]);
    if (!root || ![url.path hasPrefix:@"/"]) return nil;
    folder=[folder substringFromIndex:3];
    while ([folder hasSuffix:@"\\"]) folder=[folder substringToIndex:folder.length-1];
    int fd=open(root.fileSystemRepresentation,O_RDONLY|O_NOFOLLOW|O_DIRECTORY);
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

static NSString *mediaType(NSString *extension) {
    static NSDictionary *own;
    if (!own) own=@{@"js":@"text/javascript",@"mjs":@"text/javascript",@"css":@"text/css",@"json":@"application/json",@"map":@"application/json",
        @"wasm":@"application/wasm",@"svg":@"image/svg+xml",@"woff":@"font/woff",@"woff2":@"font/woff2",@"webmanifest":@"application/manifest+json"};
    NSString *low=extension.lowercaseString;
    return own[low] ?: [UTType typeWithFilenameExtension:low].preferredMIMEType ?: @"application/octet-stream";
}

// RFC 9110 的 User-Agent：产品和括号里的注释之间，空格有几个都一样。WebKit 的请求不说是哪扇网页要的，这是唯一每扇能不同、
// 又跟着每一样请求（连同 Worker 的）走的地方。第几扇写成四进制，每个空格垫零到三个；头一扇不动。垫不下的就不垫。
static NSString *marked(NSString *agent,unsigned slot) {
    NSMutableString *s=[NSMutableString string];
    unsigned left=slot;
    int deep=0;
    for (NSUInteger i=0;i<agent.length;i++) {
        unichar c=[agent characterAtIndex:i];
        deep+=c=='('?1:c==')'?-1:0;
        [s appendFormat:@"%C",c];
        if (c!=' ' || deep) continue;
        for (unsigned n=left%4;n;n--) [s appendString:@" "];
        left/=4;
    }
    return left?agent:s;
}
@implementation KJar (Names)
// 每次过滤器、映射有变就重算哪些域名走代理。
- (void)route {
    NSMutableSet *domains=[NSMutableSet set], *names=[NSMutableSet set];
    void (^add)(NSString *)=^(NSString *host){
        if (renamed(host)) { [names addObject:host]; host=[host stringByAppendingString:@".localhost"]; }
        [domains addObject:host];
    };
    for (NSString *host in self.taken) add(host);
    for (KWeb *w in views.allValues) if (w.jar==self) {
        for (NSString *host in w.folders) add(host);
        for (NSString *f in w.filters) {
            KGlob g;
            if (!globOf(f,&g)) continue;
            if (wild(g.host)) [domains addObject:tail(g.host)]; else add(g.host);
        }
    }
    if (domains.count && !self.net) {
        self.net=[[KNet alloc] initWithStore:self.store];
        __weak KJar *weak=self;
        self.net.serve=^(KAsk *ask){ [weak serve:ask]; };
        self.net.claim=^KClaim(NSString *host,int port){ return [weak claim:host port:port]; };
    }
    self.names=self.net?names:nil;
    [self.net route:domains];
}
- (KClaim)claim:(NSString *)host port:(int)port {
    NSString *name=trueHost(host);
    BOOL ours=[self.taken containsObject:name], secure=port==443;
    for (KWeb *w in views.allValues) if (w.jar==self) {
        ours|=w.folders[name]!=nil;
        for (NSString *f in w.filters) {
            KGlob g;
            if (!globOf(f,&g) || (g.port && g.port!=port)) continue;
            if (wild(g.host)?![[NSPredicate predicateWithFormat:@"SELF LIKE %@",g.host] evaluateWithObject:name] ||
                ([tail(g.host) isEqual:@"localhost"] && ![name hasSuffix:@".localhost"]):![g.host isEqual:name]) continue;
            ours=YES;
            if (port!=80 && g.port==port && [g.scheme isEqual:@"https"]) secure=YES;
        }
        for (NSURL *url in @[w.expected ?: w.page.URL ?: NSNull.null]) if ((id)url!=NSNull.null &&
            [url.host.lowercaseString isEqual:host] && url.port.intValue==port && [url.scheme isEqual:@"https"]) secure=YES;
    }
    return !ours?ClaimNone:secure?ClaimSecure:ClaimPlain;
}
// 几个视图共用一份存储时，先认用户代理上的记号；没地方垫记号的，看主文档、再看请求是从哪个网址来的。
- (void)serve:(KAsk *)ask {
    NSString *agent=[ask header:@"User-Agent"];
    KWeb *best=nil;
    int score=-1;
    NSString *from=[ask header:@"Referer"] ?: [ask header:@"Origin"];
    NSURL *referer=from?[NSURL URLWithString:from]:nil;
    for (NSNumber *key in [views.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        KWeb *w=views[key];
        if (w.jar!=self) continue;
        int now=[w.expected isEqual:ask.url]?4:referer && [w.page.URL isEqual:referer]?3:
            referer.host && [w.page.URL.host isEqual:referer.host]?2:w.filters.count || w.folders.count;
        if ([w.sent isEqual:agent]) now+=8;
        if (now>score) { best=w; score=now; }
    }
    if (!best) { [ask fetch:nil]; return; }
    if (best.slot && score>=8) {
        NSMutableArray *headers=[NSMutableArray array];
        for (NSArray *pair in ask.headers) [headers addObject:[pair[0] caseInsensitiveCompare:@"User-Agent"]?pair:@[pair[0],best.agent]];
        ask.headers=headers;
    }
    [best handle:ask];
}
- (NSURL *)pageURL:(NSURL *)url {
    if (!web(url) || ![self.names containsObject:url.host.lowercaseString]) return url;
    NSURLComponents *c=[NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:YES];
    c.host=[url.host.lowercaseString stringByAppendingString:@".localhost"];
    return c.URL;
}
- (NSString *)toPage:(NSString *)text {
    for (NSString *name in self.names) {
        if (![text containsString:name]) continue;
        // JSON 里的斜杠可以带反斜线。后面要正好是主机名结束的地方，0.0.0.1 不能碰到 0.0.0.10。
        NSString *pattern=[NSString stringWithFormat:@"(https?:\\\\?/\\\\?/%@)(?![\\w.-])",[NSRegularExpression escapedPatternForString:name]];
        NSRegularExpression *find=[NSRegularExpression regularExpressionWithPattern:pattern options:NSRegularExpressionCaseInsensitive error:nil];
        text=[find stringByReplacingMatchesInString:text options:0 range:NSMakeRange(0,text.length) withTemplate:@"$1.localhost"];
    }
    return text;
}
- (NSString *)toHost:(NSString *)text {
    for (NSString *name in self.names) text=[text stringByReplacingOccurrencesOfString:[@"//" stringByAppendingString:[name stringByAppendingString:@".localhost"]]
        withString:[@"//" stringByAppendingString:name]];
    return text;
}
@end

@implementation KWeb
// SDK ExecuteScript、CapturePreview、GetCookies：一旦接单就给完成通知留一格。
// 512 是本地传输上限，普通消息和预览分块都不能占用预留的位置。
- (BOOL)full {
    return self.closed || self.events.count+self.reserved>=512;
}
// SDK GetDeferral：STA 取走事件后，决定函数还要等 Complete，另算在途上限。
- (BOOL)waitingFull {
    return self.choices.count+self.dialogs.count+self.replies.count+self.downloads.count+self.asks.count>=512;
}
- (BOOL)reserve {
    if (self.full) return NO;
    self.reserved++;
    return YES;
}
- (BOOL)push:(unsigned)op tag:(unsigned)t value:(unsigned)v fields:(NSArray<NSString *> *)fields {
    return [self push:op tag:t value:v fields:fields blob:nil];
}
- (BOOL)push:(unsigned)op tag:(unsigned)t value:(unsigned)v fields:(NSArray<NSString *> *)fields blob:(NSData *)blob {
    if (self.full) return NO;
    NSMutableData *data=[NSMutableData dataWithLength:sizeof(Packet)];
    Packet *p=data.mutableBytes;
    p->op=op; p->tag=t; p->value=v; p->left=(int)blob.length;
    for (int i=0;i<4;i++) {
        NSString *s=i<fields.count?fields[i]:@"";
        if ([s rangeOfString:@"\0"].location!=NSNotFound) return NO;
        NSData *bytes=[s dataUsingEncoding:NSUTF16LittleEndianStringEncoding];
        if (!bytes || data.length+bytes.length+2+blob.length>WV_MOST) return NO;
        [data appendData:bytes]; [data increaseLengthBy:2];
    }
    if (blob) { [data appendData:blob]; [data increaseLengthBy:blob.length%2]; }
    [self.events addObject:data];
    if (!self.signaled && self.window && wake) { self.signaled=YES; wake(self.window); }
    return YES;
}
- (void)finish:(unsigned)t code:(unsigned)code {
    if (t && [self push:Finished tag:t value:code fields:@[]])
        ((Packet *)((NSMutableData *)self.events.lastObject).mutableBytes)->left=self.status;
    if (t && self.badSite) [self push:BadCertificate tag:t value:5 fields:@[self.badSite]];
    self.badSite=nil;
}
// SDK Settings3、5、6：开关在下一次换页生效。信誉检查同一份存储里有一个要就都开（Settings8）。
- (void)applySettings {
    self.page.allowsMagnification=!!(self.flags&FlagPinch);
    self.page.allowsBackForwardNavigationGestures=!!(self.flags&FlagSwipe);
    BOOL check=NO;
    for (KWeb *w in views.allValues) if (w.jar==self.jar) check|=!!(w.flags&FlagReputation);
    self.page.configuration.preferences.fraudulentWebsiteWarningEnabled=check || (self.flags&FlagReputation);
}
- (void)applyScheme {
    NSAppearanceName name=self.jar.scheme==2?NSAppearanceNameDarkAqua:self.jar.scheme==1?NSAppearanceNameAqua:nil;
    // 没说过的跟着系统，不跟着窗口的标题栏（程序能单独说标题栏用深色）
    self.page.appearance=name?[NSAppearance appearanceNamed:name]:NSApp.effectiveAppearance;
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
static KHeaders *headerPairs(NSString *lines) {
    NSMutableArray *all=[NSMutableArray array];
    for (NSString *line in [lines componentsSeparatedByString:@"\r\n"]) {
        if (!line.length) continue;
        NSRange r=[line rangeOfString:@": "];
        if (r.location==NSNotFound || !r.location || [line rangeOfCharacterFromSet:NSCharacterSet.newlineCharacterSet].length) return nil;
        [all addObject:@[[line substringToIndex:r.location],[line substringFromIndex:NSMaxRange(r)]]];
    }
    return all;
}
// WebKit 一个头只收 16384 个字，多的一声不响截掉。Tauri 把全部页面的脚本摘要写进一条安全策略，截掉的摘要对应的脚本就全被拦
// （webview-site.c 的 policy）。这么长的改放进网页最开头的 <meta>，意思一样、没有上限；W3C CSP3 不许放进 meta 的几样照旧留在头上。
static NSData *movePolicy(NSData *body,NSMutableArray<NSArray<NSString *> *> *headers) {
    NSMutableString *tags=[NSMutableString string];
    for (NSUInteger i=0;i<headers.count;i++) {
        NSArray<NSString *> *pair=headers[i];
        if (pair[1].length<=16384 || [pair[0] caseInsensitiveCompare:@"Content-Security-Policy"]) continue;
        NSMutableArray *kept=[NSMutableArray array];
        for (NSString *policy in [pair[1] componentsSeparatedByString:@","]) {
            NSMutableArray *stay=[NSMutableArray array];
            for (NSString *one in [policy componentsSeparatedByString:@";"]) {
                NSString *name=[one stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet].lowercaseString;
                for (NSString *k in @[@"frame-ancestors",@"sandbox",@"report-uri",@"report-to"]) if ([name hasPrefix:k]) [stay addObject:one];
            }
            if (stay.count) [kept addObject:[stay componentsJoinedByString:@";"]];
            NSString *text=[[policy stringByReplacingOccurrencesOfString:@"&" withString:@"&amp;"] stringByReplacingOccurrencesOfString:@"\"" withString:@"&quot;"];
            [tags appendFormat:@"<meta http-equiv=\"Content-Security-Policy\" content=\"%@\">",text];
        }
        headers[i]=@[pair[0],[kept componentsJoinedByString:@","]];
    }
    if (!tags.length) return body;
    // 照 HTML 的次序，从头认到 <head> 为止，认到哪算哪，后面的脚本都在它之后。一个字节当一个字，位置不会错。
    NSString *text=[[NSString alloc] initWithData:body encoding:NSISOLatin1StringEncoding];
    NSString *gap=@"(?:\\s|<!--[\\s\\S]*?-->)*+", *rest=@"(?:\\s(?:[^>\"']++|\"[^\"]*+\"|'[^']*+')*+)?>";
    NSString *start=[NSString stringWithFormat:@"^(?:\\u00EF\\u00BB\\u00BF)?%@(?:<!doctype%@)?%@(?:<html%@)?%@(?:<head%@)?",gap,rest,gap,rest,gap,rest];
    NSRegularExpression *cut=[NSRegularExpression regularExpressionWithPattern:start options:NSRegularExpressionCaseInsensitive error:nil];
    NSMutableData *whole=[body mutableCopy];
    NSData *add=[tags dataUsingEncoding:NSUTF8StringEncoding];
    [whole replaceBytesInRange:NSMakeRange(NSMaxRange([cut rangeOfFirstMatchInString:text options:0 range:NSMakeRange(0,text.length)]),0)
        withBytes:add.bytes length:add.length];
    return whole;
}
// WebResourceRequested 放进来的回答。走代理来的当场交给网页；开始导航时问的，记下来，认领这个主机，
// 再放行原来那次导航，它马上从代理那头来取，来源就还是原来的网址。
- (BOOL)supply:(unsigned)tag code:(unsigned)code reason:(NSString *)reason headers:(KHeaders *)headers {
    NSData *body=self.blob ?: [NSData data];
    if (code<100 || code>599 || !headers) return NO;
    KAsk *ask=self.asks[@(tag)];
    KGiven *given=[KGiven new];
    given.code=code; given.reason=reason; given.headers=headers; given.body=body;
    if (ask) {
        [self.asks removeObjectForKey:@(tag)];
        [self give:given to:ask];
        return YES;
    }
    NSURLRequest *original=self.requests[@(tag)];
    Decision decide=self.choices[@(tag)];
    if (!original || !decide) return NO;
    [self.choices removeObjectForKey:@(tag)];
    NSURL *to=original.URL;
    if (web(to)) {
        [self.jar.taken addObject:trueHost(to.host)];
        [self.jar route];
        to=[self.jar pageURL:to];
    }
    given.url=to; self.given=given;
    if ([to isEqual:original.URL]) { decide(YES); return YES; }
    [self.requests removeObjectForKey:@(tag)];
    decide(NO);
    self.replacement=to; self.active=tag; self.activeMethod=original.HTTPMethod; self.status=0;
    if ([self.page loadRequest:[NSURLRequest requestWithURL:to]]) return YES;
    self.replacement=nil; self.given=nil;
    [self finish:tag code:16];
    return NO;
}
// 头和正文里的原名换成网页认得的那个。不是文字的正文不碰。
- (void)give:(KGiven *)given to:(KAsk *)ask {
    KJar *jar=self.jar;
    NSData *body=given.body;
    NSMutableArray *headers=[NSMutableArray array];
    NSString *type=@"";
    for (NSArray *pair in given.headers) {
        if (![pair[0] caseInsensitiveCompare:@"Content-Type"]) type=[pair[1] lowercaseString];
        [headers addObject:@[pair[0],[jar toPage:pair[1]]]];
    }
    if ([ask.url isEqual:self.expected] && [[ask header:@"Sec-Fetch-Dest"] ?: @"document" isEqual:@"document"]) {
        given.url=ask.url; self.shown=given;
    }
    if (jar.names.count && ([type hasPrefix:@"text/"] || [type containsString:@"javascript"] || [type containsString:@"json"])) {
        NSString *text=[[NSString alloc] initWithData:body encoding:NSUTF8StringEncoding];
        NSString *fixed=text?[jar toPage:text]:nil;
        if (fixed!=text) body=[fixed dataUsingEncoding:NSUTF8StringEncoding];
    }
    if ([type hasPrefix:@"text/html"] && ![type containsString:@"utf-16"]) body=movePolicy(body,headers);
    // RFC 9110 的 HEAD：程序写明了多长就照它，有的软件先这样问文件多大。
    long long length=body.length;
    if ([ask.method isEqual:@"HEAD"]) {
        length=length ?: -1;
        for (NSArray *pair in given.headers) if (![pair[0] caseInsensitiveCompare:@"Content-Length"]) length=[pair[1] longLongValue];
    }
    [ask status:(int)given.code reason:given.reason headers:headers length:length];
    [ask write:body];
    [ask end];
}
// 代理收到一个请求。命中过滤器没有由 STA 判，这边只知道有没有人设过过滤器。
- (void)applyAgent {
    self.sent=marked(self.agent,self.slot);
    self.page.customUserAgent=[self.sent isEqual:@WV_AGENT]?nil:self.sent;
}
- (void)handle:(KAsk *)ask {
    if (self.given && [self.given.url isEqual:ask.url]) {
        KGiven *given=self.given;
        self.given=nil;
        [self give:given to:ask]; return;
    }
    if (!self.filters.count) { [self pass:ask]; return; }
    // SDK COREWEBVIEW2_WEB_RESOURCE_CONTEXT。WebKit 照 Fetch Metadata 说明要来做什么用，fetch 和 XHR 分不开，都是空的。
    static NSDictionary *kinds;
    if (!kinds) kinds=@{@"document":@1,@"iframe":@1,@"frame":@1,@"embed":@1,@"object":@1,@"style":@2,@"image":@3,@"audio":@4,@"video":@4,
        @"font":@5,@"script":@6,@"worker":@6,@"sharedworker":@6,@"serviceworker":@6,@"audioworklet":@6,@"paintworklet":@6,
        @"xslt":@6,@"empty":@8,@"track":@9,@"manifest":@12,@"report":@15};
    NSNumber *kind=kinds[[ask header:@"Sec-Fetch-Dest"].lowercaseString ?: @""] ?: @([ask.url isEqual:self.expected]?1:16);
    NSMutableString *lines=[NSMutableString string];
    for (NSArray *pair in ask.headers) [lines appendFormat:@"%@: %@\r\n",pair[0],[self.jar toHost:pair[1]]];
    unsigned tag=++_serial;
    if (!self.waitingFull && [self push:Asked tag:tag value:kind.unsignedIntValue
        fields:@[external(ask.url),ask.method,lines] blob:ask.body]) self.asks[@(tag)]=ask;
    else [self pass:ask];
}
// 程序没答的：映射了夹的从夹里拿，别的照原来的名字去网上取。
- (void)pass:(KAsk *)ask {
    NSArray *folder=self.folders[trueHost(ask.url.host)];
    if (folder) { [self give:[self file:ask from:folder] to:ask]; return; }
    ask.url=trueURL(ask.url);
    // RFC 1122：0 开头的地址不能当目的地。系统要连上一分多钟才说不行，Blazor 的 0.0.0.1 正好是它。
    if ([ask.url.host hasPrefix:@"0."] && renamed(ask.url.host)) { [ask fail]; return; }
    NSMutableArray *headers=[NSMutableArray array];
    for (NSArray *pair in ask.headers) [headers addObject:@[pair[0],[self.jar toHost:pair[1]]]];
    ask.headers=headers;
    __weak KWeb *weak=self;
    [ask fetch:^(NSError *error){ weak.lost=error; }];
}
// SDK SetVirtualHostNameToFolderMapping。跨源的：DENY 不给，ALLOW 明说可以，DENY_CORS 给了但不说，脚本读不到。
- (KGiven *)file:(KAsk *)ask from:(NSArray *)folder {
    KGiven *r=[KGiven new];
    r.reason=@""; r.body=[NSData data]; r.headers=@[];
    NSString *site=[ask header:@"Sec-Fetch-Site"].lowercaseString;
    BOOL cross=site && ![site isEqual:@"same-origin"] && ![site isEqual:@"none"];
    BOOL get=[ask.method isEqual:@"GET"] || [ask.method isEqual:@"HEAD"];
    NSString *raw=ask.url.absoluteString.lowercaseString;
    BOOL odd=[raw containsString:@"%2f"] || [raw containsString:@"%5c"];
    if (!get || odd || (cross && [folder[1] intValue]==0 && ![[ask header:@"Sec-Fetch-Dest"] isEqual:@"document"])) { r.code=403; return r; }
    NSData *data=fileData(folder[0],ask.url);
    if (!data) { r.code=404; return r; }
    NSMutableArray *headers=[NSMutableArray arrayWithObjects:@[@"Content-Type",mediaType(ask.url.pathExtension)],@[@"Accept-Ranges",@"bytes"],nil];
    if ([folder[1] intValue]==1) [headers addObject:@[@"Access-Control-Allow-Origin",@"*"]];
    r.code=200; r.reason=@"OK";
    // RFC 9110 的单段范围，音频、视频靠它跳着看。
    NSString *range=[ask header:@"Range"];
    unsigned long long from=0,to=0;
    int n=range?sscanf(range.UTF8String,"bytes=%llu-%llu",&from,&to):0;
    if (n>=1 && from<data.length) {
        to=n==2?MIN(to,data.length-1):data.length-1;
        if (to>=from) {
            r.code=206; r.reason=@"Partial Content";
            [headers addObject:@[@"Content-Range",[NSString stringWithFormat:@"bytes %llu-%llu/%lu",from,to,(unsigned long)data.length]]];
            data=[data subdataWithRange:NSMakeRange(from,to-from+1)];
        }
    }
    r.headers=headers; r.body=data;
    return r;
}
// 开始导航时程序只改了请求、没给回答。没认领的主机照改过的重发。
- (BOOL)rewrite:(unsigned)tag fields:(NSArray *)f {
    NSData *body=decoded(f[3]);
    KHeaders *pairs=headerPairs(f[2]);
    KAsk *ask=self.asks[@(tag)];
    if (ask) {
        NSURL *url=[NSURL URLWithString:f[0]];
        if (!web(url) || !pairs || ![f[1] length]) return NO;
        [self.asks removeObjectForKey:@(tag)];
        // 正文太大没有随改动送回来的，用原来的。
        ask.url=[self.jar pageURL:url]; ask.method=f[1]; ask.headers=pairs;
        if (self.blob) ask.body=self.blob;
        [self pass:ask];
        return YES;
    }
    Decision decide=self.choices[@(tag)];
    NSURLRequest *original=self.requests[@(tag)];
    NSDictionary *headers=headerFields(f[2]);
    if (!original || !decide || !headers || !body || self.replacement) return NO;
    NSURL *url=[f[0] isEqual:external(original.URL)]?original.URL:[NSURL URLWithString:f[0]];
    if (![url isEqual:original.URL]) {
        // 不能把原始请求的凭据、来源或正文转到另一站，不能借改写进入私有方案。
        NSURL *from=original.URL;
        if (!web(url) || url.user || url.password ||
            ![url.scheme isEqual:from.scheme] || ![url.host.lowercaseString isEqual:from.host.lowercaseString] ||
            url.port.intValue!=from.port.intValue) return NO;
    }
    if (original.HTTPBodyStream || original.HTTPBody.length>30000 || ![f[1] length] ||
        [f[1] rangeOfCharacterFromSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].length) return NO;
    NSMutableURLRequest *request=[original mutableCopy];
    request.URL=url; request.HTTPMethod=f[1]; request.allHTTPHeaderFields=headers;
    request.HTTPBody=body.length?body:nil;
    self.activeMethod=request.HTTPMethod;
    self.replacement=url; self.active=tag;
    [self.choices removeObjectForKey:@(tag)];
    [self.requests removeObjectForKey:@(tag)];
    decide(NO);
    WKNavigation *nav=[self.page loadRequest:request];
    if (nav) return YES;
    self.replacement=nil;
    [self finish:tag code:16];
    return NO;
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
- (void)want:(NSURL *)url local:(BOOL)local {
    if (!url) return;
    if (self.wanted.count>=16) [self.wanted removeObjectAtIndex:0];
    [self.wanted addObject:@[url,@(local)]];
}
// 连着去几次时 WebKit 可能跳过前面的不问，找着这一条，比它早的就都作废。答 0 不是宿主要去的，1 是，3 还是本地页。
- (unsigned)takeWanted:(NSURL *)url {
    for (NSUInteger i=0;i<self.wanted.count;i++) if ([self.wanted[i][0] isEqual:url]) {
        unsigned got=[self.wanted[i][1] boolValue]?3:1;
        [self.wanted removeObjectsInRange:NSMakeRange(0,i+1)];
        return got;
    }
    return 0;
}
// SDK NavigationCompleted：又去别处，前一次还没开始取的以 OPERATION_CANCELED 收场。
- (void)dropOlder {
    for (NSNumber *tag in [self.requests.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        Decision choose=self.choices[tag];
        [self.choices removeObjectForKey:tag];
        if (choose) choose(NO);
    }
    unsigned left=self.allowed;
    self.allowed=0;
    if (left) [self finish:left code:14];
}
- (void)webView:(WKWebView *)page decidePolicyForNavigationAction:(WKNavigationAction *)action
 preferences:(WKWebpagePreferences *)prefs decisionHandler:(void (^)(WKNavigationActionPolicy, WKWebpagePreferences *))decide {
    prefs.allowsContentJavaScript=!!(self.flags&FlagScript);
    void (^answer)(WKNavigationActionPolicy)=^(WKNavigationActionPolicy policy){ decide(policy,prefs); };
    NSURL *url=action.request.URL;
    // NavigationStartingEventArgs.IsUserInitiated 也包括宿主 API 发起的导航。
    unsigned host=action.targetFrame.mainFrame?[self takeWanted:url]:0;
    unsigned user=action.navigationType==WKNavigationTypeLinkActivated || host;
    if (self.failedTag && action.targetFrame.mainFrame) { answer(WKNavigationActionPolicyAllow); return; }
    if (!action.targetFrame) {
        answer(permitted(url) && !local(url)?WKNavigationActionPolicyAllow:WKNavigationActionPolicyCancel); return;
    }
    // 网页里写着原名的链接，换成走得了代理的那个再去。
    NSURL *to=[self.jar pageURL:url];
    BOOL claimed=web(to) && [self.jar claim:to.host.lowercaseString port:to.port?to.port.intValue:[to.scheme isEqual:@"https"]?443:80]!=ClaimNone;
    if (![to isEqual:url]) {
        answer(WKNavigationActionPolicyCancel);
        if (!action.targetFrame.mainFrame) return;
        NSMutableURLRequest *next=[action.request mutableCopy];
        next.URL=to;
        if (user) [self want:to local:NO];
        [self.page loadRequest:next]; return;
    }
    if (getenv("KEAINIE_BASE_WEBVIEW_TEST") && !claimed && !local(url) && url.host.length && ![url.host isEqual:@"127.0.0.1"]) {
        answer(WKNavigationActionPolicyCancel); return;
    }
    if (action.targetFrame.mainFrame && [url isEqual:self.replacement]) {
        self.replacement=nil; self.expected=url;
        self.allowedLocal=local(url)?url:nil;
        answer(WKNavigationActionPolicyAllow); return;
    }
    BOOL fromDisk=[action.sourceFrame.securityOrigin.protocol isEqual:@"keainie-file"] || local(action.sourceFrame.request.URL);
    if (!action.targetFrame.mainFrame) {
        // SDK FrameNavigationStarting。网页自己写出来的（about、blob、data）没有东西可取，不问。
        if (action.shouldPerformDownload) answer(WKNavigationActionPolicyDownload);
        else if (web(url)) [self ask:FrameStarting value:user url:external(url) decide:^(BOOL allow){
            answer(allow?WKNavigationActionPolicyAllow:WKNavigationActionPolicyCancel);
        }];
        else if (local(url)) answer(fromDisk && local(self.page.URL) && within(self.page.URL,url)?
            WKNavigationActionPolicyAllow:WKNavigationActionPolicyCancel);
        else answer([@[@"about",@"blob",@"data"] containsObject:url.scheme.lowercaseString ?: @""]?
            WKNavigationActionPolicyAllow:WKNavigationActionPolicyCancel);
        return;
    }
    if (!permitted(url)) { answer(WKNavigationActionPolicyCancel); return; }
    // 磁盘上的文件由宿主打开，或者由正开着的本地页自己跳到它那套东西里的另一页。外站不能借私有方案进入磁盘。
    BOOL here=NO;
    if (local(url)) {
        NSURL *from=self.page.URL;
        // 同一页里换锚点，WebKit 报的 sourceFrame 是上一次导航的（头一回是 about:blank），这时不取新东西，不看它。
        here=url.fragment && [noHash(url.absoluteString) isEqual:noHash(from.absoluteString)];
        BOOL trusted=host==3 || (local(from) && [noHash(external(from)) isEqual:noHash(self.origin)] &&
            (here || (fromDisk && within(from,url))));
        if (!url.host || url.user || url.password || url.port || !trusted) {
            answer(WKNavigationActionPolicyCancel); return;
        }
    }
    if (action.shouldPerformDownload) { answer(WKNavigationActionPolicyDownload); return; }
    [self dropOlder];
    // 只换锚点的不会再来说「开始了」
    here=url.fragment && [noHash(url.absoluteString) isEqual:noHash(self.page.URL.absoluteString)];
    unsigned tag=++_serial;
    NSURLRequest *r=action.request;
    NSString *raw=headerLines(r.allHTTPHeaderFields), *body=encoded(r.HTTPBody);
    // 超过单次答复长度的正文不能截断后重发。原始导航仍可照原样继续。
    // NavigationStartingEventArgs3.NavigationKind：0 重新载入，1 前进后退，2 新文档。
    unsigned kind=action.navigationType==WKNavigationTypeReload?0:action.navigationType==WKNavigationTypeBackForward?1:2;
    user|=kind<<3;
    if (claimed) user|=32; // 走代理的，等请求真来了再问宿主，那时头和正文都齐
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
        s.active=tag; s.activeMethod=r.HTTPMethod; s.status=0; s.expected=url; s.shown=nil; s.lost=nil;
        s.allowedLocal=local(url)?url:nil;
        s.allowed=here?0:tag;
        answer(WKNavigationActionPolicyAllow);
    };
}
- (void)webView:(WKWebView *)page decidePolicyForNavigationResponse:(WKNavigationResponse *)response
 decisionHandler:(void (^)(WKNavigationResponsePolicy))answer {
    NSHTTPURLResponse *http=[response.response isKindOfClass:NSHTTPURLResponse.class]?(id)response.response:nil;
    NSString *mode=[http valueForHTTPHeaderField:@"Content-Disposition"].lowercaseString;
    if (http && response.forMainFrame) {
        self.status=(int)http.statusCode;
        KGiven *shown=[self.shown.url isEqual:http.URL]?self.shown:nil;
        self.shown=nil;
        NSString *method=self.activeMethod ?: @"GET";
        if (shown) method=[NSString stringWithFormat:@"%@\n%@",method,shown.reason];
        [self push:ResponseReceived tag:self.active value:(unsigned)http.statusCode
            fields:@[external(http.URL),method,headerLines(http.allHeaderFields),encoded(shown.body)]];
    }
    if (!response.canShowMIMEType || [mode hasPrefix:@"attachment"]) answer(WKNavigationResponsePolicyDownload);
    else answer(WKNavigationResponsePolicyAllow);
}
- (void)webView:(WKWebView *)page didStartProvisionalNavigation:(WKNavigation *)nav {
    self.allowed=0;
    if (nav) [self.navigations setObject:@(self.failedTag ?: self.active) forKey:nav];
}
- (void)webView:(WKWebView *)page didCommitNavigation:(WKNavigation *)nav {
    unsigned tag=[self.navigations objectForKey:nav].unsignedIntValue;
    self.defaultDialogs=!!(self.flags&FlagDialog);
    [self applySettings];
    self.origin=external(page.URL);
    self.expected=nil;
    [self push:Fullscreen tag:0 value:0 fields:@[]];
    [self push:Committed tag:tag value:page.canGoBack+2*page.canGoForward+4*(self.failedTag!=0) fields:@[self.origin]];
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
            unsigned code=tag && tag==self.failedTag?self.failure:0;
            if (code) self.failedTag=0;
            [self finish:tag code:code];
        }];
    [self.navigations removeObjectForKey:nav];
}
- (void)webView:(WKWebView *)page didFailNavigation:(WKNavigation *)nav withError:(NSError *)error {
    [self failed:nav error:error early:NO];
}
- (void)webView:(WKWebView *)page didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    [self failed:nav error:error early:YES];
}
// 只认本进程刚签的那一张，逐字节比。别的一律交回系统照常查，坏证书照样拦（ADR 0403）。
- (void)webView:(WKWebView *)page didReceiveAuthenticationChallenge:(NSURLAuthenticationChallenge *)c
 completionHandler:(void (^)(NSURLSessionAuthChallengeDisposition,NSURLCredential *))answer {
    SecTrustRef trust=c.protectionSpace.serverTrust;
    if (trust && [self.jar.net issued:trust]) answer(NSURLSessionAuthChallengeUseCredential,[NSURLCredential credentialForTrust:trust]);
    else answer(NSURLSessionAuthChallengePerformDefaultHandling,nil);
}
- (void)failed:(WKNavigation *)nav error:(NSError *)error early:(BOOL)early {
    // Foundation URL Loading System 错误、ICoreWebView2_14。系统已经拒绝才通知，
    // 不接管信任挑战。坏日期也可能是尚未生效，统一报证书无效，不猜过期原因。
    unsigned tag=[self.navigations objectForKey:nav].unsignedIntValue, code=16;
    [self.navigations removeObjectForKey:nav];
    // 替网页去取的那一头才知道为什么没取到。
    if (self.lost && tag==self.active) {
        NSMutableDictionary *more=[self.lost.userInfo mutableCopy];
        more[NSURLErrorFailingURLErrorKey]=error.userInfo[NSURLErrorFailingURLErrorKey];
        error=[NSError errorWithDomain:self.lost.domain code:self.lost.code userInfo:more];
        self.lost=nil;
    }
    if ([error.domain isEqual:NSURLErrorDomain]) switch (error.code) {
        case NSURLErrorServerCertificateHasBadDate: case NSURLErrorServerCertificateUntrusted:
        case NSURLErrorServerCertificateHasUnknownRoot: case NSURLErrorServerCertificateNotYetValid: code=5; break;
        case NSURLErrorTimedOut: code=7; break;
        case NSURLErrorBadServerResponse: case NSURLErrorCannotParseResponse: code=8; break;
        case NSURLErrorNetworkConnectionLost: code=10; break;
        case NSURLErrorNotConnectedToInternet: code=11; break;
        case NSURLErrorCannotConnectToHost: code=12; break;
        case NSURLErrorCannotFindHost: case NSURLErrorDNSLookupFailed: code=13; break;
        case NSURLErrorCancelled: code=14; break;
        case NSURLErrorHTTPTooManyRedirects: case NSURLErrorRedirectToNonExistentLocation: code=15; break;
    }
    NSURL *url=error.userInfo[NSURLErrorFailingURLErrorKey];
    if (![url isKindOfClass:NSURL.class]) url=nil;
    if (code==5 && tag && url) self.badSite=external(url);
    if (self.failedTag) { tag=self.failedTag; code=self.failure; self.failedTag=0; url=nil; }
    // SDK Settings.IsBuiltInErrorPageEnabled：连不上时换成出错页，关掉时换成空白页，地址都是要去的那个。
    // 原因用系统已经译好的那句。转去下载、被撤掉的不算，原来的页面留着。
    // WebKitErrors.h 的 102（策略中途改了，比如转成下载）、204（交给插件放），头文件标了弃用，只比值。
    BOOL moved=[error.domain isEqual:@"WebKitErrorDomain"] && (error.code==102 || error.code==204);
    if (early && tag && url && code!=14 && !moved && !local(url) && permitted(url)) {
        NSString *html=@"";
        if (self.flags&FlagErrorPage) {
            NSString *(^safe)(NSString *)=^(NSString *s){
                s=[s stringByReplacingOccurrencesOfString:@"&" withString:@"&amp;"];
                return [s stringByReplacingOccurrencesOfString:@"<" withString:@"&lt;"];
            };
            html=[NSString stringWithFormat:@"<!doctype html><meta charset=utf-8><meta name=color-scheme content='light dark'>"
                @"<title>%@</title><body style='font:15px system-ui;max-width:36em;margin:15vh auto;padding:0 2em'>"
                @"<p style='font-size:1.3em'>%@<p style='opacity:.6;word-break:break-all'>%@",
                safe(url.host ?: @""),safe(error.localizedDescription ?: @""),safe(external(url))];
        }
        self.failedTag=tag; self.failure=code; self.status=0;
        WKNavigation *next=[self.page loadSimulatedRequest:[NSURLRequest requestWithURL:url] responseHTMLString:html];
        if (next) { [self.navigations setObject:@(tag) forKey:next]; return; }
        self.failedTag=0;
    }
    [self finish:tag code:code];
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
    if (!parent || self.stage || self.sheet || !acceptTitle || !cancelTitle) { reply(nil,nil); return; }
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
        case ShowDialog: case HostCall: case Received: case Asked: case FrameStarting: return YES;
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
    NSURL *main=task.request.mainDocumentURL;
    // 主文档按刚放行的完整 URL 核一次。WebView2《Working with local content》：只让明确导航到的文件取它自己和这个软件自己那套东西（owned）。
    // 拒绝编码的路径分隔符，避免目录判定和 openat 看到不同路径。
    BOOL first=[u isEqual:self.allowedLocal];
    if (first) self.allowedLocal=nil;
    BOOL same=first || ([main.scheme isEqual:u.scheme] &&
        !u.port && !u.user && !u.password && !main.port && [noHash(external(main)) isEqual:noHash(self.origin)] && owned(main,u));
    KGiven *given=first && [self.given.url isEqual:u]?self.given:nil;
    if (given) {
        self.given=nil;
        NSMutableDictionary *headers=[NSMutableDictionary dictionary];
        for (NSArray *pair in given.headers) headers[pair[0]]=pair[1];
        NSHTTPURLResponse *r=[[NSHTTPURLResponse alloc] initWithURL:u statusCode:given.code HTTPVersion:@"HTTP/1.1" headerFields:headers];
        [self push:ResponseReceived tag:self.active value:given.code fields:@[external(u),[@"GET\n" stringByAppendingString:given.reason],
            headerLines(headers),encoded(given.body)]];
        [task didReceiveResponse:r]; [task didReceiveData:given.body]; [task didFinish]; return;
    }
    NSData *bytes=(u.host && same && ![u.absoluteString.lowercaseString containsString:@"%2f"] &&
        [task.request.HTTPMethod isEqual:@"GET"])?fileData([u.host stringByAppendingString:@":\\"],u):nil;
    if (!bytes) { [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorNoPermissionsToReadFile userInfo:nil]]; return; }
    NSString *type=mediaType(u.pathExtension);
    if (first) [self push:ResponseReceived tag:self.active value:200 fields:@[external(u),@"GET\nOK",
        headerLines(@{@"Content-Type":type}),encoded(bytes)]];
    bytes=localPage(bytes,type);
    // 真浏览器里本地页能用本地的图片和脚本，不能用 fetch、XMLHttpRequest 读它们的内容；往网上连照旧。每个文件又各算一个来源，
    // 嵌进来的本地页互相看不见：给它加沙盒，只是不给 allow-same-origin。
    [task didReceiveResponse:[[NSHTTPURLResponse alloc] initWithURL:u statusCode:200 HTTPVersion:@"HTTP/1.1" headerFields:@{
        @"Content-Type":type,@"Content-Length":[NSString stringWithFormat:@"%lu",(unsigned long)bytes.length],
        @"Content-Security-Policy":first?@"connect-src http: https: ws: wss: data: blob:":@"connect-src http: https: ws: wss: data: blob:;"
            @"sandbox allow-scripts allow-forms allow-modals allow-popups allow-popups-to-escape-sandbox allow-downloads allow-top-navigation"}]];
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
        @"(()=>{const send=(...a)=>window.webkit.messageHandlers.keainie.postMessage(a),quiet=()=>{};"
        @"const deny=k=>send('deny',k).then(()=>{throw new DOMException('Denied','NotAllowedError')});"
        @"try{Object.defineProperty(navigator,'geolocation',{value:{getCurrentPosition:(ok,no)=>deny(3).catch(()=>no?.({code:1})),"
        @"watchPosition:(ok,no)=>{deny(3).catch(()=>no?.({code:1}));return 0},clearWatch:()=>{}}})}catch{}"
        @"try{Object.defineProperty(Notification,'requestPermission',{value:cb=>deny(4).catch(()=>{cb?.('denied');return 'denied'})})}catch{}"
        @"const w=new EventTarget(); if(!window.chrome)window.chrome={}; window.chrome.webview=w;"];
    if (self.flags&2) [js appendString:@"w.postMessage=x=>{send('message',x).catch(quiet)};"];
    if (self.flags&4) {
        [js appendString:@"w.hostObjects=Object.create(null);"];
        for (NSString *name in self.hosts)
            [js appendFormat:@"{const n=%@;w.hostObjects[n]=new Proxy({},{get:(_,m)=>m==='then'?undefined:(...a)=>send('call',n,m,...a)})}",json(name)];
    }
    [js appendString:@"})();"];
    [js appendString:localScript];
    [controller addUserScript:[[WKUserScript alloc] initWithSource:js injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:NO]];
    // SDK AddScriptToExecuteOnDocumentCreated：子框架里也跑。
    for (NSString *key in self.order)
        [controller addUserScript:[[WKUserScript alloc] initWithSource:[self.jar toPage:self.scripts[key]] injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:NO]];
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
        if (self.full) { reply(nil,nil); return; }
        [self push:Received tag:0 value:str fields:@[url,[self.jar toHost:json(a[1])],str?[self.jar toHost:a[1]]:@""]];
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
    if (obj==NSApp) [self applyScheme];
    else if (obj==self.page && [path isEqual:@"title"])
        [self push:Titled tag:0 value:0 fields:@[self.page.title ?: @""]];
}
- (void)cancelRequests {
    NSWindow *sheet=self.sheet.window;
    [sheet.sheetParent endSheet:sheet returnCode:NSModalResponseCancel];
    [self.requests removeAllObjects];
    self.replacement=nil; self.given=nil;
    NSArray *asks=self.asks.allValues;
    [self.asks removeAllObjects];
    for (KAsk *ask in asks) [ask fail];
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
    [NSApp removeObserver:self forKeyPath:@"effectiveAppearance"];
    self.closed=YES;
    [self cancelRequests];
    [self.events removeAllObjects];
    [self.page.configuration.userContentController removeScriptMessageHandlerForName:@"keainie" contentWorld:WKContentWorld.pageWorld];
    [self.page.configuration.userContentController removeScriptMessageHandlerForName:@"keainie" contentWorld:WKContentWorld.defaultClientWorld];
    self.page.navigationDelegate=nil; self.page.UIDelegate=nil;
    [self.page stopLoading]; [self.page removeFromSuperview]; self.page=nil; self.stage=nil;
}
@end

static BOOL focused(WKWebView *page) {
    NSResponder *r=page.window.firstResponder;
    return page.window.keyWindow && [r isKindOfClass:NSView.class] && [(NSView *)r isDescendantOf:page];
}
// Controller.ZoomFactorChanged 只报用户的缩放。WKWebView.pageZoom 不影响外框。
static void zoom(KWeb *s,int direction) {
    if (!(s.flags&FlagZoom) || s.full) return;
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
            if (e.type==NSEventTypeKeyDown && (s.flags&FlagKeys)) zoom(s,[key isEqual:@"0"]?0:[key isEqual:@"-"]?-1:1);
            return 0;
        }
        if (key.length!=1 || !(e.modifierFlags&(NSEventModifierFlagControl|NSEventModifierFlagOption|NSEventModifierFlagCommand))) return 1;
        unichar vk=[key characterAtIndex:0];
        if (!(('A'<=vk && vk<='Z') || ('0'<=vk && vk<='9'))) return 1;
        BOOL up=e.type==NSEventTypeKeyUp;
        unsigned kind=(up?1:0)+(e.modifierFlags&NSEventModifierFlagOption?2:0);
        BOOL held=!up && e.ARepeat;
        __weak WKWebView *page=s.page;
        __weak KWeb *view=s;
        [s ask:Accelerator value:vk|(kind<<16) url:@"" decide:^(BOOL forward){
            if (!forward || !page || e.window.firstResponder!=responder) return;
            // NSApplication.sendAction: 走网页自己的响应链和选区，输入法和普通按键仍走 sendEvent:。
            if (!up && (e.modifierFlags&(NSEventModifierFlagCommand|NSEventModifierFlagControl))) {
                SEL edit=vk=='C'?@selector(copy:):vk=='V'?@selector(paste:):vk=='X'?@selector(cut:):vk=='A'?@selector(selectAll:):NULL;
                if (edit && [NSApp sendAction:edit to:nil from:page]) return;
                // Settings3.AreBrowserAcceleratorKeysEnabled：Ctrl-R 重新载入是浏览器自己的动作，编辑键不归它管。
                if (vk=='R' && (view.flags&FlagKeys) && !view.keepKey) { [page reload]; return; }
            }
            [NSApp sendEvent:e];
        }];
        NSMutableData *event=(id)s.events.lastObject;
        if (held && ((const Packet *)event.bytes)->op==Accelerator) ((Packet *)event.mutableBytes)->left=1;
        return 0;
    }
    return -1;
}
// 不开窗口的台子（KEAINIE_BASE_HEADLESS）也要走动画帧、放得出过渡：WebKit 问所在的 NSWindow 看不看得见，看不见就停。
// 这一扇从不摆上屏幕，只对着那几个公开属性答台子的样子。
@implementation KStage
- (CGFloat)backingScaleFactor { return self.grain; }
- (BOOL)isVisible { return YES; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (void)orderWindow:(NSWindowOrderingMode)place relativeTo:(NSInteger)other {}
- (void)orderFrontRegardless {}
@end
static NSView *stage(KWeb *s,int scale) {
    if (!s.stage) {
        s.stage=[[KStage alloc] initWithContentRect:NSMakeRect(0,0,64,64) styleMask:NSWindowStyleMaskBorderless
            backing:NSBackingStoreBuffered defer:YES];
        s.stage.releasedWhenClosed=NO;
    }
    if (s.stage.grain!=scale) { s.stage.grain=scale; [s.page viewDidChangeBackingProperties]; }
    return s.stage.contentView;
}

static KWeb *openView(NSView *parent,NSString *folder,uint64_t tid,int scale,unsigned flags) {
    if (!folder.length) return nil;
    [NSApplication sharedApplication];
    KWeb *s=[KWeb new];
    s.wanted=[NSMutableArray array]; s.requests=[NSMutableDictionary dictionary]; s.downloads=[NSMutableDictionary dictionary];
    s.downloadDirs=[NSMutableDictionary dictionary]; s.destinations=[NSMutableDictionary dictionary];
    s.events=[NSMutableArray array]; s.choices=[NSMutableDictionary dictionary];
    s.replies=[NSMutableDictionary dictionary]; s.folders=[NSMutableDictionary dictionary]; s.asks=[NSMutableDictionary dictionary];
    s.scripts=[NSMutableDictionary dictionary]; s.order=[NSMutableArray array]; s.hosts=[NSMutableSet set];
    s.navigations=[NSMapTable strongToStrongObjectsMapTable];
    s.scale=scale; s.tid=tid; s.flags=flags; s.defaultDialogs=YES; s.dialogs=[NSMutableDictionary dictionary];
    WKWebViewConfiguration *config=[WKWebViewConfiguration new];
    NSString *key=folder.lowercaseString;
    if (!stores[key]) {
        KJar *jar=[KJar new];
        jar.taken=[NSMutableSet set];
        jar.store=[WKWebsiteDataStore nonPersistentDataStore];
        jar.queue=[NSMutableArray array];
        s.jar=jar;
    } else s.jar=stores[key];
    WKWebsiteDataStore *store=s.jar.store;
    if (!store || [store isPersistent]) return nil;
    config.websiteDataStore=store;
    config.mediaTypesRequiringUserActionForPlayback=(flags&FlagAutoplay)?WKAudiovisualMediaTypeNone:WKAudiovisualMediaTypeAll;
    [config setURLSchemeHandler:s forURLScheme:@"keainie-file"];
    BOOL quiet=!parent && getenv("KEAINIE_BASE_HEADLESS");
    config.preferences.elementFullscreenEnabled=!quiet; // 全屏会真开一扇窗口
    [config.userContentController addScriptMessageHandlerWithReply:s contentWorld:WKContentWorld.pageWorld name:@"keainie"];
    [config.userContentController addScriptMessageHandlerWithReply:s contentWorld:WKContentWorld.defaultClientWorld name:@"keainie"];
    s.page=[[WKWebView alloc] initWithFrame:NSMakeRect(0,0,1,1) configuration:config];
    if (!s.page) return nil;
    stores[key]=s.jar;
    // WKWebView.title 支持 KVO，文档加载完了还会改。关闭前先撤观察。
    [s.page addObserver:s forKeyPath:@"title" options:0 context:NULL];
    [NSApp addObserver:s forKeyPath:@"effectiveAppearance" options:0 context:NULL];
    s.page.inspectable=YES;
    s.page.navigationDelegate=s; s.page.UIDelegate=s;
    s.page.autoresizingMask=NSViewMinYMargin;
    [s applySettings]; [s applyScheme];
    NSMutableIndexSet *used=[NSMutableIndexSet indexSet];
    for (KWeb *w in views.allValues) if (w.jar==s.jar) [used addIndex:w.slot];
    while ([used containsIndex:s.slot]) s.slot++;
    s.agent=@WV_AGENT; [s applyAgent];
    [s install];
    [quiet?stage(s,scale):parent addSubview:s.page];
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
    // 按网页那头的名字存。
    NSMutableArray *names=[f mutableCopy];
    names[0]=[s.jar toPage:f[0]];
    if ([s.jar.names containsObject:f[2].lowercaseString]) names[2]=[f[2].lowercaseString stringByAppendingString:@".localhost"];
    f=names;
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
                        fields:@[item.name,item.value,trueHost(item.domain),item.path]]) { failed=YES; break; }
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
        [s want:[NSURL URLWithString:@"about:blank"] local:NO];
        return [w loadHTMLString:[s.jar toPage:a] baseURL:[NSURL URLWithString:@"about:blank"]]!=nil;
    case WatchMenu: s.watchMenu=!!p->value; break;
    case SupplyResponse: return [s supply:tag code:p->value reason:fields[0] headers:headerPairs(fields[2])];
    case RewriteRequest: return [s rewrite:tag fields:fields];
    case SetFilters:
        s.filters=a.length?[a componentsSeparatedByString:@"\n"]:@[];
        [s.jar route]; break;
    case SaveDownload: case CancelDownload: return [s download:@(tag) save:p->op==SaveDownload];
    case PrintPdf: {
        if (![s reserve]) return NO;
        [w createPDFWithConfiguration:nil completionHandler:^(NSData *data,NSError *error){
            [s transfer:error?nil:data tag:tag pdf:YES];
        }];
        break;
    }
    case SendRequest: case Url: {
        if (a.length>=5 && [[a substringToIndex:5] caseInsensitiveCompare:@"file:"]==NSOrderedSame) {
            NSURL *file=localURL(a);
            if (!file) return NO;
            [s want:file local:YES];
            return [w loadRequest:[NSURLRequest requestWithURL:file]]!=nil;
        }
        NSURLComponents *url=[NSURLComponents componentsWithString:a];
        if (!permitted(url.URL) || local(url.URL)) return NO;
        NSURL *to=[s.jar pageURL:url.URL];
        NSMutableURLRequest *request=[NSMutableURLRequest requestWithURL:to];
        if (p->op==SendRequest) {
            NSDictionary *headers=headerFields(fields[2]);
            NSData *body=decoded(fields[3]);
            NSString *method=fields[1].uppercaseString;
            if (!headers || !body || !([method isEqual:@"GET"] || [method isEqual:@"POST"])) return NO;
            request.HTTPMethod=method; request.allHTTPHeaderFields=headers;
            if ([method isEqual:@"POST"]) request.HTTPBody=body;
        }
        [s want:to local:NO];
        return [w loadRequest:request]!=nil;
    }
    case Back: [s want:w.backForwardList.backItem.URL local:YES]; [w goBack]; break;
    case Forward: [s want:w.backForwardList.forwardItem.URL local:YES]; [w goForward]; break;
    case Halt: [s.wanted removeAllObjects]; [w stopLoading]; break;
    case Refresh: [s want:w.URL local:YES]; return [w reload]!=nil;
    case Decide: case AnswerKey: {
        KAsk *ask=p->op==Decide?s.asks[@(tag)]:nil;
        if (ask) {
            [s.asks removeObjectForKey:@(tag)];
            if (p->value) [s pass:ask]; else [ask fail];
            break;
        }
        Decision block=s.choices[@(tag)];
        [s.choices removeObjectForKey:@(tag)];
        if (!block) return NO;
        s.keepKey=p->op==AnswerKey && (p->value&2);
        block(p->op==AnswerKey?p->value&1:p->value!=0);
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
        [w evaluateJavaScript:[s.jar toPage:a] completionHandler:^(id value,NSError *err){
            if (!tag) return;
            s.reserved--;
            if (s.closed) return;
            // SDK ExecuteScriptResult：抛了异常才算失败，算出来的东西写不成 JSON 是 null。
            BOOL threw=err.code==WKErrorJavaScriptExceptionOccurred && [err.domain isEqual:WKErrorDomain];
            BOOL text=[value isKindOfClass:NSString.class];
            if (![s push:Evaluated tag:tag value:threw+2*text fields:@[err?@"null":[s.jar toHost:json(value)],threw?err.localizedDescription:text?[s.jar toHost:value]:@""]])
                [s push:Evaluated tag:tag value:0 fields:@[@"null"]];
        }];
        break;
    }
    case Configure:
        s.flags=p->flags; w.inspectable=!!(s.flags&FlagTools);
        if (!s.active) [s applySettings];
        [w evaluateJavaScript:(s.flags&FlagMenu)?@"window.menus=true":@"window.menus=false" inFrame:nil
            inContentWorld:WKContentWorld.defaultClientWorld completionHandler:nil];
        [s install]; break;
    case SetAgent: s.agent=a; [s applyAgent]; break;
    // Profile.PreferredColorScheme：同一份存储的视图一起换，prefers-color-scheme 跟着视图的外观走。
    case SetScheme:
        s.jar.scheme=p->value;
        for (KWeb *other in views.allValues) if (other.jar==s.jar) [other applyScheme];
        [s applyScheme];
        break;
    // Controller4.AllowExternalDrop：NSView.registeredDraggedTypes 记下来，再开时还回去。
    case AllowDrop:
        if (!p->value && !s.dropTypes) { s.dropTypes=w.registeredDraggedTypes; [w unregisterDraggedTypes]; }
        else if (p->value && s.dropTypes) { [w registerForDraggedTypes:s.dropTypes]; s.dropTypes=nil; }
        break;
    // Profile2.ClearBrowsingData 的种类 → WKWebsiteDataType。下载记录、自动填写、密码、浏览记录从来不存。
    case ClearData: {
        NSMutableSet *types=[NSMutableSet set];
        unsigned kinds=p->value;
        if (kinds&0x4000) kinds|=0x80|0x100;
        if (kinds&0x80) kinds|=0x20|0x40|0x8000;
        if (kinds&0x20) kinds|=0x1f;
        if (kinds&0x1) [types addObject:WKWebsiteDataTypeFileSystem];
        if (kinds&0x2) [types addObject:WKWebsiteDataTypeIndexedDBDatabases];
        if (kinds&0x4) [types addObjectsFromArray:@[WKWebsiteDataTypeLocalStorage,WKWebsiteDataTypeSessionStorage]];
        if (kinds&0x8) [types addObject:WKWebsiteDataTypeWebSQLDatabases];
        if (kinds&0x10) [types addObject:WKWebsiteDataTypeFetchCache];
        if (kinds&0x40) [types addObject:WKWebsiteDataTypeCookies];
        if (kinds&0x100) [types addObjectsFromArray:@[WKWebsiteDataTypeDiskCache,WKWebsiteDataTypeMemoryCache]];
        if (kinds&0x8000) [types addObject:WKWebsiteDataTypeServiceWorkerRegistrations];
        if (![s reserve]) return NO;
        NSDate *since=[NSDate dateWithTimeIntervalSince1970:p->expires];
        WKWebsiteDataStore *store=s.jar.store;
        if ([s.jar enqueue:^(dispatch_block_t done){
            [store removeDataOfTypes:types modifiedSince:since completionHandler:^{
                s.reserved--;
                [s push:Cleared tag:tag value:0 fields:@[]];
                done();
            }];
        }]) break;
        s.reserved--;
        return NO;
    }
    case Inject: {
        NSString *key=@(tag).stringValue;
        s.scripts[key]=a; [s.order addObject:key]; [s install]; break;
    }
    case Uninject: [s.order removeObject:a]; [s.scripts removeObjectForKey:a]; [s install]; break;
    case Plain: case Json: {
        if (!(s.flags&2)) return NO;
        a=[s.jar toPage:a];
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
        s.folders[name]=@[fields[1],@(p->value)]; [s.jar route]; break;
    }
    case UnmapHost: [s.folders removeObjectForKey:a.lowercaseString]; [s.jar route]; break;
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
static uint32_t take(const Packet *p,size_t n,void *out,size_t cap,NSView *parent,int scale,uint64_t tid) {
    if (!NSThread.isMainThread || n<sizeof(*p) || n%2 || !p->view) return 0;
    if (!views) { views=[NSMutableDictionary dictionary]; stores=[NSMutableDictionary dictionary]; }
    KWeb *s=views[@(p->view)];
    if (s && s.tid!=tid) return 0;
    if (p->op==Poll) {
        BOOL active=focused(s.page);
        if (s && s.focused!=active && [s push:active?FocusIn:FocusOut tag:0 value:0 fields:@[]]) s.focused=active;
        NSData *data=s.events.firstObject;
        if (!data) { s.signaled=NO; return 0; }
        if (data.length<=cap) {
            [data getBytes:out length:data.length];
            [s.events removeObjectAtIndex:0];
            return (uint32_t)data.length;
        }
        if (cap<=sizeof(Packet)) return 0;
        NSUInteger room=MIN(cap-sizeof(Packet),data.length-s.partAt);
        Packet head={.op=Part,.view=p->view,.tag=(uint32_t)data.length,.value=(uint32_t)s.partAt};
        memcpy(out,&head,sizeof(head));
        [data getBytes:(char *)out+sizeof(head) range:NSMakeRange(s.partAt,room)];
        s.partAt+=room;
        if (s.partAt==data.length) { s.partAt=0; [s.events removeObjectAtIndex:0]; }
        return (uint32_t)(sizeof(head)+room);
    }
    if (p->op==Piece) {
        if (!s || p->tag>WV_MOST) return 0;
        if (!p->value) s.inbox=[NSMutableData dataWithCapacity:p->tag];
        if (!s.inbox || s.inbox.length!=p->value || n-sizeof(*p)>p->tag-p->value) { s.inbox=nil; return 0; }
        [s.inbox appendBytes:p->text length:n-sizeof(*p)];
        if (s.inbox.length<p->tag) return 1;
        NSData *whole=s.inbox;
        s.inbox=nil;
        const Packet *in=whole.bytes;
        return whole.length<sizeof(*in) || in->op==Piece || in->op==Poll || in->view!=p->view?0:take(in,whole.length,out,cap,parent,scale,tid);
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
    size_t rest=(const char *)end-(const char *)at;
    if (p->op==SupplyResponse || p->op==RewriteRequest) {
        if (p->left<0 || (size_t)p->left>rest) return 0;
        s.blob=p->op==SupplyResponse || p->left?[NSData dataWithBytes:at length:(size_t)p->left]:nil;
    }
    if (p->op==OpenView) {
        if (s) return 0;
        s=openView(parent,fields[0],tid,scale,p->flags);
        if (s) { s.hwnd=p->value; s.window=p->tag; views[@(p->view)]=s; }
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
        if (shared) [s.jar route]; else [s.jar.net close];
        return 1;
    }
    if (p->op==Layout) {
        if (s.stage) parent=stage(s,scale);
        if (s.page.superview!=parent) { [s.page removeFromSuperview]; [parent addSubview:s.page]; }
        s.hwnd=p->tag; s.scale=scale;
    }
    uint32_t ok=act(s,p,fields);
    s.blob=nil;
    return ok;
}
uint32_t keainie_web(const Packet *p,size_t n,void *out,size_t cap,NSView *parent,int scale,uint64_t tid) {
    return n>WV_LIMIT?0:take(p,n,out,cap,parent,scale,tid);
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

// 台子的鼠标：真窗口上点在网页上的由视图自己收、Windows 那边看不到，不开窗口时照样。x、y 是那扇窗口客户区里的像素。
// kind：0 挪，1、2 左键按下、放开，3 竖着滚，4 横着滚；n 是第几下、滚几行。右键会真弹出菜单，不送。
int keainie_web_mouse(unsigned hwnd,int x,int y,int kind,int n) {
    for (NSNumber *key in [views.allKeys sortedArrayUsingSelector:@selector(compare:)].reverseObjectEnumerator) {
        KWeb *s=views[key];
        if (!s.stage || s.page.hidden || s.hwnd!=hwnd || !NSPointInRect(NSMakePoint(x,y),s.pixels)) continue;
        NSPoint at=NSMakePoint((double)x/s.scale,s.stage.contentView.bounds.size.height-(double)y/s.scale);
        if (kind>2) {
            // NSEvent 没有造滚轮的，从 CGEvent 来。没有窗口的事件，位置按主屏左上角往下数。
            CGEventRef wheel=CGEventCreateScrollWheelEvent(NULL,kCGScrollEventUnitLine,2,kind==3?n:0,kind==4?-n:0);
            if (!wheel) return 0;
            CGEventSetLocation(wheel,CGPointMake(at.x,CGDisplayBounds(CGMainDisplayID()).size.height-at.y));
            [s.page scrollWheel:[NSEvent eventWithCGEvent:wheel]];
            CFRelease(wheel);
            return 1;
        }
        NSEventType type=kind==0?NSEventTypeMouseMoved:kind==1?NSEventTypeLeftMouseDown:NSEventTypeLeftMouseUp;
        NSEvent *event=[NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:s.stage.windowNumber context:nil eventNumber:0 clickCount:kind?n:0 pressure:kind==1];
        if (kind==1) [s.stage makeFirstResponder:s.page];
        if (kind==0) [s.page mouseMoved:event];
        else if (kind==1) [s.page mouseDown:event];
        else [s.page mouseUp:event];
        return 1;
    }
    return 0;
}

// 台子的 js 命令：自动试软件时从这里读、从这里改。
int keainie_web_script(unsigned hwnd,const char *code,void *ctx,void (*reply)(void *,const char *)) {
    for (NSNumber *key in [views.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        KWeb *s=views[key];
        if (!s.stage || s.page.hidden || (hwnd && s.hwnd!=hwnd)) continue;
        [s.page callAsyncJavaScript:@(code) arguments:nil inFrame:nil inContentWorld:WKContentWorld.pageWorld
            completionHandler:^(id value,NSError *err){
            reply(ctx,(err?[@"失败 " stringByAppendingString:err.userInfo[@"WKJavaScriptExceptionMessage"] ?: err.localizedDescription]:json(value)).UTF8String);
        }];
        return 1;
    }
    return 0;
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
