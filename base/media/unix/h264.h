// SPDX-License-Identifier: MIT
// H.264 码流的外壳：切单元、读参数集和片头、算每幅画第几个放、排好出来的次序。画面本身交给系统的 VideoToolbox 解（decode.mm）。
// 照 ITU-T H.264 建议书（公开，https://www.itu.int/rec/T-REC-H.264 ）写，括号里是它的章节号。
#ifndef KEAINIE_H264_H
#define KEAINIE_H264_H
#include <algorithm>
#include <cstdint>
#include <cstring>
#include <deque>
#include <memory>
#include <vector>

namespace h264 {
typedef std::vector<uint8_t> Bytes;
typedef std::shared_ptr<const Bytes> Shared; // 参数集的原文大家共用一份：一片一片地抄，几百字节的码流能撑出几个 GB
const int64_t NONE = INT64_MIN;    // 没说什么时候
const size_t MOST_SET = 65535;     // 参数集最长多少：系统的说明里长度只有 16 位
const size_t MOST_UNIT = 64 << 20; // 一个单元最长多少：最高的级别（6.2），一幅不压缩的也没这么大

// 去掉防撞字节（7.3.1：00 00 03 里的 03）
inline Bytes plain(const uint8_t *data, size_t size)
{
    Bytes out;
    out.reserve(size);
    int zeros = 0;
    for (size_t i = 0; i < size; i++) {
        if (zeros >= 2 && data[i] == 3) { zeros = 0; continue; }
        zeros = data[i] ? 0 : zeros + 1;
        out.push_back(data[i]);
    }
    return out;
}

struct Bits {
    const uint8_t *data;
    size_t size, at = 0; // 位
    bool over = false;
    Bits(const uint8_t *d, size_t bytes) : data(d), size(bytes * 8) {}
    uint32_t bit()
    {
        if (at >= size) { over = true; return 0; }
        const uint32_t b = data[at >> 3] >> (7 - (at & 7)) & 1;
        at++;
        return b;
    }
    uint32_t u(int n)
    {
        uint32_t v = 0;
        while (n-- > 0) v = v << 1 | bit();
        return v;
    }
    uint32_t ue() // 9.1
    {
        int zeros = 0;
        while (!over && !bit()) zeros++;
        if (over || zeros > 31) { over = true; return 0; }
        return (uint32_t)((1ull << zeros) - 1 + u(zeros));
    }
    int32_t se()
    {
        const uint32_t k = ue();
        return k & 1 ? (int32_t)((k >> 1) + 1) : -(int32_t)(k >> 1);
    }
};
struct Writer {
    Bytes out;
    int left = 0;
    void bit(uint32_t b)
    {
        if (!left) out.push_back(0), left = 8;
        out.back() |= (uint8_t)((b & 1) << --left);
    }
    void end() { bit(1), left = 0; } // 7.3.2.11
};

struct Sps {
    bool good = false;
    Shared bare; // 去掉裁剪和 VUI 的，给系统的解码器：它就把整幅画照原样给出来，不裁、不换范围
    uint32_t profile = 0, limits = 0, level = 0, id = 0, chroma = 1, depth = 8;
    bool planes = false;
    int frame_num_bits = 4, order_type = 0, order_bits = 4;
    bool always_zero = false;
    int32_t offset_non_ref = 0, offset_top_bottom = 0;
    std::vector<int32_t> cycle;
    uint32_t refs = 0, wide = 0, high = 0; // 没裁的大小，像素
    bool frames_only = true;
    uint32_t left = 0, top = 0, shown_wide = 0, shown_high = 0;
    uint32_t aspect_x = 0, aspect_y = 0, full_range = 0, matrix = 2, ticks = 0, scale = 0; // 没写的是 0（matrix 的 2 是「没说」）
    bool described = false, timed = false;
    int reorder = 0; // 最多攒几幅才能定下一幅放哪个
};

inline void skip_scaling(Bits &b, int count) // 7.3.2.1.1.1
{
    int last = 8, next = 8;
    for (int i = 0; i < count; i++) {
        if (next) next = (int)(((uint32_t)last + (uint32_t)b.se()) & 255);
        last = next ? next : last;
    }
}
// A.3.1、A.3.2：参考的画最多放得下几幅
inline int picture_room(const Sps &s)
{
    static const struct { uint32_t level, blocks; } most[] = { { 9, 396 }, { 10, 396 }, { 11, 900 }, { 12, 2376 }, { 13, 2376 }, { 20, 2376 }, { 21, 4752 }, { 22, 8100 }, { 30, 8100 }, { 31, 18000 },
        { 32, 20480 }, { 40, 32768 }, { 41, 32768 }, { 42, 34816 }, { 50, 110400 }, { 51, 184320 }, { 52, 184320 }, { 60, 696320 }, { 61, 696320 }, { 62, 696320 } };
    const bool one_b = s.level == 11 && s.limits & 0x10 && (s.profile == 66 || s.profile == 77 || s.profile == 88);
    uint32_t blocks = 696320;
    for (const auto &m : most)
        if (m.level == (one_b ? 9 : s.level)) blocks = m.blocks;
    const uint32_t each = std::max(1u, s.wide / 16 * (s.high / 16));
    return (int)std::clamp(blocks / each, 1u, 16u);
}
inline void skip_hrd(Bits &b) // E.1.2
{
    const uint32_t count = b.ue() + 1;
    b.u(8);
    for (uint32_t i = 0; i < count && !b.over; i++) b.ue(), b.ue(), b.u(1);
    b.u(20);
}

inline Sps read_sps(const uint8_t *data, size_t size) // 7.3.2.1.1；data 从单元头那一个字节起
{
    Sps s;
    if (size > MOST_SET) return s;
    const Bytes r = plain(data, size);
    Bits b(r.data(), r.size());
    b.u(8), s.profile = b.u(8), s.limits = b.u(8), s.level = b.u(8), s.id = b.ue();
    switch (s.profile) {
    case 100: case 110: case 122: case 244: case 44: case 83: case 86: case 118: case 128: case 138: case 139: case 134: case 135:
        s.chroma = b.ue();
        if (s.chroma == 3) s.planes = b.u(1);
        s.depth = 8 + b.ue();
        s.depth = std::max(s.depth, 8 + b.ue());
        b.u(1);
        if (b.u(1))
            for (int i = 0; i < (s.chroma == 3 ? 12 : 8); i++)
                if (b.u(1)) skip_scaling(b, i < 6 ? 16 : 64);
    }
    // 先看范围再加：码流里写多大的数都有可能
    const uint32_t frame_num_more = b.ue(), type = b.ue(), order_more = type == 0 ? b.ue() : 0;
    if (frame_num_more > 12 || type > 2 || order_more > 12) return s;
    s.frame_num_bits = (int)frame_num_more + 4, s.order_type = (int)type, s.order_bits = (int)order_more + 4;
    if (s.order_type == 1) {
        s.always_zero = b.u(1), s.offset_non_ref = b.se(), s.offset_top_bottom = b.se();
        const uint32_t count = b.ue();
        if (count > 255) return s;
        for (uint32_t i = 0; i < count; i++) s.cycle.push_back(b.se());
    }
    s.refs = b.ue(), b.u(1);
    const uint32_t across = b.ue(), down = b.ue(); // 都少一
    s.frames_only = b.u(1);
    if (!s.frames_only) b.u(1);
    b.u(1);
    if (b.over || s.id > 31 || across > 1023 || down > 1023) return s;
    s.wide = (across + 1) * 16, s.high = (down + 1) * 16 * (s.frames_only ? 1 : 2), s.shown_wide = s.wide, s.shown_high = s.high;
    const size_t crop_at = b.at;
    if (b.u(1)) {
        const uint32_t x = s.chroma == 1 || s.chroma == 2 ? 2 : 1, y = (s.chroma == 1 ? 2 : 1) * (s.frames_only ? 1 : 2);
        const uint64_t l = (uint64_t)b.ue() * x, rr = (uint64_t)b.ue() * x, t = (uint64_t)b.ue() * y, bb = (uint64_t)b.ue() * y;
        if (l + rr < s.wide && t + bb < s.high) s.left = (uint32_t)l, s.top = (uint32_t)t, s.shown_wide = s.wide - (uint32_t)(l + rr), s.shown_high = s.high - (uint32_t)(t + bb);
    }
    s.reorder = s.order_type == 2 ? 0 : picture_room(s);
    if (b.u(1)) { // E.1.1
        if (b.u(1)) {
            static const uint8_t known[][2] = { { 0, 0 }, { 1, 1 }, { 12, 11 }, { 10, 11 }, { 16, 11 }, { 40, 33 }, { 24, 11 }, { 20, 11 }, { 32, 11 }, { 80, 33 }, { 18, 11 }, { 15, 11 }, { 64, 33 }, { 160, 99 }, { 4, 3 }, { 3, 2 }, { 2, 1 } };
            const uint32_t which = b.u(8);
            if (which == 255) s.aspect_x = b.u(16), s.aspect_y = b.u(16);
            else if (which < 17) s.aspect_x = known[which][0], s.aspect_y = known[which][1];
        }
        if (b.u(1)) b.u(1);
        if (b.u(1)) {
            b.u(3), s.full_range = b.u(1), s.described = true;
            if (b.u(1)) b.u(16), s.matrix = b.u(8);
        }
        if (b.u(1)) b.ue(), b.ue();
        if (b.u(1)) s.ticks = b.u(32), s.scale = b.u(32), b.u(1), s.timed = s.ticks && s.scale;
        const bool nal = b.u(1);
        if (nal) skip_hrd(b);
        const bool vcl = b.u(1);
        if (vcl) skip_hrd(b);
        if (nal || vcl) b.u(1);
        b.u(1);
        if (b.u(1)) {
            b.u(1), b.ue(), b.ue(), b.ue(), b.ue();
            const uint32_t reorder = b.ue();
            b.ue();
            if (!b.over && s.order_type != 2) s.reorder = (int)std::min(reorder, 16u);
        }
    }
    // 抄到裁剪那一位为止，后面写「不裁、没有 VUI」
    Bits again(r.data(), r.size());
    Writer w;
    while (again.at < crop_at) w.bit(again.bit());
    w.bit(0), w.bit(0), w.end();
    int zeros = 0;
    Bytes bare;
    for (const uint8_t one : w.out) {
        if (zeros >= 2 && one <= 3) bare.push_back(3), zeros = 0;
        bare.push_back(one), zeros = one ? 0 : zeros + 1;
    }
    s.bare = std::make_shared<const Bytes>(std::move(bare));
    s.good = true;
    return s;
}

struct Pps { // 7.3.2.2，只要片头用得着的
    bool good = false;
    Shared raw;
    uint32_t id = 0, sps = 0, refs[2] = { 1, 1 }, groups = 1, weighted_b = 0;
    bool bottom_order = false, weighted = false, redundant = false;
};
inline Pps read_pps(const uint8_t *data, size_t size)
{
    Pps p;
    if (size > MOST_SET) return p;
    const Bytes r = plain(data, size);
    Bits b(r.data(), r.size());
    b.u(8), p.id = b.ue(), p.sps = b.ue(), b.u(1), p.bottom_order = b.u(1), p.groups = b.ue() + 1;
    if (p.groups - 1 > 7) return p; // A.2.1、A.2.3：最多八组。不拦的话，下面数位数的那个圈碰上 2 的 31 次方就转不完
    if (p.groups > 1) { // 几组片：只有基本档才有
        const uint32_t kind = b.ue();
        if (kind == 0) for (uint32_t i = 0; i < p.groups && !b.over; i++) b.ue();
        else if (kind == 2) for (uint32_t i = 0; i + 1 < p.groups && !b.over; i++) b.ue(), b.ue();
        else if (kind >= 3 && kind <= 5) b.u(1), b.ue();
        else if (kind == 6) {
            const uint32_t count = b.ue() + 1;
            int bits = 0;
            while ((1u << bits) < p.groups) bits++;
            for (uint32_t i = 0; i < count && !b.over; i++) b.u(bits);
        }
    }
    p.refs[0] = b.ue() + 1, p.refs[1] = b.ue() + 1, p.weighted = b.u(1), p.weighted_b = b.u(2), b.se(), b.se(), b.se(), b.u(2), p.redundant = b.u(1);
    p.good = !b.over && p.id < 256 && p.sps < 32;
    if (p.good) p.raw = std::make_shared<const Bytes>(data, data + size);
    return p;
}

struct Slice { // 7.3.3，读到 dec_ref_pic_marking 为止
    bool good = false, idr = false, field = false, bottom = false, forget = false; // forget：做完把参考的画全扔了（memory_management_control_operation 5）
    uint32_t ref = 0, kind = 0, pps = 0, frame_num = 0, idr_id = 0, order_low = 0, redundant = 0;
    int32_t order_bottom = 0, order_delta[2] = { 0, 0 };
};
inline Slice read_slice(const uint8_t *data, size_t size, const std::shared_ptr<const Sps> *sps, const Pps *pps)
{
    Slice h;
    // 片头再长也就几百字节；整片都去防撞字节白花时间
    const Bytes r = plain(data, std::min<size_t>(size, 4096));
    Bits b(r.data(), r.size());
    b.u(1), h.ref = b.u(2), h.idr = b.u(5) == 5;
    b.ue(), h.kind = b.ue() % 5, h.pps = b.ue();
    if (b.over || h.pps > 255 || !pps[h.pps].good || !sps[pps[h.pps].sps]) return h;
    const Pps &p = pps[h.pps];
    const Sps &s = *sps[p.sps];
    if (s.planes) b.u(2);
    h.frame_num = b.u(s.frame_num_bits);
    if (!s.frames_only) h.field = b.u(1), h.bottom = h.field && b.u(1);
    if (h.idr) h.idr_id = b.ue();
    if (s.order_type == 0) {
        h.order_low = b.u(s.order_bits);
        if (p.bottom_order && !h.field) h.order_bottom = b.se();
    }
    if (s.order_type == 1 && !s.always_zero) {
        h.order_delta[0] = b.se();
        if (p.bottom_order && !h.field) h.order_delta[1] = b.se();
    }
    if (p.redundant) h.redundant = b.ue();
    h.good = !b.over;
    if (!h.ref || h.idr) return h;
    // 后面只为找第 5 号
    uint32_t refs[2] = { p.refs[0], p.refs[1] };
    const bool b_kind = h.kind == 1, intra = h.kind == 2 || h.kind == 4;
    if (b_kind) b.u(1);
    if (!intra && b.u(1)) {
        refs[0] = b.ue() + 1;
        if (b_kind) refs[1] = b.ue() + 1;
    }
    for (int list = 0; list < (intra ? 0 : b_kind ? 2 : 1); list++)
        if (b.u(1))
            for (int i = 0; i < 128 && !b.over; i++) {
                if (b.ue() == 3) break;
                b.ue();
            }
    if ((p.weighted && (h.kind == 0 || h.kind == 3)) || (p.weighted_b == 1 && b_kind)) {
        const bool color = s.chroma != 0 && !s.planes;
        b.ue();
        if (color) b.ue();
        for (int list = 0; list < (b_kind ? 2 : 1); list++)
            for (uint32_t i = 0; i < refs[list] && i < 32; i++) {
                if (b.u(1)) b.se(), b.se();
                if (color && b.u(1)) b.se(), b.se(), b.se(), b.se();
            }
    }
    if (b.u(1))
        for (int i = 0; i < 128 && !b.over; i++) {
            const uint32_t op = b.ue();
            if (!op) break;
            if (op == 5) h.forget = true;
            if (op == 1 || op == 2 || op == 3 || op == 4 || op == 6) b.ue();
            if (op == 3) b.ue();
        }
    if (b.over) h.forget = false;
    return h;
}

// 每幅画第几个放（8.2.1）。码流里写什么数都有可能，加、乘一律按无符号的绕回去算
struct Order {
    uint32_t high = 0, prev_low = 0;           // 第 0 种
    uint32_t offset = 0, prev_frame = 0;       // 第 1、2 种
    bool forgot = false, forgot_bottom = false;
    uint32_t forgot_top = 0;
    void next(const Sps &s, const Slice &h, int32_t &out_top, int32_t &out_bottom)
    {
        uint32_t top = 0, bottom = 0;
        if (s.order_type == 0) {
            const uint32_t most = 1u << s.order_bits, low = h.order_low;
            if (h.idr) high = 0, prev_low = 0;
            else if (forgot) high = 0, prev_low = forgot_bottom ? 0 : forgot_top;
            uint32_t now = high;
            if ((int32_t)low < (int32_t)prev_low && prev_low - low >= most / 2) now += most;
            else if ((int32_t)low > (int32_t)prev_low && low - prev_low > most / 2) now -= most;
            top = bottom = now + low;
            if (!h.field) bottom = top + (uint32_t)h.order_bottom;
            if (h.ref) high = now, prev_low = low, forgot = false;
        } else {
            if (h.idr) offset = 0;
            else if (forgot) offset = 0, prev_frame = 0;
            if (!h.idr && prev_frame > h.frame_num) offset += 1u << s.frame_num_bits;
            prev_frame = h.frame_num, forgot = false;
            const uint32_t count = (uint32_t)s.cycle.size();
            if (s.order_type == 1) {
                uint32_t abs = count ? offset + h.frame_num : 0, expected = 0, total = 0;
                if (!h.ref && abs > 0) abs--;
                for (const int32_t c : s.cycle) total += (uint32_t)c;
                if (abs > 0) {
                    expected = (abs - 1) / count * total;
                    for (uint32_t i = 0; i <= (abs - 1) % count; i++) expected += (uint32_t)s.cycle[i];
                }
                if (!h.ref) expected += (uint32_t)s.offset_non_ref;
                top = expected + (uint32_t)h.order_delta[0];
                bottom = (h.field ? expected + (uint32_t)h.order_delta[0] : top + (uint32_t)h.order_delta[1]) + (uint32_t)s.offset_top_bottom;
            } else top = bottom = h.idr ? 0 : 2 * (offset + h.frame_num) - (h.ref ? 0 : 1);
        }
        out_top = (int32_t)top, out_bottom = (int32_t)bottom;
        // 做完以后当它是从 0 起的（8.2.1 末尾）
        if (h.forget) forgot = true, forgot_bottom = h.field && h.bottom, forgot_top = h.field ? 0 : top - (uint32_t)std::min(out_top, out_bottom);
    }
};

// 一幅画（两场的是两场一起）：码流里的样子和该什么时候放
struct Picture {
    std::shared_ptr<const Sps> sps;
    struct Part { uint32_t id; Shared pps; Bytes slice; };
    std::vector<Part> parts; // 一片片，每片带着它用的 PPS：两场之间也能换
    size_t bytes = 0;        // 这些片一共多长
    bool idr = false, start = false, field = false, bottom = false, whole = true, forget = false; // start：能从它解起；bottom：头一场是底场
    uint32_t frame_num = 0, ref = 0;
    int32_t order = 0;
    int64_t time = NONE, lasts = NONE;
};

// 收字节，出一幅幅画（照解的次序）
class Splitter {
public:
    std::deque<std::unique_ptr<Picture>> ready;

