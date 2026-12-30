// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0403。网页的请求问到宿主那里去的那条路：本机回环上的一个 HTTP CONNECT 代理。只在主线程用。
#import <WebKit/WebKit.h>
typedef NSArray<NSArray<NSString *> *> KHeaders; // 一对一对，重名的和次序都留着

// 网页要的一样东西。没有人答完以前，那条连接等着。
@interface KAsk : NSObject
@property(nonatomic,copy) NSURL *url;
@property(nonatomic,copy) NSString *method;
@property(nonatomic,strong) KHeaders *headers;
@property(nonatomic,strong) NSData *body;
@property(nonatomic) BOOL dead; // 网页那头已经不等了
- (NSString *)header:(NSString *)name;
- (void)status:(int)code reason:(NSString *)reason headers:(KHeaders *)headers length:(long long)length; // 不知道多长给 -1
- (void)write:(NSData *)data;
- (void)end;
- (void)fail; // 网页看到的是连不上，不是某个状态码
- (void)fetch:(void (^)(NSError *))failed; // 宿主没答的，照原样去网上取
@end

typedef NS_ENUM(int, KClaim) { ClaimNone, ClaimPlain, ClaimSecure };
@interface KNet : NSObject
@property(nonatomic,copy) void (^serve)(KAsk *);
@property(nonatomic,copy) KClaim (^claim)(NSString *host,int port); // 这个主机归不归宿主答，按不按 https 答
- (instancetype)initWithStore:(WKWebsiteDataStore *)store;
- (void)route:(NSSet<NSString *> *)domains; // 只有这些域名走代理，别的照旧
- (BOOL)issued:(SecTrustRef)trust; // 是不是本进程刚签的那一张
- (void)close;
@end
