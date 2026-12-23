// SPDX-License-Identifier: MIT
// Keainie 自己写的 H.264 解码器，Mac 那一半（约定见 ../kvid.h）：码流的外壳自己读（h264.h），画面交给系统公开的 VideoToolbox 解，
// 有硬件解码器就用硬件的。照 Wine 的 unix 库那套办法过桥：表 __wine_unix_call_funcs 里第几项就是 kvid_call 的第几个。
#import <CoreMedia/CoreMedia.h>
#import <Foundation/Foundation.h>
#import <VideoToolbox/VideoToolbox.h>
#include "../kvid.h"
#include "h264.h"
#include <map>
#include <mutex>

namespace {
// 设了 KEAINIE_MEDIA_TRACE=1 就往错误输出说：哪幅没解出来、为什么
bool tracing()
{
    static const bool on = getenv("KEAINIE_MEDIA_TRACE") != NULL;
    return on;
}

// 交给系统的一幅画：解好了 done 会响
struct Shown {
    unsigned round = 0; // 交给第几个会话的
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    CVPixelBufferRef image = NULL;
    OSStatus status = 0;
    h264::Picture from; // 一片片的码流交出去以后就清掉
    uint64_t group = 0; // 每个 IDR 换一组：前一组的全在后一组前面放
    ~Shown() { if (image) CVPixelBufferRelease(image); }
};

const unsigned MOST_WASTED = 64; // 连着开这么多个会话都没解出画来，就不接着试了

// 会话死了：系统的解码服务崩了、被收走了。后面交给它的都不成，要重开一个
bool gone(OSStatus status)
{
    return status == kVTInvalidSessionErr || status == kVTVideoDecoderMalfunctionErr || status == kVTVideoDecoderRemovedErr || status == kVTSessionMalfunctionErr || status == kVTVideoDecoderCallbackMessagingErr ||
           status == kVTVideoDecoderUnknownErr;
}

struct Stream {
    std::mutex lock;
    h264::Splitter splitter;
    std::vector<std::shared_ptr<Shown>> waiting;
    VTDecompressionSessionRef session = NULL;
    CMVideoFormatDescriptionRef format = NULL;
    h264::Shared now_sps; // 系统的解码器现在手上的参数集
    std::map<uint32_t, h264::Shared> now_pps;
    uint64_t group = 0, open_group = 0;
    int32_t open_order = INT32_MIN; // 从恢复点起的（不是 IDR）：open_group 里比它早放的，参考的画在更前面，没有，不解
    unsigned round = 0;
    bool started = false, drained = false, lost = false; // lost：现在这个会话死了
    bool hurry = false;  // 程序说了要快：给一份就是一幅，不等后面的
    unsigned wasted = 0; // 上一回解出画来以后，又开了几个会话
    bool single = false; // 上一幅只有一场
    ~Stream() { close(); }

    void close()
    {
        if (session) VTDecompressionSessionWaitForAsynchronousFrames(session), VTDecompressionSessionInvalidate(session), CFRelease(session), session = NULL;
        if (format) CFRelease(format), format = NULL;
        now_sps.reset(), now_pps.clear(), lost = false;
    }
    void flush() { splitter.flush(), close(), waiting.clear(), started = drained = false, group++; }
    static bool same(const h264::Shared &a, const h264::Shared &b) { return a == b || (a && b && *a == *b); }