    // pieces：给的是码流的一段，单元可能切在两次中间，一幅画等下一幅的头来了才算完；不然每次给的都是整的，给完就能解
    // （说是整的、其实切碎了给，真 Windows 出的是花的画，不用管）
    void push(const uint8_t *data, size_t size, int64_t time, int64_t lasts, bool pieces)
    {
        if (!size) return;
        marks.push_back({ took + kept.size(), time, time == NONE ? NONE : lasts });
        kept.insert(kept.end(), data, data + size);
        cut(!pieces);
        if (!pieces) end_picture(false);
        // 后面的画最早从这里起；整个在它前面的那几次给的，没人用得着了
        const uint64_t start = began_set ? began : took;
        while (!marks.empty() && (marks.size() > 1 ? marks[1].at : took + kept.size()) <= start) marks.pop_front();
    }
    // 还没交出去的里头，比 after 晚的最早一个时候；so_far 是别处已经找到的
    int64_t soonest(int64_t after, int64_t so_far) const
    {
        const auto see = [&](int64_t time) { if (time != NONE && time > after && (so_far == NONE || time < so_far)) so_far = time; };
        for (const auto &one : ready) see(one->time);
        for (const Mark &one : marks) see(one.time);
        if (now) see(now->time);
        return so_far;
    }
    void drain() { cut(true), end_picture(true), order = Order(), recovery = false, began_set = false; }
    void flush()
    {
        took += kept.size(), kept.clear(), seen = 0, marks.clear(), now.reset(), first_field = false, ready.clear();
        order = Order(), recovery = false, began_set = false;
    }

private:
    struct Mark { uint64_t at; int64_t time, lasts; };
    Bytes kept;             // 还没切完的
    size_t seen = 0;        // kept 里头一个单元后面，到这里为止没有别的单元起头：下次从这里接着找，不从头
    uint64_t took = 0;      // kept 的头一个字节是整条流的第几个
    std::deque<Mark> marks; // 每次给的从第几个字节起、说了什么时候放：没说的也记，不然后面的画会拿到前面剩下的
    std::shared_ptr<const Sps> sps[32];
    Pps pps[256];
    std::unique_ptr<Picture> now;
    Slice last;
    bool first_field = false, recovery = false;
    Order order;
    uint64_t unit_at = 0, began = 0; // 这个单元、这幅画的头一个单元从流里第几个字节起
    bool began_set = false;

