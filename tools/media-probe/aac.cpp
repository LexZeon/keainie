// SPDX-License-Identifier: MIT
// 问系统自带的 AAC 解码器（媒体框架里的 CLSID_CMSAACDecMFT）怎么答：先在真 Windows 上跑出 answers/aac-windows-11.tsv，再拿自己写的对。
// 每行「MF/<名字>\t<答案>」。info_ 开头的每台机器不同，不比；_sound 结尾的是抽出来的声音，按差多少比（compare.py）。
// 小声音是 aac_streams.py 做的。编法见 ask.sh。aac.exe [--keep <文件夹>]：带了就把解出来的声音整段存下来。
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <mmreg.h>
#include <codecapi.h>
#include <strmif.h>
#include <wmcodecdsp.h>
#include <algorithm>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <map>
#include <string>
#include <vector>
#include "streams/aac.h"

typedef std::vector<BYTE> Bytes;

#ifdef _WIN64
#define SYM(name) #name
#else
#define SYM(name) "_" #name // 32 位的 C 名字前面有一杠
#endif
#define EMBED(name) \
    asm(".section .rdata\n.globl " SYM(aac_##name) "\n" SYM(aac_##name) ":\n.incbin \"streams/aac_" #name ".adts\"\n.globl " SYM(aac_##name##_end) "\n" SYM(aac_##name##_end) ":\n.byte 0\n.text\n"); \
    extern "C" const BYTE aac_##name[], aac_##name##_end[];
AACS(EMBED)

static const unsigned rates[] = { 96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350 };
// 一条流：整个的 ADTS，和一帧一帧去了头的
struct Stream {
    Bytes whole;
    std::vector<size_t> cut; // 每帧（带头的）从哪起，最后一个是末尾
    std::vector<Bytes> raw;
    unsigned index = 0, channels = 0; // 头里写的：采样率是第几个、声道的摆法
    unsigned rate() const { return rates[index]; }
    UINT count() const { return (UINT)raw.size(); }
};
static const Stream &stream(const char *name)
{
    static std::map<std::string, Stream> known;
    static const struct { const char *name; const BYTE *from, *to; } all[] = {
#define ONE(name) { #name, aac_##name, aac_##name##_end },
        AACS(ONE)
#undef ONE
    };
    Stream &s = known[name];
    if (!s.whole.empty()) return s;
    for (const auto &one : all)
        if (!strcmp(name, one.name)) s.whole.assign(one.from, one.to);
    if (s.whole.empty()) abort();
    const Bytes &d = s.whole;
    s.index = d[2] >> 2 & 15, s.channels = (d[2] & 1) << 2 | d[3] >> 6;
    for (size_t at = 0; at < d.size();) {
        const size_t size = (d[at + 3] & 3) << 11 | d[at + 4] << 3 | d[at + 5] >> 5, head = d[at + 1] & 1 ? 7 : 9;
        s.cut.push_back(at), s.raw.emplace_back(d.begin() + at + head, d.begin() + at + size), at += size;
    }
    s.cut.push_back(d.size());
    return s;
}

static void line(const std::string &name, const char *format, ...)
{
    va_list list;
    va_start(list, format);
    printf("MF/%s\t", name.c_str()), vprintf(format, list), printf("\n");
    va_end(list);
    fflush(stdout);
}
static std::string text(const char *format, ...)
{
    char out[1024];
    va_list list;
    va_start(list, format);
    vsnprintf(out, sizeof out, format, list);
    va_end(list);
    return out;
}

static const GUID raw_aac = { WAVE_FORMAT_RAW_AAC1, 0x0000, 0x0010, { 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71 } }; // MEDIASUBTYPE_RAW_AAC1
static const GUID loas_aac = { WAVE_FORMAT_MPEG_LOAS, 0x0000, 0x0010, { 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71 } };
static const GUID low_latency = { 0x9c27891a, 0xed7a, 0x40e1, { 0x88, 0xe8, 0xb2, 0x27, 0x27, 0xa0, 0x24, 0xee } };
static const IID IID_real_time = { 0x2347d60b, 0x3fb5, 0x480c, { 0x88, 0x03, 0x8d, 0xf3, 0xad, 0xcd, 0x3e, 0xf0 } }, IID_real_time_ex = { 0x03910848, 0xab16, 0x4611, { 0xb1, 0x00, 0x17, 0xb8, 0x8a, 0xe2, 0xf2, 0x48 } };
static const IID IID_quality = { 0xec15e2e9, 0xe36b, 0x4f7c, { 0x87, 0x58, 0x77, 0xd4, 0x52, 0xef, 0x4c, 0xe7 } };

// 认得的 GUID 打名字，别的打原样
static std::string guid(const GUID &g)
{
    static const struct { const GUID *id; const char *name; } known[] = {
#define G(x) { &x, #x },
        G(MF_MT_MAJOR_TYPE) G(MF_MT_SUBTYPE) G(MF_MT_SAMPLE_SIZE) G(MF_MT_FIXED_SIZE_SAMPLES) G(MF_MT_ALL_SAMPLES_INDEPENDENT) G(MF_MT_AUDIO_NUM_CHANNELS) G(MF_MT_AUDIO_SAMPLES_PER_SECOND)
        G(MF_MT_AUDIO_FLOAT_SAMPLES_PER_SECOND) G(MF_MT_AUDIO_AVG_BYTES_PER_SECOND) G(MF_MT_AUDIO_BLOCK_ALIGNMENT) G(MF_MT_AUDIO_BITS_PER_SAMPLE) G(MF_MT_AUDIO_VALID_BITS_PER_SAMPLE)
        G(MF_MT_AUDIO_SAMPLES_PER_BLOCK) G(MF_MT_AUDIO_CHANNEL_MASK) G(MF_MT_AUDIO_FOLDDOWN_MATRIX) G(MF_MT_AUDIO_PREFER_WAVEFORMATEX) G(MF_MT_AAC_PAYLOAD_TYPE) G(MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION)
        G(MF_MT_AVG_BITRATE) G(MF_MT_COMPRESSED) G(MF_MT_USER_DATA) G(MF_MT_AM_FORMAT_TYPE) G(MF_MT_WRAPPED_TYPE) G(MFMediaType_Video) G(MFMediaType_Audio) G(MFAudioFormat_PCM) G(MFAudioFormat_Float) G(MFAudioFormat_AAC)
        G(MFAudioFormat_ADTS) G(MFAudioFormat_MP3) G(raw_aac) G(loas_aac) G(MF_SA_D3D_AWARE) G(MF_SA_D3D11_AWARE) G(MFT_SUPPORT_DYNAMIC_FORMAT_CHANGE) G(low_latency)
        G(CODECAPI_AVDecAudioDualMono) G(CODECAPI_AVDecAudioDualMonoReproMode) G(CODECAPI_AVDecCommonMeanBitRate) G(CODECAPI_AVDecCommonInputFormat) G(CODECAPI_AVDecCommonOutputFormat)
        G(CODECAPI_AVAudioChannelCount) G(CODECAPI_AVAudioChannelConfig) G(CODECAPI_AVAudioSampleRate) G(CODECAPI_AVDecCommonMeanBitRateInterval)
        G(MFSampleExtension_CleanPoint) G(MFSampleExtension_Discontinuity)
#undef G
    };
    for (const auto &k : known)
        if (*k.id == g) return strncmp(k.name, "MF_MT_", 6) ? k.name : k.name + 6;
    return text("{%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x}", g.Data1, g.Data2, g.Data3, g.Data4[0], g.Data4[1], g.Data4[2], g.Data4[3], g.Data4[4], g.Data4[5], g.Data4[6], g.Data4[7]);
}
static std::string dump(IMFAttributes *attributes, bool named = false) // named：只要认得名字的
{
    if (!attributes) return "没有";
    std::vector<std::string> all;
    UINT32 count = 0;
    attributes->GetCount(&count);
    for (UINT32 i = 0; i < count; i++) {
        GUID key;
        PROPVARIANT value;
        PropVariantInit(&value);
        if (FAILED(attributes->GetItemByIndex(i, &key, &value))) continue;
        std::string said = guid(key) + "=";
        switch (value.vt) {
        case VT_UI4: said += text("%lu", value.ulVal); break;
        case VT_UI8: said += text("%llu", value.uhVal.QuadPart); break;
        case VT_R8: said += text("%g", value.dblVal); break;
        case VT_CLSID: said += guid(*value.puuid); break;
        case VT_LPWSTR: said += text("%ls", value.pwszVal); break;
        case VT_VECTOR | VT_UI1:
            for (ULONG k = 0; k < value.caub.cElems && k < 64; k++) said += text("%02x", value.caub.pElems[k]);
            break;
        default: said += text("(类型 %u)", value.vt);
        }
        if (!named || said[0] != '{') all.push_back(said);
        PropVariantClear(&value);
    }
    std::sort(all.begin(), all.end());
    std::string out;
    for (const std::string &one : all) out += (out.empty() ? "" : " ") + one;
    return out;
}
template <class T> static std::string dropped(HRESULT hr, T *p) // 打出来就放掉
{
    std::string out = text("%08lx", hr);
    if (p) out += " " + dump(p), p->Release();
    return out;
}

struct Decoder {
    IMFTransform *it = NULL;
    HRESULT made;
    Decoder() { made = CoCreateInstance(CLSID_CMSAACDecMFT, NULL, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&it)); }
    ~Decoder() { if (it) it->Release(); }
    IMFTransform *operator->() { return it; }
};

// AudioSpecificConfig（ISO/IEC 14496-3 的 1.6.2.1）：一位一位拼
struct Bits {
    Bytes out;
    unsigned n = 0;
    Bits &u(unsigned value, unsigned bits)
    {
        while (bits--) {
            if (n % 8 == 0) out.push_back(0);
            if (value >> bits & 1) out.back() |= (BYTE)(0x80 >> n % 8);
            n++;
        }
        return *this;
    }
};
static Bytes config(unsigned kind, unsigned index, unsigned channels, unsigned ga = 0) { return Bits().u(kind, 5).u(index, 4).u(channels, 4).u(ga, 3).out; }
// 明写着有 SBR、PS 的两种写法：跟在后面的（向后兼容），和摆在前面的（一层套一层）
static Bytes config_tail(unsigned index, unsigned channels, unsigned full, bool parametric)
{
    Bits b;
    b.u(2, 5).u(index, 4).u(channels, 4).u(0, 3).u(0x2b7, 11).u(5, 5).u(1, 1).u(full, 4);
    if (parametric) b.u(0x548, 11).u(1, 1);
    return b.out;
}
// 明写着没有 SBR 的（ffmpeg 编 AAC-LC 就这么写）
static Bytes config_without(unsigned index, unsigned channels) { return Bits().u(2, 5).u(index, 4).u(channels, 4).u(0, 3).u(0x2b7, 11).u(5, 5).u(0, 1).out; }
static Bytes config_head(unsigned kind, unsigned index, unsigned channels, unsigned full) { return Bits().u(kind, 5).u(index, 4).u(channels, 4).u(full, 4).u(2, 5).u(0, 3).out; }

struct In { // 输入类型里写什么；-1 是不写
    const GUID *sub = &MFAudioFormat_AAC;
    int rate = -1, channels = -1, bits = -1, payload = -1, level = -1, mask = -1, block = -1, average = -1;
    bool info = true, data = true; // 前面那 12 个字节、AudioSpecificConfig 要不要
    Bytes config;
    int said_payload = -1; // USER_DATA 里写的装法；-1 是和 payload 一样
};
static In in_of(const Stream &s)
{
    In in;
    in.rate = (int)s.rate(), in.channels = s.channels == 7 ? 8 : (int)s.channels, in.config = config(2, s.index, s.channels);
    return in;
}
static IMFMediaType *type_of(const In &in, const GUID &major = MFMediaType_Audio)
{
    IMFMediaType *type = NULL;
    MFCreateMediaType(&type);
    type->SetGUID(MF_MT_MAJOR_TYPE, major), type->SetGUID(MF_MT_SUBTYPE, *in.sub);
    const struct { const GUID *key; int value; } numbers[] = { { &MF_MT_AUDIO_SAMPLES_PER_SECOND, in.rate }, { &MF_MT_AUDIO_NUM_CHANNELS, in.channels }, { &MF_MT_AUDIO_BITS_PER_SAMPLE, in.bits }, { &MF_MT_AAC_PAYLOAD_TYPE, in.payload },
        { &MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, in.level }, { &MF_MT_AUDIO_CHANNEL_MASK, in.mask }, { &MF_MT_AUDIO_BLOCK_ALIGNMENT, in.block }, { &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, in.average } };
    for (const auto &n : numbers)
        if (n.value != -1) type->SetUINT32(*n.key, (UINT32)n.value);
    Bytes blob;
    if (in.info && *in.sub != raw_aac) {
        const int payload = in.said_payload != -1 ? in.said_payload : in.payload == -1 ? 0 : in.payload;
        blob.resize(12), blob[0] = (BYTE)payload, blob[2] = (BYTE)(in.level == -1 ? 0xfe : in.level);
    }
    if (in.data) blob.insert(blob.end(), in.config.begin(), in.config.end());
    if (!blob.empty()) type->SetBlob(MF_MT_USER_DATA, blob.data(), (UINT32)blob.size());
    return type;
}
struct Out {
    const GUID *sub = &MFAudioFormat_PCM;
    int rate = 44100, channels = 2, bits = 16, block = 4, average = 176400, mask = -1, plain = -1, whole = -1; // plain：要不带扩展的 WAVEFORMATEX；whole：每份都能单独用
};
static IMFMediaType *type_of(const Out &out, const GUID &major = MFMediaType_Audio)
{
    IMFMediaType *type = NULL;
    MFCreateMediaType(&type);
    type->SetGUID(MF_MT_MAJOR_TYPE, major), type->SetGUID(MF_MT_SUBTYPE, *out.sub);
    const struct { const GUID *key; int value; } numbers[] = { { &MF_MT_AUDIO_SAMPLES_PER_SECOND, out.rate }, { &MF_MT_AUDIO_NUM_CHANNELS, out.channels }, { &MF_MT_AUDIO_BITS_PER_SAMPLE, out.bits }, { &MF_MT_AUDIO_BLOCK_ALIGNMENT, out.block },
        { &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, out.average }, { &MF_MT_AUDIO_CHANNEL_MASK, out.mask }, { &MF_MT_AUDIO_PREFER_WAVEFORMATEX, out.plain }, { &MF_MT_ALL_SAMPLES_INDEPENDENT, out.whole } };
    for (const auto &n : numbers)
        if (n.value != -1) type->SetUINT32(*n.key, (UINT32)n.value);
    return type;
}
static IMFMediaBuffer *buffer_of(const void *data, DWORD bytes)
{
    IMFMediaBuffer *buffer = NULL;
    BYTE *into = NULL;
    MFCreateMemoryBuffer(bytes ? bytes : 1, &buffer);
    if (data && bytes) buffer->Lock(&into, NULL, NULL), memcpy(into, data, bytes), buffer->Unlock(), buffer->SetCurrentLength(bytes);
    return buffer;
}
static const LONGLONG NONE = INT64_MIN; // 不说什么时候
static IMFSample *sample_of(const void *data, DWORD bytes, LONGLONG time = NONE, LONGLONG lasts = NONE)
{
    IMFSample *sample = NULL;
    IMFMediaBuffer *buffer = buffer_of(data, bytes);
    MFCreateSample(&sample), sample->AddBuffer(buffer), buffer->Release();
    if (time != NONE) sample->SetSampleTime(time);
    if (lasts != NONE) sample->SetSampleDuration(lasts);
    return sample;
}
static std::string output_info(Decoder &d)
{
    MFT_OUTPUT_STREAM_INFO info = {};
    const HRESULT hr = d->GetOutputStreamInfo(0, &info);
    return text("%08lx flags=%lx size=%lu align=%lu", hr, info.dwFlags, info.cbSize, info.cbAlignment);
}
static std::string input_info(Decoder &d)
{
    MFT_INPUT_STREAM_INFO info = {};
    const HRESULT hr = d->GetInputStreamInfo(0, &info);
    return text("%08lx latency=%lld flags=%lx size=%lu ahead=%lu align=%lu", hr, info.hnsMaxLatency, info.dwFlags, info.cbSize, info.cbMaxLookahead, info.cbAlignment);
}
// 肯出哪几种：每种只写要紧的几样
static std::string outputs(Decoder &d)
{
    std::string all;
    for (DWORD i = 0; i < 12; i++) {
        IMFMediaType *type = NULL;
        const HRESULT hr = d->GetOutputAvailableType(0, i, &type);
        if (FAILED(hr)) return all + text("%s%08lx", i ? " " : "", hr);
        GUID sub = {};
        type->GetGUID(MF_MT_SUBTYPE, &sub);
        all += text("%s%s/%u/%u/%u/%x", i ? " " : "", guid(sub).c_str() + 14, MFGetAttributeUINT32(type, MF_MT_AUDIO_SAMPLES_PER_SECOND, 0), MFGetAttributeUINT32(type, MF_MT_AUDIO_NUM_CHANNELS, 0), MFGetAttributeUINT32(type, MF_MT_AUDIO_BITS_PER_SAMPLE, 0),
                    MFGetAttributeUINT32(type, MF_MT_AUDIO_CHANNEL_MASK, 0));
        type->Release();
    }
    return all;
}

// 什么都没设的时候各样问一遍
static void fresh()
{
    Decoder d;
    line("make", "%08lx", d.made);
    if (!d.it) return;
    IMFAttributes *attributes = NULL;
    HRESULT hr = d->GetAttributes(&attributes);
    line("attributes", "%08lx %s", hr, dump(attributes, true).c_str());
    line("info_attributes", "%s", dump(attributes).c_str());
    if (attributes) attributes->Release();
    for (int out = 0; out < 2; out++) {
        attributes = NULL;
        hr = out ? d->GetOutputStreamAttributes(0, &attributes) : d->GetInputStreamAttributes(0, &attributes);
        line(out ? "attributes_out" : "attributes_in", "%s", dropped(hr, attributes).c_str());
    }
    DWORD a = 9, b = 9, c = 9, e = 9, in[2] = { 9, 9 }, out[2] = { 9, 9 };
    hr = d->GetStreamLimits(&a, &b, &c, &e);
    line("limits", "%08lx %lu %lu %lu %lu", hr, a, b, c, e);
    hr = d->GetStreamCount(&a, &b);
    line("count", "%08lx %lu %lu", hr, a, b);
    line("ids", "%08lx", d->GetStreamIDs(1, in, 1, out));
    line("add_remove", "%08lx %08lx", d->AddInputStreams(1, in), d->DeleteInputStream(0));
    line("bounds_event", "%08lx %08lx", d->SetOutputBounds(0, 1), d->ProcessEvent(0, NULL));
    line("fresh_info", "%s | %s", input_info(d).c_str(), output_info(d).c_str());
    for (DWORD i = 0; i < 12; i++) {
        IMFMediaType *type = NULL;
        hr = d->GetInputAvailableType(0, i, &type);
        line(text("input_type_%lu", i), "%s", dropped(hr, type).c_str());
        if (FAILED(hr)) break;
    }
    IMFMediaType *type = NULL;
    line("fresh_current", "%08lx %08lx", d->GetInputCurrentType(0, &type), d->GetOutputCurrentType(0, &type));
    line("fresh_outputs", "%s", outputs(d).c_str());
    type = type_of(Out());
    line("fresh_set_output", "%08lx %08lx", d->SetOutputType(0, type, MFT_SET_TYPE_TEST_ONLY), d->SetOutputType(0, type, 0)), type->Release();
    const Stream &mono = stream("mono");
    IMFSample *sample = sample_of(mono.raw[0].data(), (DWORD)mono.raw[0].size(), 0, 1);
    line("fresh_input", "%08lx", d->ProcessInput(0, sample, 0)), sample->Release();
    MFT_OUTPUT_DATA_BUFFER into = {};
    DWORD status = 0, ready = 9, more = 9;
    into.pSample = sample_of(NULL, 16384);
    line("fresh_output", "%08lx", d->ProcessOutput(0, 1, &into, &status)), into.pSample->Release();
    HRESULT said[2] = { d->GetInputStatus(0, &ready), d->GetOutputStatus(&more) };
    line("fresh_status", "%08lx %lx %08lx %lx", said[0], ready, said[1], more);
    line("wrong_stream", "%08lx %08lx %08lx %08lx", d->GetInputAvailableType(1, 0, &type), d->GetOutputAvailableType(1, 0, &type), d->GetInputStatus(1, &ready), d->GetInputCurrentType(1, &type));
    MFT_INPUT_STREAM_INFO info = {};
    MFT_OUTPUT_STREAM_INFO info_out = {};
    line("wrong_stream_info", "%08lx %08lx", d->GetInputStreamInfo(1, &info), d->GetOutputStreamInfo(1, &info_out));
    static const struct { const char *name; const IID *iid; } faces[] = { { "ICodecAPI", &IID_ICodecAPI }, { "IMFGetService", &IID_IMFGetService }, { "IMFRealTimeClient", &IID_real_time }, { "IMFRealTimeClientEx", &IID_real_time_ex },
        { "IMFQualityAdvise", &IID_quality }, { "IPropertyStore", &IID_IPropertyStore }, { "IMFAttributes", &IID_IMFAttributes }, { "IMFShutdown", &IID_IMFShutdown }, { "IPersistStream", &IID_IPersistStream }, { "IMarshal", &IID_IMarshal } };
    std::string all;
    for (const auto &f : faces) {
        IUnknown *got = NULL;
        all += text("%s%s=%08lx", all.empty() ? "" : " ", f.name, d->QueryInterface(*f.iid, (void **)&got));
        if (got) got->Release();
    }
    line("faces", "%s", all.c_str());
}

// 什么都没设就发消息。每样单独一个进程
static const struct { const char *name; MFT_MESSAGE_TYPE what; } messages[] = {
    { "flush", MFT_MESSAGE_COMMAND_FLUSH }, { "drain", MFT_MESSAGE_COMMAND_DRAIN }, { "manager", MFT_MESSAGE_SET_D3D_MANAGER }, { "begin", MFT_MESSAGE_NOTIFY_BEGIN_STREAMING },
    { "end", MFT_MESSAGE_NOTIFY_END_STREAMING }, { "start", MFT_MESSAGE_NOTIFY_START_OF_STREAM }, { "finish", MFT_MESSAGE_NOTIFY_END_OF_STREAM }, { "marker", MFT_MESSAGE_COMMAND_MARKER }, { "unknown", (MFT_MESSAGE_TYPE)0x7777 },
};
static void message(const std::string &name)
{
    for (const auto &m : messages)
        if (name == m.name) {
            Decoder d;
            line("fresh_" + name, "%08lx", d->ProcessMessage(m.what, 0));
        }
}

// 开关（ICodecAPI）、登记的样子
static void codec()
{
    {
        MFT_REGISTER_TYPE_INFO *in = NULL, *out = NULL;
        UINT32 ins = 0, outs = 0;
        WCHAR *name = NULL;
        IMFAttributes *attributes = NULL;
        const HRESULT hr = MFTGetInfo(CLSID_CMSAACDecMFT, &name, &in, &ins, &out, &outs, &attributes);
        std::string all;
        for (UINT32 i = 0; i < ins; i++) all += " " + guid(in[i].guidSubtype);
        all += " →";
        for (UINT32 i = 0; i < outs; i++) all += " " + guid(out[i].guidSubtype);
        line("registered", "%08lx %ls%s", hr, name ? name : L"", all.c_str());
        line("info_registered", "%s", dump(attributes).c_str());
        if (attributes) attributes->Release();
    }
    for (const GUID *sub : { &MFAudioFormat_AAC, &MFAudioFormat_ADTS, &raw_aac, &loas_aac }) {
        MFT_REGISTER_TYPE_INFO in = { MFMediaType_Audio, *sub };
        IMFActivate **all = NULL;
        UINT32 count = 0;
        const HRESULT hr = MFTEnumEx(MFT_CATEGORY_AUDIO_DECODER, MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER, &in, NULL, &all, &count);
        line("listed_" + guid(*sub), "%08lx %u", hr, count);
        line("info_listed_" + guid(*sub), "%s", count ? dump(all[0]).c_str() : "");
        for (UINT32 i = 0; i < count; i++) all[i]->Release();
        CoTaskMemFree(all);
    }
    Decoder d;
    ICodecAPI *api = NULL;
    if (!d.it || FAILED(d->QueryInterface(IID_ICodecAPI, (void **)&api))) return line("codec", "没有");
    static const struct { const char *name; const GUID *id; } keys[] = { { "low", &low_latency }, { "dual", &CODECAPI_AVDecAudioDualMono }, { "dual_mode", &CODECAPI_AVDecAudioDualMonoReproMode }, { "bit_rate", &CODECAPI_AVDecCommonMeanBitRate },
        { "in_format", &CODECAPI_AVDecCommonInputFormat }, { "out_format", &CODECAPI_AVDecCommonOutputFormat }, { "channels", &CODECAPI_AVAudioChannelCount }, { "rate", &CODECAPI_AVAudioSampleRate }, { "other", &MF_MT_SUBTYPE } };
    for (const auto &k : keys) {
        VARIANT value, set;
        VariantInit(&value), VariantInit(&set);
        const HRESULT known = api->IsSupported(k.id), change = api->IsModifiable(k.id), got = api->GetValue(k.id, &value);
        const std::string was = text("%08lx %08lx %08lx vt=%u %lu", known, change, got, value.vt, value.vt == VT_BSTR ? 0 : value.vt == VT_BOOL ? (ULONG)value.boolVal : value.ulVal);
        set.vt = value.vt == VT_EMPTY || value.vt == VT_BSTR ? (VARTYPE)VT_UI4 : value.vt, set.ulVal = 2;
        const HRESULT wrote = api->SetValue(k.id, &set);
        VariantClear(&value), api->GetValue(k.id, &value);
        line(text("codec_%s", k.name), "%s | %08lx vt=%u %lu", was.c_str(), wrote, value.vt, value.vt == VT_BSTR ? 0 : value.vt == VT_BOOL ? (ULONG)value.boolVal : value.ulVal);
    }
    api->Release();
}

// 设输入类型：给多少说多少
static void input_types()
{
    struct Try { std::string name; In in; };
    std::vector<Try> tries;
    const auto add = [&](const std::string &name, const std::function<void(In &)> &change, const char *of = "stereo") {
        Try t = { name, in_of(stream(of)) };
        change(t.in), tries.push_back(t);
    };
    add("plain", [](In &) {});
    add("full", [](In &i) { i.bits = 16, i.payload = 0, i.level = 0x29, i.mask = 3, i.block = 1, i.average = 16000; });
    add("no_rate", [](In &i) { i.rate = -1; });
    add("no_channels", [](In &i) { i.channels = -1; });
    add("no_data", [](In &i) { i.info = i.data = false; });
    add("no_config", [](In &i) { i.data = false; });
    add("no_info", [](In &i) { i.info = false; });
    add("short_config", [](In &i) { i.config.resize(1); });
    add("long_config", [](In &i) { i.config.resize(40); });
    add("other_rate", [](In &i) { i.rate = 48000; });
    add("other_channels", [](In &i) { i.channels = 1; });
    add("more_channels", [](In &i) { i.channels = 6; });
    add("other_payload", [](In &i) { i.payload = 0, i.said_payload = 1; });
    for (int bits : { 8, 16, 24, 32 }) add(text("bits_%d", bits), [&](In &i) { i.bits = bits; });
    add("mask_odd", [](In &i) { i.mask = 0x30; });
    add("mask_many", [](In &i) { i.mask = 0x3f; });
    add("block_4", [](In &i) { i.block = 4; });
    add("level_2", [](In &i) { i.level = 2; });
    add("level_ff", [](In &i) { i.level = 0xff; });
    for (int payload = 1; payload < 5; payload++) add(text("payload_%d", payload), [&](In &i) { i.payload = payload; });
    add("payload_1_no_data", [](In &i) { i.payload = 1, i.info = i.data = false; });
    add("payload_1_no_config", [](In &i) { i.payload = 1, i.data = false; });
    add("payload_3_no_config", [](In &i) { i.payload = 3, i.data = false; });
    for (unsigned kind : { 0, 1, 3, 4, 5, 17, 23, 29, 42 }) add(text("kind_%u", kind), [&](In &i) { i.config = config(kind, 4, 2); });
    add("frame_960", [](In &i) { i.config = config(2, 4, 2, 4); });
    add("core_coder", [](In &i) { i.config = config(2, 4, 2, 2); });
    add("rate_index_13", [](In &i) { i.config = config(2, 13, 2); });
    add("rate_written", [](In &i) { i.config = Bits().u(2, 5).u(15, 4).u(44100, 24).u(2, 4).u(0, 3).out; });
    add("rate_written_odd", [](In &i) { i.config = Bits().u(2, 5).u(15, 4).u(44000, 24).u(2, 4).u(0, 3).out, i.rate = 44000; });
    add("channels_in_stream", [](In &i) { i.config = config(2, 4, 0); });
    add("channels_7", [](In &i) { i.config = config(2, 4, 7), i.channels = 8; });
    add("channels_9", [](In &i) { i.config = config(2, 4, 9), i.channels = 9; });
    add("tail_sbr", [](In &i) { i.config = config_tail(7, 2, 4, false), i.rate = 22050; });
    add("tail_sbr_full", [](In &i) { i.config = config_tail(7, 2, 4, false), i.rate = 44100; });
    add("tail_ps", [](In &i) { i.config = config_tail(7, 1, 4, true), i.rate = 22050, i.channels = 1; });
    add("tail_ps_full", [](In &i) { i.config = config_tail(7, 1, 4, true), i.rate = 44100, i.channels = 2; });
    add("head_sbr", [](In &i) { i.config = config_head(5, 7, 2, 4), i.rate = 22050; });
    add("head_sbr_full", [](In &i) { i.config = config_head(5, 7, 2, 4), i.rate = 44100; });
    add("head_ps", [](In &i) { i.config = config_head(29, 7, 1, 4), i.rate = 22050, i.channels = 1; });
    add("tail_sbr_48", [](In &i) { i.config = config_tail(3, 2, 3, false), i.rate = 48000; }); // SBR 可是采样率不加倍
    add("tail_sbr_96", [](In &i) { i.config = config_tail(3, 2, 0, false), i.rate = 48000; }); // 加倍就到 96 千赫了
    add("tail_none", [](In &i) { i.config = config_without(4, 2); });
    add("tail_none_half", [](In &i) { i.config = config_without(7, 2), i.rate = 22050; });
    add("tail_none_half_mono", [](In &i) { i.config = config_without(7, 1), i.rate = 22050, i.channels = 1; });
    add("tail_sbr_mono", [](In &i) { i.config = config_tail(7, 1, 4, false), i.rate = 22050, i.channels = 1; });
    add("tail_sbr_mono_two", [](In &i) { i.config = config_tail(7, 1, 4, false), i.rate = 44100, i.channels = 2; });
    add("tail_sbr_mono_unsaid", [](In &i) { i.config = config_tail(7, 1, 4, false), i.rate = i.channels = -1; });
    add("half_mono_two", [](In &i) { i.config = config(2, 7, 1), i.rate = 22050, i.channels = 2; });
    add("half_mono_unsaid", [](In &i) { i.config = config(2, 7, 1), i.rate = i.channels = -1; });
    add("half_said_full", [](In &i) { i.config = config(2, 7, 2), i.rate = 44100; });
    add("half_no_config", [](In &i) { i.data = false, i.rate = 22050; });
    add("half_mono_no_config", [](In &i) { i.data = false, i.rate = 22050, i.channels = 1; });
    add("channels_config_1", [](In &i) { i.config = config(2, 4, 1); });
    add("channels_config_1_unsaid", [](In &i) { i.config = config(2, 4, 1), i.channels = -1; });
    add("channels_in_stream_unsaid", [](In &i) { i.config = config(2, 4, 0), i.channels = -1; });
    for (int channels : { 0, 7, 8, 9 }) add(text("said_%d", channels), [&](In &i) { i.channels = channels; });
    add("adts_half", [](In &i) { i.sub = &MFAudioFormat_ADTS, i.rate = 22050, i.info = i.data = false; });
    add("adts_half_mono", [](In &i) { i.sub = &MFAudioFormat_ADTS, i.rate = 24000, i.channels = 1, i.info = i.data = false; });
    add("adts_said_8", [](In &i) { i.sub = &MFAudioFormat_ADTS, i.channels = 8, i.info = i.data = false; });
    add("adts_mask_odd", [](In &i) { i.sub = &MFAudioFormat_ADTS, i.mask = 0x30, i.info = i.data = false; });
    add("adts_rate_odd", [](In &i) { i.sub = &MFAudioFormat_ADTS, i.rate = 44000, i.info = i.data = false; });
    add("rate_odd_no_config", [](In &i) { i.rate = 44000, i.data = false; });
    add("implicit_half", [](In &i) { i.config = config(2, 7, 2), i.rate = 22050; });
    const auto raw = [](In &i) { i.sub = &raw_aac; };
    add("raw", raw);
    add("raw_no_config", [&](In &i) { raw(i), i.data = false; });
    add("raw_half", [&](In &i) { raw(i), i.config = config(2, 7, 2); });
    add("raw_tail_sbr", [&](In &i) { raw(i), i.config = config_tail(7, 2, 4, false); });
    add("raw_ps", [&](In &i) { raw(i), i.config = config_tail(7, 1, 4, true); });
    const auto adts = [](In &i) { i.sub = &MFAudioFormat_ADTS; };
    add("adts", adts);
    add("adts_no_data", [&](In &i) { adts(i), i.info = i.data = false; });
    add("adts_bare", [&](In &i) { adts(i), i.info = i.data = false, i.rate = i.channels = -1; });
    add("bare", [&](In &i) { i.info = i.data = false, i.rate = i.channels = -1; });
    add("loas", [](In &i) { i.sub = &loas_aac; });
    add("mp3", [](In &i) { i.sub = &MFAudioFormat_MP3; });
    add("pcm", [](In &i) { i.sub = &MFAudioFormat_PCM; });
    for (const char *of : { "mono", "three", "four", "five", "six", "eight", "r7350", "r8000", "r11025", "r12000", "r16000", "r22050", "r24000", "r32000", "r48000", "r64000", "r88200", "r96000", "he", "he_mono", "he2", "he_six" })
        add(text("of_%s", of), [](In &) {}, of);
    for (const char *of : { "three", "four", "five", "six" }) // 说有几个声道、怎么摆的
        for (int mask : { 0x3f, 0x60f, 0x37, 0x607, 0x107, 0x33, 0x603, 0x7, 0x103 }) {
            In in = in_of(stream(of));
            if (__builtin_popcount(mask) == in.channels) add(text("mask_%s_%x", of, mask), [&](In &i) { i.mask = mask; }, of);
        }
    for (const Try &t : tries) {
        Decoder d;
        IMFMediaType *type = type_of(t.in);
        const HRESULT tested = d->SetInputType(0, type, MFT_SET_TYPE_TEST_ONLY), hr = d->SetInputType(0, type, 0);
        line("input_" + t.name, "%08lx %08lx %s", tested, hr, outputs(d).c_str());
        type->Release(), type = NULL;
        if (SUCCEEDED(hr) && SUCCEEDED(d->GetOutputAvailableType(0, 0, &type))) line("input_" + t.name + "_first", "%s", dropped(S_OK, type).c_str()), line("input_" + t.name + "_info", "%s | %s", input_info(d).c_str(), output_info(d).c_str());
        type = NULL;
        if (SUCCEEDED(hr) && SUCCEEDED(d->GetInputCurrentType(0, &type)) && type) line("input_" + t.name + "_current", "%s", dropped(S_OK, type).c_str());
    }
    {
        Decoder d;
        IMFMediaType *type = type_of(in_of(stream("stereo")), MFMediaType_Video), *good = type_of(in_of(stream("stereo"))), *empty = NULL;
        MFCreateMediaType(&empty);
        line("input_odd", "视频%08lx 空的%08lx 没给%08lx 只试%08lx 别的流%08lx 不认得的标志%08lx", d->SetInputType(0, type, 0), d->SetInputType(0, empty, 0), d->SetInputType(0, NULL, 0), d->SetInputType(0, NULL, MFT_SET_TYPE_TEST_ONLY),
             d->SetInputType(1, good, 0), d->SetInputType(0, good, 0x10));
        empty->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Audio);
        line("input_no_subtype", "%08lx", d->SetInputType(0, empty, 0));
        // 设好再清、清了再看
        const HRESULT set = d->SetInputType(0, good, 0), clear = d->SetInputType(0, NULL, 0);
        IMFMediaType *now = NULL;
        line("input_cleared", "%08lx %08lx %s | %s", set, clear, dropped(d->GetInputCurrentType(0, &now), (IMFMediaType *)NULL).c_str(), outputs(d).c_str());
        if (now) now->Release();
        // 设了一个好的，再设一个坏的：好的还在不在
        In bad = in_of(stream("stereo"));
        bad.config = config(1, 4, 2);
        IMFMediaType *wrong = type_of(bad);
        const HRESULT again = d->SetInputType(0, good, 0), refused = d->SetInputType(0, wrong, 0);
        line("input_bad_after_good", "%08lx %08lx %s", again, refused, outputs(d).c_str());
        type->Release(), good->Release(), empty->Release(), wrong->Release();
    }
}

