// SPDX-License-Identifier: MIT
// Keainie 自己写的 AAC 解码器，Mac 那一半：一帧一帧交给系统的 AudioConverter（AudioToolbox 公开的接口）。约定见 ../kaud.h。
// 系统的解码器四处和 Windows 的不一样，在这儿垫平：
//   · 声道照 AAC 自己的次序出（C L R Ls Rs LFE），这里换成 Windows 的（FL FR FC LFE BL BR）；
//   · 有 SBR 的头 962 格扔掉不给，从头来以后第一帧的前半截总照正弦窗收（Windows 还记着最后那一帧
//     的窗形，again_flush）：开头和从头来以后先喂一帧没声音的垫着，窗形写成要的那种；
//   · 高频、左右怎么还原（SBR、PS）的头隔二十来帧才来一个，碰到一帧坏的它就忘了，要等下一个；Windows 记得（broken_he*）。
//     留着最近的几十帧，忘了以后先从头再解一遍、声音不要。冲掉、排干以后 Windows 自己也忘（seek_*），那时不补；
//   · 坏帧一格也不出，还把前一帧没出完的后半截一起扔了，补的那一份就从没声音爬起：同一个办法，留着的先解一遍再接
//     （没有 SBR 的留一帧就够）。出不出、补什么是上面那一半的事。
#include "../aac.h"
#include "../kaud.h"
#include <AudioToolbox/AudioToolbox.h>
#include <cstring>
#include <deque>
#include <new>
#include <vector>

namespace {
constexpr OSStatus no_more = 'more'; // 手上这一帧给完了
constexpr size_t most_past = 64, most_past_bytes = 1 << 17; // 留几帧：三秒左右，头没有隔这么久的；再补解一遍两三毫秒

struct Stream {
    AudioConverterRef converter = nullptr;
    kaud_open said = {};
    std::vector<uint8_t> frame; // 正在解的这一帧；AudioConverter 会记着地址，不能用程序那边的
    AudioStreamPacketDescription packet = {};
    bool waiting = false;
    unsigned shape = 0; // 最近一帧好的是什么窗形
    std::deque<std::vector<uint8_t>> past; // 没有 SBR 的留最近一帧；有的留头一帧（有的流只在那儿写头）和最近的几十帧
    size_t past_bytes = 0;
    bool lost = false; // 刚坏过，前面的都忘了
    float raw[KAUD_MOST_FRAMES * KAUD_MOST_CHANNELS];

