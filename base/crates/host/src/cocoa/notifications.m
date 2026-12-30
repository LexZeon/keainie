// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple「UNUserNotificationCenter」「UNUserNotificationCenterDelegate」「UNNotificationRequest」。
// 主队列串行处理授权、投递、撤回和点击。异步答复都要再核对这一轮的标识。
//
// 框架头一回弹气泡才装：这里不许有 @"…"、@[…]、@(…)，也不许直接写类名发消息，
// 哪一样都会让每个程序开起来就把 Foundation 装上（tests/main_thread.rs 看着）。
#import <UserNotifications/UserNotifications.h>
#import <dlfcn.h>
#import <objc/runtime.h>
#include <stdlib.h>
#include <unistd.h>

extern void *keainie_note_icon(const char *name);
extern void keainie_finish_icon(void *icon);

#define K(name) ((Class)objc_getClass(#name))

typedef void (*Report)(uint64_t, uint32_t);
enum { Show = 0x402, Timeout = 0x404, Click = 0x405 };

@interface KeainieBalloons : NSObject <UNUserNotificationCenterDelegate>
@property(nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *live;
@property(nonatomic) Report report;
@end

static KeainieBalloons *listener;
static UNUserNotificationCenter *center;
static NSString *opened;  // UNNotificationDefaultActionIdentifier

static NSString *string(const char *text) { return [K(NSString) stringWithUTF8String:text]; }
static NSArray *only(id one) { return [K(NSArray) arrayWithObject:one]; }

static void withdraw(NSString *key) {
    [listener.live removeObjectForKey:key];
    [center removePendingNotificationRequestsWithIdentifiers:only(key)];
    [center removeDeliveredNotificationsWithIdentifiers:only(key)];
}

static void report(NSString *key, uint32_t event) {
    NSNumber *number = listener.live[key];
    if (!number) return;
    listener.report(number.unsignedLongLongValue, event);
    if (event == Click) withdraw(key);
}

@implementation KeainieBalloons
- (void)userNotificationCenter:(UNUserNotificationCenter *)sender
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSString *key = notification.request.identifier;
        done(self.live[key] ? UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList : 0);
    });
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)sender
didReceiveNotificationResponse:(UNNotificationResponse *)response
         withCompletionHandler:(void (^)(void))done {
    dispatch_async(dispatch_get_main_queue(), ^{
        if ([response.actionIdentifier isEqual:opened])
            report(response.notification.request.identifier, Click);
        done();
    });
}
@end

// getDeliveredNotifications 只答还在通知中心的。Mac 没有横幅消失的回调，
// 放进中心才报显示，已显示又移出才报超时，给同时来的点击留一个主队列回合。
// 用户把它留在通知中心里不理时，十秒后也报超时、不再盯着（真 Windows 平常显示 5 秒）；那条还在，往后点它照样报点击。
static void observe(NSString *key, unsigned attempts, BOOL shown) {
    if (!listener.live[key]) return;
    [center getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *all) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!listener.live[key]) return;
            BOOL there = NO;
            for (UNNotification *n in all)
                if ([n.request.identifier isEqual:key]) { there = YES; break; }
            if (there && !shown) report(key, Show);
            if (!there && shown) {
                dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2), dispatch_get_main_queue(), ^{
                    report(key, Timeout);
                    withdraw(key);
                });
                return;
            }
            if (!there && attempts == 0) { withdraw(key); return; }
            if (there && shown && attempts == 0) { report(key, Timeout); return; }
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, there ? 2 * NSEC_PER_SEC : NSEC_PER_SEC / 4),
                           dispatch_get_main_queue(), ^{
                observe(key, there && !shown ? 5 : attempts ? attempts - 1 : 0, there);
            });
        });
    }];
}

static void skip(NSString *key) {
    if (listener.live[key]) {
        [listener.live removeObjectForKey:key];
        if (getenv("KEAINIE_BASE_VERBOSE")) fprintf(stderr, "底座：收到托盘气泡（NIF_INFO），没有打开 Mac 通知\n");
    }
}

static void submit(NSString *key, UNMutableNotificationContent *content, NSData *png, BOOL realtime) {
    if (!listener.live[key]) return;
    // UNNotificationAttachment 只接文件。授权后才写，名字由系统生成，提交完收走。
    void *icon = NULL;
    if (png) {
        NSString *uuid = [[[K(NSUUID) UUID] UUIDString] stringByReplacingOccurrencesOfString:string("-") withString:string("")];
        NSString *name = [K(NSString) stringWithFormat:string("keainie-icon-%d-%@.png"), getpid(), uuid];
        NSURL *url = [[[K(NSFileManager) defaultManager] temporaryDirectory] URLByAppendingPathComponent:name];
        if ([png writeToURL:url options:NSDataWritingWithoutOverwriting error:NULL]) {
            icon = keainie_note_icon(url.fileSystemRepresentation);
            UNNotificationAttachment *attachment = [K(UNNotificationAttachment)
                attachmentWithIdentifier:string("icon") URL:url options:nil error:NULL];
            if (attachment) content.attachments = only(attachment);
        }
    }
    UNNotificationRequest *request = [K(UNNotificationRequest) requestWithIdentifier:key content:content trigger:nil];
    [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            keainie_finish_icon(icon);
            if (!listener.live[key]) withdraw(key);
            else if (error) skip(key);
            else observe(key, realtime ? 1 : 16, NO);
        });
    }];
}

// 文档「NOTIFYICONDATAW」的 NIF_REALTIME：不排队等授权，不能马上发就丢弃。
// UNAuthorizationStatusNotDetermined 才请求一次，只要提示，不请求声音。
void keainie_balloon(uint64_t token, const uint16_t *title, size_t titles,
                     const uint16_t *text, size_t chars, bool realtime, NSData *png, Report callback) {
    static NSString *prefix;
    static BOOL asked;
    if (!listener) {
        if (!text) return;
        void *framework = dlopen("/System/Library/Frameworks/UserNotifications.framework/UserNotifications", RTLD_NOW);
        NSString *__unsafe_unretained *action = framework ? (NSString *__unsafe_unretained *)dlsym(framework, "UNNotificationDefaultActionIdentifier") : NULL;
        if (!action) return;
        opened = *action;
        prefix = [[K(NSUUID) UUID] UUIDString];
        center = [K(UNUserNotificationCenter) currentNotificationCenter];
        listener = [KeainieBalloons new];
        listener.live = [K(NSMutableDictionary) dictionary];
        listener.report = callback;
        center.delegate = listener;
    }
    char number[24];
    snprintf(number, sizeof number, "-%llu", token);
    NSString *key = [prefix stringByAppendingString:string(number)];
    if (!text) { withdraw(key); return; }
    listener.live[key] = [K(NSNumber) numberWithUnsignedLongLong:token];
    UNMutableNotificationContent *content = [K(UNMutableNotificationContent) new];
    if (titles) content.title = [K(NSString) stringWithCharacters:title length:titles];
    content.body = [K(NSString) stringWithCharacters:text length:chars];
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!listener.live[key]) return;
            if (settings.authorizationStatus == UNAuthorizationStatusAuthorized &&
                settings.alertSetting == UNNotificationSettingEnabled) {
                submit(key, content, png, realtime);
            } else if (!asked && settings.authorizationStatus == UNAuthorizationStatusNotDetermined) {
                asked = YES;
                if (realtime) skip(key);
                [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                                      completionHandler:^(BOOL granted, NSError *error) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        if (granted && !error) submit(key, content, png, NO);
                        else skip(key);
                    });
                }];
            } else skip(key);
        });
    }];
}