    void cut(bool all)
    {
        const size_t none = SIZE_MAX;
        size_t from = none, i = 0;
        const size_t size = kept.size();
        const uint8_t *d = kept.data();
        size_t done = 0, look = 0;
        while (true) {
            // 找 00 00 01
            const uint8_t *found = NULL;
            for (i = look; i + 2 < size;) {
                const uint8_t *one = (const uint8_t *)memchr(d + i + 2, 1, size - i - 2);
                if (!one) break;
                if (!one[-1] && !one[-2]) { found = one - 2; break; }
                i = (size_t)(one - d) - 1;
            }
            const size_t at = found ? (size_t)(found - d) : size;
            if (from != none && (found || all)) {
                size_t end = at;
                while (end > from && !d[end - 1]) end--; // 单元后面垫的 0（B.1）
                unit_at = took + from - 3;
                if (end > from) unit(d + from, end - from);
                done = at;
            }
            if (!found) break;
            from = at + 3, look = at ? from : std::max(from, seen);
            if (!all) done = at;
        }
        if (all || (from != none && size - done > MOST_UNIT)) done = size; // 长得没道理的扔掉，等下一个单元起头
        else if (from == none) done = size > 2 ? size - 2 : 0; // 还没碰到开头：只留可能是半个记号的
        took += done, kept.erase(kept.begin(), kept.begin() + (ptrdiff_t)done);
        seen = from != none && kept.size() > 2 ? kept.size() - 2 : 0;
    }