static void output_types()
{
    for (const char *of : { "mono", "stereo", "three", "four", "five", "six" }) {
        Decoder d;
        IMFMediaType *type = type_of(in_of(stream(of)));
        d->SetInputType(0, type, 0), type->Release();
        for (DWORD i = 0; i < 12; i++) {
            type = NULL;
            if (FAILED(d->GetOutputAvailableType(0, i, &type))) break;
            const HRESULT hr = d->SetOutputType(0, type, 0);
            line(text("output_%s_%lu", of, i), "%08lx %s | %s", hr, output_info(d).c_str(), dump(type).c_str()), type->Release();
        }
    }
    struct Try { std::string name; Out out; const char *of; };
    std::vector<Try> tries;
    const auto add = [&](const std::string &name, const std::function<void(Out &)> &change, const char *of = "stereo") {
        Try t = { name, Out(), of };
        change(t.out), tries.push_back(t);
    };
    const auto real = [](Out &o) { o.sub = &MFAudioFormat_Float, o.bits = 32, o.block = 8, o.average = 352800; };
    const auto shaped = [](Out &o, int rate, int channels, bool floating) { o.rate = rate, o.channels = channels, o.sub = floating ? &MFAudioFormat_Float : &MFAudioFormat_PCM, o.bits = floating ? 32 : 16, o.block = channels * o.bits / 8, o.average = rate * o.block; };
    add("pcm", [](Out &) {});
    add("float", real);
    add("pcm_bare", [](Out &o) { o.rate = o.channels = o.bits = o.block = o.average = -1; });
    add("float_bare", [&](Out &o) { real(o), o.rate = o.channels = o.bits = o.block = o.average = -1; });
    add("float_bits_only", [&](Out &o) { real(o), o.rate = o.channels = o.block = o.average = -1; });
    add("no_bits", [](Out &o) { o.bits = -1; });
    add("no_rate", [](Out &o) { o.rate = -1; });
    add("no_channels", [](Out &o) { o.channels = -1; });
    add("no_block", [](Out &o) { o.block = -1; });
    add("no_average", [](Out &o) { o.average = -1; });
    for (int bits : { 8, 24, 32 }) add(text("pcm_%d", bits), [&](Out &o) { o.bits = bits, o.block = bits / 4, o.average = o.block * 44100; });
    add("float_16", [&](Out &o) { real(o), o.bits = 16, o.block = 4, o.average = 176400; });
    add("float_64", [&](Out &o) { real(o), o.bits = 64, o.block = 16, o.average = 705600; });
    add("wrong_block", [](Out &o) { o.block = 6; });
    add("wrong_average", [](Out &o) { o.average = 1; });
    add("wrong_rate", [](Out &o) { o.rate = 48000, o.average = 192000; });
    add("one_from_two", [&](Out &o) { shaped(o, 44100, 1, false); });
    add("two_from_one", [&](Out &o) { shaped(o, 44100, 2, false); }, "mono");
    add("six_from_two", [&](Out &o) { shaped(o, 44100, 6, false); });
    add("one_from_six", [&](Out &o) { shaped(o, 48000, 1, false); }, "six");
    add("four_from_six", [&](Out &o) { shaped(o, 48000, 4, false); }, "six");
    add("two_from_six", [&](Out &o) { shaped(o, 48000, 2, true); }, "six");
    add("two_from_three", [&](Out &o) { shaped(o, 48000, 2, true); }, "three");
    add("six_masked", [&](Out &o) { shaped(o, 48000, 6, true), o.mask = 0x3f; }, "six");
    add("six_other_mask", [&](Out &o) { shaped(o, 48000, 6, true), o.mask = 0x60f; }, "six");
    add("mask_odd", [](Out &o) { o.mask = 0x30; });
    add("he_core_rate", [&](Out &o) { shaped(o, 22050, 2, false); }, "he");
    add("he_full_rate", [&](Out &o) { shaped(o, 44100, 2, false); }, "he");
    add("he2_mono", [&](Out &o) { shaped(o, 22050, 1, false); }, "he2");
    add("he2_mono_full", [&](Out &o) { shaped(o, 44100, 1, false); }, "he2");
    // 32 位浮点的两声道：上面那样写不收，它自己列出来的收，差在哪
    for (const bool floating : { false, true })
        for (const char *of : { "mono", "stereo", "three", "six" })
            for (int channels : { 1, 2, 6 })
                for (int way = 0; way < 6; way++) {
                    if (channels > 2 ? strcmp(of, "six") : (channels == 1) != !strcmp(of, "mono")) continue;
                    static const char *const ways[] = { "none", "plain", "not_plain", "whole", "mask", "mask_plain" };
                    add(text("%s_%d_from_%s_%s", floating ? "float" : "pcm", channels, of, ways[way]), [&](Out &o) {
                        shaped(o, !strcmp(of, "mono") || !strcmp(of, "stereo") ? 44100 : 48000, channels, floating);
                        if (way == 1 || way == 2 || way == 5) o.plain = way != 2;
                        if (way == 3) o.whole = 1;
                        if (way >= 4) o.mask = channels == 1 ? 4 : channels == 2 ? 3 : 0x3f;
                    }, of);
                }
    add("aac", [](Out &o) { o.sub = &MFAudioFormat_AAC; });
    add("mp3", [](Out &o) { o.sub = &MFAudioFormat_MP3; });
    for (const Try &t : tries) {
        Decoder d;
        IMFMediaType *type = type_of(in_of(stream(t.of)));
        d->SetInputType(0, type, 0), type->Release(), type = type_of(t.out);
        const HRESULT tested = d->SetOutputType(0, type, MFT_SET_TYPE_TEST_ONLY), hr = d->SetOutputType(0, type, 0);
        type->Release(), type = NULL;
        const HRESULT got = d->GetOutputCurrentType(0, &type);
        line("output_" + t.name, "%08lx %08lx %s | %s", tested, hr, dropped(got, type).c_str(), output_info(d).c_str());
    }
    Decoder d;
    IMFMediaType *in = type_of(in_of(stream("stereo"))), *good = type_of(Out()), *video = type_of(Out(), MFMediaType_Video), *empty = NULL;
    MFCreateMediaType(&empty), d->SetInputType(0, in, 0);
    line("output_odd", "视频%08lx 空的%08lx 没给%08lx 只试%08lx 别的流%08lx 不认得的标志%08lx", d->SetOutputType(0, video, 0), d->SetOutputType(0, empty, 0), d->SetOutputType(0, NULL, 0), d->SetOutputType(0, NULL, MFT_SET_TYPE_TEST_ONLY),
         d->SetOutputType(1, good, 0), d->SetOutputType(0, good, 0x10));
    const HRESULT set = d->SetOutputType(0, good, 0), clear = d->SetOutputType(0, NULL, 0);
    IMFMediaType *now = NULL;
    line("output_cleared", "%08lx %08lx %08lx", set, clear, d->GetOutputCurrentType(0, &now));
    if (now) now->Release(), now = NULL;
    // 输出设好了，输入再设一遍：输出还在不在
    d->SetOutputType(0, good, 0);
    const HRESULT same = d->SetInputType(0, in, 0), left = d->GetOutputCurrentType(0, &now);
    if (now) now->Release(), now = NULL;
    IMFMediaType *mono = type_of(in_of(stream("mono")));
    const HRESULT other = d->SetInputType(0, mono, 0), left_too = d->GetOutputCurrentType(0, &now);
    if (now) now->Release();
    line("output_after_input", "一样的%08lx %08lx 换了的%08lx %08lx", same, left, other, left_too);
    mono->Release(), in->Release(), good->Release(), video->Release(), empty->Release();
}

