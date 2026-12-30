// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSURL 的资源键、fileReferenceURL 和 NSWorkspace。
// AppKit 由 cocoa::on_main 装好，类和常量不直接链接。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#include <sys/stat.h>
#include <fcntl.h>
#include <unistd.h>

#define K(name) ((Class)objc_getClass(#name))
struct target { const char *path; int fd; int64_t changed, nanos; size_t depth; };

// Apple stat(2) 的 SF_DATALESS。只看标记，不打开占位文件。
bool keainie_dataless(unsigned flags) { return (flags & SF_DATALESS) != 0; }
enum { document = 1, folder, selectItems, choose };

static bool no(NSURL *url, const char *name)
{
    NSString *__unsafe_unretained *key = (NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT, name);
    NSNumber *value = nil;
    return key && [url getResourceValue:&value forKey:*key error:NULL] && value && !value.boolValue;
}

// Apple open(2) 的 O_NOFOLLOW_ANY。选择期间也可能被换掉，送出前重新开一次，
// 核对原先开着的文件和时间。用引用网址交原件，保留它的隔离标记。
static NSURL *checked(const struct target *item, unsigned action)
{
    struct stat a, b;
    int fd = open(item->path, O_RDONLY | O_CLOEXEC | O_NONBLOCK | O_NOFOLLOW_ANY);
    if (fd < 0) return nil;
    bool same = !fstat(fd, &a) && !fstat(item->fd, &b) && a.st_dev == b.st_dev && a.st_ino == b.st_ino &&
                a.st_ctimespec.tv_sec == item->changed && a.st_ctimespec.tv_nsec == item->nanos;
    close(fd);
    if (!same || (a.st_flags & UF_HIDDEN)) return nil;
    bool dir = S_ISDIR(a.st_mode);
    if (action == folder && !dir) return nil;
    if ((action == document || action == choose) && (!S_ISREG(a.st_mode) || (a.st_mode & 0111) || a.st_nlink != 1))
        return nil;
    NSURL *url = [K(NSURL) fileURLWithFileSystemRepresentation:item->path isDirectory:dir relativeToURL:nil];
    NSURL *part = url;
    for (size_t n = 0; n <= item->depth; ++n) {
        if (!no(part,"NSURLIsAliasFileKey") || !no(part,"NSURLIsHiddenKey") ||
            !no(part,"NSURLIsSymbolicLinkKey") || !no(part,"NSURLIsPackageKey") ||
            !no(part,"NSURLIsApplicationKey")) return nil;
        part = part.URLByDeletingLastPathComponent;
    }
    NSURL *ref = url.fileReferenceURL;
    NSURL *resolved = ref.filePathURL;
    if (!resolved || ![resolved.path isEqualToString:url.path] ||
        lstat(resolved.fileSystemRepresentation, &b) || a.st_dev != b.st_dev || a.st_ino != b.st_ino ||
        b.st_ctimespec.tv_sec != item->changed || b.st_ctimespec.tv_nsec != item->nanos) return nil;
    return ref;
}

static NSString *str(const char *s) { return [K(NSString) stringWithUTF8String:s]; }

// Apple NSWorkspace.URLsForApplicationsToOpenURL:、NSAlert.runModal。
// 用户只从系统给这个文件列出的程序中选，不接受 Windows 传来的程序或命令行。
static unsigned chooseOnce(NSWorkspace *ws, const struct target *item, NSURL *url, const char **labels, bool rtl)
{
    NSArray<NSURL *> *apps = [ws URLsForApplicationsToOpenURL:url];
    if (!apps.count || ![K(NSApplication) sharedApplication]) return 0;
    NSPopUpButton *menu = [[K(NSPopUpButton) alloc] initWithFrame:NSMakeRect(0,0,380,28) pullsDown:NO];
    for (NSURL *app in apps) {
        if (!app.isFileURL || !app.path.length) continue;
        [menu addItemWithTitle:app.path];
        [menu itemWithTitle:app.path].representedObject = app;
    }
    if (!menu.numberOfItems) return 0;
    NSAlert *alert = [K(NSAlert) new];
    alert.messageText = str(labels[0]);
    alert.informativeText = url.filePathURL.path;
    alert.accessoryView = menu;
    [alert addButtonWithTitle:str(labels[1])];
    [alert addButtonWithTitle:str(labels[2])];
    // Apple NSMenu、NSView.userInterfaceLayoutDirection。文件路径与程序身份保持原样。
    NSUserInterfaceLayoutDirection dir = rtl ? NSUserInterfaceLayoutDirectionRightToLeft : NSUserInterfaceLayoutDirectionLeftToRight;
    menu.menu.userInterfaceLayoutDirection = menu.userInterfaceLayoutDirection = dir;
    alert.window.contentView.userInterfaceLayoutDirection = dir;
    if ([alert runModal] != NSAlertFirstButtonReturn) return 2;
    NSURL *app = menu.selectedItem.representedObject;
    if (!app || ![apps containsObject:app]) return 0;
    url = checked(item, choose);
    if (!url) return 0;
    NSWorkspaceOpenConfiguration *config = [K(NSWorkspaceOpenConfiguration) configuration];
    [ws openURLs:[K(NSArray) arrayWithObject:url] withApplicationAtURL:app
           configuration:config completionHandler:nil];
    return 1;
}

unsigned keainie_workspace(unsigned action, const struct target *items, size_t count, const char **labels, bool rtl)
{
    if (!count || getenv("KEAINIE_BASE_HEADLESS") || getenv("KEAINIE_BASE_OPEN_TEST")) return 0;
    NSWorkspace *ws = [K(NSWorkspace) sharedWorkspace];
    if (!ws) return 0;
    NSMutableArray *urls = [K(NSMutableArray) arrayWithCapacity:count];
    for (size_t i = 0; i < count; ++i) {
        NSURL *url = checked(&items[i], action);
        if (!url) return 0;
        [urls addObject:url];
    }
    // Apple activateFileViewerSelectingURLs: 只选中。selectFile:inFileViewerRootedAtPath:
    // 第一个参数为空只打开目录，不把它当应用程序启动。
    NSURL *first = urls.firstObject;
    switch (action) {
    case selectItems: [ws activateFileViewerSelectingURLs:urls]; return 1;
    case folder: return [ws selectFile:nil inFileViewerRootedAtPath:first.filePathURL.path];
    case document: return [ws openURL:first];
    case choose: return chooseOnce(ws, items, first, labels, rtl);
    default: return 0;
    }
}