    void end_picture(bool all)
    {
        if (!now || (first_field && !all)) return;
        if (!now->whole) now->lasts = NONE; // 只有一场的：说的是一场多长，不是这幅多长。当没说的算（真 Windows 的 lone_）
        ready.push_back(std::move(now)), first_field = false;
    }
    static bool same_picture(const Slice &a, const Slice &b) // 7.4.1.2.4
    {
        return a.frame_num == b.frame_num && a.pps == b.pps && a.field == b.field && a.bottom == b.bottom && !a.ref == !b.ref && a.idr == b.idr && (!a.idr || a.idr_id == b.idr_id) && a.order_low == b.order_low &&
               a.order_bottom == b.order_bottom && a.order_delta[0] == b.order_delta[0] && a.order_delta[1] == b.order_delta[1];
    }

    void unit(const uint8_t *data, size_t size)
    {
        const int kind = data[0] & 31;
        if ((kind >= 6 && kind <= 9) || (kind >= 14 && kind <= 18)) { // 这些只在一幅画前头（7.4.1.2.3）
            // 14 号（SVC、MVC 的前缀单元）例外：同一幅画每一片前面都有一个，是不是新的一幅看后面那一片
            if (now && !first_field && kind != 14) end_picture(false);
            if (!began_set) began = unit_at, began_set = true;
        }
        switch (kind) {
        case 7: {
            Sps one = read_sps(data, size);
            if (one.good) sps[one.id] = std::make_shared<const Sps>(std::move(one));
            break;
        }
        case 8: {
            Pps one = read_pps(data, size);
            if (one.good) pps[one.id] = std::move(one);
            break;
        }
        case 6: { // 恢复点（D.1.8）：不是 IDR 也能从这里解起。要再解几幅才全的（一条条刷新的）不算，真 Windows 也不从那里起
            const Bytes r = plain(data, std::min<size_t>(size, 4096));
            for (size_t at = 1; at + 2 < r.size();) {
                uint32_t type = 0, bytes = 0;
                while (at < r.size() && r[at] == 255) type += 255, at++;
                if (at < r.size()) type += r[at++];
                while (at < r.size() && r[at] == 255) bytes += 255, at++;
                if (at < r.size()) bytes += r[at++];
                if (type == 6 && at < r.size()) recovery = r[at] & 0x80; // recovery_frame_cnt 是 0
                at += bytes;
            }
            break;
        }
        case 1: case 5: slice(data, size); break;
        }
    }

