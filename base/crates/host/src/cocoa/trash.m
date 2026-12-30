// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple「NSFileManager trashItemAtURL:resultingItemURL:error:」。由系统挑卷、处理重名和记原处。
// 挪到了哪写进 moved（以零结尾），问不出、放不下的是空的。
// 同 print.m，只在第一次真正回收时装 Foundation，类也不直接链接。
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <stdatomic.h>

bool keainie_trash(const char *path, bool directory, char *moved, size_t size)
{
    moved[0] = 0;
    if (getenv("KEAINIE_BASE_TRASH_TEST")) return false;
    // 同 late.rs，第一次用才装，装好一直留着。几条线程同时来只留一份引用。
    static _Atomic(bool) loaded;
    if (!atomic_load(&loaded)) {
        void *lib = dlopen("/System/Library/Frameworks/Foundation.framework/Foundation", RTLD_LAZY | RTLD_LOCAL);
        if (!lib) return false;
        if (atomic_exchange(&loaded, true)) dlclose(lib);
    }
    @autoreleasepool {
        Class urls = objc_getClass("NSURL");
        NSFileManager *manager = [(Class)objc_getClass("NSFileManager") defaultManager];
        NSURL *url = [urls fileURLWithFileSystemRepresentation:path isDirectory:directory relativeToURL:nil];
        NSURL *now = nil;
        if (!url || ![manager trashItemAtURL:url resultingItemURL:&now error:NULL]) return false;
        if (![now getFileSystemRepresentation:moved maxLength:size]) moved[0] = 0;
        return true;
    }
}
