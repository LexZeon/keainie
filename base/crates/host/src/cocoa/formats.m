// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSDateFormatter、NSNumberFormatter 和 Unicode UTS #35 Dates、Numbers。
// 宿主用 Foundation 的地区数据。没有日期、货币或计数要显示时不加载它。
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#define K(name) ((Class)objc_getClass(#name))

static NSString *str(const char *s) { return [K(NSString) stringWithUTF8String:s]; }

bool keainie_format(const char *tag, unsigned kind, int64_t value, unsigned scale,
                    char *out, size_t capacity) {
    void *lib = dlopen("/System/Library/Frameworks/Foundation.framework/Foundation", RTLD_LAZY | RTLD_LOCAL);
    if (!lib) return false;
    bool ok = false;
    @autoreleasepool {
        NSString *name = str(tag);
        NSLocale *locale = [[K(NSLocale) alloc] initWithLocaleIdentifier:name];
        NSString *text = nil;
        if (locale && kind == 0) {
            // 输入是 UTC 日历日。不要让本机的时区把零点移到前一天。
            NSDateFormatter *format = [K(NSDateFormatter) new];
            format.locale = locale;
            format.timeZone = [K(NSTimeZone) timeZoneForSecondsFromGMT:0];
            format.dateStyle = NSDateFormatterShortStyle;
            format.timeStyle = NSDateFormatterNoStyle;
            // ICU 79.1 的 udat_toPattern，CLDR 49，Unicode-3.0，见 tools/nt-answers/lang/。
            // 系统短日期有两处年份位数不同，一处补了月份的零。
            if ([name isEqualToString:str("cs_cz")]) format.dateFormat = str("dd.MM.yy");
            if ([name isEqualToString:str("ko_kr")]) format.dateFormat = str("yy. M. d.");
            if ([name isEqualToString:str("id_id")]) format.dateFormat = str("d/M/yy");
            text = [format stringFromDate:[K(NSDate) dateWithTimeIntervalSince1970:value]];
        } else if (locale && (kind == 1 || locale.countryCode.length)) {
            // 整数和十进制小数不经过 double，货币符号、位置和舍入位数由地区决定。
            NSNumberFormatter *format = [K(NSNumberFormatter) new];
            format.locale = locale;
            format.numberStyle = kind == 1 ? NSNumberFormatterDecimalStyle : NSNumberFormatterCurrencyStyle;
            // 同一份数据，UTS #35 currencySpacing。只在字母符号紧贴数字时补不换行空格。
            if (kind == 2) {
                if ([name isEqualToString:str("ja_jp")]) format.currencySymbol = str("￥");
                if ([name isEqualToString:str("id_id")] || [name isEqualToString:str("ms_my")]) {
                    NSString *symbol = format.currencySymbol;
                    NSString *space = str("\u00a0");
                    if ([format.positivePrefix hasSuffix:symbol])
                        format.positivePrefix = [format.positivePrefix stringByAppendingString:space];
                    if ([format.negativePrefix hasSuffix:symbol])
                        format.negativePrefix = [format.negativePrefix stringByAppendingString:space];
                }
            }
            uint64_t magnitude = value < 0 ? 0 - (uint64_t)value : (uint64_t)value;
            NSDecimalNumber *number = [K(NSDecimalNumber) decimalNumberWithMantissa:magnitude
                                               exponent:-(short)scale isNegative:value < 0];
            text = [format stringFromNumber:number];
        }
        ok = text.length && [text getCString:out maxLength:capacity encoding:NSUTF8StringEncoding];
    }
    dlclose(lib);
    return ok;
}
