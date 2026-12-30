// SPDX-License-Identifier: LGPL-2.1-or-later
// AppKit「Supporting drag and drop through file promises」「NSFilePromiseReceiver」。
// 只有窗口已装好时才用 AppKit。和 notifications.m 一样，类在用时找。
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

#define K(name) ((Class)objc_getClass(#name))

void keainie_drag_types(NSView *view, NSMutableArray *types) {
    [types addObjectsFromArray:[K(NSFilePromiseReceiver) readableDraggedTypes]];
    [view registerForDraggedTypes:types];
}

static NSArray *receivers(NSPasteboard *board) {
    NSArray *classes = [K(NSArray) arrayWithObject:K(NSFilePromiseReceiver)];
    return [board readObjectsForClasses:classes options:nil];
}

bool keainie_promised(NSPasteboard *board) {
    return receivers(board).count != 0;
}

// reader 的一次回调对应一个文件。串行队列，整批接齐后才交回主线程。
// 只传路径，不在 AppKit 的队列里投 Windows 消息。
typedef bool (*ReceivedFile)(void *, const char *);
typedef void (*Received)(void *, bool);
// 源中途退出、系统放开 reader 时，即使回调数不足也交还临时目录。
@interface KeainieReceipt : NSObject
@property(nonatomic) void *token;
@property(nonatomic) Received done;
@end
@implementation KeainieReceipt
- (void)dealloc {
    Received done = _done;
    void *token = _token;
    if (token) dispatch_async(dispatch_get_main_queue(), ^{ done(token, false); });
}
@end

static bool receiveFiles(NSArray *all, NSString *folder, void *token, ReceivedFile file, Received done) {
    if (!all.count || !folder) return false;
    NSURL *dir = [K(NSURL) fileURLWithPath:folder isDirectory:YES];
    NSOperationQueue *queue = [K(NSOperationQueue) new];
    queue.maxConcurrentOperationCount = 1;
    KeainieReceipt *receipt = [KeainieReceipt new];
    receipt.token = token;
    receipt.done = done;
    // Apple NSFilePromiseReceiver.fileTypes。各自收齐才算一批，一处多报不能抵另一处少报。
    __block NSUInteger pending = all.count;
    __block BOOL failed = NO;
    for (NSFilePromiseReceiver *r in all) {
        __block NSUInteger left = MAX(1UL,r.fileTypes.count);
        [r receivePromisedFilesAtDestination:dir options:[K(NSDictionary) dictionary] operationQueue:queue
            reader:^(NSURL *url, NSError *error) {
                if (!left) return;
                // NSFilePromiseReceiver 每次回报一件。即使整批已失败，也登记后来收到的原稿供清理。
                // 和原先取 url.path 一样保留 UTF-8 拼法。中间的零不能把名字截成另一个文件。
                NSString *path = !error && url.isFileURL ? url.path : nil;
                const char *name = path.UTF8String;
                if (!name || strlen(name) != [path lengthOfBytesUsingEncoding:NSUTF8StringEncoding] || !file(token, name))
                    failed = YES;
                if (!--left && !--pending) {
                    receipt.token = NULL;
                    dispatch_async(dispatch_get_main_queue(), ^{ done(token, !failed); });
                }
            }];
    }
    return true;
}

bool keainie_receive(NSPasteboard *board, NSString *folder, void *token, ReceivedFile file, Received done) {
    return receiveFiles(receivers(board), folder, token, file, done);
}

// NSView.beginDraggingSessionWithItems:event:source: 要真正的鼠标事件。
// 供 Windows 的 DoDragDrop 判断何时可以把后半程交给 AppKit。
static NSEvent *lastDrag;
void keainie_drag_event(NSEvent *event) {
    lastDrag = event.type == NSEventTypeLeftMouseDragged ? event : nil;
}
static NSString *str(const char *s) { return [K(NSString) stringWithUTF8String:s]; }
typedef void (*End)(void *,bool,NSPoint);
typedef bool (*Write)(void *,NSUInteger,const char *);
typedef void (*Release)(void *);

@interface KeainieDrag : NSObject <NSDraggingSource, NSFilePromiseProviderDelegate>
@property(nonatomic) void *token;
@property(nonatomic) End endDrag;
@property(nonatomic) Write write;
@property(nonatomic) Release dispose;
@property(nonatomic,strong) NSArray *names;
@property(nonatomic,strong) NSData *ordinary;
@property(nonatomic,strong) NSOperationQueue *queue;
@end
static KeainieDrag *active;

// NSFilePromiseProvider 的 delegate 是弱引用。接收方可以在会话结束后才取，
// 用 userInfo 留住源到最后一次请求，源本身不持有 provider。
static void bindPromise(NSFilePromiseProvider *provider, KeainieDrag *source, NSUInteger index) {
    provider.userInfo = [K(NSArray) arrayWithObjects:[K(NSNumber) numberWithUnsignedInteger:index],source,nil];
}