static std::string keep; // 解出来的声音整段存到哪
// 一段一段给、一段一段取；said 记次序，heard 攒声音
struct Session {
    Decoder d;
    std::string said, sounds;
    std::vector<float> heard;
    unsigned channels = 0, rate = 0;
    bool floating = false;
    DWORD room = 0; // 每回给多大的地方；0 是照它说的
    int changes = 0;
    HRESULT input(const In &in)
    {
        IMFMediaType *type = type_of(in);
        const HRESULT hr = d->SetInputType(0, type, 0);
        type->Release();
        return hr;
    }
    std::string pick(const GUID &want, unsigned wanted = 0) // 挑要的那种；wanted：要几个声道的
    {
        for (DWORD i = 0;; i++) {
            IMFMediaType *one = NULL;
            GUID sub = {};
            HRESULT got = d->GetOutputAvailableType(0, i, &one);
            if (FAILED(got)) return text("没有 %08lx", got);
            one->GetGUID(MF_MT_SUBTYPE, &sub);
            const unsigned n = MFGetAttributeUINT32(one, MF_MT_AUDIO_NUM_CHANNELS, 0);
            if (sub == want && (!wanted || wanted == n)) {
                got = d->SetOutputType(0, one, 0), channels = n, rate = MFGetAttributeUINT32(one, MF_MT_AUDIO_SAMPLES_PER_SECOND, 0), floating = sub == MFAudioFormat_Float;
                one->Release();
                return text("%08lx %u/%u", got, rate, channels);
            }
            one->Release();
        }
    }
    void start(const In &in, const GUID &want = MFAudioFormat_PCM, unsigned wanted = 0)
    {
        said += text("输入%08lx ", input(in)), said += pick(want, wanted);
        d->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), d->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    }
    HRESULT give(const void *data, size_t bytes, LONGLONG time = NONE, LONGLONG lasts = NONE, bool broken = false)
    {
        IMFSample *sample = sample_of(data, (DWORD)bytes, time, lasts);
        if (broken) sample->SetUINT32(MFSampleExtension_Discontinuity, 1);
        const HRESULT hr = d->ProcessInput(0, sample, 0);
        sample->Release();
        said += hr ? text(" >%08lx", hr) : " >";
        return hr;
    }
    HRESULT give(const Bytes &data, LONGLONG time = NONE, LONGLONG lasts = NONE, bool broken = false) { return give(data.data(), data.size(), time, lasts, broken); }
    HRESULT once(bool quiet = false)
    {
        MFT_OUTPUT_STREAM_INFO info = {};
        d->GetOutputStreamInfo(0, &info);
        MFT_OUTPUT_DATA_BUFFER into = {};
        DWORD status = 0;
        IMFSample *mine = into.pSample = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES ? NULL : sample_of(NULL, room ? room : info.cbSize);
        const HRESULT hr = d->ProcessOutput(0, 1, &into, &status);
        if (FAILED(hr)) {
            if (hr != MF_E_TRANSFORM_NEED_MORE_INPUT || !quiet) said += text(" !%08lx", hr);
            if (into.dwStatus || status) said += text("(%lx,%lx)", into.dwStatus, status);
        } else {
            LONGLONG time = NONE, lasts = NONE;
            DWORD bytes = 0, buffers = 0;
            IMFMediaBuffer *buffer = NULL;
            BYTE *data = NULL;
            const HRESULT timed = into.pSample->GetSampleTime(&time), long_ = into.pSample->GetSampleDuration(&lasts);
            into.pSample->GetBufferCount(&buffers), into.pSample->GetTotalLength(&bytes);
            said += text(" %lu@%s+%s", bytes, timed ? text("%08lx", timed).c_str() : text("%lld", time).c_str(), long_ ? text("%08lx", long_).c_str() : text("%lld", lasts).c_str());
            const std::string more = dump(into.pSample);
            if (!more.empty()) said += "{" + more + "}";
            if (buffers != 1) said += text("(%lu 块)", buffers);
            if (into.dwStatus || status) said += text("(%lx,%lx)", into.dwStatus, status);
            if (SUCCEEDED(into.pSample->ConvertToContiguousBuffer(&buffer))) {
                buffer->Lock(&data, NULL, &bytes);
                for (DWORD i = 0; i + (floating ? 4 : 2) <= bytes; i += floating ? 4 : 2) heard.push_back(floating ? *(const float *)(data + i) * 32768 : (float)*(const short *)(data + i));
                buffer->Unlock(), buffer->Release();
            }
        }
        if (into.pEvents) into.pEvents->Release();
        if (into.pSample && into.pSample != mine) into.pSample->Release();
        if (mine) mine->Release();
        return hr;
    }
    void take() // 能拿几份拿几份
    {
        for (int turn = 0; turn < 64; turn++) {
            const HRESULT hr = once(true);
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE && changes++ < 4) {
                said += " 换" + outputs(d), said += " 挑" + pick(floating ? MFAudioFormat_Float : MFAudioFormat_PCM);
                continue;
            }
            if (FAILED(hr)) return;
        }
        said += " 拿不完";
    }
    void tell(const char *name, MFT_MESSAGE_TYPE what) { said += text(" %s%08lx", name, d->ProcessMessage(what, 0)); }
    void drain() { tell("排", MFT_MESSAGE_COMMAND_DRAIN), take(); }
    std::string states()
    {
        DWORD in = 9, out = 9;
        const HRESULT a = d->GetInputStatus(0, &in), b = d->GetOutputStatus(&out);
        return text(" 收%08lx,%lx 有%08lx,%lx", a, in, b, out);
    }
    // 抽几个数出来：每个声道从 from 起隔 step 个取一个
    void sound(const std::string &name, unsigned step = 211, size_t from = 100)
    {
        if (!keep.empty() && from == 100) {
            FILE *f = fopen((keep + "/" + name + text("-%u-%u.f32", rate, channels)).c_str(), "wb");
            if (f) fwrite(heard.data(), 4, heard.size(), f), fclose(f);
        }
        const size_t each = channels ? heard.size() / channels : 0;
        std::string out = text("%u/%u %zu", rate, channels, each);
        for (unsigned c = 0; c < channels; c++) {
            out += " |";
            for (size_t i = from; i < each; i += step) out += text(" %.0f", heard[i * channels + c]);
        }
        line(name + "_sound", "%s", out.c_str());
    }
    void end(const std::string &name) { line(name, "%s", said.c_str()); }
};
static LONGLONG at(const Stream &s, unsigned i) { return (LONGLONG)i * 10240000000ll / s.rate(); }

