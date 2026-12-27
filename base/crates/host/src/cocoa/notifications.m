// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple「UNUserNotificationCenter」「UNUserNotificationCenterDelegate」「UNNotificationRequest」。
// 主队列串行处理授权、投递、撤回和点击。异步答复都要再核对这一轮的标识。
#import <UserNotifications/UserNotifications.h>

typedef void (*Report)(uint64_t, uint32_t);
enum { Show = 0x402, Timeout = 0x404, Click = 0x405 };

@interface KeainieBalloons : NSObject <UNUserNotificationCenterDelegate>
@property(nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *live;
@property(nonatomic) Report report;
@end

static KeainieBalloons *listener;
static UNUserNotificationCenter *center;

static void withdraw(NSString *key) {
    [listener.live removeObjectForKey:key];
    [center removePendingNotificationRequestsWithIdentifiers:@[key]];
    [center removeDeliveredNotificationsWithIdentifiers:@[key]];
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
        if ([response.actionIdentifier isEqual:UNNotificationDefaultActionIdentifier])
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
        fprintf(stderr, "底座：收到托盘气泡（NIF_INFO），没有打开 Mac 通知\n");
    }
}

static void submit(NSString *key, UNMutableNotificationContent *content, NSData *png, BOOL realtime) {
    if (!listener.live[key]) return;
    // UNNotificationAttachment 只接文件。授权后才写，名字由系统生成，提交完收走。
    NSURL *file = nil;
    if (png) {
        NSURL *url = [[NSFileManager.defaultManager.temporaryDirectory
            URLByAppendingPathComponent:NSUUID.UUID.UUIDString] URLByAppendingPathExtension:@"png"];
        if ([png writeToURL:url options:NSDataWritingWithoutOverwriting error:NULL]) {
            file = url;
            UNNotificationAttachment *attachment = [UNNotificationAttachment
                attachmentWithIdentifier:@"icon" URL:url options:nil error:NULL];
            if (attachment) content.attachments = @[attachment];
        }
    }
    UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:key content:content trigger:nil];
    [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (file) [NSFileManager.defaultManager removeItemAtURL:file error:NULL];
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
        prefix = NSUUID.UUID.UUIDString;
        center = UNUserNotificationCenter.currentNotificationCenter;
        listener = [KeainieBalloons new];
        listener.live = [NSMutableDictionary dictionary];
        listener.report = callback;
        center.delegate = listener;
    }
    NSString *key = [NSString stringWithFormat:@"%@-%llu", prefix, token];
    if (!text) { withdraw(key); return; }
    listener.live[key] = @(token);
    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    if (titles) content.title = [NSString stringWithCharacters:title length:titles];
    content.body = [NSString stringWithCharacters:text length:chars];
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
