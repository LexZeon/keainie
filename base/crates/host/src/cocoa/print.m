// SPDX-License-Identifier: LGPL-2.1-or-later
// CUPS Programming Manual「Destinations」「Printing Files」。只在查打印机、交作业时打开。
// 系统的公开头文件给出函数签名，不让链接器在启动时装 CUPS 或 AppKit。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <cups/cups.h>
#include <dlfcn.h>
#include <stdbool.h>
#include <string.h>

#define CUPS(name) __typeof__(&name) api_##name = dlsym(lib, #name); if (!api_##name) return false
#define USE(name) api_##name
#define OPEN_CUPS void *lib = dlopen("/usr/lib/libcups.2.dylib", RTLD_LOCAL | RTLD_LAZY); if (!lib) return false

// CUPS 的 instance 是同一台机器的选项预设。只列队列，默认预设仍指向原队列。
bool keainie_destinations(void *data, void (*add)(void *, const char *, bool)) {
    OPEN_CUPS;
    CUPS(cupsGetDests);
    CUPS(cupsFreeDests);
    CUPS(cupsGetDefault);
    cups_dest_t *list = NULL;
    int n = USE(cupsGetDests)(&list);
    const char *preferred = USE(cupsGetDefault)();
    for (int i = 0; i < n; ++i)
        if (!list[i].instance)
            add(data, list[i].name, preferred ? !strcasecmp(preferred, list[i].name) : list[i].is_default);
    USE(cupsFreeDests)(n, list);
    dlclose(lib);
    return true;
}

// CUPS Destination API，IPP Everywhere。纸和四边留白的单位都是百分之一毫米。
// 查具体设备才要 IPP，不让离线的设备拖住问默认打印机的程序。
bool keainie_media_info(const char *name, void *data,
                        void (*add)(void *, const char *, const int *, bool), int *settings) {
    OPEN_CUPS;
    CUPS(cupsGetNamedDest);
    CUPS(cupsFreeDests);
    CUPS(cupsCopyDestInfo);
    CUPS(cupsFreeDestInfo);
    CUPS(cupsGetDestMediaDefault);
    CUPS(cupsGetDestMediaCount);
    CUPS(cupsGetDestMediaByIndex);
    CUPS(cupsGetOption);
    CUPS(cupsCheckDestSupported);
    CUPS(cupsFindDestDefault);
    CUPS(ippGetString);
    CUPS(ippGetInteger);
    CUPS(ippGetResolution);
    cups_dest_t *dest = USE(cupsGetNamedDest)(CUPS_HTTP_DEFAULT, name, NULL);
    if (!dest) { dlclose(lib); return false; }
    cups_dinfo_t *info = USE(cupsCopyDestInfo)(CUPS_HTTP_DEFAULT, dest);
    if (info) {
        cups_size_t paper = {0}, def = {0};
        #define OPTION(k) USE(cupsGetOption)(k, dest->num_options, dest->options)
        #define DEFAULT(k) USE(cupsFindDestDefault)(CUPS_HTTP_DEFAULT, dest, info, k)
        #define SUPPORTED(k,v) USE(cupsCheckDestSupported)(CUPS_HTTP_DEFAULT, dest, info, k, v)
        const char *media = OPTION("media");
        USE(cupsGetDestMediaDefault)(CUPS_HTTP_DEFAULT, dest, info, 0, &def);
        int count = USE(cupsGetDestMediaCount)(CUPS_HTTP_DEFAULT, dest, info, 0);
        for (int i = 0; i < count; ++i) {
            if (!USE(cupsGetDestMediaByIndex)(CUPS_HTTP_DEFAULT, dest, info, i, 0, &paper)) continue;
            int size[] = {paper.width, paper.length, paper.left, paper.top, paper.right, paper.bottom};
            add(data, paper.media, size, !strcmp(media ? media : def.media, paper.media));
        }
        const char *sides = OPTION("sides"), *color = OPTION("print-color-mode");
        ipp_attribute_t *attr;
        if (!sides && (attr = DEFAULT("sides"))) sides = USE(ippGetString)(attr, 0, NULL);
        if (!color && (attr = DEFAULT("print-color-mode"))) color = USE(ippGetString)(attr, 0, NULL);
        settings[0] = SUPPORTED("sides", "two-sided-long-edge") || SUPPORTED("sides", "two-sided-short-edge");
        settings[1] = SUPPORTED("print-color-mode", "color");
        settings[2] = sides && !strcmp(sides, "two-sided-long-edge") ? 2 :
                      sides && !strcmp(sides, "two-sided-short-edge") ? 3 : 1;
        settings[3] = settings[1] && (!color || strcmp(color, "monochrome")) ? 2 : 1;
        if ((attr = DEFAULT("printer-resolution"))) {
            ipp_res_t units;
            int y = 0, x = USE(ippGetResolution)(attr, 0, &y, &units);
            settings[4] = units == IPP_RES_PER_CM ? x * 2.54 : x;
        }
        const char *copies = OPTION("copies"), *orientation = OPTION("orientation-requested");
        settings[5] = copies ? atoi(copies) : (attr = DEFAULT("copies")) ? USE(ippGetInteger)(attr, 0) : 1;
        int o = orientation ? atoi(orientation) : (attr = DEFAULT("orientation-requested")) ? USE(ippGetInteger)(attr, 0) : 3;
        settings[6] = o == 4 || o == 5 ? 2 : 1;
        USE(cupsFreeDestInfo)(info);
    }
    USE(cupsFreeDests)(1, dest);
    dlclose(lib);
    return info != NULL;
}

