// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple MPRemoteCommandCenter、MPRemoteCommand.addTargetWithHandler:、AudioObjectGetPropertyData。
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

static void install(bool (*tell)(unsigned,bool)) {
    if (!dlopen("/System/Library/Frameworks/MediaPlayer.framework/MediaPlayer",RTLD_LAZY|RTLD_LOCAL)) return;
    MPRemoteCommandCenter *center = [(Class)objc_getClass("MPRemoteCommandCenter") sharedCommandCenter];
    MPRemoteCommand *commands[] = {center.togglePlayPauseCommand, center.previousTrackCommand, center.nextTrackCommand,
                                   center.playCommand, center.pauseCommand};
    for (unsigned i=0;i<5;i++) {
        [commands[i] addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            if (!tell(i,output())) return MPRemoteCommandHandlerStatusCommandFailed;
            return MPRemoteCommandHandlerStatusSuccess;
        }];
    }
}

// Apple NSOperationQueue.mainQueue。让首窗先显示，无窗口的进程不排这件事。
void keainie_media(bool (*tell)(unsigned,bool)) {
    static bool scheduled;
    if (scheduled) return;
    scheduled = true;
    [[(Class)objc_getClass("NSOperationQueue") mainQueue] addOperationWithBlock:^{install(tell);}];
}