    static void add(h264::Bytes &to, const h264::Bytes &unit) // 每个单元前面四个字节写长度
    {
        const uint32_t n = (uint32_t)unit.size();
        const uint8_t length[4] = { (uint8_t)(n >> 24), (uint8_t)(n >> 16), (uint8_t)(n >> 8), (uint8_t)n };
        to.insert(to.end(), length, length + 4), to.insert(to.end(), unit.begin(), unit.end());
    }
    // 换了 SPS 才换说明。半路换 PPS 的（有的码流每一场换一回）放在要用它的那一片前面一起给：换说明的话，系统的解码器会把参考的画都扔了
    // given：交成了以后系统手上有哪些 PPS
    OSStatus ready_for(const h264::Picture &p, h264::Bytes &out, std::map<uint32_t, h264::Shared> &given)
    {
        if (!session || !same(now_sps, p.sps->bare)) {
            // 说明里只写这幅画用得着的：没人用的里头要是有一个系统不收（两组片的、满 256 个），整条流就都放不了
            std::map<uint32_t, h264::Shared> all;
            for (auto one = p.parts.rbegin(); one != p.parts.rend(); ++one) all[one->id] = one->pps;
            const OSStatus status = describe(p, all);
            if (status) return status;
        }
        given = now_pps;
        for (const auto &one : p.parts) {
            if (!same(given[one.id], one.pps)) add(out, *one.pps), given[one.id] = one.pps;
            add(out, one.slice);
        }
        return 0;
    }
    OSStatus describe(const h264::Picture &p, const std::map<uint32_t, h264::Shared> &all)
    {
        if (tracing()) fprintf(stderr, "keainie-media: 换说明，%zu 个 PPS，第 %u 号%s\n", all.size(), p.frame_num, p.idr ? " IDR" : "");
        std::vector<const uint8_t *> data = { p.sps->bare->data() };
        std::vector<size_t> sizes = { p.sps->bare->size() };
        for (const auto &one : all) data.push_back(one.second->data()), sizes.push_back(one.second->size());
        CMVideoFormatDescriptionRef made = NULL;
        OSStatus status = CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, data.size(), data.data(), sizes.data(), 4, &made);
        if (status) return status;
        // 一律从头开一个：问它收不收新说明（CanAcceptFormatDescription）答收，PPS 编号一样、里头不一样的，它还拿旧的解（一致性测试流 FRExt2_Panasonic_C）
        close();
        format = made;
        // SPS 里的裁剪和范围都去掉了（h264.h 的 bare），要的又是一样的排法：出来的就是解码器写的那些数，不经过换算
        // 黑白的，硬件的解码器总当全范围，要全范围的才不换算；软件的（没有硬件，或者画太小硬件不收）反过来
        status = open(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, false);
        if (!status && !p.sps->chroma && open(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, true)) status = open(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, false);
        if (status) return close(), status;
        now_sps = p.sps->bare, now_pps = all;
        return 0;
    }
    OSStatus open(OSType kind, bool hard) // hard：非硬件的不要
    {
        if (session) VTDecompressionSessionInvalidate(session), CFRelease(session), session = NULL;
        NSDictionary *want = @{ (id)kCVPixelBufferPixelFormatTypeKey : @(kind), (id)kCVPixelBufferIOSurfacePropertiesKey : @{} };
        NSDictionary *how = hard ? @{ (id)kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder : @YES } : nil;
        round++, wasted++;
        return VTDecompressionSessionCreate(NULL, format, (__bridge CFDictionaryRef)how, (__bridge CFDictionaryRef)want, NULL, &session);
    }
    void submit(std::unique_ptr<h264::Picture> p)
    {
        if (lost) close(), started = false;
        if (p->idr || p->forget) group++; // 在丢画的前面：丢掉的那一幅把次序清了，后面的也是从头数的
        if (!started && !p->start) return; // 半路开始的：等到能从头解的那一幅
        if (!started) open_group = group, open_order = p->idr ? INT32_MIN : p->order;
        // 从半路接着放的：会话里还留着上一段的参考画，编号对不上，后面的就解不出来。只有一场的 IDR，用过的会话不收，新开的才出画；解过它的会话，后面来了完整的也解不出来
        if ((!started && !p->idr) || (p->idr && (!p->whole || single))) close();
        started = true, single = !p->whole;
        if (group == open_group && p->order < open_order) return;
        auto shown = std::make_shared<Shown>();
        shown->from = std::move(*p), shown->group = group;
        h264::Bytes data;
        std::map<uint32_t, h264::Shared> given;
        OSStatus status = ready_for(shown->from, data, given);
        shown->round = round;
        CMBlockBufferRef block = NULL;
        CMSampleBufferRef sample = NULL;
        const size_t size = data.size();
        if (!status) status = CMBlockBufferCreateWithMemoryBlock(NULL, NULL, size, NULL, NULL, 0, size, kCMBlockBufferAssureMemoryNowFlag, &block);
        if (!status) status = CMBlockBufferReplaceDataBytes(data.data(), block, 0, size);
        if (!status) status = CMSampleBufferCreateReady(NULL, block, format, 1, 0, NULL, 1, &size, &sample);
        if (!status)
            status = VTDecompressionSessionDecodeFrameWithOutputHandler(session, sample, kVTDecodeFrame_EnableAsynchronousDecompression, NULL, ^(OSStatus said, VTDecodeInfoFlags, CVImageBufferRef image, CMTime, CMTime) {
              shown->status = said ? said : image ? 0 : kVTVideoDecoderBadDataErr;
              if (image) shown->image = CVPixelBufferRetain(image);
              dispatch_semaphore_signal(shown->done);
            });
        if (sample) CFRelease(sample);
        if (block) CFRelease(block);
        if (status) shown->status = status, lost |= gone(status), dispatch_semaphore_signal(shown->done);
        else now_pps.swap(given);
        shown->from.parts.clear();
        waiting.push_back(shown);
    }
    // 切好的交给系统解：够定下一幅的，再多三幅让它一边解着。不全交：几十 KB 的码流能解出几百幅大画，占掉几个 GB
    void take()
    {
        while (!splitter.ready.empty() && (next() < 0 || waiting.size() < (size_t)splitter.ready.front()->sps->reorder + 4)) {
            std::unique_ptr<h264::Picture> one = std::move(splitter.ready.front());
            splitter.ready.pop_front(), submit(std::move(one));
        }
    }

