// SPDX-License-Identifier: MIT
// AAC 的头：AudioSpecificConfig（ISO/IEC 14496-3 的 1.6.2.1、4.4.1）、ADTS 的帧头（ISO/IEC 13818-7 的 6.2）、一帧没有声音的。
// 只认和拼头，不解声音；Windows 那一半和 Mac 那一半、单独的测试都用它。
#pragma once
#include <cstddef>
#include <cstdint>

namespace aac {
constexpr uint32_t rates[] = { 96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350 };
constexpr unsigned rate_count = sizeof rates / sizeof *rates;

class Reader {
    const uint8_t *data;
    size_t bits, at = 0;

public:
    bool short_of = false; // 要的比有的多
    Reader(const uint8_t *d, size_t bytes) : data(d), bits(bytes * 8) {}
    size_t left() const { return bits - at; }
    uint32_t u(unsigned n)
    {
        uint32_t value = 0;
        if (n > left()) return short_of = true, 0;
        for (; n; n--, at++) value = value << 1 | (data[at / 8] >> (7 - at % 8) & 1);
        return value;
    }
    void skip(size_t n) { n > left() ? (void)(short_of = true) : (void)(at += n); }
};
class Writer {
public:
    uint8_t data[32] = {};
    size_t bits = 0;
    Writer &u(uint32_t value, unsigned n)
    {
        while (n-- && bits < sizeof data * 8) data[bits / 8] |= (uint8_t)((value >> n & 1) << (7 - bits % 8)), bits++;
        return *this;
    }
    size_t bytes() const { return (bits + 7) / 8; }
};

struct Config {
    unsigned rate = 0;       // 核心的采样率是表里第几个
    unsigned channels = 0;   // 声道的摆法；0 是写在流里的
    bool sbr = false, ps = false; // 明写着有
    uint32_t full = 0;       // 明写着有 SBR 时：翻倍以后的采样率
};
inline unsigned kind_of(Reader &r)
{
    const unsigned kind = r.u(5);
    return kind == 31 ? 32 + r.u(6) : kind;
}
// 采样率：第几个，或者写明是多少（要正好是表里的一个；真 Windows 的 rate_written、rate_written_odd）
inline bool rate_of(Reader &r, unsigned &index)
{
    index = r.u(4);
    if (index == 15) {
        const uint32_t said = r.u(24);
        for (index = 0; index < rate_count && rates[index] != said;) index++;
    }
    return index < rate_count && !r.short_of;
}
// 只认 AAC-LC（外面可以套着 SBR、PS），一帧 1024 格的：别的真 Windows 也不收（input_kind_*、input_frame_960）
inline bool parse(const uint8_t *data, size_t bytes, Config &out)
{
    Reader r(data, bytes);
    Config c;
    unsigned full = 0, kind = kind_of(r);
    if (!rate_of(r, c.rate)) return false;
    c.channels = r.u(4);
    if (kind == 5 || kind == 29) {
        if (!rate_of(r, full)) return false;
        c.sbr = true, c.ps = kind == 29, c.full = rates[full], kind = kind_of(r);
    }
    if (kind != 2 || c.channels > 6) return false;
    if (r.u(1) || r.short_of) return false; // frameLengthFlag：一帧 960 格
    if (r.u(1)) r.u(14);                    // dependsOnCoreCoder；后面不够长的真 Windows 也收（input_core_coder）
    r.u(1);
    // 跟在后面、老的解码器看不见的那种写法。声道写在流里的，中间还隔着一段，不找了
    if (!c.sbr && c.channels && r.left() >= 16 && r.u(11) == 0x2b7 && kind_of(r) == 5 && r.u(1) && rate_of(r, full)) {
        c.sbr = true, c.full = rates[full];
        if (r.left() >= 12 && r.u(11) == 0x548) c.ps = r.u(1);
    }
    out = c;
    return true;
}

struct Header { // ADTS 的帧头
    unsigned rate = 0, channels = 0;
    size_t head = 0, size = 0; // 头多长；连头带声音多长
    unsigned blocks = 0;       // 一帧里有几块，多数是 1
    unsigned kind = 0;
};
constexpr size_t header_bytes = 7;
// 这儿是不是一帧的开头。data 至少有 header_bytes 个字节
inline bool parse(const uint8_t *data, Header &out)
{
    if (data[0] != 0xff || (data[1] & 0xf6) != 0xf0) return false; // 十二个 1，layer 是 0
    out.kind = (data[2] >> 6) + 1, out.rate = data[2] >> 2 & 15, out.channels = (data[2] & 1u) << 2 | data[3] >> 6;
    out.head = data[1] & 1 ? 7 : 9, out.size = (data[3] & 3u) << 11 | data[4] << 3 | data[5] >> 5, out.blocks = (data[6] & 3u) + 1;
    return out.rate < rate_count && out.size > out.head;
}
inline void write(uint8_t (&to)[header_bytes], unsigned rate, unsigned channels, size_t bytes) // bytes：声音那部分多长
{
    const size_t size = bytes + header_bytes;
    to[0] = 0xff, to[1] = 0xf1, to[2] = (uint8_t)(1 << 6 | rate << 2 | channels >> 2), to[3] = (uint8_t)((channels & 3) << 6 | size >> 11);
    to[4] = (uint8_t)(size >> 3), to[5] = (uint8_t)((size & 7) << 5 | 0x1f), to[6] = 0xfc;
}

// 一帧里头一个声道的窗形（window_shape：0 正弦，1 KBD）。看不出来的当正弦
inline unsigned shape(const uint8_t *data, size_t bytes)
{
    Reader r{ data, bytes };
    const unsigned id = r.u(3);
    if (id > 1) return 0;
    r.u(4);
    if (!id || !r.u(1)) r.u(8); // 一对声道合着用一个窗的，窗写在前头；不然先是 global_gain
    r.u(3);
    const unsigned found = r.u(1);
    return r.short_of ? 0 : found;
}

// 一帧里头一个声道也没有：开头除了填充（FIL）就是「完」（END）
inline bool empty(const uint8_t *data, size_t bytes)
{
    Reader r{ data, bytes };
    for (;;) {
        const unsigned id = r.u(3);
        if (r.short_of || id < 6) return false;
        if (id == 7) return true;
        const unsigned count = r.u(4); // 填了几个字节；15 的后面接着还有一个数
        r.skip(8 * (count == 15 ? 14 + r.u(8) : count));
    }
}

// 一帧没有声音的（14496-3 的 4.4.2）：每个声道一个长窗、一条频带都没有。接在别的帧后面，出来的就是前一帧剩下的半截
inline Writer silent(unsigned channels, unsigned shape)
{
    Writer w;
    const auto one = [&](unsigned form) { w.u(0, 8).u(0, 1).u(0, 2).u(form, 1).u(0, 6).u(0, 1).u(0, 3); }; // global_gain、ics_info、没有脉冲、TNS、增益控制
    const auto element = [&](unsigned id, unsigned tag) {
        w.u(id, 3).u(tag, 4);
        if (id == 1) w.u(0, 1), one(shape); // 一对声道，各写各的窗
        one(id == 3 ? 0 : shape); // 低音的总是正弦窗（rechoose_six_up_sound）
    };
    const char *const shapes[] = { "", "0", "1", "01", "010", "011", "0113" }; // 摆法 1～6 各有哪些：0 单个，1 一对，3 低音
    unsigned count[4] = {};
    for (const char *p = shapes[channels <= 6 ? channels : 0]; *p; p++) element((unsigned)(*p - '0'), count[*p - '0']++);
    w.u(7, 3);
    return w;
}
} // namespace aac
