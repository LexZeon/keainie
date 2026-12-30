// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0403。WKWebView 不许给 http、https 登记自己的处理，WKWebsiteDataStore.proxyConfigurations（macOS 14）是公开的口子。
// 代理只听 127.0.0.1，端口随机，口令每份存储一个、只在内存里。认领了的主机在这里解开，别的主机一个字节不看地转过去。
// 苹果 Network.framework 的 nw_framer、nw_listener，Security 的 SecIdentityCreate；HTTP/1.1 照 RFC 9112。
#import "webview_net.h"
#import <Network/Network.h>
#import <Security/Security.h>
#if __MAC_OS_X_VERSION_MAX_ALLOWED < 260000
// 公开接口：SecIdentity.h 写着 macOS 10.12 起就有，26 的开发包才把声明放进头文件，GitHub 上的是 15.5
extern SecIdentityRef SecIdentityCreate(CFAllocatorRef, SecCertificateRef, SecKeyRef) CF_RETURNS_RETAINED;
#endif

static NSData *utf8(NSString *s) { return [s dataUsingEncoding:NSUTF8StringEncoding]; }
static NSData *bytes(const void *p,size_t n) { return [NSData dataWithBytes:p length:n]; }
#define RAW(...) bytes((uint8_t[]){__VA_ARGS__},sizeof((uint8_t[]){__VA_ARGS__}))