@implementation KeainieDrag
- (void)dealloc { if (self.token) self.dispose(self.token); }
- (NSDragOperation)draggingSession:(NSDraggingSession *)session sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return NSDragOperationCopy;
}
- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point operation:(NSDragOperation)operation {
    self.endDrag(self.token,(operation & NSDragOperationCopy) != 0,point);
}
- (NSString *)filePromiseProvider:(NSFilePromiseProvider *)provider fileNameForType:(NSString *)type {
    return self.names[[[provider.userInfo firstObject] unsignedIntegerValue]];
}
- (NSOperationQueue *)operationQueueForFilePromiseProvider:(NSFilePromiseProvider *)provider {
    return self.queue;
}
- (void)filePromiseProvider:(NSFilePromiseProvider *)provider writePromiseToURL:(NSURL *)url
          completionHandler:(void (^)(NSError *))done {
    if (self.ordinary) {
        NSError *error = nil;
        [self.ordinary writeToURL:url options:NSDataWritingWithoutOverwriting error:&error];
        done(error);
        return;
    }
    BOOL ok = url.isFileURL && self.write(self.token,[[provider.userInfo firstObject] unsignedIntegerValue],url.fileSystemRepresentation);
    done(ok ? nil : [K(NSError) errorWithDomain:str("org.keainie.drag") code:1 userInfo:nil]);
}
@end

// Apple NSPasteboardWriting、NSFilePromiseProvider。给编辑器的类型按保真度排列，
// 访达要文件时也按这一次序选。图片仍优先，有 NSPasteboardTypeRTF 时保留文字格式。
static NSArray *ordinaryTypes(NSDictionary *formats, NSString **name) {
    static const struct { const char *type, *file; } order[] = {
        {"public.png", "Image.png"}, {"public.tiff", "Image.tiff"}, {"public.rtf", "Text.rtf"},
        {"public.utf8-plain-text", "Text.txt"}, {"public.html", "Text.html"},
    };
    NSMutableArray *types = [K(NSMutableArray) array];
    for (NSUInteger i=0;i<sizeof(order)/sizeof(order[0]);i++) {
        NSString *type = str(order[i].type);
        if (!formats[type]) continue;
        if (!types.count) *name = str(order[i].file);
        [types addObject:type];
    }
    return types;
}

// NSPasteboardWriting：一件东西同时提供公开的图文和文件承诺。访达可以要文件，
// 编辑器可以直接取字节。保留委托，避免结束会话以后才来的写请求找不到人。
@interface KeainieWriting : NSObject <NSPasteboardWriting>
@property(nonatomic,strong) NSFilePromiseProvider *provider;
@property(nonatomic,strong) NSDictionary *formats;
@property(nonatomic,strong) NSArray *types;
@end
@implementation KeainieWriting
- (NSArray *)writableTypesForPasteboard:(NSPasteboard *)board {
    return [[self.provider writableTypesForPasteboard:board] arrayByAddingObjectsFromArray:self.types];
}
- (id)pasteboardPropertyListForType:(NSString *)type {
    return self.formats[type] ?: [self.provider pasteboardPropertyListForType:type];
}
- (NSPasteboardWritingOptions)writingOptionsForType:(NSString *)type pasteboard:(NSPasteboard *)board {
    if (self.formats[type] || ![self.provider respondsToSelector:_cmd]) return 0;
    return [self.provider writingOptionsForType:type pasteboard:board];
}
@end

bool keainie_held(void) {
    return !active && lastDrag.window.contentView && ([K(NSEvent) pressedMouseButtons] & 1);
}

bool keainie_begin(NSArray *paths,NSArray *names,NSDictionary *formats,void *token,End end,Write write,Release dispose) {
    KeainieDrag *source = [KeainieDrag new];
    source.token = token;
    source.dispose = dispose;
    source.endDrag = end;
    source.write = write;
    source.names = names;
    source.queue = [K(NSOperationQueue) new];
    source.queue.maxConcurrentOperationCount = 1;
    NSMutableArray *items = [K(NSMutableArray) array];
    NSEvent *event = lastDrag;
    NSView *view = event.window.contentView;
    if (!keainie_held()) return false;
    NSPoint origin = [view convertPoint:event.locationInWindow fromView:nil];
    void (^add)(id<NSPasteboardWriting>,NSImage *) = ^(id<NSPasteboardWriting> writer,NSImage *icon) {
        NSDraggingItem *item = [[K(NSDraggingItem) alloc] initWithPasteboardWriter:writer];
        if (!icon) icon = [K(NSImage) imageNamed:str("NSMultipleDocuments")];
        [item setDraggingFrame:NSMakeRect(origin.x-16,origin.y-16,32,32) contents:icon];
        [items addObject:item];
    };
    if (paths.count) {
        for (NSString *path in paths)
            add([K(NSURL) fileURLWithPath:path],[[K(NSWorkspace) sharedWorkspace] iconForFile:path]);
    } else if (names.count) {
        for (NSUInteger i=0;i<names.count;i++) {
            NSFilePromiseProvider *p = [[K(NSFilePromiseProvider) alloc] initWithFileType:str("public.data") delegate:source];
            bindPromise(p,source,i);
            add(p,nil);
        }
    } else {
        NSString *name = nil;
        NSArray *types = ordinaryTypes(formats,&name);
        NSString *type = types.firstObject;
        if (!type) return false;
        source.names = [K(NSArray) arrayWithObject:name];
        source.ordinary = formats[type];
        KeainieWriting *item = [KeainieWriting new];
        item.formats = formats;
        item.types = types;
        item.provider = [[K(NSFilePromiseProvider) alloc] initWithFileType:type delegate:source];
        bindPromise(item.provider,source,0);
        NSData *image = formats[str("public.png")] ?: formats[str("public.tiff")];
        add(item,image ? [[K(NSImage) alloc] initWithData:image] : nil);
    }
    active = source;
    lastDrag = nil;
    if (![view beginDraggingSessionWithItems:items event:event source:source]) {
        active = nil;
        return false;
    }
    return true;
}

void keainie_finish(void) { active = nil; }
