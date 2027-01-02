// SPDX-License-Identifier: LGPL-2.1-or-later
// Apple AVSpeechSynthesis.h：speechVoices、initWithSSMLRepresentation:、writeUtterance:toBufferCallback:toMarkerCallback:。
// 只合成进内存，从不出声；要主线程的 run loop 在转，回叫都从那里来。
#import <AVFAudio/AVFAudio.h>
#import <dlfcn.h>
#import <objc/runtime.h>

struct keainie_hear {
    void *to;
    void (*sound)(void *to, const float *samples, size_t count, double rate);   // count 是 0：念完了
    void (*mark)(void *to, unsigned kind, size_t at, size_t from, size_t length, const unichar *name, size_t name_length);
    void (*gone)(void *to);
};

// 框架是后装的，它导出的名字也后找
static void *audio(void) {
    static void *handle;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ handle = dlopen("/System/Library/Frameworks/AVFAudio.framework/AVFAudio", RTLD_LAZY | RTLD_LOCAL); });
    return handle;
}
static Class named(const char *name) {
    return audio() ? objc_getClass(name) : Nil;
}

void keainie_voices(void *to, void (*each)(void *to, const char *identifier, const char *name, const char *language,
                                           unsigned gender, unsigned quality, bool odd, bool usual)) {
    @autoreleasepool {
        if (!audio()) return;     // 字典的类也是跟着它装进来的
        // 这门语言 Mac 自己会挑哪把
        NSMutableDictionary<NSString *, NSString *> *chosen = [objc_getClass("NSMutableDictionary") dictionary];
        // 用户自己录的那种要另外点头才列得出来，从不去问；万一列出来也当不摆的
        for (AVSpeechSynthesisVoice *voice in [named("AVSpeechSynthesisVoice") speechVoices]) {
            NSString *language = voice.language;
            if (!language) continue;
            if (!chosen[language]) chosen[language] = [named("AVSpeechSynthesisVoice") voiceWithLanguage:language].identifier ?: language;
            each(to, voice.identifier.UTF8String ?: "", voice.name.UTF8String ?: "", language.UTF8String ?: "",
                 (unsigned)voice.gender, (unsigned)voice.quality, voice.voiceTraits != AVSpeechSynthesisVoiceTraitNone,
                 [chosen[language] isEqualToString:voice.identifier]);
        }
    }
}

@interface KeainieReader : NSObject {
  @public
    AVSpeechSynthesizer *synthesizer;
    struct keainie_hear hear;
    size_t frame;       // Mac 说位置用字节数，一格几个字节
    bool stopped;
}
@end
@implementation KeainieReader
- (void)dealloc {
    hear.gone(hear.to);
}
- (void)sound:(AVAudioPCMBuffer *)buffer {
    if (stopped) return;
    size_t count = buffer.frameLength;
    if (!count) {
        stopped = true;
        hear.sound(hear.to, NULL, 0, 0);
        return;
    }
    double rate = buffer.format.sampleRate;
    size_t step = buffer.stride;
    if (buffer.floatChannelData && step == 1) {
        hear.sound(hear.to, buffer.floatChannelData[0], count, rate);
        return;
    }
    float *to = malloc(count * sizeof(float));
    if (!to) return;
    for (size_t i = 0; i < count; i++)
        to[i] = buffer.floatChannelData ? buffer.floatChannelData[0][i * step]
            : buffer.int16ChannelData ? buffer.int16ChannelData[0][i * step] / 32768.0f
            : buffer.int32ChannelData ? buffer.int32ChannelData[0][i * step] / 2147483648.0f : 0;
    hear.sound(hear.to, to, count, rate);
    free(to);
}
- (void)marks:(NSArray<AVSpeechSynthesisMarker *> *)marks {
    if (stopped) return;
    for (AVSpeechSynthesisMarker *mark in marks) {
        NSString *name = mark.bookmarkName;
        size_t count = MIN(name.length, 255);
        unichar units[255];
        if (count) [name getCharacters:units range:NSMakeRange(0, count)];
        hear.mark(hear.to, (unsigned)mark.mark, mark.byteSampleOffset / frame, mark.textRange.location, mark.textRange.length,
                  units, count);
    }
}
@end

// 只在主线程上叫。答 NULL：这份 SSML 读不懂，或者没有这个嗓子；那时 gone 已经叫过
void *keainie_read(const unichar *ssml, size_t length, const char *voice, const struct keainie_hear *hear) {
    @autoreleasepool {
        KeainieReader *reader = [KeainieReader new];
        reader->hear = *hear;
        AVSpeechSynthesisVoice *who = [named("AVSpeechSynthesisVoice") voiceWithIdentifier:[objc_getClass("NSString") stringWithUTF8String:voice]];
        AVSpeechUtterance *utterance =
            [[named("AVSpeechUtterance") alloc] initWithSSMLRepresentation:[objc_getClass("NSString") stringWithCharacters:ssml length:length]];
        if (!who || !utterance) return NULL;
        utterance.voice = who;
        NSString *const __unsafe_unretained *depth = (NSString *const __unsafe_unretained *)dlsym(audio(), "AVLinearPCMBitDepthKey");
        unsigned bits = depth ? [who.audioFileSettings[*depth] unsignedIntValue] : 0;
        reader->frame = bits >= 8 ? bits / 8 : sizeof(float);
        reader->synthesizer = [named("AVSpeechSynthesizer") new];
        // 两个 block 各留着 reader，合成器放掉它们时才走
        [reader->synthesizer writeUtterance:utterance
            toBufferCallback:^(AVAudioBuffer *buffer) { [reader sound:(AVAudioPCMBuffer *)buffer]; }
            toMarkerCallback:^(NSArray<AVSpeechSynthesisMarker *> *marks) { [reader marks:marks]; }];
        return (void *)CFBridgingRetain(reader);
    }
}

// 只在主线程上叫，每个 keainie_read 答的叫一回
void keainie_read_end(void *given) {
    @autoreleasepool {
        KeainieReader *reader = CFBridgingRelease(given);
        if (!reader->stopped) [reader->synthesizer stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        reader->stopped = true;
        reader->synthesizer = nil;
    }
}
