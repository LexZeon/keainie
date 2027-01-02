// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSSpellChecker.h：availableLanguages、checkSpellingOfString:startingAt:language:…、guessesForWordRange:…。
// 字只交给这台 Mac 自己的拼写服务。都要在主线程上叫。
#import <AppKit/AppKit.h>
#import <dlfcn.h>
#import <objc/runtime.h>

// 框架是后装的，类也后找
static NSSpellChecker *checker(void) {
    static void *handle;
    if (!handle) handle = dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_LAZY | RTLD_LOCAL);
    return handle ? [objc_getClass("NSSpellChecker") sharedSpellChecker] : nil;
}
static NSString *string(const unichar *text, size_t length) {
    return [objc_getClass("NSString") stringWithCharacters:text length:length];
}

void keainie_spelling_languages(void *to, void (*each)(void *to, const char *name)) {
    @autoreleasepool {
        for (NSString *name in checker().availableLanguages) each(to, name.UTF8String ?: "");
    }
}

void keainie_spelling_wrong(const unichar *text, size_t length, const char *language, void *to,
                            void (*each)(void *to, size_t from, size_t length)) {
    @autoreleasepool {
        NSSpellChecker *mac = checker();
        if (!mac) return;       // 字符串的类也是跟着它装进来的
        NSString *all = string(text, length), *name = [objc_getClass("NSString") stringWithUTF8String:language];
        for (size_t at = 0; at < length;) {
            NSRange r = [mac checkSpellingOfString:all startingAt:(NSInteger)at language:name wrap:NO inSpellDocumentWithTag:0 wordCount:NULL];
            if (!r.length || r.location == NSNotFound || r.location < at) break;
            each(to, r.location, r.length);
            at = NSMaxRange(r);
        }
    }
}

void keainie_spelling_guesses(const unichar *text, size_t length, const char *language, void *to,
                              void (*each)(void *to, const unichar *word, size_t length)) {
    @autoreleasepool {
        NSSpellChecker *mac = checker();
        if (!mac) return;
        NSString *name = [objc_getClass("NSString") stringWithUTF8String:language];
        for (NSString *word in [mac guessesForWordRange:NSMakeRange(0, length) inString:string(text, length) language:name inSpellDocumentWithTag:0]) {
            size_t count = word.length;
            unichar *to_give = malloc(count * sizeof(unichar) + 1);
            if (!to_give) return;
            [word getCharacters:to_give range:NSMakeRange(0, count)];
            each(to, to_give, count);
            free(to_give);
        }
    }
}
