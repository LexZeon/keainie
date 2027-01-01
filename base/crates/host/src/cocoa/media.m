// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple MPRemoteCommandCenter、MPRemoteCommand.addTargetWithHandler:、MPNowPlayingInfoCenter、AudioObjectGetPropertyData。
// 只问本进程有没有正在运行的输出，不打开设备，不登记全局键盘钩子。
#import <AppKit/AppKit.h>
#import <MediaPlayer/MediaPlayer.h>
#import <CoreAudio/CoreAudio.h>
#import <objc/runtime.h>
#import <dlfcn.h>
#import <unistd.h>

static bool output(void) {
    // 已由音频引擎装入的库可能只在局部可见。RTLD_NOLOAD 不为查状态装音频库。
    void *audio = dlopen("/System/Library/Frameworks/CoreAudio.framework/CoreAudio",RTLD_LAZY | RTLD_NOLOAD);
    if (!audio) return false;
    __typeof__(&AudioObjectGetPropertyData) get = dlsym(audio,"AudioObjectGetPropertyData");
    if (!get) { dlclose(audio); return false; }
    AudioObjectPropertyAddress prop = { kAudioHardwarePropertyTranslatePIDToProcessObject,
                                        kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
    AudioObjectID process = kAudioObjectUnknown;
    pid_t pid = getpid();
    UInt32 size = sizeof(process), running = 0;
    bool ok = !get(kAudioObjectSystemObject,&prop,sizeof(pid),&pid,&size,&process) && process;
    prop.mSelector = kAudioProcessPropertyIsRunningOutput;
    size = sizeof(running);
    ok = ok && !get(process,&prop,0,NULL,&size,&running) && running;
    dlclose(audio);
    return ok;
}

// 播放器交来的一份（nt/src/playing.rs 的 Shown），字是 UTF-8、带结尾的 0
struct keainie_shown {
    const char *title, *artist, *album;
    const void *picture;
    size_t picture_size;
    double rate, at, length;
    unsigned status, can;
    bool enabled, seeks;
};
enum { CAN_PLAY = 1, CAN_STOP = 1 << 1, CAN_PAUSE = 1 << 2, CAN_PREVIOUS = 1 << 6, CAN_NEXT = 1 << 7 };
enum { CLOSED, CHANGING, STOPPED, PLAYING, PAUSED };

// 下面几样只在主线程上用
static void *player;
static bool (*tell_host)(unsigned,bool,double);
static NSDictionary *latest;
static struct { unsigned status, can; bool enabled, seeks, said; } state;

// 框架是后装的，它导出的名字也后找
static NSString *name(const char *symbol) {
    NSString *const __unsafe_unretained *at = (NSString *const __unsafe_unretained *)dlsym(player,symbol);
    return at ? *at : nil;
}

static void apply(void) {
    if (!player || !state.said) return;
    MPNowPlayingInfoCenter *center = (id)[(Class)objc_getClass("MPNowPlayingInfoCenter") defaultCenter];
    bool on = state.enabled && state.status != CLOSED;
    center.nowPlayingInfo = on ? latest : nil;
    center.playbackState = !on ? MPNowPlayingPlaybackStateStopped : state.status == PLAYING ? MPNowPlayingPlaybackStatePlaying
        : state.status == STOPPED ? MPNowPlayingPlaybackStateStopped : MPNowPlayingPlaybackStatePaused;
    // 没有播放器登记的程序照旧：键变成按键，程序自己认
    MPRemoteCommandCenter *keys = [(Class)objc_getClass("MPRemoteCommandCenter") sharedCommandCenter];
    bool all = !state.enabled;
    keys.playCommand.enabled = all || state.can & CAN_PLAY;
    keys.pauseCommand.enabled = all || state.can & CAN_PAUSE;
    keys.togglePlayPauseCommand.enabled = all || state.can & (CAN_PLAY | CAN_PAUSE);
    keys.previousTrackCommand.enabled = all || state.can & CAN_PREVIOUS;
    keys.nextTrackCommand.enabled = all || state.can & CAN_NEXT;
    keys.stopCommand.enabled = state.enabled && state.can & CAN_STOP;
    keys.changePlaybackPositionCommand.enabled = state.enabled && state.seeks;
}

static void install(void) {
    player = dlopen("/System/Library/Frameworks/MediaPlayer.framework/MediaPlayer",RTLD_LAZY|RTLD_LOCAL);
    if (!player) return;
    MPRemoteCommandCenter *center = [(Class)objc_getClass("MPRemoteCommandCenter") sharedCommandCenter];
    MPRemoteCommand *commands[] = {center.togglePlayPauseCommand, center.previousTrackCommand, center.nextTrackCommand,
                                   center.playCommand, center.pauseCommand, center.stopCommand, center.changePlaybackPositionCommand};
    for (unsigned i=0;i<7;i++) {
        [commands[i] addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            double at = i == 6 ? ((MPChangePlaybackPositionCommandEvent *)event).positionTime : 0;
            if (!tell_host(i,output(),at)) return MPRemoteCommandHandlerStatusCommandFailed;
            return MPRemoteCommandHandlerStatusSuccess;
        }];
    }
    center.stopCommand.enabled = center.changePlaybackPositionCommand.enabled = NO;
    apply();
}

