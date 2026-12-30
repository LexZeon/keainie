// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple NSOpenPanel、NSSavePanel、NSOpenSavePanelDelegate。类由 cocoa 动态装入。
// beginWithCompletionHandler 不阻塞主线程的工作队列，主人消失时仍能处理 cancel:。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <sys/stat.h>
#include <dlfcn.h>
#define K(name) ((Class)objc_getClass(#name))
static NSString *str(const char *s) { return [K(NSString) stringWithUTF8String:s]; }
typedef void (*Done)(void *, unsigned, const char **, size_t);

enum { Open=1, Save=2, Folder=3, Multi=4, Overwrite=8, MustExist=16, Hidden=32,
       NoCreate=64, Strict=128, Writable=256 };

@interface KeainiePanel : NSObject <NSOpenSavePanelDelegate>
@property NSSavePanel *panel;
@property NSPopUpButton *types;
@property NSTextField *name;
@property NSString *ext, *warning;
@property unsigned flags;
@property uint64_t token;
@end
static KeainiePanel *active;
bool keainie_panel_active(void) { return active != nil; }

// Apple NSURL 资源键和 stat(2)。不读占位文件的内容，不进入包，不把别名指向的目录交给程序。
static bool ordinary(NSURL *url) {
    struct stat info;
    if (!url.isFileURL || lstat(url.fileSystemRepresentation,&info) ||
        (info.st_flags & SF_DATALESS) || !(S_ISREG(info.st_mode) || S_ISDIR(info.st_mode))) return false;
    const char *keys[]={"NSURLIsAliasFileKey","NSURLIsPackageKey","NSURLIsSymbolicLinkKey"};
    for (unsigned i=0;i<3;i++) {
        NSString *__unsafe_unretained *key=(NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,keys[i]);
        NSNumber *value=nil;
        if (!key || ![url getResourceValue:&value forKey:*key error:NULL] || !value || value.boolValue) return false;
    }
    return true;
}

@implementation KeainiePanel
- (void)go:(NSPopUpButton *)sender {
    NSURL *url=sender.selectedItem.representedObject;
    if (url) self.panel.directoryURL=url;
}
- (void)changed:(id)sender {
    [self.panel validateVisibleColumns];
}
- (BOOL)matches:(NSString *)name {
    NSString *spec=self.types.selectedItem.representedObject;
    if (!spec.length) return YES;
    for (NSString *suffix in [spec componentsSeparatedByString:str(";")])
        if ([name.lowercaseString hasSuffix:[str(".") stringByAppendingString:suffix.lowercaseString]]) return YES;
    return NO;
}
- (BOOL)panel:(id)sender shouldEnableURL:(NSURL *)url {
    if (url.hasDirectoryPath) return YES;
    return (self.flags&3)!=Folder && [self matches:url.lastPathComponent];
}
// Apple panel:userEnteredFilename:confirmed: 在系统核对覆盖前给出最终名字。
- (NSString *)panel:(id)sender userEnteredFilename:(NSString *)name confirmed:(BOOL)confirmed {
    if ((self.flags&3)!=Save || !confirmed || !self.ext.length || name.pathExtension.length) return name;
    return [name stringByAppendingPathExtension:self.ext];
}
- (NSURL *)target:(NSURL *)url {
    if (!self.name) return url;
    NSString *name=self.name.stringValue;
    if (!name.length || ![name isEqualToString:name.lastPathComponent] ||
        [name isEqualToString:str(".")] || [name isEqualToString:str("..")]) return nil;
    name=[self panel:self.panel userEnteredFilename:name confirmed:YES];
    return [url URLByAppendingPathComponent:name isDirectory:NO];
}
- (BOOL)panel:(id)sender validateURL:(NSURL *)url error:(NSError **)error {
    NSURL *file=[self target:url];
    struct stat st;
    BOOL ok=NO;
    if (file.isFileURL && !lstat(file.fileSystemRepresentation,&st)) {
        ok=ordinary(file) && ((self.flags&3)==Folder ? S_ISDIR(st.st_mode) : S_ISREG(st.st_mode));
        if ((self.flags&Writable) && !(st.st_mode & 0222)) ok=NO;
    } else if (file.isFileURL && errno==ENOENT && (self.flags&3)==Save && !(self.flags&MustExist)) {
        ok=ordinary(file.URLByDeletingLastPathComponent);
    }
    if (((self.flags&Strict) || (self.flags&3)==Open) && ![self matches:file.lastPathComponent]) ok=NO;
    if (!ok) {
        self.panel.message=self.warning;
        if (error) {
            NSString *__unsafe_unretained *key=(NSString *__unsafe_unretained *)dlsym(RTLD_DEFAULT,"NSLocalizedDescriptionKey");
            NSDictionary *info=key ? [K(NSDictionary) dictionaryWithObject:self.warning forKey:*key] : nil;
            *error=[K(NSError) errorWithDomain:str("org.keainie.panel") code:1 userInfo:info];
        }
    }
    return ok;
}
@end