// 每条流从头放到尾
static void play(const std::string &name, const std::string &which, const GUID &want, unsigned wanted = 0, const std::function<void(In &)> &change = nullptr)
{
    const Stream &s = stream(which.c_str());
    Session r;
    In in = in_of(s);
    if (change) change(in);
    r.start(in, want, wanted);
    for (unsigned i = 0; i < s.count(); i++) {
        if (in.payload == 1) r.give(&s.whole[s.cut[i]], s.cut[i + 1] - s.cut[i], at(s, i), at(s, 1));
        else r.give(s.raw[i], at(s, i), at(s, 1));
        r.take();
    }
    r.drain(), r.end("play_" + name), r.sound("play_" + name);
}
// 同一条流出 16 位整数和浮点各一遍，逐格比：差的几格不照四舍五入，正好半格的往哪边
static void rounding(const char *name)
{
    const Stream &s = stream(name);
    std::vector<float> heard[2];
    for (int floating = 0; floating < 2; floating++) {
        Session r;
        r.start(in_of(s), floating ? MFAudioFormat_Float : MFAudioFormat_PCM);
        for (unsigned i = 0; i < s.count(); i++) r.give(s.raw[i], at(s, i), at(s, 1)), r.take();
        r.drain(), heard[floating] = r.heard;
    }
    size_t wrong = 0, half = 0, away = 0, up = 0, even = 0;
    for (size_t i = 0; i < std::min(heard[0].size(), heard[1].size()); i++) {
        const float got = heard[0][i], real = std::min(32767.f, std::max(-32768.f, heard[1][i])), low = std::floor(real);
        if (real - low != .5f) wrong += got != std::floor((double)real + .5);
        else half++, away += got == (real < 0 ? low : low + 1), up += got == low + 1, even += got == std::nearbyint(real);
    }
    line(text("pcm_%s", name), "%zu %zu 不照四舍五入的 %zu，正好半格的%s%s%s%s", heard[0].size(), heard[1].size(), wrong, half ? "" : "没有", half && away == half ? "都离零远" : "", half && up == half ? "都往上" : "", half && even == half ? "都往双数" : "");
}
static void plays()
{
#define NAME(name) #name,
    for (const char *name : { AACS(NAME) })
        play(name, name, MFAudioFormat_PCM);
    for (const char *name : { "stereo", "loud", "six", "he", "he2" }) play(text("%s_float", name), name, MFAudioFormat_Float);
    for (const char *name : { "three", "four", "five", "six", "he_six" }) play(text("%s_down", name), name, MFAudioFormat_Float, 2);
    play("six_down_pcm", "six", MFAudioFormat_PCM, 2), play("mono_up", "mono", MFAudioFormat_Float, 2);
    for (const char *name : { "stereo", "six", "he", "he2" }) play(text("%s_adts", name), name, MFAudioFormat_Float, 0, [](In &i) { i.payload = 1; });
    play("he_tail", "he", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(7, 2, 4, false); });
    play("he_head", "he", MFAudioFormat_Float, 0, [](In &i) { i.config = config_head(5, 7, 2, 4); });
    play("he_tail_full", "he", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(7, 2, 4, false), i.rate = 44100; });
    play("he2_tail", "he2", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(7, 1, 4, true); });
    play("he2_said_two", "he2", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(7, 1, 4, true), i.channels = 2; });
    play("plain_said_sbr", "r22050", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(7, 1, 4, false); }); // 说有 SBR，流里没有
    play("raw", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.sub = &raw_aac; });
    play("raw_he", "he", MFAudioFormat_Float, 0, [](In &i) { i.sub = &raw_aac, i.rate = 44100; });
    play("half_said_none", "r22050", MFAudioFormat_Float, 0, [](In &i) { i.config = config_without(7, 1); });
    play("he_said_none", "he", MFAudioFormat_Float, 0, [](In &i) { i.config = config_without(7, 2); });
    play("said_none", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.config = config_without(4, 2); });
    play("he_mono_tail", "he_mono", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(6, 1, 3, false); });
    play("he_mono_tail_two", "he_mono", MFAudioFormat_Float, 0, [](In &i) { i.config = config_tail(6, 1, 3, false), i.channels = 2; });
    play("he_mono_adts", "he_mono", MFAudioFormat_Float, 0, [](In &i) { i.payload = 1; });
    play("r22050_adts", "r22050", MFAudioFormat_Float, 0, [](In &i) { i.payload = 1; });
    play("mono_float", "mono", MFAudioFormat_Float), play("mono_said_two", "mono", MFAudioFormat_Float, 0, [](In &i) { i.channels = 2; });
    play("mono_config_two", "mono", MFAudioFormat_Float, 0, [](In &i) { i.config = config(2, 4, 2), i.channels = 2; });
    play("stereo_said_one", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.channels = 1; });
    play("stereo_config_one", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.config = config(2, 4, 1), i.channels = 1; });
    play("stereo_said_six", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.channels = 6; });
    play("stereo_said_six_down", "stereo", MFAudioFormat_Float, 2, [](In &i) { i.channels = 6; });
    play("six_said_two", "six", MFAudioFormat_Float, 0, [](In &i) { i.channels = 2; });
    play("stereo_no_config", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.data = false; });
    play("he_no_config", "he", MFAudioFormat_Float, 0, [](In &i) { i.data = false; });
    play("six_no_config", "six", MFAudioFormat_Float, 0, [](In &i) { i.data = false; });
    play("stereo_config_unsaid", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.config = config(2, 4, 0); });
    play("stereo_config_rate", "stereo", MFAudioFormat_Float, 0, [](In &i) { i.config = config(2, 3, 2); });
    play("eight_adts", "eight", MFAudioFormat_Float, 0, [](In &i) { i.payload = 1; });
    for (int mask : { 0x60f, 0x3f }) play(text("six_%x", mask), "six", MFAudioFormat_Float, 6, [&](In &i) { i.mask = mask; });
    for (const char *name : { "loud", "stereo", "six" }) rounding(name);
}