    // 现在就能定下来的下一幅，没有是 -1
    ptrdiff_t next() const
    {
        if (waiting.empty()) return -1;
        size_t first = 0, same = 0;
        for (size_t i = 1; i < waiting.size(); i++) {
            const Shown &a = *waiting[i], &b = *waiting[first];
            if (a.group != b.group ? a.group < b.group : a.from.order < b.from.order) first = i;
        }
        for (const auto &one : waiting) same += one->group == waiting[first]->group;
        const bool sure = (drained && splitter.ready.empty()) || waiting[first]->group != group || same > (size_t)waiting[first]->from.sps->reorder;
        return sure ? (ptrdiff_t)first : -1;
    }
    std::shared_ptr<Shown> pull()
    {
        for (ptrdiff_t i; (i = next()) >= 0;) {
            const std::shared_ptr<Shown> one = waiting[(size_t)i];
            waiting.erase(waiting.begin() + i);
            dispatch_semaphore_wait(one->done, DISPATCH_TIME_FOREVER);
            if (gone(one->status) && one->round == round) lost = true;
            take();
            if (one->image) return wasted = 0, one;
            // 一直换参数集、一幅都解不出来：开一个会话要几毫秒，一份样本里塞得下几万个，程序就停在这一回里了。这一份剩下的不解了
            if (wasted > MOST_WASTED && !splitter.ready.empty()) splitter.ready.clear(), lost = true, group++;
            if (tracing())
                fprintf(stderr, "keainie-media: 一幅没解出来（%d）：第 %u 号，放的次序 %d，%s%s%s\n", (int)one->status, one->from.frame_num, one->from.order, one->from.idr ? "IDR " : "", one->from.field ? "两场 " : "", one->from.whole ? "" : "只有一场 ");
        }
        return NULL;
    }
};

typedef std::shared_ptr<Shown> *PictureRef;
Stream *stream_of(uint64_t h) { return (Stream *)(uintptr_t)h; }