// CUPS「Submitting a Job」。RAW 不过 PDF 解释器，不附加纸张或颜色转换。
bool keainie_submit(const char *name, bool raw, const void *bytes, size_t n, int count, cups_option_t *options) {
    OPEN_CUPS;
    CUPS(cupsCreateJob);
    CUPS(cupsStartDocument);
    CUPS(cupsWriteRequestData);
    CUPS(cupsFinishDocument);
    CUPS(cupsCancelJob2);
    int job = USE(cupsCreateJob)(NULL, name, "Keainie", count, options);
    bool ok = job > 0 &&
        USE(cupsStartDocument)(NULL, name, job, NULL, raw ? CUPS_FORMAT_RAW : CUPS_FORMAT_PDF, 1) == HTTP_STATUS_CONTINUE &&
        USE(cupsWriteRequestData)(NULL, bytes, n) == HTTP_STATUS_CONTINUE &&
        USE(cupsFinishDocument)(NULL, name) < IPP_STATUS_ERROR_BAD_REQUEST;
    if (!ok && job > 0) USE(cupsCancelJob2)(NULL, name, job, 0);
    dlclose(lib);
    return ok;
}

// Apple NSLocale.currentLocale、NSSavePanel.runModal。面板只在主线程上用。
bool keainie_letter(void) {
    if (!dlopen("/System/Library/Frameworks/Foundation.framework/Foundation", RTLD_LOCAL | RTLD_LAZY)) return false;
    @autoreleasepool {
        // Unicode CLDR supplementalData/paperSize，缺地区照世界默认 A4。
        const char *region = [[(Class)objc_getClass("NSLocale") currentLocale] countryCode].UTF8String;
        const char *letter[] = {"BZ","CA","CL","CO","CR","GT","MX","NI","PA","PH","PR","SV","US","VE"};
        if (region) for (unsigned i = 0; i < sizeof(letter)/sizeof(*letter); i++)
            if (!strcmp(letter[i], region)) return true;
        return false;
    }
}

char *keainie_save_pdf(void) {
    if (!dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_LOCAL | RTLD_LAZY)) return NULL;
    @autoreleasepool {
        [(Class)objc_getClass("NSApplication") sharedApplication];
        NSSavePanel *panel = [(Class)objc_getClass("NSSavePanel") savePanel];
        panel.nameFieldStringValue = [(Class)objc_getClass("NSString") stringWithUTF8String:"Document.pdf"];
        if ([panel runModal] != NSModalResponseOK) return NULL;
        const char *path = panel.URL.fileSystemRepresentation;
        return path ? strdup(path) : NULL;
    }
}