// X.690 DER，RFC 5280 的证书。私钥和证书只活在这个进程的内存里，不进钥匙串，也不让系统信任它。
static NSData *der(uint8_t tag,NSArray<NSData *> *parts) {
    NSMutableData *in=[NSMutableData data];
    for (NSData *p in parts) [in appendData:p];
    NSUInteger n=in.length;
    NSMutableData *out=[NSMutableData dataWithBytes:&tag length:1];
    if (n<128) [out appendBytes:(uint8_t[]){n} length:1];
    else if (n<256) [out appendBytes:(uint8_t[]){0x81,n} length:2];
    else [out appendBytes:(uint8_t[]){0x82,n>>8,n} length:3];
    [out appendData:in];
    return out;
}
static NSData *leaf;
static sec_identity_t identity(void) {
    static sec_identity_t made;
    if (made) return made;
    NSDictionary *kind=@{(id)kSecAttrKeyType:(id)kSecAttrKeyTypeECSECPrimeRandom,(id)kSecAttrKeySizeInBits:@256,
        (id)kSecAttrIsPermanent:@NO};
    id key=CFBridgingRelease(SecKeyCreateRandomKey((CFDictionaryRef)kind,NULL));
    id open=key?CFBridgingRelease(SecKeyCopyPublicKey((__bridge SecKeyRef)key)):nil;
    NSData *point=open?CFBridgingRelease(SecKeyCopyExternalRepresentation((__bridge SecKeyRef)open,NULL)):nil;
    if (!point) return nil;
    NSData *how=der(0x30,@[RAW(6,8,0x2a,0x86,0x48,0xce,0x3d,4,3,2)]); // ecdsa-with-SHA256
    NSData *name=der(0x30,@[der(0x31,@[der(0x30,@[RAW(6,3,0x55,4,3),der(0x0c,@[utf8(@"Keainie WebView2")])])])]);
    uint8_t serial[8];
    arc4random_buf(serial,sizeof(serial));
    serial[0]=1;
    NSDateFormatter *f=[NSDateFormatter new];
    f.locale=[NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    f.timeZone=[NSTimeZone timeZoneForSecondsFromGMT:0];
    f.dateFormat=@"yyMMddHHmmss'Z'";
    NSData *(^day)(int)=^(int d){ return der(0x17,@[utf8([f stringFromDate:[NSDate dateWithTimeIntervalSinceNow:86400*d]])]); };
    NSData *info=der(0x30,@[der(0x30,@[RAW(6,7,0x2a,0x86,0x48,0xce,0x3d,2,1),RAW(6,8,0x2a,0x86,0x48,0xce,0x3d,3,1,7)]),
        der(3,@[RAW(0),point])]);
    NSData *body=der(0x30,@[der(0xa0,@[RAW(2,1,2)]),der(2,@[bytes(serial,sizeof(serial))]),how,name,
        der(0x30,@[day(-1),day(30)]),name,info]);
    NSData *sign=CFBridgingRelease(SecKeyCreateSignature((__bridge SecKeyRef)key,kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
        (CFDataRef)body,NULL));
    if (!sign) return nil;
    NSData *whole=der(0x30,@[body,how,der(3,@[RAW(0),sign])]);
    id cert=CFBridgingRelease(SecCertificateCreateWithData(NULL,(CFDataRef)whole));
    id both=cert?CFBridgingRelease(SecIdentityCreate(NULL,(__bridge SecCertificateRef)cert,(__bridge SecKeyRef)key)):nil;
    if (!both) return nil;
    leaf=whole;
    return made=sec_identity_create((__bridge SecIdentityRef)both);
}

@class KLink;
@interface KNet ()
@property(nonatomic,strong) WKWebsiteDataStore *store;
@property(nonatomic,strong) nw_listener_t listener;
@property(nonatomic,copy) NSString *token;
@property(nonatomic) int port;
@property(nonatomic,copy) NSSet *domains;
@property(nonatomic,strong) NSMutableSet<KLink *> *links;
@end
// 网页开过来的一条连接。HTTP/1.1，一问一答，连着用。
@interface KLink : NSObject
@property(nonatomic,weak) KNet *net;
@property(nonatomic,strong) nw_connection_t connection, beyond; // beyond：没认领的主机，原样转过去的那一头
@property(nonatomic,strong) NSMutableData *buffer;
@property(nonatomic) NSUInteger head, need; // 头的长度、正文的长度，头还没收全是 0
@property(nonatomic,strong) KAsk *ask, *next; // next 是收了头、还在等正文的
@property(nonatomic) BOOL chunked, ended;
- (void)send:(NSData *)data;
- (void)done:(BOOL)ok;
@end

// NSURLSession：临时配置，不存 Cookie、缓存、账号。证书照系统的规矩查，转址交还给网页自己跟。
@interface KFetch : NSObject <NSURLSessionDataDelegate>
@property(nonatomic,strong) NSMapTable<NSURLSessionTask *,KAsk *> *asks;
@property(nonatomic,strong) NSMapTable<NSURLSessionTask *,void (^)(NSError *)> *endings;
@property(nonatomic,strong) NSURLSession *session;
@end

@interface KAsk ()
@property(nonatomic,weak) KLink *link;
@property(nonatomic,strong) NSURLSessionTask *task;
@property(nonatomic) BOOL started, mute; // mute：这个状态码、HEAD 不带正文
@end

static BOOL hop(NSString *name) {
    static NSSet *names;
    if (!names) names=[NSSet setWithArray:@[@"connection",@"keep-alive",@"proxy-connection",@"proxy-authenticate",
        @"proxy-authorization",@"te",@"trailer",@"transfer-encoding",@"upgrade",@"content-length"]];
    return [names containsObject:name.lowercaseString];
}

@implementation KAsk
- (NSString *)header:(NSString *)name {
    for (NSArray *pair in self.headers) if (![pair[0] caseInsensitiveCompare:name]) return pair[1];
    return nil;
}
- (void)status:(int)code reason:(NSString *)reason headers:(KHeaders *)headers length:(long long)length {
    if (self.dead || self.started) return;
    self.started=YES;
    self.mute=code==204 || code==304 || [self.method isEqual:@"HEAD"];
    NSMutableString *s=[NSMutableString stringWithFormat:@"HTTP/1.1 %d %@\r\n",code,reason ?: @""];
    for (NSArray *pair in headers) if (!hop(pair[0])) [s appendFormat:@"%@: %@\r\n",pair[0],pair[1]];
    if (code!=204 && code!=304) {
        self.link.chunked=length<0 && !self.mute;
        if (length>=0) [s appendFormat:@"Content-Length: %lld\r\n",length];
        else if (!self.mute) [s appendString:@"Transfer-Encoding: chunked\r\n"];
    }
    [s appendString:@"\r\n"];
    [self.link send:utf8(s)];
}
- (void)write:(NSData *)data {
    if (self.dead || self.mute || !data.length) return;
    if (!self.link.chunked) { [self.link send:data]; return; }
    [self.link send:utf8([NSString stringWithFormat:@"%lx\r\n",(unsigned long)data.length])];
    [self.link send:data];
    [self.link send:utf8(@"\r\n")];
}
- (void)end {
    if (self.dead) return;
    if (self.link.chunked) [self.link send:utf8(@"0\r\n\r\n")];
    [self.link done:YES];
}
- (void)fail {
    if (!self.dead) [self.link done:NO];
}
- (void)fetch:(void (^)(NSError *))failed {
    static KFetch *shared;
    if (!shared) shared=[KFetch new];
    NSMutableURLRequest *r=[NSMutableURLRequest requestWithURL:self.url];
    r.HTTPMethod=self.method;
    for (NSArray *pair in self.headers) {
        NSString *name=[pair[0] lowercaseString];
        // 压缩由会话自己谈、自己解开。
        if (!hop(name) && ![name isEqual:@"host"] && ![name isEqual:@"accept-encoding"]) [r addValue:pair[1] forHTTPHeaderField:pair[0]];
    }
    if (self.body.length) r.HTTPBody=self.body;
    self.task=[shared.session dataTaskWithRequest:r];
    [shared.asks setObject:self forKey:self.task];
    if (failed) [shared.endings setObject:[failed copy] forKey:self.task];
    [self.task resume];
}
@end

@implementation KFetch
- (instancetype)init {
    if (!(self=[super init])) return nil;
    NSURLSessionConfiguration *c=NSURLSessionConfiguration.ephemeralSessionConfiguration;
    c.HTTPShouldSetCookies=NO; c.HTTPCookieAcceptPolicy=NSHTTPCookieAcceptPolicyNever; c.HTTPCookieStorage=nil;
    c.URLCache=nil; c.URLCredentialStorage=nil;
    c.requestCachePolicy=NSURLRequestReloadIgnoringLocalCacheData;
    c.timeoutIntervalForRequest=300;
    self.session=[NSURLSession sessionWithConfiguration:c delegate:self delegateQueue:NSOperationQueue.mainQueue];
    self.asks=[NSMapTable strongToStrongObjectsMapTable];
    self.endings=[NSMapTable strongToStrongObjectsMapTable];
    return self;
}
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)task willPerformHTTPRedirection:(NSHTTPURLResponse *)r
 newRequest:(NSURLRequest *)next completionHandler:(void (^)(NSURLRequest *))answer { answer(nil); }
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)task didReceiveResponse:(NSHTTPURLResponse *)r
 completionHandler:(void (^)(NSURLSessionResponseDisposition))answer {
    KAsk *ask=[self.asks objectForKey:task];
    NSMutableArray *headers=[NSMutableArray array];
    BOOL packed=NO;
    for (NSString *name in r.allHeaderFields) {
        NSString *value=r.allHeaderFields[name];
        if (![name caseInsensitiveCompare:@"Content-Encoding"]) { packed=YES; continue; }
        if ([name caseInsensitiveCompare:@"Set-Cookie"]) { [headers addObject:@[name,value]]; continue; }
        // Foundation 把几条 Set-Cookie 用逗号连成一条，日期里也有逗号。逗号后面是「名字=」的才拆。
        NSRegularExpression *cut=[NSRegularExpression regularExpressionWithPattern:@",\\s*(?=[^;,=\\s]+=)" options:0 error:nil];
        NSString *lines=[cut stringByReplacingMatchesInString:value options:0 range:NSMakeRange(0,value.length) withTemplate:@"\n"];
        for (NSString *one in [lines componentsSeparatedByString:@"\n"]) [headers addObject:@[name,one]];
    }
    [ask status:(int)r.statusCode reason:nil headers:headers length:packed?-1:r.expectedContentLength];
    answer(ask.dead?NSURLSessionResponseCancel:NSURLSessionResponseAllow);
}
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    [[self.asks objectForKey:task] write:data];
}
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    KAsk *ask=[self.asks objectForKey:task];
    void (^failed)(NSError *)=[self.endings objectForKey:task];
    [self.asks removeObjectForKey:task]; [self.endings removeObjectForKey:task];
    ask.task=nil;
    if (!error) { [ask end]; return; }
    if (failed && !ask.dead) failed(error);
    [ask fail];
}
@end