    ~Stream()
    {
        if (converter) AudioConverterDispose(converter);
    }
};

OSStatus feed(AudioConverterRef, UInt32 *count, AudioBufferList *list, AudioStreamPacketDescription **packets, void *user)
{
    Stream &s = *(Stream *)user;
    if (!s.waiting) return *count = 0, no_more;
    s.waiting = false, *count = 1;
    list->mNumberBuffers = 1, list->mBuffers[0] = { 0, (UInt32)s.frame.size(), s.frame.data() };
    s.packet = { 0, 0, (UInt32)s.frame.size() };
    if (packets) *packets = &s.packet;
    return noErr;
}
// 答出了几格，放在 s.raw 里；0 是这一帧坏了
UInt32 decode(Stream &s, const uint8_t *data, size_t bytes)
{
    s.frame.assign(data, data + bytes), s.waiting = true;
    AudioBufferList list = { 1, { { s.said.out, (UInt32)(KAUD_MOST_FRAMES * s.said.out * sizeof(float)), s.raw } } };
    UInt32 frames = KAUD_MOST_FRAMES;
    const OSStatus wrong = AudioConverterFillComplexBuffer(s.converter, feed, &s, &frames, &list, nullptr);
    return wrong && wrong != no_more ? 0 : frames;
}
UInt32 silence(Stream &s)
{
    const aac::Writer w = aac::silent(s.said.channels, s.shape);
    return decode(s, w.data, w.bytes());
}

// 从头来：前面的全不要
void fresh(Stream &s)
{
    s.waiting = false, AudioConverterReset(s.converter);
    silence(s);
}
void forget(Stream &s) { s.past.clear(), s.past_bytes = 0, s.lost = false; }
void remember(Stream &s, const uint8_t *data, size_t bytes)
{
    if (bytes > 8191) return; // ADTS 一帧最长也就这么多；再长的是后面跟着别的东西
    if (s.said.kind == KAUD_LC) s.past.clear(), s.past_bytes = 0;
    s.past.emplace_back(data, data + bytes), s.past_bytes += bytes;
    while (s.past.size() > 2 && (s.past.size() > most_past || s.past_bytes > most_past_bytes)) s.past_bytes -= s.past[1].size(), s.past.erase(s.past.begin() + 1);
}
// 暗含的 SBR 只有把一帧的声音整个走一遍才看得见；系统解析 ADTS 的那一套会看，拿它问
struct Seen {
    uint32_t found = 0;
};
void noticed(void *user, AudioFileStreamID file, AudioFileStreamPropertyID what, AudioFileStreamPropertyFlags *)
{
    UInt32 size = 0;
    if (what != kAudioFileStreamProperty_FormatList || AudioFileStreamGetPropertyInfo(file, what, &size, nullptr) || !size) return;
    std::vector<AudioFormatListItem> list(size / sizeof(AudioFormatListItem));
    size = (UInt32)(list.size() * sizeof(AudioFormatListItem));
    if (AudioFileStreamGetProperty(file, what, &size, list.data())) return;
    for (size_t i = 0; i < size / sizeof(AudioFormatListItem); i++) ((Seen *)user)->found |= list[i].mASBD.mFormatID == kAudioFormatMPEG4AAC_HE;
}
void passed(void *, UInt32, UInt32, const void *, AudioStreamPacketDescription *) {}
bool has_sbr(unsigned rate, unsigned channels, const uint8_t *data, size_t bytes)
{
    if (rate >= aac::rate_count || bytes > 8191 - aac::header_bytes) return false;
    // 看见下一帧的头才肯看这一帧，攒得太少（一百来个字节）也不看：同一帧反复给几遍
    uint8_t head[aac::header_bytes];
    aac::write(head, rate, channels, bytes);
    std::vector<uint8_t> many;
    for (int i = 0; i < 2 || many.size() < 512; i++) many.insert(many.end(), head, head + sizeof head), many.insert(many.end(), data, data + bytes);
    Seen seen;
    AudioFileStreamID file = nullptr;
    if (AudioFileStreamOpen(&seen, noticed, passed, kAudioFileAAC_ADTSType, &file)) return false;
    AudioFileStreamParseBytes(file, (UInt32)many.size(), many.data(), 0);
    AudioFileStreamClose(file);
    return seen.found;
}

// 忘了的补回来：留着的先解一遍，声音不要
void again(Stream &s)
{
    fresh(s);
    for (const auto &one : s.past) decode(s, one.data(), one.size());
}
// 没声音的一帧。刚坏过还来要的，是补坏帧补到头了：前面的后半截要接得上；也记下来，后面好的来了别再把旧的带出来
UInt32 nothing(Stream &s)
{
    if (!s.lost) return silence(s);
    again(s);
    const aac::Writer w = aac::silent(s.said.channels, s.shape);
    const UInt32 frames = decode(s, w.data, w.bytes());
    if (frames) s.lost = false, remember(s, w.data, w.bytes());
    return frames;
}
// 解程序给的一帧
UInt32 decode_given(Stream &s, const uint8_t *data, size_t bytes)
{
    const bool plain = s.said.kind == KAUD_LC;
    UInt32 frames = decode(s, data, bytes);
    // 头还记着的时候解不出：是坏的，或者是好的、只是没有 SBR（记着头它就不肯解）。这时头已经忘了，再解一回就分得清
    if (!frames && !s.lost) s.lost = true, frames = plain ? 0 : decode(s, data, bytes);
    if (!frames) return 0;
    // 忘了的时候上面解一回只看这一帧好不好，好的、有 SBR 的才值得把头补回来：连着坏的不会一帧补一回
    if (s.lost) {
        if (!plain && !has_sbr(s.said.rate, s.said.channels, data, bytes)) return frames;
        again(s);
        frames = decode(s, data, bytes), s.lost = !frames;
    }
    if (frames) remember(s, data, bytes);
    return frames;
}

// 配置串要套在 MPEG-4 的描述里（ISO/IEC 14496-1 的 7.2.6）才认
std::vector<uint8_t> cookie(const kaud_open &a, unsigned rate)
{
    aac::Writer w; // 有 SBR、PS 的写在外面一层
    if (a.kind != KAUD_LC) w.u(a.kind == KAUD_PS ? 29 : 5, 5).u(rate, 4).u(a.channels, 4).u(15, 4).u(aac::rates[rate] * 2, 24).u(2, 5).u(0, 3);
    else w.u(2, 5).u(rate, 4).u(a.channels, 4).u(0, 3);
    const uint8_t size = (uint8_t)w.bytes();
    std::vector<uint8_t> out = { 3, (uint8_t)(23 + size), 0, 0, 0, 4, (uint8_t)(15 + size), 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, size };
    out.insert(out.end(), w.data, w.data + size), out.insert(out.end(), { 6, 1, 2 });
    return out;
}

unsigned open_stream(void *args)
{
    kaud_open *a = (kaud_open *)args;
    a->stream = 0;
    if (a->rate >= aac::rate_count || !a->channels || a->channels > 6 || a->kind > KAUD_PS || (a->kind == KAUD_PS && a->channels != 1)) return 0;
    // 7350 赫兹它不收；频带的分法和 8000 的是同一张表（14496-3 的表 4.138），解出来一样
    const unsigned rate = a->rate == 12 ? 11 : a->rate, twice = a->kind != KAUD_LC ? 2 : 1;
    a->out = a->kind == KAUD_PS ? 2 : a->channels;
    Stream *s = new (std::nothrow) Stream;
    if (!s) return 0;
    s->said = *a;
    AudioStreamBasicDescription in = {}, out = {};
    in.mFormatID = a->kind == KAUD_PS ? kAudioFormatMPEG4AAC_HE_V2 : a->kind == KAUD_SBR ? kAudioFormatMPEG4AAC_HE : kAudioFormatMPEG4AAC;
    in.mSampleRate = aac::rates[rate] * twice, in.mFramesPerPacket = 1024 * twice, in.mChannelsPerFrame = a->out;
    out.mFormatID = kAudioFormatLinearPCM, out.mFormatFlags = kAudioFormatFlagsNativeFloatPacked, out.mSampleRate = in.mSampleRate;
    out.mBitsPerChannel = 32, out.mChannelsPerFrame = a->out, out.mFramesPerPacket = 1, out.mBytesPerFrame = out.mBytesPerPacket = 4 * a->out;
    const std::vector<uint8_t> config = cookie(*a, rate);
    if (AudioConverterNew(&in, &out, &s->converter) || AudioConverterSetProperty(s->converter, kAudioConverterDecompressionMagicCookie, (UInt32)config.size(), config.data())) return delete s, 0;
    silence(*s);
    a->stream = (uint64_t)(uintptr_t)s;
    return 0;
}
Stream &stream_of(uint64_t handle) { return *(Stream *)(uintptr_t)handle; }
unsigned close_stream(void *args) { return delete &stream_of(((kaud_handle *)args)->stream), 0; }
unsigned reset(void *args)
{
    Stream &s = stream_of(((kaud_handle *)args)->stream);
    fresh(s), forget(s);
    return 0;
}
unsigned decode_frame(void *args)
{
    kaud_decode *a = (kaud_decode *)args;
    Stream &s = stream_of(a->stream);
    const uint8_t *data = (const uint8_t *)(uintptr_t)a->data;
    a->frames = a->bytes ? decode_given(s, data, a->bytes) : nothing(s);
    if (a->bytes && a->frames) s.shape = aac::shape(data, a->bytes);
    // Windows 的第几个声道是 AAC 的第几个
    static const uint8_t orders[7][6] = { {}, { 0 }, { 0, 1 }, { 1, 2, 0 }, { 1, 2, 0, 3 }, { 1, 2, 0, 3, 4 }, { 1, 2, 0, 5, 3, 4 } };
    const unsigned n = s.said.out;
    float *to = (float *)(uintptr_t)a->to;
    if (n < 3) return memcpy(to, s.raw, a->frames * n * sizeof *to), 0;
    for (UInt32 i = 0; i < a->frames; i++)
        for (unsigned c = 0; c < n; c++) to[i * n + c] = s.raw[i * n + orders[n][c]];
    return 0;
}

unsigned sniff(void *args)
{
    kaud_sniff *a = (kaud_sniff *)args;
    return a->found = has_sbr(a->rate, a->channels, (const uint8_t *)(uintptr_t)a->data, a->bytes), 0;
}
} // namespace

typedef unsigned (*entry)(void *);
#define TABLE { open_stream, close_stream, reset, decode_frame, sniff }
extern "C" __attribute__((visibility("default"))) const entry __wine_unix_call_funcs[KAUD_CALL_COUNT] = TABLE;
extern "C" __attribute__((visibility("default"))) const entry __wine_unix_call_wow64_funcs[KAUD_CALL_COUNT] = TABLE; // 32 位的程序用这张
static_assert(KAUD_OPEN == 0 && KAUD_CLOSE == 1 && KAUD_RESET == 2 && KAUD_DECODE == 3 && KAUD_SNIFF == 4, "表的次序要和 kaud_call 一样");
