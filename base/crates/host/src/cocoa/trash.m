// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple「NSFileManager trashItemAtURL:resultingItemURL:error:」。由系统挑卷、处理重名和记原处。
// 同 print.m，只在第一次真正回收时装 Foundation，类也不直接链接。
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <stdatomic.h>

bool keainie_trash(const char *path, bool directory)
{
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
        return url && [manager trashItemAtURL:url resultingItemURL:NULL error:NULL];
    }
}