static const NSUInteger mostHead=256*1024, mostBody=512u*1024*1024;
static NSData *flat(dispatch_data_t d) {
    const void *p; size_t n;
    dispatch_data_t whole=dispatch_data_create_map(d,&p,&n);
    NSData *data=bytes(p,n);
    (void)whole;
    return data;
}
@implementation KLink
- (void)start {
    __weak KLink *weak=self;
    nw_connection_set_queue(self.connection,dispatch_get_main_queue());
    nw_connection_set_state_changed_handler(self.connection,^(nw_connection_state_t state,nw_error_t error){
        if (state==nw_connection_state_ready) [weak receive];
        else if (state==nw_connection_state_failed || state==nw_connection_state_cancelled) [weak drop];
    });
    nw_connection_start(self.connection);
}
- (void)receive {
    __weak KLink *weak=self;
    nw_connection_receive(self.connection,1,1<<20,^(dispatch_data_t d,nw_content_context_t c,bool fin,nw_error_t e){
        KLink *l=weak;
        if (!l) return;
        if (d) {
            if (l.beyond) nw_connection_send(l.beyond,d,NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT,false,^(nw_error_t x){});
            else { [l.buffer appendData:flat(d)]; [l step]; }
        }
        if (e || fin) { [l drop]; return; }
        [l receive];
    });
}
- (void)drop {
    KAsk *ask=self.ask;
    self.ask=self.next=nil;
    ask.dead=YES;
    [ask.task cancel];
    if (self.beyond) nw_connection_cancel(self.beyond);
    nw_connection_cancel(self.connection);
    [self.net.links removeObject:self];
}
- (void)send:(NSData *)data {
    // NSData 不会再变，交出去的一份由它自己留着。
    dispatch_data_t d=dispatch_data_create(data.bytes,data.length,dispatch_get_main_queue(),^{ (void)data; });
    nw_connection_send(self.connection,d,NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT,true,^(nw_error_t e){});
}
- (void)done:(BOOL)ok {
    KAsk *ask=self.ask;
    self.ask=nil; self.chunked=NO;
    ask.dead=YES;
    if (ok) { [self step]; return; }
    // 直接断开的话 CFNetwork 会换条连接再问三四遍，https 上有的一直等。转到一个谁也不认的方案去，WebKit 当场报连不上，不重试。
    if (!ask.started) {
        [self send:utf8(@"HTTP/1.1 302 Unreachable\r\nLocation: keainie-unreachable:/\r\nContent-Length: 0\r\n\r\n")];
        [self step];
    } else [self drop]; // 正文半路断了，网页该看到断
}
// 没认领的主机：代理的域名是按结尾比的，会带进来几个不归宿主答的，照普通代理那样两头对倒。
- (void)tunnel:(NSString *)host port:(NSString *)port {
    nw_parameters_t plain=nw_parameters_create_secure_tcp(NW_PARAMETERS_DISABLE_PROTOCOL,NW_PARAMETERS_DEFAULT_CONFIGURATION);
    self.beyond=nw_connection_create(nw_endpoint_create_host(host.UTF8String,port.UTF8String),plain);
    __weak KLink *weak=self;
    nw_connection_set_queue(self.beyond,dispatch_get_main_queue());
    nw_connection_set_state_changed_handler(self.beyond,^(nw_connection_state_t state,nw_error_t error){
        if (state==nw_connection_state_ready) [weak back];
        else if (state==nw_connection_state_failed) [weak drop];
    });
    nw_connection_start(self.beyond);
    if (self.buffer.length) nw_connection_send(self.beyond,dispatch_data_create(self.buffer.bytes,self.buffer.length,NULL,
        DISPATCH_DATA_DESTRUCTOR_DEFAULT),NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT,false,^(nw_error_t e){});
    self.buffer=[NSMutableData data];
}
- (void)back {
    __weak KLink *weak=self;
    nw_connection_receive(self.beyond,1,1<<20,^(dispatch_data_t d,nw_content_context_t c,bool fin,nw_error_t e){
        KLink *l=weak;
        if (!l) return;
        if (d) nw_connection_send(l.connection,d,NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT,true,^(nw_error_t x){});
        if (e || fin) { nw_connection_send(l.connection,NULL,NW_CONNECTION_FINAL_MESSAGE_CONTEXT,true,^(nw_error_t x){ [weak drop]; }); return; }
        [l back];
    });
}
- (void)refuse:(NSString *)line {
    [self send:utf8([NSString stringWithFormat:@"HTTP/1.1 %@\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",line])];
    nw_connection_send(self.connection,NULL,NW_CONNECTION_FINAL_MESSAGE_CONTEXT,true,^(nw_error_t e){});
}
- (void)step {
    if (self.ask || self.ended || self.beyond) return;
    if (!self.next) {
        NSRange stop=[self.buffer rangeOfData:utf8(@"\r\n\r\n") options:0 range:NSMakeRange(0,self.buffer.length)];
        if (stop.location==NSNotFound) {
            if (self.buffer.length>mostHead) { self.ended=YES; [self refuse:@"431 Too Large"]; }
            return;
        }
        NSString *head=[[NSString alloc] initWithBytes:self.buffer.bytes length:stop.location encoding:NSISOLatin1StringEncoding];
        NSArray<NSString *> *lines=[head componentsSeparatedByString:@"\r\n"];
        NSArray<NSString *> *line=[lines[0] componentsSeparatedByString:@" "];
        self.head=NSMaxRange(stop);
        if (line.count==4 && [line[0] isEqual:@"TUNNEL"] && [line[1] isEqual:self.net.token]) {
            [self.buffer replaceBytesInRange:NSMakeRange(0,self.head) withBytes:NULL length:0];
            [self tunnel:line[2] port:line[3]]; return;
        }
        KAsk *ask=[KAsk new];
        NSMutableArray *headers=[NSMutableArray array];
        NSString *host=nil;
        BOOL odd=line.count!=3;
        self.need=0;
        for (NSUInteger i=1;i<lines.count;i++) {
            NSRange colon=[lines[i] rangeOfString:@":"];
            if (colon.location==NSNotFound) { odd=YES; break; }
            NSString *name=[lines[i] substringToIndex:colon.location];
            NSString *value=[[lines[i] substringFromIndex:NSMaxRange(colon)] stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
            NSString *low=name.lowercaseString;
            if ([low isEqual:@"host"]) host=value;
            else if ([low isEqual:@"content-length"]) self.need=(NSUInteger)MAX(0,value.longLongValue);
            else if ([low isEqual:@"transfer-encoding"] || [low isEqual:@"upgrade"]) odd=YES; // WebKit 都不这么发正文；WebSocket 不接
            if (!hop(low) && ![low isEqual:@"host"]) [headers addObject:@[name,value]];
        }
        nw_protocol_definition_t tls=nw_protocol_copy_tls_definition();
        BOOL safe=nw_connection_copy_protocol_metadata(self.connection,tls)!=nil;
        ask.url=host?[NSURL URLWithString:[NSString stringWithFormat:@"%@://%@%@",safe?@"https":@"http",host,line.count>1?line[1]:@""]]:nil;
        if (odd || !ask.url || self.need>mostBody) { self.ended=YES; [self refuse:@"501 Not Implemented"]; return; }
        ask.method=line[0]; ask.headers=headers; ask.link=self;
        self.next=ask;
    }
    if (self.buffer.length<self.head+self.need) return;
    KAsk *ask=self.next;
    ask.body=[self.buffer subdataWithRange:NSMakeRange(self.head,self.need)];
    if (self.buffer.length==self.head+self.need) self.buffer=[NSMutableData data];
    else [self.buffer replaceBytesInRange:NSMakeRange(0,self.head+self.need) withBytes:NULL length:0];
    self.next=nil; self.ask=ask;
    if (self.net.serve) self.net.serve(ask); else [ask fail];
}
@end

@implementation KNet
// nw_framer：每条连接先收 CONNECT 核口令，认领了的 https 主机再在上面加一层 TLS，后面就都是普通字节流。
- (nw_parameters_t)parameters {
    __weak KNet *weak=self;
    NSString *want=[@"Basic " stringByAppendingString:[utf8([@"k:" stringByAppendingString:self.token]) base64EncodedStringWithOptions:0]];
    nw_protocol_definition_t def=nw_framer_create_definition("keainie.connect",NW_FRAMER_CREATE_FLAGS_DEFAULT,^(nw_framer_t fr){
        __block BOOL open=NO;
        nw_framer_set_input_handler(fr,^size_t(nw_framer_t f){
            if (!open) {
                __block NSString *head=nil;
                nw_framer_parse_input(f,1,65536,NULL,^size_t(uint8_t *b,size_t n,bool done){
                    NSRange r=[[NSData dataWithBytesNoCopy:b length:n freeWhenDone:NO] rangeOfData:utf8(@"\r\n\r\n") options:0 range:NSMakeRange(0,n)];
                    if (r.location==NSNotFound) return 0;
                    head=[[NSString alloc] initWithBytes:b length:r.location encoding:NSISOLatin1StringEncoding];
                    return NSMaxRange(r);
                });
                if (!head) return 1;
                NSArray<NSString *> *lines=[head componentsSeparatedByString:@"\r\n"], *line=[lines[0] componentsSeparatedByString:@" "];
                BOOL known=NO;
                for (NSString *s in lines) known|=[s.lowercaseString hasPrefix:@"proxy-authorization: "] && [[s substringFromIndex:21] isEqual:want];
                NSRange colon=line.count==3?[line[1] rangeOfString:@":" options:NSBackwardsSearch]:NSMakeRange(NSNotFound,0);
                if (!known || ![line[0] isEqual:@"CONNECT"] || colon.location==NSNotFound) {
                    // WebKit 头一回不带口令，收到 407 在同一条连接上再来一次。
                    NSData *no=utf8(@"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"k\"\r\nContent-Length: 0\r\n\r\n");
                    nw_framer_write_output(f,no.bytes,no.length);
                    return 1;
                }
                NSData *yes=utf8(@"HTTP/1.1 200 OK\r\n\r\n");
                nw_framer_write_output(f,yes.bytes,yes.length);
                open=YES;
                NSString *host=[line[1] substringToIndex:colon.location], *port=[line[1] substringFromIndex:NSMaxRange(colon)];
                KNet *net=weak;
                KClaim claim=net.claim?net.claim(host.lowercaseString,port.intValue):ClaimNone;
                if (claim==ClaimSecure) {
                    nw_protocol_options_t tls=nw_tls_create_options();
                    sec_protocol_options_set_local_identity(nw_tls_copy_sec_protocol_options(tls),identity());
                    nw_framer_prepend_application_protocol(f,tls);
                }
                nw_framer_mark_ready(f);
                nw_framer_pass_through_output(f);
                if (claim==ClaimNone) {
                    NSData *mark=utf8([NSString stringWithFormat:@"TUNNEL %@ %@ %@\r\n\r\n",net.token,host,port]);
                    nw_framer_deliver_input(f,mark.bytes,mark.length,nw_framer_message_create(f),false);
                }
                return 1;
            }
            // 收进来的不用 pass_through_input：和早到的 ClientHello 抢，会丢头几个字节。有多少交多少。
            for (;;) {
                __block size_t have=0;
                nw_framer_parse_input(f,1,1<<20,NULL,^size_t(uint8_t *b,size_t n,bool done){ have=n; return 0; });
                if (!have || !nw_framer_deliver_input_no_copy(f,have,nw_framer_message_create(f),false)) return 1;
            }
        });
        return nw_framer_start_result_will_mark_ready;
    });
    nw_parameters_t p=nw_parameters_create_secure_tcp(NW_PARAMETERS_DISABLE_PROTOCOL,NW_PARAMETERS_DEFAULT_CONFIGURATION);
    nw_protocol_stack_prepend_application_protocol(nw_parameters_copy_default_protocol_stack(p),nw_framer_create_options(def));
    nw_parameters_set_local_endpoint(p,nw_endpoint_create_host("127.0.0.1","0"));
    return p;
}
- (instancetype)initWithStore:(WKWebsiteDataStore *)store {
    if (!(self=[super init]) || !identity()) return nil;
    self.store=store; self.token=NSUUID.UUID.UUIDString; self.links=[NSMutableSet set];
    self.listener=nw_listener_create([self parameters]);
    if (!self.listener) return nil;
    // 端口要当场知道，紧接着就要去那个网址。监听放在自己的队列上，主线程等它报好。
    dispatch_semaphore_t up=dispatch_semaphore_create(0);
    __weak KNet *weak=self;
    nw_listener_t listener=self.listener;
    nw_listener_set_queue(listener,dispatch_queue_create("keainie.web",DISPATCH_QUEUE_SERIAL));
    __block int port=0;
    nw_listener_set_state_changed_handler(listener,^(nw_listener_state_t state,nw_error_t error){
        if (state==nw_listener_state_ready) port=nw_listener_get_port(listener);
        if (state==nw_listener_state_ready || state==nw_listener_state_failed) dispatch_semaphore_signal(up);
    });
    nw_listener_set_new_connection_handler(listener,^(nw_connection_t c){
        dispatch_async(dispatch_get_main_queue(),^{
            KNet *net=weak;
            if (!net) { nw_connection_cancel(c); return; }
            KLink *l=[KLink new];
            l.net=net; l.connection=c; l.buffer=[NSMutableData data];
            [net.links addObject:l];
            [l start];
        });
    });
    nw_listener_start(listener);
    dispatch_semaphore_wait(up,dispatch_time(DISPATCH_TIME_NOW,3*NSEC_PER_SEC));
    if (!(self.port=port)) { nw_listener_cancel(listener); return nil; }
    return self;
}
- (void)route:(NSSet<NSString *> *)domains {
    // 换配置可能打断正在取的东西，没有变就不动。
    if ([domains isEqual:self.domains]) return;
    self.domains=domains;
    if (!domains.count) { self.store.proxyConfigurations=nil; return; }
    nw_proxy_config_t p=nw_proxy_config_create_http_connect(nw_endpoint_create_host("127.0.0.1",@(self.port).stringValue.UTF8String),NULL);
    nw_proxy_config_set_username_and_password(p,"k",self.token.UTF8String);
    for (NSString *d in domains) nw_proxy_config_add_match_domain(p,d.UTF8String);
    self.store.proxyConfigurations=@[p];
}
- (BOOL)issued:(SecTrustRef)trust {
    NSArray *chain=trust?CFBridgingRelease(SecTrustCopyCertificateChain(trust)):nil;
    return leaf && chain.count &&
        [(NSData *)CFBridgingRelease(SecCertificateCopyData((__bridge SecCertificateRef)chain[0])) isEqual:leaf];
}
- (void)close {
    self.serve=nil;
    self.store.proxyConfigurations=nil;
    nw_listener_cancel(self.listener);
    for (KLink *l in self.links.allObjects) [l drop];
}
@end