// 32 位的程序写着「2 GB 以上也认」的，先把 2 GB 以下的地方占满，后面要的内存都在上面：地址过桥时照没有符号的数扩成 64 位才对。
// 64 位的照放一遍就是，答案一样
static void high()
{
#ifndef _WIN64
    Session warm; // 先走一遍，该装进来的都装好
    warm.start(in_of(stream("mono"))), warm.give(stream("mono").raw[0]), warm.take(), warm.give(stream("mono").raw[1]), warm.take();
    for (SIZE_T size = 0x10000000; size >= 0x10000; size /= 2)
        for (;;) {
            void *const got = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_NOACCESS);
            if (!got) break;
            if ((INT_PTR)got < 0) { VirtualFree(got, 0, MEM_RELEASE); break; }
        }
    void *volatile got = NULL; // 不写 volatile，编译器看没人用就不要了
    for (size_t size : { 100000, 50000, 5000, 1000, 400, 100 }) // 堆里原来就有的空地方也占掉
        for (int i = 0; i < 100000 && (got = malloc(size), (INT_PTR)got > 0); i++) {}
#endif
    line("info_high", "%p %p", malloc(50000), malloc(400));
    play("high_mono", "mono", MFAudioFormat_Float), play("high_he", "he", MFAudioFormat_Float), play("high_adts", "stereo", MFAudioFormat_PCM, 0, [](In &i) { i.payload = 1; });
}

// 时间：说的和出来的
static void times()
{
    const Stream &s = stream("mono");
    const LONGLONG one = at(s, 1);
    struct Try { const char *name; std::function<void(unsigned, LONGLONG &, LONGLONG &, bool &)> when; };
    const Try tries[] = {
        { "none", [](unsigned, LONGLONG &t, LONGLONG &l, bool &) { t = l = NONE; } },
        { "no_length", [](unsigned, LONGLONG &, LONGLONG &l, bool &) { l = NONE; } },
        { "length_only", [](unsigned, LONGLONG &t, LONGLONG &, bool &) { t = NONE; } },
        { "base", [](unsigned, LONGLONG &t, LONGLONG &, bool &) { t += 1234567; } },
        { "negative", [](unsigned, LONGLONG &t, LONGLONG &, bool &) { t -= 600000; } },
        { "jump", [](unsigned i, LONGLONG &t, LONGLONG &, bool &) { if (i >= 6) t += 10000000; } },
        { "jump_marked", [](unsigned i, LONGLONG &t, LONGLONG &, bool &b) { if (i >= 6) t += 10000000, b = i == 6; } },
        { "small_jump", [](unsigned i, LONGLONG &t, LONGLONG &, bool &) { if (i >= 6) t += 30000; } },
        { "back", [](unsigned i, LONGLONG &t, LONGLONG &, bool &) { if (i >= 6) t -= 900000; } },
        { "first_only", [](unsigned i, LONGLONG &t, LONGLONG &l, bool &) { if (i) t = l = NONE; else t += 5000000; } },
        { "third_on", [](unsigned i, LONGLONG &t, LONGLONG &l, bool &) { if (i < 2) t = l = NONE; else t += 5000000; } },
        { "whole_ms", [](unsigned, LONGLONG &t, LONGLONG &l, bool &) { t = t / 10000 * 10000, l = 230000; } },
        { "wrong_length", [](unsigned, LONGLONG &, LONGLONG &l, bool &) { l = 77; } },
        { "same", [](unsigned, LONGLONG &t, LONGLONG &, bool &) { t = 1000; } },
        { "marked", [](unsigned i, LONGLONG &, LONGLONG &, bool &b) { b = i == 6; } },
        { "marked_first", [](unsigned i, LONGLONG &, LONGLONG &, bool &b) { b = !i; } },
    };
    for (const Try &t : tries) {
        Session r;
        r.start(in_of(s));
        for (unsigned i = 0; i < 12; i++) {
            LONGLONG time = at(s, i), lasts = one;
            bool broken = false;
            t.when(i, time, lasts, broken), r.give(s.raw[i], time, lasts, broken), r.take();
        }
        r.drain(), r.end(text("times_%s", t.name)), r.sound(text("times_%s", t.name), 1021);
    }
}