void keainie_cancel_panel(uint64_t token) {
    if (active.token==token) [active.panel cancel:nil];
}

// Apple NSView.frame。附属视图的横向坐标从左算，镜像后两个按钮仍相隔 5 点。
typedef struct { double driveX, driveWidth, typesX, typesWidth; } PanelRow;
PanelRow keainie_panel_row(bool rtl, double fitting) {
    double width = MIN(240,MAX(140,ceil(fitting)));
    return (PanelRow){rtl ? 440-width : 0, width, rtl ? 0 : width+5, 435-width};
}

void keainie_panel(uint64_t token,unsigned flags,unsigned index,const char **s,size_t count,bool rtl,Done done,void *context) {
    if (active || getenv("KEAINIE_BASE_HEADLESS") || getenv("KEAINIE_BASE_PANEL_TEST")) {
        done(context,0,NULL,0);
        return;
    }
    BOOL save=(flags&3)==Save, folder=(flags&3)==Folder;
    // NSSavePanel 自己确认替换。没要确认时选目录，在附属视图里给新文件命名。
    NSOpenPanel *open=save && (flags&Overwrite) ? nil : [K(NSOpenPanel) openPanel];
    NSSavePanel *panel=save && (flags&Overwrite) ? [K(NSSavePanel) savePanel] : open;
    if (!panel) { done(context,0,NULL,0); return; }
    KeainiePanel *state=[KeainiePanel new];
    active=state;
    state.token=token;
    state.panel=panel;
    state.flags=flags;
    state.ext=str(s[3]);
    state.warning=str(s[10]);
    panel.delegate=state;
    panel.message=str(s[9]);
    if (*s[0]) {
        panel.title=str(s[0]);
        panel.message=[str(s[0]) stringByAppendingString:[str("\n") stringByAppendingString:panel.message]];
    }
    if (*s[4]) panel.prompt=str(s[4]);
    else if (save && open) panel.prompt=str(s[7]);
    if (*s[1]) panel.directoryURL=[K(NSURL) fileURLWithPath:str(s[1]) isDirectory:YES];
    panel.showsHiddenFiles=(flags&Hidden)!=0;
    panel.treatsFilePackagesAsDirectories=NO;
    panel.canCreateDirectories=!(flags&NoCreate);
    open.resolvesAliases=NO;
    open.canChooseFiles=!folder && !save;
    open.canChooseDirectories=folder || save;
    open.allowsMultipleSelection=(flags&Multi)!=0;
    NSView *view=[[K(NSView) alloc] initWithFrame:NSMakeRect(0,0,440,open && save ? 72:36)];
    // Apple FileManager.displayName(atPath:)。只看 C 盘里这两个固定位置，不枚举宿主目录。
    NSPopUpButton *drive=[[K(NSPopUpButton) alloc] initWithFrame:NSMakeRect(0,2,140,30) pullsDown:YES];
    [drive addItemWithTitle:str(s[6])];
    [drive addItemWithTitle:str("C:\\")];
    drive.lastItem.representedObject=[K(NSURL) fileURLWithPath:str(s[5]) isDirectory:YES];
    NSFileManager *fm=[K(NSFileManager) defaultManager];
    const char *places[]={"users","Program Files"};
    for (size_t i=0;i<2;i++) {
        NSString *path=[str(s[5]) stringByAppendingPathComponent:str(places[i])];
        NSURL *url=[K(NSURL) fileURLWithPath:path isDirectory:YES];
        if (!ordinary(url)) continue;
        [drive addItemWithTitle:[fm displayNameAtPath:path]];
        drive.lastItem.representedObject=url;
    }
    drive.target=state;
    drive.action=@selector(go:);
    // Apple NSView.fittingSize、userInterfaceLayoutDirection 和 NSMenu 同名属性。
    // 手写坐标的控件按前缘镜像，弹出列表仍按原来的下标回答。
    NSUserInterfaceLayoutDirection dir = rtl ? NSUserInterfaceLayoutDirectionRightToLeft : NSUserInterfaceLayoutDirectionLeftToRight;
    view.userInterfaceLayoutDirection = drive.userInterfaceLayoutDirection = drive.menu.userInterfaceLayoutDirection = dir;
    PanelRow row = keainie_panel_row(rtl,drive.fittingSize.width);
    drive.frame = NSMakeRect(row.driveX,2,row.driveWidth,30);
    drive.toolTip = str(s[6]);
    [view addSubview:drive];
    if (count) {
        NSPopUpButton *types=[[K(NSPopUpButton) alloc] initWithFrame:NSMakeRect(row.typesX,2,row.typesWidth,30) pullsDown:NO];
        for (size_t i=0;i<count;i++) {
            NSMenuItem *item=[[K(NSMenuItem) alloc] initWithTitle:str(s[11+2*i]) action:NULL keyEquivalent:str("")];
            item.representedObject=str(s[12+2*i]);
            [types.menu addItem:item];
        }
        types.menu.userInterfaceLayoutDirection = types.userInterfaceLayoutDirection = dir;
        [types selectItemAtIndex:index-1];
        types.target=state;
        types.action=@selector(changed:);
        state.types=types;
        [view addSubview:types];
    }
    if (open && save) {
        state.name=[[K(NSTextField) alloc] initWithFrame:NSMakeRect(6,40,428,24)];
        state.name.userInterfaceLayoutDirection = dir;
        state.name.alignment = rtl ? NSTextAlignmentRight : NSTextAlignmentLeft;
        state.name.placeholderString=str(s[8]);
        state.name.stringValue=str(s[2]);
        [view addSubview:state.name];
    } else if (*s[2]) panel.nameFieldStringValue=str(s[2]);
    panel.accessoryView=view;
    open.accessoryViewDisclosed=YES;
    [panel beginWithCompletionHandler:^(NSModalResponse response) {
        NSArray<NSURL *> *urls=nil;
        if (response==NSModalResponseOK) {
            if (open) urls=open.URLs;
            else if (panel.URL) urls=[K(NSArray) arrayWithObject:panel.URL];
        }
        __attribute__((objc_precise_lifetime)) NSMutableArray *keep=[K(NSMutableArray) array];
        const char *names[1024];
        size_t n=0;
        if (urls.count<=1024) for (NSURL *url in urls) {
            if (![state panel:panel validateURL:url error:NULL]) { n=0; break; }
            NSURL *target=[state target:url];
            [keep addObject:target];
            names[n++]=target.fileSystemRepresentation;
        }
        panel.delegate=nil;
        active=nil;
        state.panel=nil;
        done(context,count ? (unsigned)state.types.indexOfSelectedItem+1 : 0,names,n);
    }];
}