    void slice(const uint8_t *data, size_t size)
    {
        const Slice h = read_slice(data, size, sps, pps);
        if (!h.good || h.redundant) return;
        if (!now || !same_picture(last, h)) {
            // 一幅画的第二场：另一面，同一个号，头一场是 IDR 的话第二场可以不是（7.4.1.2.4、3.30）
            // 头一场做完把参考全扔了的，号也当 0 了（7.4.3）；第二场自己扔的不算一对（3.30）
            const bool second = now && first_field && h.field && h.bottom != last.bottom && h.frame_num == (last.forget ? 0 : last.frame_num) && !h.idr && (h.ref || !last.ref) && !h.forget;
            const std::shared_ptr<const Sps> &s = sps[pps[h.pps].sps];
            int32_t top = 0, bottom = 0;
            // 这幅画（这一场）从哪个字节起，就用盖着那个字节的那次给的；一次给了好几幅，只有头一幅有
            const uint64_t from = began_set ? began : unit_at;
            while (marks.size() > 1 && marks[1].at <= from) marks.pop_front();
            Mark said = marks.front();
            marks.front().time = marks.front().lasts = NONE;
            if (second) { // 两场分开给、各说各的：什么时候放听头一场的，放多久加起来
                if (said.lasts > 0 && now->lasts > 0 && said.lasts <= INT64_MAX - now->lasts) now->lasts += said.lasts;
            } else {
                if (now) end_picture(true);
                now.reset(new Picture);
                now->sps = s, now->idr = h.idr, now->field = h.field, now->bottom = h.bottom, now->start = h.idr || recovery, now->ref = h.ref, now->frame_num = h.frame_num;
                // 那次没说，或者给前面的画用掉了：往后借，到这一片那次给的为止。只是借，从那次里头起的下一幅照样用它（真 Windows 的 tails）
                for (size_t i = 1; said.time == NONE && i < marks.size() && marks[i].at <= unit_at; i++) said = marks[i];
                now->time = said.time, now->lasts = said.lasts;
            }
            order.next(*s, h, top, bottom);
            // 做完把参考全扔了的那一幅，自己也当从 0 起：后面的次序都从它数起（8.2.1 末尾、C.4.4）
            const int32_t mine = h.forget ? 0 : h.field ? (h.bottom ? bottom : top) : std::min(top, bottom);
            now->order = second ? std::min(now->order, mine) : mine;
            now->whole = !h.field || second, first_field = h.field && !second;
            recovery = false;
        }
        began_set = false;
        now->forget |= h.forget;
        last = h;
        // 一片至少一个宏块（7.3.4），再多就是坏的；总共多长也有个顶。不然片头一直不变，这幅永远不完，码流多长内存就吃多少
        if (now->parts.size() >= (size_t)now->sps->wide / 16 * (now->sps->high / 16) || now->bytes + size > MOST_UNIT) return;
        now->parts.push_back({ h.pps, pps[h.pps].raw, Bytes(data, data + size) }), now->bytes += size;
    }
};
} // namespace h264
#endif