// 收多少、出多少、什么时候不收；冲掉、排干以后接着给
static void feeding()
{
    const Stream &s = stream("stereo");
    const LONGLONG one = at(s, 1);
    {
        Session r;
        r.start(in_of(s)), r.said += r.states();
        for (unsigned i = 0; i < 6; i++) r.give(s.raw[i], at(s, i), one), r.said += r.states();
        r.take(), r.said += r.states(), r.give(s.raw[6], at(s, 6), one), r.take(), r.drain(), r.said += r.states(), r.end("feed_only"), r.sound("feed_only");
    }
    for (const bool eager : { false, true }) { // 先问要不要出，再给
        Session r;
        r.start(in_of(s)), eager ? (void)r.once() : (void)0;
        for (unsigned i = 0; i < 4; i++) r.give(s.raw[i], at(s, i), one), r.said += r.states(), r.once(), r.said += r.states(), eager ? (void)r.once() : (void)0;
        r.end(eager ? "feed_once_twice" : "feed_once");
    }
    for (const DWORD room : { 1024u, 4095u, 4096u, 8192u, 16383u, 16384u, 24575u, 24576u, 32768u, 49151u, 49152u, 65536u }) {
        Session r;
        r.start(in_of(s)), r.room = room;
        r.give(s.raw[0], at(s, 0), one), r.once(), r.once(), r.give(s.raw[1], at(s, 1), one), r.once(), r.room = 0, r.take(), r.give(s.raw[2], at(s, 2), one), r.take(), r.drain();
        r.end(text("room_%lu", room)), r.sound(text("room_%lu", room), 1021);
    }
    for (const DWORD flags : { 0u, (unsigned)MFT_PROCESS_OUTPUT_DISCARD_WHEN_NO_BUFFER, 0x10u }) { // 没给放的样本
        Session r;
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one);
        for (int i = 0; i < 2; i++) {
            MFT_OUTPUT_DATA_BUFFER into = {};
            DWORD status = 0;
            const HRESULT hr = r.d->ProcessOutput(flags, 1, &into, &status);
            r.said += text(" 空%08lx,%d", hr, into.pSample != NULL);
        }
        r.take(), r.end(text("no_sample_%lx", flags));
    }
    {
        Session r; // 参数不对的
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one);
        MFT_OUTPUT_DATA_BUFFER into[2] = {};
        DWORD status = 0;
        into[0].pSample = sample_of(NULL, 16384), into[1].pSample = sample_of(NULL, 16384), into[1].dwStreamID = 1;
        r.said += text(" 两份%08lx", r.d->ProcessOutput(0, 2, into, &status)), r.said += text(" 零份%08lx", r.d->ProcessOutput(0, 0, into, &status)), r.said += text(" 别的流%08lx", r.d->ProcessOutput(0, 1, into + 1, &status));
        r.said += text(" 没给%08lx", r.d->ProcessInput(0, NULL, 0));
        IMFSample *sample = sample_of(s.raw[2].data(), (DWORD)s.raw[2].size(), 2 * one, one), *none = NULL, *bare = NULL;
        MFCreateSample(&none), MFCreateSample(&bare);
        r.said += text(" 标志%08lx", r.d->ProcessInput(0, sample, 1)), r.said += text(" 别的流%08lx", r.d->ProcessInput(1, sample, 0)), r.take(), r.said += text(" 没块的%08lx", r.d->ProcessInput(0, none, 0)), r.take();
        MFT_OUTPUT_DATA_BUFFER bufferless = {};
        bufferless.pSample = bare, r.give(s.raw[2], 2 * one, one), r.said += text(" 没块的%08lx", r.d->ProcessOutput(0, 1, &bufferless, &status)), r.take();
        into[0].pSample->Release(), into[1].pSample->Release(), sample->Release(), none->Release(), bare->Release(), r.end("wrong_ways");
    }
    { // 放的样本里已经有东西、有两块、本来写着时间
        Session r;
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one);
        IMFSample *sample = sample_of(s.raw[0].data(), 4096 > s.raw[0].size() ? (DWORD)s.raw[0].size() : 4096, 777, 888);
        IMFMediaBuffer *extra = buffer_of(NULL, 16384);
        sample->AddBuffer(extra), extra->Release(), sample->SetUINT32(MF_MT_AVG_BITRATE, 5);
        MFT_OUTPUT_DATA_BUFFER into = {};
        DWORD status = 0, buffers = 0, bytes = 0;
        LONGLONG time = 0;
        into.pSample = sample;
        const HRESULT hr = r.d->ProcessOutput(0, 1, &into, &status);
        sample->GetBufferCount(&buffers), sample->GetTotalLength(&bytes), sample->GetSampleTime(&time);
        r.said += text(" 两块%08lx,%lu,%lu,%lld %s", hr, buffers, bytes, time, dump(sample).c_str()), sample->Release(), r.take(), r.end("used_sample");
    }
    { // 一帧拆在两块里；空的一份；两帧连在一起；一帧分两份给；后面多出几个字节
        Session r;
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take();
        IMFSample *sample = sample_of(s.raw[1].data(), 50, one, one);
        IMFMediaBuffer *rest = buffer_of(s.raw[1].data() + 50, (DWORD)s.raw[1].size() - 50);
        sample->AddBuffer(rest), rest->Release(), r.said += text(" 两块%08lx", r.d->ProcessInput(0, sample, 0)), sample->Release(), r.take(), r.give(s.raw[2], 2 * one, one), r.take(), r.end("split_buffers"), r.sound("split_buffers");
    }
    {
        Session r;
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give("", 0, one, one), r.take(), r.give(s.raw[1], one, one), r.take(), r.give(s.raw[2], 2 * one, one), r.take(), r.drain(), r.end("empty_input"), r.sound("empty_input");
    }
    {
        Session r;
        Bytes both = s.raw[1];
        both.insert(both.end(), s.raw[2].begin(), s.raw[2].end());
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(both, one, 2 * one), r.take(), r.give(s.raw[3], 3 * one, one), r.take(), r.drain(), r.end("two_in_one"), r.sound("two_in_one");
    }
    {
        Session r;
        const size_t half = s.raw[1].size() / 2;
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1].data(), half, one, one), r.take(), r.give(s.raw[1].data() + half, s.raw[1].size() - half, one, one), r.take();
        for (unsigned i = 2; i < 5; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.drain(), r.end("half_frames"), r.sound("half_frames");
    }
    {
        Session r;
        Bytes more = s.raw[1];
        more.insert(more.end(), 9, 0x5a);
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(more, one, one), r.take(), r.give(s.raw[2], 2 * one, one), r.take(), r.drain(), r.end("junk_after"), r.sound("junk_after");
    }
    for (int way = 0; way < 6; way++) { // 冲掉、排干、重新开始以后接着给；间隔一样、换了时候
        static const char *const names[] = { "again_flush", "again_drain", "again_flush_moved", "again_drain_moved", "again_streaming", "again_untaken_flush" };
        Session r;
        r.start(in_of(s));
        for (unsigned i = 0; i < 4; i++) r.give(s.raw[i], at(s, i), one), i < 3 || way != 5 ? r.take() : (void)0;
        if (way == 1 || way == 3) r.drain();
        else if (way == 4) r.tell("停", MFT_MESSAGE_NOTIFY_END_STREAMING), r.tell("开", MFT_MESSAGE_NOTIFY_BEGIN_STREAMING), r.tell("头", MFT_MESSAGE_NOTIFY_START_OF_STREAM);
        else r.tell("冲", MFT_MESSAGE_COMMAND_FLUSH), r.once();
        const LONGLONG moved = way == 2 || way == 3 ? 90000000 : 0;
        for (unsigned i = 4; i < 9; i++) r.give(s.raw[i], at(s, i) + moved, one), r.take();
        r.drain(), r.end(names[way]), r.sound(names[way]);
    }
    {
        Session r; // 只给了一帧就排；冲掉再来一回，头一帧没说时间
        r.start(in_of(s)), r.give(s.raw[0], 5000000, one), r.take(), r.drain(), r.tell("冲", MFT_MESSAGE_COMMAND_FLUSH), r.give(s.raw[1]), r.take(), r.give(s.raw[2]), r.take(), r.drain();
        r.tell("冲", MFT_MESSAGE_COMMAND_FLUSH), r.give(s.raw[0], 7000000, one), r.take(), r.give(s.raw[1], 8000000, one), r.take(), r.drain(), r.end("drain_flush_again"), r.sound("drain_flush_again");
    }
    {
        Session r; // 排干以后不冲，再排一回；说一声流完了、从头开始，不发命令
        r.start(in_of(s));
        for (unsigned i = 0; i < 3; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.drain(), r.once(), r.drain(), r.tell("完", MFT_MESSAGE_NOTIFY_END_OF_STREAM), r.tell("头", MFT_MESSAGE_NOTIFY_START_OF_STREAM);
        for (unsigned i = 3; i < 6; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.drain(), r.end("drain_twice"), r.sound("drain_twice");
    }
    {
        Session r; // 手上没有东西的时候：标志不对、放的样本里没有块、样本里两块都够大
        r.start(in_of(s));
        IMFSample *sample = sample_of(s.raw[0].data(), (DWORD)s.raw[0].size(), 0, one), *bare = NULL, *two = sample_of(NULL, 65536);
        IMFMediaBuffer *extra = buffer_of(NULL, 65536);
        r.said += text(" 标志%08lx", r.d->ProcessInput(0, sample, 1)), r.said += r.states(), r.take(), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one);
        MFCreateSample(&bare), two->AddBuffer(extra), extra->Release();
        for (IMFSample *given : { bare, two }) {
            MFT_OUTPUT_DATA_BUFFER into = {};
            DWORD status = 0;
            into.pSample = given;
            r.said += text(" 放的%08lx(%lx,%lx)", r.d->ProcessOutput(0, 1, &into, &status), into.dwStatus, status), r.said += r.states();
        }
        r.take(), sample->Release(), bare->Release(), two->Release(), r.end("odd_samples");
    }
    { // 要换格式了，不换接着取、接着给
        const Stream &half = stream("r22050");
        Session r;
        r.start(in_of(half)), r.give(half.raw[0], 0, at(half, 1)), r.once(), r.said += r.states(), r.once(), r.give(half.raw[1], at(half, 1), at(half, 1)), r.once(), r.said += " 挑" + r.pick(MFAudioFormat_PCM), r.take();
        for (unsigned i = 1; i < 4; i++) r.give(half.raw[i], at(half, i), at(half, 1)), r.take();
        r.drain(), r.end("change_ignored"), r.sound("change_ignored");
    }
    {
        Session r; // 排干、可是还没取的时候给
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one), r.tell("排", MFT_MESSAGE_COMMAND_DRAIN), r.give(s.raw[2], 2 * one, one), r.said += r.states(), r.take(), r.give(s.raw[2], 2 * one, one), r.take(), r.drain(), r.drain(), r.end("drain_then_give");
    }
    {
        Session r; // 一份都没给就排
        r.start(in_of(s)), r.drain(), r.give(s.raw[0], 0, one), r.take(), r.drain(), r.end("drain_first");
    }
    {
        Session r; // 只设了输入就给、就取；后来才挑输出
        r.said += text("%08lx", r.input(in_of(s))), r.give(s.raw[0], 0, one), r.said += r.states(), r.once(), r.said += " 挑" + r.pick(MFAudioFormat_PCM), r.take(), r.give(s.raw[1], one, one), r.take(), r.end("pick_later");
    }
}

// 放到一半改类型
static void changes()
{
    const Stream &s = stream("stereo"), &mono = stream("mono"), &six = stream("six");
    const LONGLONG one = at(s, 1);
    const auto now = [](Session &r) {
        IMFMediaType *in = NULL, *out = NULL;
        const HRESULT a = r.d->GetInputCurrentType(0, &in), b = r.d->GetOutputCurrentType(0, &out);
        if (in) in->Release();
        if (out) out->Release();
        return text(" 现在%08lx,%08lx", a, b);
    };
    for (int way = 0; way < 6; way++) {
        static const char *const names[] = { "change_same", "change_other", "change_other_untaken", "change_other_drained", "change_six", "change_same_untaken" };
        const Stream &next = way == 0 || way == 5 ? s : way == 4 ? six : mono;
        Session r;
        r.start(in_of(s));
        for (unsigned i = 0; i < 3; i++) r.give(s.raw[i], at(s, i), one), i < 2 || (way != 2 && way != 5) ? r.take() : (void)0;
        if (way == 3) r.drain();
        r.said += text(" 改%08lx", r.input(in_of(next))), r.said += now(r), r.said += r.states(), r.once(), r.give(next.raw[0], at(s, 3), one), r.said += " 挑" + r.pick(MFAudioFormat_PCM), r.take();
        for (unsigned i = 1; i < 4; i++) r.give(next.raw[i], at(s, 3 + i), one), r.take();
        r.drain(), r.end(names[way]), r.sound(names[way]);
    }
    for (int way = 0; way < 4; way++) { // 只改输出
        static const char *const names[] = { "change_output_float", "change_output_untaken", "change_output_down", "change_output_none" };
        const Stream &from = way == 2 ? six : s;
        Session r;
        r.start(in_of(from));
        for (unsigned i = 0; i < 3; i++) r.give(from.raw[i], at(from, i), at(from, 1)), i < 2 || way != 1 ? r.take() : (void)0;
        if (way == 3) r.said += text(" 清%08lx", r.d->SetOutputType(0, NULL, 0)), r.said += now(r), r.once();
        else r.said += " 挑" + r.pick(MFAudioFormat_Float, way == 2 ? 2 : 0), r.take();
        for (unsigned i = 3; i < 6; i++) r.give(from.raw[i], at(from, i), at(from, 1)), r.take();
        r.drain(), r.end(names[way]), r.sound(names[way]);
    }
    {
        Session r; // 有东西没取就清掉输入
        r.start(in_of(s)), r.give(s.raw[0], 0, one), r.take(), r.give(s.raw[1], one, one), r.said += text(" 清%08lx", r.d->SetInputType(0, NULL, 0)), r.said += now(r), r.once(), r.give(s.raw[2], 2 * one, one), r.end("clear_input");
    }
}

// 一帧后面垫上没有用的（fill_element，ISO/IEC 14496-3 的 4.4.2.7），垫到 want 个字节以上。最后一个 1 是结束记号 111 的末尾
static Bytes padded(const Bytes &raw, size_t want)
{
    size_t bits = raw.size() * 8;
    while (!(raw[(bits - 1) / 8] >> (7 - (bits - 1) % 8) & 1)) bits--;
    Bits b;
    for (size_t i = 0; i < bits - 3; i++) b.u(raw[i / 8] >> (7 - i % 8) & 1, 1);
    while (b.out.size() < want) {
        b.u(6, 3).u(15, 4).u(255, 8);
        for (int i = 0; i < 269; i++) b.u(0, 8);
    }
    return b.u(7, 3).out;
}
// 去了头的一帧装上 ADTS 的头。checked 就带校验（ISO/IEC 13818-7 的 6.2.3）：头，加上单个声道的 192 位，从元素的号后面算起
// （连号一起算的真 Windows 当错的，试过）；只给单声道的用
static Bytes framed(const Stream &of, unsigned i, const Bytes &raw, bool checked, bool wrong = false)
{
    Bytes out(of.whole.begin() + (ptrdiff_t)of.cut[i], of.whole.begin() + (ptrdiff_t)of.cut[i] + 7);
    const size_t head = checked ? 9 : 7, size = head + raw.size();
    out[1] = (BYTE)((out[1] & 0xfe) | !checked), out[3] = (BYTE)((out[3] & 0xfc) | size >> 11), out[4] = (BYTE)(size >> 3), out[5] = (BYTE)((size & 7) << 5 | (out[5] & 0x1f));
    if (checked) {
        unsigned crc = 0xffff;
        const auto add = [&](const Bytes &from, size_t bit) { crc = crc << 1 ^ (((bit / 8 < from.size() ? from[bit / 8] >> (7 - bit % 8) & 1u : 0u) ^ (crc >> 15 & 1)) ? 0x8005 : 0), crc &= 0xffff; };
        for (size_t bit = 0; bit < 56; bit++) add(out, bit);
        for (size_t bit = 0; bit < 192; bit++) add(raw, bit + 3);
        if (wrong) crc ^= 0x1234;
        out.push_back((BYTE)(crc >> 8)), out.push_back((BYTE)crc);
    }
    out.insert(out.end(), raw.begin(), raw.end());
    return out;
}