unsigned open_stream(void *args) { ((kvid_open *)args)->stream = (uint64_t)(uintptr_t) new Stream; return 0; }
unsigned close_stream(void *args)
{
    @autoreleasepool { delete stream_of(((kvid_handle *)args)->stream); }
    return 0;
}
unsigned push(void *args)
{
    kvid_push *a = (kvid_push *)args;
    Stream *s = stream_of(a->stream);
    std::lock_guard<std::mutex> hold(s->lock);
    @autoreleasepool {
        // 排干以后再给的当一条新的：等到能从头解的那一幅，不拿上一段的画当参考（真 Windows 的 resume）
        if (s->drained) s->started = false, s->group++;
        s->drained = false, s->hurry = !a->pieces;
        s->splitter.push((const uint8_t *)(uintptr_t)a->data, a->bytes, a->time, a->lasts, a->pieces), s->take();
    }
    return 0;
}
unsigned drain(void *args)
{
    Stream *s = stream_of(((kvid_handle *)args)->stream);
    std::lock_guard<std::mutex> hold(s->lock);
    @autoreleasepool { s->splitter.drain(), s->drained = true, s->take(); }
    return 0;
}
unsigned flush(void *args)
{
    Stream *s = stream_of(((kvid_handle *)args)->stream);
    std::lock_guard<std::mutex> hold(s->lock);
    @autoreleasepool { s->flush(); }
    return 0;
}
unsigned ready(void *args)
{
    kvid_handle *a = (kvid_handle *)args;
    Stream *s = stream_of(a->stream);
    std::lock_guard<std::mutex> hold(s->lock);
    a->value = s->next() >= 0;
    return 0;
}
unsigned pull(void *args)
{
    kvid_pull *a = (kvid_pull *)args;
    Stream *s = stream_of(a->stream);
    std::lock_guard<std::mutex> hold(s->lock);
    a->picture = 0;
    std::shared_ptr<Shown> one;
    @autoreleasepool { one = s->pull(); }
    if (!one) return 0;
    a->following = KVID_NONE;
    if (one->from.time != KVID_NONE && !s->hurry) { // 要快的，后一幅多半还没给，手上有的不一定是下一幅；真 Windows 这时只看上一幅
        for (const auto &other : s->waiting)
            if (other->from.time != KVID_NONE && other->from.time > one->from.time && (a->following == KVID_NONE || other->from.time < a->following)) a->following = other->from.time;
        a->following = s->splitter.soonest(one->from.time, a->following);
    }
    const h264::Picture &p = one->from;
    const h264::Sps &sps = *p.sps;
    a->time = p.time, a->lasts = p.lasts, a->wide = sps.wide, a->high = sps.high, a->left = sps.left, a->top = sps.top, a->shown_wide = sps.shown_wide, a->shown_high = sps.shown_high;
    a->aspect_x = sps.aspect_x, a->aspect_y = sps.aspect_y, a->full_range = sps.full_range, a->matrix = sps.matrix, a->clean = p.start, a->field = p.field;
    a->picture = (uint64_t)(uintptr_t) new std::shared_ptr<Shown>(one);
    return 0;
}
unsigned copy(void *args)
{
    kvid_copy *a = (kvid_copy *)args;
    const Shown &one = **(PictureRef)(uintptr_t)a->picture;
    const size_t wide = one.from.sps->wide, high = one.from.sps->high, stride = a->stride;
    a->bytes = 0;
    const size_t need = a->layout == KVID_YUY2 ? stride * high : stride * high * 3 / 2;
    if (stride < wide * (a->layout == KVID_YUY2 ? 2 : 1) || need > a->room || need > UINT32_MAX || CVPixelBufferGetWidth(one.image) < wide || CVPixelBufferGetHeight(one.image) < high) return 0;
    if (CVPixelBufferLockBaseAddress(one.image, kCVPixelBufferLock_ReadOnly)) return 0;
    const uint8_t *light = (const uint8_t *)CVPixelBufferGetBaseAddressOfPlane(one.image, 0), *color = (const uint8_t *)CVPixelBufferGetBaseAddressOfPlane(one.image, 1);
    const size_t light_row = CVPixelBufferGetBytesPerRowOfPlane(one.image, 0), color_row = CVPixelBufferGetBytesPerRowOfPlane(one.image, 1);
    uint8_t *to = (uint8_t *)(uintptr_t)a->data;
    // 只有一场的画：缺的那场照抄有的这一场（真 Windows 的 fields）。系统的解码器填的是它猜的
    const auto row = [&](size_t y) { return one.from.whole ? y : (y & ~(size_t)1) + one.from.bottom; };
    if (a->layout == KVID_YUY2) {
        for (size_t y = 0; y < high; y++) {
            const uint8_t *l = light + row(y) * light_row, *c = color + row(y / 2) * color_row;
            uint8_t *out = to + y * stride;
            for (size_t x = 0; x < wide; x += 2) out[x * 2] = l[x], out[x * 2 + 1] = c[x], out[x * 2 + 2] = l[x + 1], out[x * 2 + 3] = c[x + 1];
        }
    } else {
        for (size_t y = 0; y < high; y++) memcpy(to + y * stride, light + row(y) * light_row, wide);
        to += stride * high;
        if (a->layout == KVID_NV12) {
            for (size_t y = 0; y < high / 2; y++) memcpy(to + y * stride, color + row(y) * color_row, wide);
        } else {
            uint8_t *u = to, *v = to + stride / 2 * (high / 2);
            if (a->layout == KVID_YV12) std::swap(u, v);
            for (size_t y = 0; y < high / 2; y++) {
                const uint8_t *c = color + row(y) * color_row;
                for (size_t x = 0; x < wide / 2; x++) u[y * (stride / 2) + x] = c[x * 2], v[y * (stride / 2) + x] = c[x * 2 + 1];
            }
        }
    }
    CVPixelBufferUnlockBaseAddress(one.image, kCVPixelBufferLock_ReadOnly);
    a->bytes = (uint32_t)need;
    return 0;
}
unsigned drop(void *args) { delete (PictureRef)(uintptr_t)((kvid_handle *)args)->value; return 0; }
} // namespace

typedef unsigned (*entry)(void *);
extern "C" __attribute__((visibility("default"))) const entry __wine_unix_call_funcs[KVID_CALL_COUNT] = { open_stream, close_stream, push, drain, flush, ready, pull, copy, drop };
static_assert(KVID_OPEN == 0 && KVID_CLOSE == 1 && KVID_PUSH == 2 && KVID_DRAIN == 3 && KVID_FLUSH == 4 && KVID_READY == 5 && KVID_PULL == 6 && KVID_COPY == 7 && KVID_DROP == 8, "表的次序要和 kvid_call 一样");