// Apple NSOperationQueue.mainQueue。让首窗先显示，无窗口的进程不排这件事。
void keainie_media(bool (*tell)(unsigned,bool,double)) {
    static bool scheduled;
    if (scheduled) return;
    scheduled = true;
    tell_host = tell;
    [[(Class)objc_getClass("NSOperationQueue") mainQueue] addOperationWithBlock:^{install();}];
}

// 在主线程上叫。窗口还没显示过的先记着，install 时再摆。
void keainie_now_playing(const struct keainie_shown *shown) {
    Class strings = objc_getClass("NSString"), numbers = objc_getClass("NSNumber");
    NSMutableDictionary *info = [(Class)objc_getClass("NSMutableDictionary") dictionary];
    state.status = shown->status;
    state.can = shown->can;
    state.enabled = shown->enabled;
    state.seeks = shown->seeks;
    state.said = true;
    const struct { const char *key, *text; } texts[] = {{"MPMediaItemPropertyTitle",shown->title},
        {"MPMediaItemPropertyArtist",shown->artist}, {"MPMediaItemPropertyAlbumTitle",shown->album}};
    if (!player) player = dlopen("/System/Library/Frameworks/MediaPlayer.framework/MediaPlayer",RTLD_LAZY|RTLD_LOCAL);
    if (!player) return;
    for (unsigned i=0;i<3;i++) if (*texts[i].text) info[name(texts[i].key)] = [strings stringWithUTF8String:texts[i].text];
    info[name("MPNowPlayingInfoPropertyPlaybackRate")] = [numbers numberWithDouble:shown->status == PLAYING ? shown->rate : 0];
    if (shown->length > 0) {
        info[name("MPMediaItemPropertyPlaybackDuration")] = [numbers numberWithDouble:shown->length];
        info[name("MPNowPlayingInfoPropertyElapsedPlaybackTime")] = [numbers numberWithDouble:shown->at];
    }
    if (shown->picture_size) {
        NSData *data = [(Class)objc_getClass("NSData") dataWithBytes:shown->picture length:shown->picture_size];
        NSImage *image = [[(Class)objc_getClass("NSImage") alloc] initWithData:data];
        if (image) info[name("MPMediaItemPropertyArtwork")] = [[(Class)objc_getClass("MPMediaItemArtwork") alloc]
            initWithBoundsSize:image.size requestHandler:^NSImage *(CGSize size) {return image;}];
    }
    latest = info;
    if (tell_host) apply();
}