// 有 SBR、PS 的流（写着怎么还原高频、左右的头隔二十来帧才有一个）：冲掉、排干、改类型、从半路放起，高频和左右什么时候回来，有没有前面的尾巴
static void seeks()
{
    for (const char *name : { "he", "he_mono", "he2", "he_six" }) {
        const Stream &s = stream(name);
        const LONGLONG one = at(s, 1);
        static const char *const ways[] = { "flush", "flush_jump", "flush_start", "flush_twice", "drain", "drain_flush", "type", "late" };
        for (int way = 0; way < 8; way++) {
            Session r;
            r.start(in_of(s), MFAudioFormat_Float);
            if (way < 7)
                for (unsigned i = 0; i < 5; i++) r.give(s.raw[i], at(s, i), one), r.take();
            if (way == 4 || way == 5) r.drain();
            if (way < 4 || way == 5) r.tell("冲", MFT_MESSAGE_COMMAND_FLUSH);
            if (way == 6) r.said += text(" 改%08lx", r.input(in_of(s))), r.said += " 挑" + r.pick(MFAudioFormat_Float);
            for (unsigned i = way == 1 ? 7 : way == 2 ? 0 : 5, n = 0; n < 5; i++, n++) {
                if (way == 3 && n == 2) r.tell("冲", MFT_MESSAGE_COMMAND_FLUSH);
                r.give(s.raw[i], at(s, i), one), r.take();
            }
            r.drain(), r.end(text("seek_%s_%s", name, ways[way])), r.sound(text("seek_%s_%s", name, ways[way]), 101);
        }
    }
    for (const char *name : { "he", "he_mono", "he2", "he_six" }) // 坏一帧、连着坏两帧，再好好放几帧：高频和左右接不接得回去（_after 是第三份好的起）
        for (unsigned many = 1; many < 3; many++) {
            const Stream &s = stream(name);
            const std::string title = text("recover_%s_%u", name, many);
            Session r;
            r.start(in_of(s), MFAudioFormat_Float);
            for (unsigned i = 0; i < 12; i++) r.give(i >= 4 && i < 4 + many ? Bytes(s.raw[i].begin(), s.raw[i].begin() + 3) : s.raw[i], at(s, i), at(s, 1)), r.take();
            r.drain(), r.end(title), r.sound(title, 101), r.sound(title + "_after", 101, (4 + many + 2) * 2048);
        }
    for (const char *name : { "mono", "stereo", "he" }) { // 连着坏十帧：一份比一份轻多少（fade_* 是每一份的响度）
        const Stream &s = stream(name);
        Session r;
        r.start(in_of(s), MFAudioFormat_Float);
        for (unsigned i = 0; i < 16; i++) r.give(i >= 4 && i < 14 ? Bytes(s.raw[4].begin(), s.raw[4].begin() + 3) : s.raw[i % s.raw.size()], at(s, i), at(s, 1)), r.take();
        r.drain(), r.end(text("fade_%s", name)), r.sound(text("fade_%s", name), 101);
    }
    // 头几帧没有 SBR，后面才有；反过来的
    static const struct { const char *name, *first, *then; } mixed[] = { { "mixed_lc_he", "r24000", "he_mono" }, { "mixed_he_lc", "he_mono", "r24000" }, { "mixed_lc_he2", "r22050", "he2" }, { "mixed_he2_lc", "he2", "r22050" } };
    for (const auto &m : mixed)
        for (const bool adts : { false, true }) {
            const Stream &a = stream(m.first), &b = stream(m.then);
            const std::string name = std::string(m.name) + (adts ? "_adts" : "");
            Session r;
            In in = in_of(a);
            if (adts) in.payload = 1;
            r.start(in, MFAudioFormat_Float);
            for (unsigned i = 0; i < 12; i++) {
                const Stream &s = i < 6 ? a : b;
                const unsigned k = i % 6;
                if (adts) r.give(&s.whole[s.cut[k]], s.cut[k + 1] - s.cut[k], at(a, i), at(a, 1));
                else r.give(s.raw[k], at(a, i), at(a, 1));
                r.take();
            }
            r.drain(), r.end(name), r.sound(name, 101);
        }
}

// 一份样本里装着一兆字节：几千帧好的；八个字节一帧的坏帧，后面跟着几帧好的
static void longs()
{
    const Stream &s = stream("stereo");
    for (const bool bad : { false, true }) {
        Bytes all;
        while (all.size() < 1 << 20) {
            if (!bad) all.insert(all.end(), s.whole.begin(), s.whole.end());
            else for (const BYTE one : { 0xff, 0xf1, 0x50, 0x80, 0x01, 0x1f, 0xfc, 0x00 }) all.push_back(one);
        }
        if (bad) all.insert(all.end(), s.whole.begin(), s.whole.end());
        Session r;
        In in = in_of(s);
        in.payload = 1, r.start(in), r.give(all, 0);
        const DWORD from = GetTickCount();
        const std::string head = r.said;
        std::string last;
        int got = 0;
        while (r.said.clear(), SUCCEEDED(r.once())) got++, last = r.said;
        line(bad ? "long_bad" : "long_good", "%s 一共%zu字节 出了%d份 最后一份%s 然后%s", head.c_str(), all.size(), got, last.c_str(), r.said.c_str());
        line(bad ? "info_long_bad" : "info_long_good", "%lu 毫秒", GetTickCount() - from);
    }
}

// 放到一半改挑几个声道。说是六个声道、流里真是两个，和真是六个的
static void rechoose()
{
    static const struct { const char *name, *of; bool adts; unsigned first, then, before; } tries[] = {
        { "up", "stereo", false, 2, 6, 3 }, { "up_adts", "stereo", true, 2, 6, 3 }, { "up_first", "stereo", false, 2, 6, 1 }, { "up_none", "stereo", false, 2, 6, 0 },
        { "six_down", "six", false, 6, 2, 3 }, { "six_up", "six", false, 2, 6, 3 }, { "six_up_adts", "six", true, 2, 6, 3 }, { "he_six_down", "he_six", false, 6, 2, 4 }, { "he_six_up", "he_six", false, 2, 6, 4 },
    };
    for (const auto &t : tries)
        for (const bool floating : { true, false }) {
            const Stream &s = stream(t.of);
            const std::string name = text("rechoose_%s%s", t.name, floating ? "" : "_pcm");
            const GUID &want = floating ? MFAudioFormat_Float : MFAudioFormat_PCM;
            Session r;
            In in = in_of(s);
            in.channels = 6;
            if (t.adts) in.payload = 1;
            const auto give = [&](unsigned i) { t.adts ? r.give(&s.whole[s.cut[i]], s.cut[i + 1] - s.cut[i], at(s, i), at(s, 1)) : r.give(s.raw[i], at(s, i), at(s, 1)); };
            r.start(in, want, t.first);
            for (unsigned i = 0; i < t.before; i++) give(i), r.take();
            r.heard.clear(), r.said += " 能挑" + outputs(r.d), r.said += " 挑" + r.pick(want, t.then), r.take();
            for (unsigned i = t.before; i < t.before + 5; i++) give(i), r.take();
            r.drain(), r.end(name), r.sound(name, 101);
        }
    for (const bool up : { false, true }) { // 带头的，说六个挑两个，半路从六个变成两个；up：再改挑六个
        const Stream &a = stream("six"), &b = stream("r48000");
        Session r;
        In in = in_of(a);
        in.payload = 1, r.start(in, MFAudioFormat_Float, 2);
        for (unsigned i = 0; i < 3; i++) r.give(&a.whole[a.cut[i]], a.cut[i + 1] - a.cut[i], at(a, i), at(a, 1)), r.take();
        for (unsigned i = 0; i < 2; i++) r.give(&b.whole[b.cut[i]], b.cut[i + 1] - b.cut[i], at(a, 3 + i), at(a, 1)), r.take();
        if (up) r.said += " 能挑" + outputs(r.d), r.said += " 挑" + r.pick(MFAudioFormat_Float, 6), r.take();
        for (unsigned i = 2; i < 6; i++) r.give(&b.whole[b.cut[i]], b.cut[i + 1] - b.cut[i], at(a, 3 + i), at(a, 1)), r.take();
        r.drain(), r.end(up ? "rechoose_moved_up" : "rechoose_moved");
    }
}

// 手上拿着类工厂的时候，dll 说不说能卸、COM 收不收走、收了以后类工厂还能不能用
static void factory(const char *name, REFCLSID clsid, const char *file)
{
    IClassFactory *made = NULL;
    const HRESULT got = CoGetClassObject(clsid, CLSCTX_INPROC_SERVER, NULL, IID_IClassFactory, (void **)&made);
    if (FAILED(got)) return line(text("factory_%s", name), "%08lx", got);
    HMODULE module = GetModuleHandleA(file);
    typedef HRESULT(STDMETHODCALLTYPE * Asks)();
    const Asks can = module ? (Asks)(void *)GetProcAddress(module, "DllCanUnloadNow") : NULL;
    const auto free_all = [&] { CoFreeUnusedLibrariesEx(0, 0), CoFreeUnusedLibrariesEx(0, 0); };
    const auto here = [&] { return GetModuleHandleA(file) ? "在" : "没了"; };
    std::string said = text("拿着%08lx", can ? can() : E_FAIL);
    free_all(), said += text(" 收过%s", here());
    line(text("factory_%s_held", name), "%s", said.c_str());
    IMFTransform *one = NULL, *two = NULL;
    said = text("造%08lx", made->CreateInstance(NULL, IID_IMFTransform, (void **)&one));
    made->Release(), free_all(), said += text(" 放了类工厂%s", here());
    if (one) {
        DWORD in = 0, out = 0;
        said += text(" 解码器还能用%08lx", one->GetStreamCount(&in, &out)), said += text(" 能卸%08lx", can && GetModuleHandleA(file) ? can() : E_FAIL), one->Release();
    }
    if (GetModuleHandleA(file) && can) said += text(" 都放了%08lx", can());
    free_all(), said += text(" 收过%s", here());
    said += text(" 再要%08lx", CoCreateInstance(clsid, NULL, CLSCTX_INPROC_SERVER, IID_IMFTransform, (void **)&two));
    if (two) two->Release();
    line(text("factory_%s", name), "%s", said.c_str());
}
static void factories()
{
    factory("aac", CLSID_CMSAACDecMFT, "msauddecmft.dll");
#ifdef _WIN64 // 我们的 H.264 解码器还只有 64 位的
    factory("h264", CLSID_CMSH264DecoderMFT, "msmpeg2vdec.dll");
#endif
}

// 带头的（ADTS）：切碎了给、连着给、头上有杂的、说的和流里的不一样、半路换
static void headed()
{
    const Stream &s = stream("stereo"), &mono = stream("mono"), &six = stream("six"), &he = stream("he");
    const LONGLONG one = at(s, 1);
    const auto with = [](const Stream &of) {
        In in = in_of(of);
        in.payload = 1;
        return in;
    };
    for (const size_t piece : { 100, 700, 3000 }) {
        Session r;
        r.start(with(s));
        for (size_t from = 0; from < s.cut[10]; from += piece) r.give(&s.whole[from], std::min(piece, s.cut[10] - from), at(s, (unsigned)(std::upper_bound(s.cut.begin(), s.cut.end(), from) - s.cut.begin() - 1)), one), r.take();
        r.drain(), r.end(text("adts_pieces_%zu", piece)), r.sound(text("adts_pieces_%zu", piece));
    }
    {
        Session r; // 切碎了，不说时间
        r.start(with(s));
        for (size_t from = 0; from < s.cut[6]; from += 200) r.give(&s.whole[from], std::min<size_t>(200, s.cut[6] - from)), r.take();
        r.drain(), r.end("adts_pieces_untimed");
    }
    {
        Session r; // 一份两帧
        r.start(with(s));
        for (unsigned i = 0; i < 8; i += 2) r.give(&s.whole[s.cut[i]], s.cut[i + 2] - s.cut[i], at(s, i), 2 * one), r.take();
        r.drain(), r.end("adts_pairs"), r.sound("adts_pairs");
    }
    {
        Session r; // 头上有杂的，从半帧开始
        Bytes data(37, 0x5a);
        data.insert(data.end(), s.whole.begin() + (ptrdiff_t)s.cut[1] + 40, s.whole.begin() + (ptrdiff_t)s.cut[3]);
        r.start(with(s)), r.give(data, 1000, one), r.take();
        for (unsigned i = 3; i < 8; i++) r.give(&s.whole[s.cut[i]], s.cut[i + 1] - s.cut[i], at(s, i), one), r.take();
        r.drain(), r.end("adts_junk"), r.sound("adts_junk");
    }
    const struct { const char *name; const Stream *said, *given; } differ[] = { { "adts_wrong_channels", &mono, &s }, { "adts_wrong_rate", &stream("r48000"), &mono }, { "adts_wrong_six", &s, &six }, { "adts_wrong_he", &s, &he } };
    for (const auto &one_ : differ) {
        Session r;
        r.start(with(*one_.said));
        for (unsigned i = 0; i < 6; i++) r.give(&one_.given->whole[one_.given->cut[i]], one_.given->cut[i + 1] - one_.given->cut[i], at(*one_.given, i), at(*one_.given, 1)), r.take();
        r.drain(), r.end(one_.name), r.sound(one_.name);
    }
    const struct { const char *name; const Stream *next; } later[] = { { "adts_to_mono", &mono }, { "adts_to_six", &six }, { "adts_to_he", &he } };
    for (const auto &l : later) {
        Session r;
        r.start(with(s));
        for (unsigned i = 0; i < 4; i++) r.give(&s.whole[s.cut[i]], s.cut[i + 1] - s.cut[i], at(s, i), one), r.take();
        for (unsigned i = 0; i < 6; i++) r.give(&l.next->whole[l.next->cut[i]], l.next->cut[i + 1] - l.next->cut[i], at(s, 4 + i), one), r.take();
        r.drain(), r.end(l.name), r.sound(l.name);
    }
    for (int way = 0; way < 5; way++) { // 样本上写着「和前面接不上」：一份一帧、一份两帧、切碎了的、写在开头
        static const char *const names[] = { "adts_marked", "adts_marked_pairs", "adts_marked_pieces", "adts_marked_first", "adts_marked_first_pairs" };
        Session r;
        r.start(with(s));
        if (way == 2)
            for (size_t from = 0, k = 0; from < s.cut[6]; from += 200, k++) r.give(&s.whole[from], std::min<size_t>(200, s.cut[6] - from), k ? NONE : 0, NONE, k == 5), r.take();
        else
            for (unsigned i = 0, many = way == 1 || way == 4 ? 2 : 1; i < 8; i += many) r.give(&s.whole[s.cut[i]], s.cut[i + many] - s.cut[i], at(s, i), many * one, i == (way >= 3 ? 0u : 2u)), r.take();
        r.drain(), r.end(names[way]);
    }
    for (const bool wrong : { false, true }) { // 带校验的头（9 个字节）；校验错的真 Windows 一份也不出
        Session r;
        r.start(with(mono));
        for (unsigned i = 0; i < 8; i++) r.give(framed(mono, i, mono.raw[i], true, wrong), at(mono, i), one), r.take();
        r.drain(), r.end(wrong ? "adts_crc_wrong" : "adts_crc"), r.sound(wrong ? "adts_crc_wrong" : "adts_crc", 509);
    }
    for (const Stream *of : { &s, &six }) { // 垫长了的：一帧超过 2047 个字节，长度的高两位才用得上
        const std::string name = of == &s ? "adts_long_stereo" : "adts_long_six";
        Session r;
        r.start(with(*of));
        for (unsigned i = 0; i < 8; i++) r.give(framed(*of, i, padded(of->raw[i], 2500), false), at(*of, i), at(*of, 1)), r.take();
        r.drain(), r.end(name), r.sound(name, 509);
    }
    {
        Session r; // 说是去了头的，给的带着头
        r.start(in_of(s));
        for (unsigned i = 0; i < 4; i++) r.give(&s.whole[s.cut[i]], s.cut[i + 1] - s.cut[i], at(s, i), one), r.take();
        r.end("raw_given_adts");
    }
    {
        Session r; // 说带头的，给的去了头
        r.start(with(s));
        for (unsigned i = 0; i < 4; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.drain(), r.end("adts_given_raw");
    }
}

// 坏的：截断、乱改、别的采样率的、根本不是。先好好放两帧，给一帧坏的，再给好的。
// 坏的那几帧补成什么样没有公开说法，听着差不多就行；_after 是坏的过去以后的声音，要一格不差地接回去
static void broken()
{
    const Stream &s = stream("stereo"), &six = stream("six");
    const LONGLONG one = at(s, 1);
    struct Try { const char *name; Bytes data; };
    std::vector<Try> tries;
    Bytes b = s.raw[2];
    tries.push_back({ "cut_1", Bytes(b.begin(), b.begin() + 1) }), tries.push_back({ "cut_half", Bytes(b.begin(), b.begin() + (ptrdiff_t)b.size() / 2) }), tries.push_back({ "cut_last", Bytes(b.begin(), b.end() - 1) });
    tries.push_back({ "zeros", Bytes(200, 0) }), tries.push_back({ "ones", Bytes(200, 0xff) }), tries.push_back({ "six", six.raw[2] }), tries.push_back({ "mono", stream("mono").raw[2] });
    b[0] ^= 0x40, tries.push_back({ "first_bit", b }), b = s.raw[2], b[b.size() / 2] ^= 0x10, tries.push_back({ "middle_bit", b });
    tries.push_back({ "only_end", Bytes{ 0xe0 } }), tries.push_back({ "coupling", Bits().u(2, 3).u(0, 4).u(0, 32).u(0, 32).out });
    for (const Try &t : tries) {
        Session r;
        r.start(in_of(s));
        for (unsigned i = 0; i < 2; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.give(t.data, at(s, 2), one), r.said += r.states(), r.once(), r.take();
        for (unsigned i = 3; i < 6; i++) r.give(s.raw[i], at(s, i), one), r.take();
        r.drain(), r.end(text("broken_%s", t.name)), r.sound(text("broken_%s", t.name), 101), r.sound(text("broken_%s_after", t.name), 101, 4 * 1024);
    }
    for (const char *name : { "he", "he2" }) { // 有 SBR 的坏在哪儿：只写着「完」的（ones、only_end）真 Windows 当没给过，别的照补
        const Stream &from = stream(name);
        const Bytes &good = from.raw[4];
        std::vector<Try> ways = { { "cut_1", Bytes(good.begin(), good.begin() + 1) }, { "cut_half", Bytes(good.begin(), good.begin() + (ptrdiff_t)good.size() / 2) }, { "cut_last", Bytes(good.begin(), good.end() - 1) },
            { "zeros", Bytes(200, 0) }, { "ones", Bytes(200, 0xff) }, { "only_end", Bytes{ 0xe0 } }, { "fill_end", Bits().u(6, 3).u(0, 4).u(7, 3).out }, { "lc_mono", stream("mono").raw[2] }, { "coupling", Bits().u(2, 3).u(0, 4).u(0, 32).u(0, 32).out } };
        Bytes other = good;
        other[0] ^= 0x40, ways.push_back({ "first_bit", other }), other = good, other[other.size() / 2] ^= 0x10, ways.push_back({ "middle_bit", other });
        for (const Try &t : ways) {
            const std::string title = text("broken_%s_%s", name, t.name);
            Session r;
            r.start(in_of(from), MFAudioFormat_Float);
            for (unsigned i = 0; i < 9; i++) r.give(i == 4 ? t.data : from.raw[i], at(from, i), at(from, 1)), r.take();
            r.drain(), r.end(title), r.sound(title, 101), r.sound(title + "_after", 101, 7 * 2048);
        }
    }
    for (const Try &t : tries) { // 头一帧就是坏的
        Session r;
        r.start(in_of(s)), r.give(t.data, 0, one), r.take(), r.give(s.raw[1], at(s, 1), one), r.take(), r.give(s.raw[2], at(s, 2), one), r.take(), r.drain(), r.end(text("broken_first_%s", t.name)), r.sound(text("broken_first_%s", t.name), 101);
    }
    for (const char *name : { "mono", "six", "he", "he2", "he_six", "clicks" }) { // 别的几种流，坏一帧、连着坏两帧，后面怎么接上
        const Stream &from = stream(name);
        for (unsigned many = 1; many < 3; many++) {
            Session r;
            r.start(in_of(from), MFAudioFormat_Float);
            for (unsigned i = 0; i < 9; i++) r.give(i >= 4 && i < 4 + many ? Bytes(from.raw[i].begin(), from.raw[i].begin() + 3) : from.raw[i], at(from, i), at(from, 1)), r.take();
            r.drain(), r.end(text("broken_%s_%u", name, many)), r.sound(text("broken_%s_%u", name, many), 101);
            if (strncmp(name, "he", 2)) r.sound(text("broken_%s_%u_after", name, many), 101, (4 + 2 * many) * 1024); // 有 SBR 的要好几帧才接回去
        }
    }
    {
        Session r; // 带头的，中间一帧里头改坏了
        In in = in_of(s);
        in.payload = 1, r.start(in);
        for (unsigned i = 0; i < 6; i++) {
            Bytes whole(s.whole.begin() + (ptrdiff_t)s.cut[i], s.whole.begin() + (ptrdiff_t)s.cut[i + 1]);
            if (i == 2) std::fill(whole.begin() + 9, whole.end(), (BYTE)0xff);
            r.give(whole, at(s, i), one), r.take();
        }
        r.drain(), r.end("broken_adts"), r.sound("broken_adts", 101), r.sound("broken_adts_after", 101, 4 * 1024);
    }
    // 乱改很多份，只数哪几种结果
    std::map<std::string, int> seen;
    unsigned dice = 12345;
    for (int turn = 0; turn < 120; turn++) {
        Session r;
        r.start(in_of(s)), r.said.clear();
        for (unsigned i = 0; i < 3; i++) {
            Bytes data = s.raw[i];
            for (int k = 0; i && k < 3; k++) dice = dice * 1103515245 + 12345, data[(dice >> 8) % data.size()] ^= (BYTE)(1 << (dice >> 5 & 7));
            r.give(data, at(s, i), one), r.take();
        }
        seen[r.said]++;
    }
    int n = 0;
    for (const auto &one_ : seen) line(text("info_shaken_%d", n++), "%d %s", one_.second, one_.first.c_str());
}

// 每一块单独一个进程：一块崩了，别的照样答
int main(int count, char **args)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    const char *part = NULL;
    for (int i = 1; i < count; i++) !strcmp(args[i], "--keep") && i + 1 < count ? (void)(keep = args[++i]) : (void)(part = args[i]);
    if (!part) {
        std::vector<std::string> parts = { "fresh", "codec" };
        for (const auto &m : messages) parts.push_back(m.name);
        for (const char *one : { "inputs", "outputs", "plays", "times", "feeding", "changes", "headed", "broken", "high", "seeks", "longs", "rechoose", "factories" }) parts.push_back(one);
        char self[MAX_PATH];
        GetModuleFileNameA(NULL, self, MAX_PATH);
        for (const std::string &one : parts) {
            std::string command = std::string("\"") + self + "\" " + one + (keep.empty() ? "" : " --keep \"" + keep + "\"");
            STARTUPINFOA start = {};
            PROCESS_INFORMATION child = {};
            DWORD code = 0;
            start.cb = sizeof start;
            if (!CreateProcessA(NULL, &command[0], NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) return 1;
            if (WaitForSingleObject(child.hProcess, 60000) == WAIT_TIMEOUT) TerminateProcess(child.hProcess, 0x102);
            WaitForSingleObject(child.hProcess, INFINITE), GetExitCodeProcess(child.hProcess, &code);
            CloseHandle(child.hThread), CloseHandle(child.hProcess);
            if (code) line("crash_" + one, "%08lx", code);
        }
        line("done", "1");
        return 0;
    }
    const std::string which = part;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    const HRESULT hr = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    if (which == "fresh") line("startup", "%08lx", hr), fresh();
    message(which);
    if (which == "codec") codec();
    if (which == "inputs") input_types();
    if (which == "outputs") output_types();
    if (which == "plays") plays();
    if (which == "times") times();
    if (which == "feeding") feeding();
    if (which == "changes") changes();
    if (which == "headed") headed();
    if (which == "broken") broken();
    if (which == "high") high();
    if (which == "seeks") seeks();
    if (which == "longs") longs();
    if (which == "rechoose") rechoose();
    if (which == "factories") factories();
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
}
