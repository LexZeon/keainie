// SPDX-License-Identifier: MIT
// 问系统自带的 H.264 解码器（媒体框架里的 CLSID_CMSH264DecoderMFT）怎么答：先在真 Windows 上跑出 answers/windows-11.tsv，再拿自己写的对。
// 每行「MF/<名字>\t<答案>」。info_ 开头的每台机器不同，不比。小视频是 streams.py 做的。编法见 ask.sh
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <codecapi.h>
#include <strmif.h>
#include <wmcodecdsp.h>
#include <algorithm>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>
#include "streams/streams.h"

// mingw-w64 的头文件里没有这两个接口，编号来自公开文档
static const IID IID_real_time = { 0x2347d60b, 0x3fb5, 0x480c, { 0x88, 0x03, 0x8d, 0xf3, 0xad, 0xcd, 0x3e, 0xf0 } };
static const IID IID_quality = { 0xec15e2e9, 0xe36b, 0x4f7c, { 0x87, 0x58, 0x77, 0xd4, 0x52, 0xef, 0x4c, 0xe7 } };

#define EMBED(name) \
    asm(".section .rdata\n.globl data_" #name "\n.balign 16\ndata_" #name ":\n.incbin \"streams/" #name ".h264\"\n.text\n"); \
    extern "C" const unsigned char data_##name[];
STREAMS(EMBED)

struct Stream { const char *name; const unsigned char *data; const unsigned *cut; const unsigned char *shown; unsigned count; };
#define STREAM(name) { #name, data_##name, cut_##name, shown_##name, sizeof shown_##name },
static const Stream streams[] = { STREAMS(STREAM) };
static const Stream &stream(const char *name)
{
    for (const Stream &s : streams)
        if (!strcmp(s.name, name)) return s;
    abort();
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

// 认得的 GUID 打名字，别的打原样
static std::string guid(const GUID &g)
{
    static const struct { const GUID *id; const char *name; } known[] = {
#define G(x) { &x, #x },
        G(MF_MT_MAJOR_TYPE) G(MF_MT_SUBTYPE) G(MF_MT_FRAME_SIZE) G(MF_MT_FRAME_RATE) G(MF_MT_PIXEL_ASPECT_RATIO) G(MF_MT_INTERLACE_MODE) G(MF_MT_DEFAULT_STRIDE) G(MF_MT_SAMPLE_SIZE)
        G(MF_MT_FIXED_SIZE_SAMPLES) G(MF_MT_ALL_SAMPLES_INDEPENDENT) G(MF_MT_VIDEO_ROTATION) G(MF_MT_VIDEO_NOMINAL_RANGE) G(MF_MT_MINIMUM_DISPLAY_APERTURE) G(MF_MT_GEOMETRIC_APERTURE)
        G(MF_MT_PAN_SCAN_APERTURE) G(MF_MT_PAN_SCAN_ENABLED) G(MF_MT_VIDEO_PRIMARIES) G(MF_MT_TRANSFER_FUNCTION) G(MF_MT_YUV_MATRIX) G(MF_MT_VIDEO_CHROMA_SITING) G(MF_MT_VIDEO_LIGHTING)
        G(MF_MT_AVG_BITRATE) G(MF_MT_AVG_BIT_ERROR_RATE) G(MF_MT_COMPRESSED) G(MF_MT_USER_DATA) G(MF_MT_MPEG2_PROFILE) G(MF_MT_MPEG2_LEVEL) G(MF_MT_MPEG_SEQUENCE_HEADER)
        G(MFMediaType_Video) G(MFMediaType_Audio) G(MFVideoFormat_H264) G(MFVideoFormat_H264_ES) G(MFVideoFormat_NV12) G(MFVideoFormat_YV12) G(MFVideoFormat_IYUV) G(MFVideoFormat_I420)
        G(MFVideoFormat_YUY2) G(MFVideoFormat_RGB32) G(MFVideoFormat_HEVC) G(MF_SA_D3D_AWARE) G(MF_SA_D3D11_AWARE) G(MF_LOW_LATENCY) G(MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT)
        G(MFT_DECODER_EXPOSE_OUTPUT_TYPES_IN_NATIVE_ORDER) G(MFT_SUPPORT_DYNAMIC_FORMAT_CHANGE) G(CODECAPI_AVDecVideoAcceleration_H264) G(CODECAPI_AVDecVideoThumbnailGenerationMode)
        G(CODECAPI_AVDecVideoMaxCodedWidth) G(CODECAPI_AVDecVideoMaxCodedHeight) G(CODECAPI_AVDecNumWorkerThreads) G(MFSampleExtension_CleanPoint) G(MFSampleExtension_Interlaced)
        G(MFSampleExtension_BottomFieldFirst) G(MFSampleExtension_RepeatFirstField) G(MFSampleExtension_SingleField) G(MFSampleExtension_Discontinuity) G(MF_SA_D3D11_BINDFLAGS) G(MF_SA_D3D11_USAGE)
        G(MF_SA_REQUIRED_SAMPLE_COUNT)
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
        case VT_UI8: said += text("%u/%u", (UINT)(value.uhVal.QuadPart >> 32), (UINT)value.uhVal.QuadPart); break;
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
// 只算该看得见的那一块：裁掉的地方真 Windows 写不写、写什么每次都不一样
static UINT64 shown_hash(IMFTransform *d, const BYTE *data, DWORD bytes)
{
    IMFMediaType *type = NULL;
    MFVideoArea area = {};
    GUID sub = {};
    UINT32 wide = 0, high = 0;
    UINT64 h = 14695981039346656037ull;
    if (FAILED(d->GetOutputCurrentType(0, &type))) return 0;
    MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &wide, &high), type->GetGUID(MF_MT_SUBTYPE, &sub);
    if (FAILED(type->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE, (UINT8 *)&area, sizeof area, NULL))) area.Area.cx = (LONG)wide, area.Area.cy = (LONG)high;
    type->Release();
    const auto plane = [&](size_t from, size_t stride, size_t across, size_t down) {
        for (size_t y = 0; y < down; y++)
            for (size_t x = 0; x < across; x++) h = (h ^ (from + y * stride + x < bytes ? data[from + y * stride + x] : 0)) * 1099511628211ull;
    };
    const size_t w = (size_t)area.Area.cx, t = (size_t)area.Area.cy, half = (size_t)wide * high;
    if (sub == MFVideoFormat_YUY2) return plane(0, wide * 2, w * 2, t), h;
    plane(0, wide, w, t);
    if (sub == MFVideoFormat_NV12) return plane(half, wide, w, t / 2), h;
    plane(half, wide / 2, w / 2, t / 2), plane(half + half / 4, wide / 2, w / 2, t / 2);
    return h;
}

struct Decoder {
    IMFTransform *it = NULL;
    HRESULT made;
    Decoder() { made = CoCreateInstance(CLSID_CMSH264DecoderMFT, NULL, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&it)); }
    ~Decoder() { if (it) it->Release(); }
    IMFTransform *operator->() { return it; }
};
static IMFMediaType *type_of(const GUID &major, const GUID &sub, UINT wide = 0, UINT high = 0, UINT rate = 0)
{
    IMFMediaType *type = NULL;
    MFCreateMediaType(&type);
    type->SetGUID(MF_MT_MAJOR_TYPE, major), type->SetGUID(MF_MT_SUBTYPE, sub);
    if (wide) MFSetAttributeSize(type, MF_MT_FRAME_SIZE, wide, high);
    if (rate) MFSetAttributeRatio(type, MF_MT_FRAME_RATE, rate, 1);
    return type;
}
static IMFSample *sample_of(const void *data, DWORD bytes, LONGLONG time = INT64_MIN, LONGLONG lasts = -1) // INT64_MIN：不说什么时候
{
    IMFSample *sample = NULL;
    IMFMediaBuffer *buffer = NULL;
    BYTE *into = NULL;
    MFCreateSample(&sample), MFCreateMemoryBuffer(bytes ? bytes : 1, &buffer);
    if (data) buffer->Lock(&into, NULL, NULL), memcpy(into, data, bytes), buffer->Unlock(), buffer->SetCurrentLength(bytes);
    sample->AddBuffer(buffer), buffer->Release();
    if (time != INT64_MIN) sample->SetSampleTime(time);
    if (lasts >= 0) sample->SetSampleDuration(lasts);
    return sample;
}
static std::string outputs(Decoder &d)
{
    std::string all;
    for (DWORD i = 0; i < 12; i++) {
        IMFMediaType *type = NULL;
        const HRESULT hr = d->GetOutputAvailableType(0, i, &type);
        if (FAILED(hr)) return all + text(" %08lx", hr);
        GUID sub = {};
        type->GetGUID(MF_MT_SUBTYPE, &sub), type->Release();
        all += (i ? " " : "") + guid(sub);
    }
    return all;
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
        line(out ? "attributes_out" : "attributes_in", "%08lx %s", hr, dump(attributes).c_str());
        if (attributes) attributes->Release();
    }
    DWORD a = 9, b = 9, c = 9, e = 9, in[2] = { 9, 9 }, out[2] = { 9, 9 };
    hr = d->GetStreamLimits(&a, &b, &c, &e);
    line("limits", "%08lx %lu %lu %lu %lu", hr, a, b, c, e);
    hr = d->GetStreamCount(&a, &b);
    line("count", "%08lx %lu %lu", hr, a, b);
    line("ids", "%08lx", d->GetStreamIDs(1, in, 1, out));
    line("add_remove", "%08lx %08lx", d->AddInputStreams(1, in), d->DeleteInputStream(0));
    line("fresh_info", "%s | %s", input_info(d).c_str(), output_info(d).c_str());
    for (DWORD i = 0; i < 8; i++) {
        IMFMediaType *type = NULL;
        hr = d->GetInputAvailableType(0, i, &type);
        line(text("input_type_%lu", i), "%08lx %s", hr, type ? dump(type).c_str() : "");
        if (type) type->Release();
        if (FAILED(hr)) break;
    }
    IMFMediaType *type = NULL;
    line("fresh_current", "%08lx %08lx", d->GetInputCurrentType(0, &type), d->GetOutputCurrentType(0, &type));
    line("fresh_outputs", "%s", outputs(d).c_str());
    type = type_of(MFMediaType_Video, MFVideoFormat_NV12, 64, 48);
    line("fresh_set_output", "%08lx", d->SetOutputType(0, type, 0)), type->Release();
    IMFSample *sample = sample_of("\0\0\0\1\x09\x10", 6, 0, 1);
    line("fresh_input", "%08lx", d->ProcessInput(0, sample, 0)), sample->Release();
    MFT_OUTPUT_DATA_BUFFER into = {};
    DWORD status = 0, ready = 9, more = 9;
    into.pSample = sample_of(NULL, 6144);
    line("fresh_output", "%08lx", d->ProcessOutput(0, 1, &into, &status)), into.pSample->Release();
    HRESULT said[2] = { d->GetInputStatus(0, &ready), d->GetOutputStatus(&more) };
    line("fresh_status", "%08lx %lx %08lx %lx", said[0], ready, said[1], more);
    line("wrong_stream", "%08lx %08lx %08lx", d->GetInputAvailableType(1, 0, &type), d->GetOutputAvailableType(1, 0, &type), d->ProcessInput(1, NULL, 0));
    static const struct { const char *name; const IID *iid; } faces[] = { { "ICodecAPI", &IID_ICodecAPI }, { "IMFGetService", &IID_IMFGetService }, { "IMFRealTimeClient", &IID_real_time },
        { "IMFQualityAdvise", &IID_quality }, { "IMFRateControl", &IID_IMFRateControl }, { "IMFRateSupport", &IID_IMFRateSupport }, { "IPropertyStore", &IID_IPropertyStore }, { "IMFMediaEventGenerator", &IID_IMFMediaEventGenerator } };
    std::string all;
    for (const auto &f : faces) {
        IUnknown *got = NULL;
        all += text("%s%s=%08lx", all.empty() ? "" : " ", f.name, d->QueryInterface(*f.iid, (void **)&got));
        if (got) got->Release();
    }
    line("faces", "%s", all.c_str());
}

// 什么都没设就发消息。有的会让真 Windows 的崩：每样单独一个进程
static const struct { const char *name; MFT_MESSAGE_TYPE what; } messages[] = {
    { "flush", MFT_MESSAGE_COMMAND_FLUSH }, { "drain", MFT_MESSAGE_COMMAND_DRAIN }, { "no_manager", MFT_MESSAGE_SET_D3D_MANAGER }, { "begin", MFT_MESSAGE_NOTIFY_BEGIN_STREAMING },
    { "end", MFT_MESSAGE_NOTIFY_END_STREAMING }, { "start", MFT_MESSAGE_NOTIFY_START_OF_STREAM }, { "finish", MFT_MESSAGE_NOTIFY_END_OF_STREAM }, { "marker", MFT_MESSAGE_COMMAND_MARKER },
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
    Decoder d;
    ICodecAPI *api = NULL;
    if (FAILED(d->QueryInterface(IID_ICodecAPI, (void **)&api))) return line("codec", "没有");
    static const GUID low = { 0x9c27891a, 0xed7a, 0x40e1, { 0x88, 0xe8, 0xb2, 0x27, 0x27, 0xa0, 0x24, 0xee } }; // CODECAPI_AVLowLatencyMode，和 MF_LOW_LATENCY 一个号
    static const struct { const char *name; const GUID *id; } keys[] = { { "low", &low }, { "accelerate", &CODECAPI_AVDecVideoAcceleration_H264 }, { "thumbnail", &CODECAPI_AVDecVideoThumbnailGenerationMode },
        { "wide", &CODECAPI_AVDecVideoMaxCodedWidth }, { "high", &CODECAPI_AVDecVideoMaxCodedHeight }, { "threads", &CODECAPI_AVDecNumWorkerThreads }, { "other", &MF_MT_FRAME_SIZE } };
    for (const auto &k : keys) {
        VARIANT value, set;
        VariantInit(&value), VariantInit(&set);
        const HRESULT known = api->IsSupported(k.id), change = api->IsModifiable(k.id), got = api->GetValue(k.id, &value);
        const std::string was = text("%08lx %08lx %08lx vt=%u %lu", known, change, got, value.vt, value.vt == VT_BOOL ? (ULONG)value.boolVal : value.ulVal);
        set.vt = value.vt == VT_EMPTY ? (VARTYPE)VT_UI4 : value.vt, set.ulVal = 1;
        const HRESULT wrote = api->SetValue(k.id, &set);
        VariantClear(&value);
        api->GetValue(k.id, &value);
        line(text("codec_%s", k.name), "%s | %08lx vt=%u %lu", was.c_str(), wrote, value.vt, value.vt == VT_BOOL ? (ULONG)value.boolVal : value.ulVal);
    }
    api->Release();
    IMFAttributes *attributes = NULL;
    d->GetAttributes(&attributes);
    line("codec_after", "low=%u", MFGetAttributeUINT32(attributes, MF_LOW_LATENCY, 9)), attributes->Release();
    for (const GUID *sub : { &MFVideoFormat_H264, &MFVideoFormat_H264_ES }) {
        MFT_REGISTER_TYPE_INFO in = { MFMediaType_Video, *sub };
        IMFActivate **all = NULL;
        UINT32 count = 0;
        const HRESULT hr = MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_SYNCMFT, &in, NULL, &all, &count);
        line("info_listed_" + guid(*sub), "%08lx %u %s", hr, count, count ? dump(all[0]).c_str() : "");
        for (UINT32 i = 0; i < count; i++) all[i]->Release();
        CoTaskMemFree(all);
    }
}

// 设输入类型：给多少说多少
static void input_types()
{
    static const BYTE some[] = { 1, 2, 3, 4 };
    struct Try { const char *name; IMFMediaType *type; } tries[] = {
        { "bare", type_of(MFMediaType_Video, MFVideoFormat_H264) }, { "es", type_of(MFMediaType_Video, MFVideoFormat_H264_ES) }, { "sized", type_of(MFMediaType_Video, MFVideoFormat_H264, 96, 80) },
        { "rated", type_of(MFMediaType_Video, MFVideoFormat_H264, 96, 80, 25) }, { "odd", type_of(MFMediaType_Video, MFVideoFormat_H264, 101, 59) }, { "small", type_of(MFMediaType_Video, MFVideoFormat_H264, 16, 16) },
        { "wide", type_of(MFMediaType_Video, MFVideoFormat_H264, 4096, 2304) }, { "huge", type_of(MFMediaType_Video, MFVideoFormat_H264, 8192, 4320) }, { "zero", type_of(MFMediaType_Video, MFVideoFormat_H264) },
        { "hevc", type_of(MFMediaType_Video, MFVideoFormat_HEVC, 96, 80) }, { "audio", type_of(MFMediaType_Audio, MFVideoFormat_H264) }, { "nothing", NULL }, { "extra", type_of(MFMediaType_Video, MFVideoFormat_H264, 96, 80, 25) },
    };
    MFSetAttributeSize(tries[8].type, MF_MT_FRAME_SIZE, 0, 0);
    tries[12].type->SetBlob(MF_MT_USER_DATA, some, sizeof some), tries[12].type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    MFSetAttributeRatio(tries[12].type, MF_MT_PIXEL_ASPECT_RATIO, 4, 3), tries[12].type->SetUINT32(MF_MT_VIDEO_PRIMARIES, 2), tries[12].type->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, 1);
    for (const Try &t : tries) {
        Decoder d;
        const HRESULT tested = d->SetInputType(0, t.type, MFT_SET_TYPE_TEST_ONLY), hr = d->SetInputType(0, t.type, 0);
        line(text("input_%s", t.name), "%08lx %08lx %s", tested, hr, outputs(d).c_str());
        IMFMediaType *type = NULL;
        if (SUCCEEDED(hr) && SUCCEEDED(d->GetOutputAvailableType(0, 0, &type))) {
            line(text("%sinput_%s_first", t.type && !strcmp(t.name, "extra") ? "info_" : "", t.name), "%s", dump(type).c_str()), type->Release();
            line(text("input_%s_info", t.name), "%s | %s", input_info(d).c_str(), output_info(d).c_str());
        }
        type = NULL;
        if (SUCCEEDED(hr) && SUCCEEDED(d->GetInputCurrentType(0, &type)) && type) line(text("input_%s_current", t.name), "%s", dump(type).c_str()), type->Release();
        if (t.type) t.type->Release();
    }
}

static void output_types()
{
    IMFMediaType *in = type_of(MFMediaType_Video, MFVideoFormat_H264, 96, 80, 25), *type;
    {
        Decoder d;
        d->SetInputType(0, in, 0);
        for (DWORD i = 0; i < 12; i++) {
            type = NULL;
            if (FAILED(d->GetOutputAvailableType(0, i, &type))) break;
            const HRESULT hr = d->SetOutputType(0, type, 0);
            line(text("output_%lu", i), "%08lx %s | %s", hr, output_info(d).c_str(), dump(type).c_str()), type->Release();
        }
    }
    struct Try { const char *name; IMFMediaType *type; } tries[] = {
        { "bare", type_of(MFMediaType_Video, MFVideoFormat_NV12) }, { "same", type_of(MFMediaType_Video, MFVideoFormat_NV12, 96, 80) }, { "other", type_of(MFMediaType_Video, MFVideoFormat_NV12, 64, 48) },
        { "rgb", type_of(MFMediaType_Video, MFVideoFormat_RGB32, 96, 80) }, { "rate", type_of(MFMediaType_Video, MFVideoFormat_NV12, 96, 80, 50) }, { "stride", type_of(MFMediaType_Video, MFVideoFormat_NV12, 96, 80) },
    };
    tries[5].type->SetUINT32(MF_MT_DEFAULT_STRIDE, 128);
    for (const Try &t : tries) {
        Decoder d;
        d->SetInputType(0, in, 0);
        const HRESULT tested = d->SetOutputType(0, t.type, MFT_SET_TYPE_TEST_ONLY), hr = d->SetOutputType(0, t.type, 0);
        type = NULL;
        const HRESULT got = d->GetOutputCurrentType(0, &type);
        line(text("output_%s", t.name), "%08lx %08lx %08lx %s", tested, hr, got, type ? dump(type).c_str() : "");
        if (type) type->Release();
        t.type->Release();
    }
    in->Release();
}

struct How {
    unsigned rate = 25;       // 输入类型里写的帧率
    LONGLONG step = 400000;   // 两幅隔多久
    const GUID *sub = &MFVideoFormat_NV12, *es = &MFVideoFormat_H264;
    bool sized = true, timed = true, drain = true, whole = false, low = false, shared = false, start = true;
    UINT cut_at = 0;       // 不为 0：不按访问单元给，每回给这么多字节
    int flush_after = -1;  // 给完第几个以后冲掉
    int skip = 0;          // 从第几个访问单元给起
    IUnknown *manager = NULL;
    UINT wide = 0, high = 0; // 输入类型里写多大，0 是照流来
    UINT stride = 0;         // 输出类型里改写一行多少字节
    bool lasts = true;       // 说不说放多久
    bool dump = false;       // 头一幅整个打出来
    bool decoded = false;    // 说的时候是解的次序（DTS），不是放的次序
    int timed_every = 1;     // 每几个才说一次什么时候放
    LONGLONG base = 1000;    // 头一幅什么时候放
    int uneven = 0;          // 时间不匀：第 i 幅晚 i % 3 个这么多
    UINT aspect_x = 0, aspect_y = 0; // 输入类型里写的像素宽高比
    int split = 0;           // 1：每个单元一份样本；2：参数集单独一份、不说时间；3：参数集单独一份、说时间
};
// 放一遍：_order 是出来的每一帧，_steps 是每给一个出了几帧，_change 是每次说换格式
static void play(const std::string &name, const char *which, const How &how)
{
    const Stream &s = stream(which);
    Decoder d;
    if (!d.it) return;
    std::string steps, order;
    int changes = 0, frames = 0;
    if (how.low) {
        IMFAttributes *attributes = NULL;
        d->GetAttributes(&attributes);
        line(name + "_low", "%08lx", attributes ? attributes->SetUINT32(MF_LOW_LATENCY, 1) : E_FAIL);
        if (attributes) attributes->Release();
    }
    if (how.manager) line(name + "_manager", "%08lx", d->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)how.manager));
    const bool first = !strcmp(which, "plain") || !strcmp(which, "switch");
    IMFMediaType *type = how.sized ? type_of(MFMediaType_Video, *how.es, how.wide ? how.wide : first ? 80 : 96, how.high ? how.high : first ? 64 : 80, how.rate) : type_of(MFMediaType_Video, *how.es);
    if (how.aspect_x) MFSetAttributeRatio(type, MF_MT_PIXEL_ASPECT_RATIO, how.aspect_x, how.aspect_y);
    HRESULT hr = d->SetInputType(0, type, 0);
    type->Release();
    const auto pick = [&] { // 挑要的那种输出
        for (DWORD i = 0;; i++) {
            IMFMediaType *one = NULL;
            GUID sub = {};
            HRESULT got = d->GetOutputAvailableType(0, i, &one);
            if (FAILED(got)) return text("没有 %08lx", got);
            one->GetGUID(MF_MT_SUBTYPE, &sub);
            if (sub == *how.sub) {
                if (how.stride) one->SetUINT32(MF_MT_DEFAULT_STRIDE, how.stride), one->DeleteItem(MF_MT_SAMPLE_SIZE);
                got = d->SetOutputType(0, one, 0);
                const std::string said = text("%08lx ", got) + dump(one);
                one->Release();
                return said;
            }
            one->Release();
        }
    };
    const std::string picked = pick();
    line(name + "_types", "%08lx %s | %s", hr, picked.c_str(), output_info(d).c_str());
    if (how.start) d->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), d->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    const auto pull = [&] { // 能拿几帧拿几帧
        int got = 0;
        for (int turn = 0; turn < 64; turn++) {
            MFT_OUTPUT_STREAM_INFO info = {};
            d->GetOutputStreamInfo(0, &info);
            MFT_OUTPUT_DATA_BUFFER into = {};
            DWORD status = 0;
            if (!(info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)) into.pSample = sample_of(NULL, std::max(info.cbSize, 1ul));
            const HRESULT hr = d->ProcessOutput(0, 1, &into, &status);
            if (into.pEvents) into.pEvents->Release();
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                const std::string said = pick();
                line(text("%s_change_%d", name.c_str(), changes++), "第 %d 帧后 status=%lx/%lx %s | %s", frames, status, into.dwStatus, said.c_str(), output_info(d).c_str());
                steps += "c";
                if (into.pSample) into.pSample->Release();
                continue;
            }
            if (hr != S_OK) {
                if (hr != MF_E_TRANSFORM_NEED_MORE_INPUT) steps += text("[%08lx]", hr);
                if (into.pSample) into.pSample->Release();
                break;
            }
            LONGLONG time = -1, lasts = -1;
            if (FAILED(into.pSample->GetSampleTime(&time))) time = -1;
            if (FAILED(into.pSample->GetSampleDuration(&lasts))) lasts = -1;
            IMFMediaBuffer *buffer = NULL;
            BYTE *data = NULL;
            DWORD bytes = 0;
            std::string kind;
            if (SUCCEEDED(into.pSample->GetBufferByIndex(0, &buffer))) {
                IMFDXGIBuffer *surface = NULL;
                if (SUCCEEDED(buffer->QueryInterface(IID_PPV_ARGS(&surface)))) kind = " 纹理", surface->Release();
                buffer->Release();
            }
            if (SUCCEEDED(into.pSample->ConvertToContiguousBuffer(&buffer)) && SUCCEEDED(buffer->Lock(&data, NULL, &bytes))) {
                order += text("%s%lld+%lld %lu %016llx", order.empty() ? "" : " | ", time, lasts, bytes, shown_hash(d.it, data, bytes)) + kind;
                if (!frames && how.dump) { // 头一幅整个打出来，对不上的时候好看是哪里
                    std::string all;
                    for (DWORD k = 0; k < bytes; k++) all += text("%02x", data[k]);
                    line("info_" + name + "_first", "%s", all.c_str());
                }
                buffer->Unlock();
            }
            if (buffer) buffer->Release();
            if (!frames) {
                UINT32 clean = 9, laced = 9;
                into.pSample->GetUINT32(MFSampleExtension_CleanPoint, &clean), into.pSample->GetUINT32(MFSampleExtension_Interlaced, &laced);
                line(name + "_sample", "status=%lx/%lx clean=%u interlaced=%u", status, into.dwStatus, clean, laced);
                line("info_" + name + "_sample", "%s", dump(into.pSample).c_str());
            }
            into.pSample->Release();
            frames++, got++;
        }
        steps += text("%d", got);
    };
    if (how.split) {
        for (unsigned i = how.skip; i < s.count; i++) {
            const LONGLONG time = how.base + how.step * s.shown[i];
            std::vector<unsigned> from;
            bool heads_before = false;
            for (unsigned at = s.cut[i]; at + 3 < s.cut[i + 1]; at++) {
                if (s.data[at] || s.data[at + 1] || s.data[at + 2] != 1) continue;
                const bool heads_now = (s.data[at + 3] & 31) > 5; // 起始码三个、四个字节的都有：前面那个 0 跟着后一个单元走
                if (how.split == 1 || from.empty() || (!heads_now && heads_before)) from.push_back(at > s.cut[i] && !s.data[at - 1] ? at - 1 : at);
                heads_before = heads_now;
            }
            from.push_back(s.cut[i + 1]);
            for (size_t k = 0; k + 1 < from.size(); k++) {
                const bool heads = how.split > 1 && k + 2 < from.size();
                IMFSample *sample = heads && how.split == 2 ? sample_of(s.data + from[k], from[k + 1] - from[k]) : sample_of(s.data + from[k], from[k + 1] - from[k], time, 400000);
                steps += " ", hr = d->ProcessInput(0, sample, 0), sample->Release();
                if (hr != S_OK) steps += text("(%08lx)", hr);
                pull();
            }
        }
    }
    const unsigned total = s.cut[s.count];
    const unsigned pieces = how.whole ? 1 : how.cut_at ? (total + how.cut_at - 1) / how.cut_at : s.count;
    for (unsigned i = how.skip; i < pieces && !how.split; i++) {
        const unsigned from = how.whole ? 0 : how.cut_at ? i * how.cut_at : s.cut[i], to = how.whole ? total : how.cut_at ? std::min(from + how.cut_at, total) : s.cut[i + 1];
        const bool units = !how.whole && !how.cut_at;
        IMFSample *sample = how.timed && units && i % how.timed_every == 0 ? sample_of(s.data + from, to - from, how.step * (how.decoded ? i : s.shown[i]) + how.uneven * (s.shown[i] % 3) + how.base, how.lasts ? 400000 : -1) : sample_of(s.data + from, to - from);
        steps += " ";
        hr = d->ProcessInput(0, sample, 0);
        if (hr == MF_E_NOTACCEPTING) steps += "满", pull(), hr = d->ProcessInput(0, sample, 0);
        if (hr != S_OK) steps += text("(%08lx)", hr);
        sample->Release();
        pull();
        if ((int)i == how.flush_after) order.clear(), frames = 0, steps += text(" 冲%08lx", d->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0));
    }
    if (how.drain) {
        d->ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
        steps += text(" 排%08lx:", d->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)), pull(), pull();
        // 排干以后接着从头给，不冲
        IMFSample *sample = sample_of(s.data, s.cut[1], 90000000, 400000);
        steps += text(" 再(%08lx)", d->ProcessInput(0, sample, 0)), pull(), sample->Release();
        steps += text(" 排%08lx:", d->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)), pull();
    }
    line((name == "low_plain" ? "" : "info_") + name + "_steps", "%s", steps.c_str()); // 几时出画每台机器不一样；要快的又没有重排的，给一幅出一幅，哪台都一样
    line((how.uneven ? "info_" : "") + name + "_order", "%d %s", frames, order.c_str());
}

static void plays()
{
    for (const Stream &s : streams)
        if (strncmp(s.name, "matrix_", 7)) {
            How how;
            how.dump = !strcmp(s.name, "plain") || !strcmp(s.name, "crop");
            play(s.name, s.name, how);
        }
}
static void ways()
{
    How how;
    how.sized = false, play("bare", "order", how), play("bare_crop", "crop", how), how = How();
    how.es = &MFVideoFormat_H264_ES, play("es", "order", how), how = How();
    how.timed = false, play("untimed", "order", how), how = How();
    how.whole = true, play("whole", "order", how), how = How();
    how.es = &MFVideoFormat_H264_ES, how.cut_at = 200, play("pieces", "order", how), how = How();
    how.cut_at = 1, play("bytes", "plain", how), how = How();
    how.decoded = true, play("decoded", "order", how), how = How();
    how.cut_at = 200, play("pieces_h264", "order", how), how = How();
    how.low = true, play("low_plain", "plain", how), play("low", "order", how), play("low_deep", "deep", how), how = How();
    how.flush_after = 5, play("flush", "keys", how), how = How();
    how.skip = 1, play("late", "keys", how), how = How();
    how.start = false, play("quiet", "plain", how), how = How();
    // 从半路给起：恢复点（开放的一组、一条条刷新的），参数集单独一份
    how.skip = 7, play("open_late", "open", how), how.skip = 8, play("refresh_late", "refresh", how), how.skip = 3, play("refresh_middle", "refresh", how), how = How();
    how.split = 1, play("units", "slices", how), how.split = 2, play("heads", "keys", how), how.split = 3, play("heads_timed", "keys", how), how = How();
    how.base = -800000, play("negative", "order", how), how = How();
}
// 要快的，可是没照一份一幅给
static void hurry()
{
    How how;
    how.low = true, how.split = 1, play("low_units", "slices", how), play("low_units_plain", "plain", how);
    how.split = 0, how.cut_at = 200, play("low_pieces", "order", how), play("low_pieces_keys", "keys", how), how = How();
    how.low = true, how.lasts = false, play("low_no_length", "plain", how), how.timed = false, play("low_untimed", "plain", how);
}

// 放到一半重设类型、清掉类型、不给样本
struct Session {
    Decoder d;
    std::string said, came; // 每一步答什么；出来的画另记：第几步出画每台机器不一样
    bool spans = false; // 连放多久一起记
    bool renew = false; // 说换格式的时候连输入类型也重设一遍
    IMFMediaType *in = NULL;
    HRESULT input(UINT wide, UINT high)
    {
        if (in) in->Release();
        in = type_of(MFMediaType_Video, MFVideoFormat_H264, wide, high, 25);
        return d->SetInputType(0, in, 0);
    }
    HRESULT pick(const GUID &want = MFVideoFormat_NV12)
    {
        for (DWORD i = 0;; i++) {
            IMFMediaType *one = NULL;
            GUID sub = {};
            HRESULT hr = d->GetOutputAvailableType(0, i, &one);
            if (FAILED(hr)) return hr;
            one->GetGUID(MF_MT_SUBTYPE, &sub);
            if (sub == want) hr = d->SetOutputType(0, one, 0), one->Release();
            else { one->Release(); continue; }
            return hr;
        }
    }
    std::string now()
    {
        std::string out;
        for (int side = 0; side < 2; side++) {
            IMFMediaType *type = NULL;
            UINT32 wide = 0, high = 0;
            const HRESULT hr = side ? d->GetOutputCurrentType(0, &type) : d->GetInputCurrentType(0, &type);
            if (type) MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &wide, &high), type->Release();
            out += text(" %s%08lx,%ux%u", side ? "出" : "进", hr, wide, high);
        }
        return out;
    }
    void give(const Stream &s, unsigned i, LONGLONG time)
    {
        IMFSample *sample = sample_of(s.data + s.cut[i], s.cut[i + 1] - s.cut[i], time, 400000);
        const HRESULT hr = d->ProcessInput(0, sample, 0);
        said += hr ? text(" 给%08lx", hr) : " 给", sample->Release();
    }
    // 随便哪一段字节；broken：标上「和前面不连着」
    void feed(const Stream &s, unsigned from, unsigned to, LONGLONG time = INT64_MIN, LONGLONG lasts = -1, bool broken = false)
    {
        IMFSample *sample = sample_of(s.data + from, to - from, time, lasts);
        if (broken) sample->SetUINT32(MFSampleExtension_Discontinuity, 1);
        const HRESULT hr = d->ProcessInput(0, sample, 0);
        said += hr ? text(" 给%08lx", hr) : " 给", sample->Release();
    }
    void take()
    {
        for (int turn = 0, changes = 0; turn < 40; turn++) {
            MFT_OUTPUT_DATA_BUFFER into = {};
            DWORD status = 0;
            LONGLONG time = -1;
            into.pSample = sample_of(NULL, 1920 * 1088 * 2);
            const HRESULT hr = d->ProcessOutput(0, 1, &into, &status);
            if (!hr) {
                IMFMediaBuffer *buffer = NULL;
                BYTE *data = NULL;
                DWORD bytes = 0;
                into.pSample->GetSampleTime(&time), into.pSample->ConvertToContiguousBuffer(&buffer), buffer->Lock(&data, NULL, &bytes);
                LONGLONG lasts = -1;
                into.pSample->GetSampleDuration(&lasts);
                came += text(" %lld", time) + (spans ? text("+%lld", lasts) : "") + text(":%016llx", shown_hash(d.it, data, bytes)), buffer->Unlock(), buffer->Release();
            }
            into.pSample->Release();
            if (!hr) continue;
            if (hr != MF_E_TRANSFORM_STREAM_CHANGE) {
                if (hr != MF_E_TRANSFORM_NEED_MORE_INPUT) said += text(" [%08lx]", hr);
                return;
            }
            came += " 换";
            if (renew) came += text("%08lx", d->SetInputType(0, in, 0));
            came += text(",%08lx", pick());
            if (++changes == 4) { came += " 换个没完"; return; }
        }
    }
    void start(UINT wide, UINT high) { input(wide, high), pick(), d->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), d->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0); }
    void drain() { d->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), said += " 排", take(); }
    // wet：没排干就重设、就清掉的，那时出来了几幅看机器快慢，不比
    void end(const std::string &name, bool wet = false) { line(name, "%s", said.c_str()), line((wet ? "info_" : "") + name + "_came", "%s", came.c_str()); }
    ~Session() { if (in) in->Release(); }
};
static void again()
{
    const Stream &plain = stream("plain"), &order = stream("order"), &crop = stream("crop");
    // 同样的输入再设一遍、换个大小：先排干的，没排干的；输出不重设
    for (int way = 0; way < 6; way++) {
        static const char *const names[] = { "again_same", "again_same_wet", "again_other", "again_other_wet", "again_same_picked", "again_wrong" };
        Session r;
        r.start(80, 64);
        for (unsigned i = 0; i < 4; i++) r.give(plain, i, 1000 + 400000 * i), r.take();
        if (way != 1 && way != 3) r.drain();
        const bool other = way == 2 || way == 3 || way == 5;
        r.said += text(" 设%08lx", r.input(other ? 96 : 80, other ? 80 : 64)), r.said += r.now();
        if (way == 4) r.said += text(" 挑%08lx", r.pick());
        const Stream &next = way == 2 || way == 3 ? order : plain; // again_wrong：说换了大小，给的还是原来的
        for (unsigned i = 0; i < 6; i++) r.give(next, i, 80000000 + 400000 * next.shown[i]), r.take();
        r.drain(), r.end(names[way], way == 1 || way == 3);
    }
    {
        Session r; // 说的大小和码流不一样，换格式的时候连输入一起重设
        r.renew = true, r.start(100, 58);
        for (unsigned i = 0; i < crop.count; i++) r.give(crop, i, 1000 + 400000 * crop.shown[i]), r.take();
        r.drain(), r.end("again_in_change");
    }
    {
        Session r; // 有画没取，改要另一种排法
        r.start(80, 64);
        r.give(plain, 0, 1000), r.give(plain, 1, 401000);
        r.said += text(" 挑%08lx", r.pick(MFVideoFormat_YV12)), r.take();
        for (unsigned i = 2; i < 5; i++) r.give(plain, i, 1000 + 400000 * i), r.take();
        r.drain(), r.end("again_output");
    }
    for (int side = 0; side < 2; side++) { // 给 NULL
        Session r;
        r.start(80, 64);
        if (side) r.give(plain, 0, 1000), r.take(), r.give(plain, 1, 401000), r.take();
        r.said += text(" 清出%08lx", r.d->SetOutputType(0, NULL, 0)), r.said += r.now(), r.give(plain, side ? 2 : 0, 801000);
        r.said += text(" 清进%08lx", r.d->SetInputType(0, NULL, 0)), r.said += r.now(), r.give(plain, side ? 3 : 1, 1201000), r.end(side ? "clear_playing" : "clear_fresh", side);
    }
    {
        Session r;
        r.start(80, 64);
        r.said += text(" 清进%08lx", r.d->SetInputType(0, NULL, 0)), r.said += r.now(), r.said += text(" 挑%08lx", r.pick()), r.end("clear_input_only");
    }
    {
        Session r; // 只设了输入就给，后来才挑输出
        r.input(80, 64), r.give(plain, 0, 1000), r.take(), r.give(plain, 1, 401000);
        DWORD in = 9, out = 9;
        const HRESULT a = r.d->GetInputStatus(0, &in), b = r.d->GetOutputStatus(&out);
        r.said += text(" 能给%08lx 有画%08lx", a, b), r.said += text(" 挑%08lx", r.pick()), r.take(), r.give(plain, 2, 801000), r.take(), r.drain(), r.end("pick_later");
    }
    for (const DWORD flags : { 0u, (unsigned)MFT_PROCESS_OUTPUT_DISCARD_WHEN_NO_BUFFER }) { // 有画，可是没给放画的样本
        Session r;
        r.start(80, 64);
        for (unsigned i = 0; i < 4; i++) r.give(plain, i, 1000 + 400000 * i), i < 3 ? r.take() : (void)0;
        r.d->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), Sleep(300); // 排干以后一定有画
        for (int i = 0; i < 2; i++) {
            MFT_OUTPUT_DATA_BUFFER into = {};
            DWORD status = 0;
            const HRESULT hr = r.d->ProcessOutput(flags, 1, &into, &status);
            r.said += text(" 空%08lx,%d", hr, into.pSample != NULL);
        }
        r.take(), r.end(flags ? "no_sample_discard" : "no_sample");
    }
}
// 一份样本里装的不是正好一幅：时候算谁的；没说长度的，要快的时候怎么算；排干以后从半路接着给
static void times()
{
    const Stream &plain = stream("plain");
    const auto begin = [](Session &r) { r.spans = true, r.start(80, 64); };
    // 头一幅切成两份：两份说一样的、说不一样的、参数集一份片一份；后面的都不说
    for (int way = 0; way < 3; way++) {
        Session r;
        begin(r);
        unsigned at = plain.cut[1] * 3 / 4;
        if (way == 2)
            for (at = 0; plain.data[at] || plain.data[at + 1] || plain.data[at + 2] != 1 || (plain.data[at + 3] & 31) != 5;) at++;
        r.feed(plain, 0, at, 1000, 400000), r.take(), r.feed(plain, at, plain.cut[1], way == 1 ? 201000 : 1000, 400000), r.take();
        for (unsigned i = 1; i < 6; i++) r.feed(plain, plain.cut[i], plain.cut[i + 1]), r.take();
        r.drain(), r.end(way == 2 ? "halves_heads" : way ? "halves_apart" : "halves_same");
    }
    // 下一幅的 AUD（起始码四个字节、单元两个）跟在前一份末尾；每份一幅，或者一份里有两幅
    for (const bool two : { false, true }) {
        Session r;
        begin(r);
        for (unsigned i = 0, n = 0; i < 6; n++) {
            const unsigned some = two && n % 2 ? 2 : 1;
            r.feed(plain, plain.cut[i] + (i ? 6 : 0), std::min(plain.cut[i + some] + 6, plain.cut[plain.count]), 1000 + 400000 * (i + (i && some == 2)), 400000), r.take();
            i += some;
        }
        r.drain(), r.end(two ? "tails_two" : "tails");
    }
    // 前一份末尾已经带着下一幅的 AUD，这时排干，再从那一幅（能从头解的）接着给：时间是谁的
    {
        const Stream &keys = stream("keys");
        Session r;
        r.spans = true, r.start(64, 64);
        for (unsigned i = 0; i < 6; i++) {
            r.feed(keys, keys.cut[i] + (i ? 6 : 0), keys.cut[i + 1] + 6, 1000 + 400000 * i + (i > 2 ? 5000000 : 0), 400000), r.take();
            if (i == 2) r.drain();
        }
        r.drain(), r.end("tails_drained");
    }
    // 整幅整幅地给，只有几份说了时间
    static const struct { const char *name; unsigned said; } some[] = { { "first_only", 1 }, { "first_two", 3 }, { "third_only", 4 }, { "last_only", 32 }, { "late_only", 32 } };
    for (const auto &one : some) {
        Session r;
        begin(r);
        for (unsigned i = 0; i < (strcmp(one.name, "late_only") ? 6 : 8); i++) one.said >> i & 1 ? r.feed(plain, plain.cut[i], plain.cut[i + 1], 1000 + 1000000 * i, 400000) : r.feed(plain, plain.cut[i], plain.cut[i + 1]), r.take();
        r.drain(), r.end(one.name);
    }
    // 没说放多久，排干以后从头再来，时间差得很远
    {
        Session r;
        begin(r);
        for (const LONGLONG base : { 1000, 90000000 }) {
            for (unsigned i = 0; i < 3; i++) r.feed(plain, plain.cut[i], plain.cut[i + 1], base + 1000000 * i), r.take();
            r.drain();
        }
        r.feed(plain, 0, plain.cut[1], 180000000), r.take(), r.drain(), r.end("again_no_length");
    }
    // 都没说时间，排干以后再给
    {
        Session r;
        begin(r);
        for (int turn = 0; turn < 2; turn++) {
            for (unsigned i = 0; i < 3; i++) r.feed(plain, plain.cut[i], plain.cut[i + 1]), r.take();
            r.drain();
        }
        r.end("again_untimed");
    }
    How how;
    how.low = true, how.lasts = false, how.step = 1000000, play("low_wide_no_length", "plain", how), how.uneven = 50000, play("low_uneven_no_length", "plain", how), how = How();
    how.low = true, how.lasts = false, play("low_keys_no_length", "keys", how), play("low_deep_no_length", "deep", how), play("low_order_no_length", "order", how), how = How();
    // 一场一份，各说各的
    how.step = 200000, play("fields_halves", "fields", how), how.lasts = false, play("fields_no_length", "fields", how);
    how.low = true, play("low_fields_no_length", "fields", how), how.lasts = true, play("low_fields", "fields", how), how = How();
    // 半路少了一场：开头的、中间的、末尾的
    static const struct { const char *name; unsigned skip; } lone[] = { { "lone_first", 1 }, { "lone_middle", 5 }, { "lone_top", 4 }, { "lone_last", 9 } };
    for (const auto &one : lone) {
        const Stream &s = stream("fields");
        Session r;
        r.spans = true, r.start(64, 64);
        for (unsigned i = 0; i < s.count; i++)
            if (i != one.skip) r.feed(s, s.cut[i], s.cut[i + 1], 1000 + 200000 * i, 200000), r.take();
        r.drain(), r.end(one.name);
    }
    // 关键帧只来了一场，后面从头再来：这一幅多长、缺的那场是什么
    {
        const Stream &s = stream("fields");
        Session r;
        r.spans = true, r.start(64, 64);
        r.feed(s, s.cut[0], s.cut[1], 1000, 200000), r.take(), r.drain();
        for (unsigned i = 0; i < s.count; i++) r.feed(s, s.cut[i], s.cut[i + 1], 501000 + 200000 * i, 200000), r.take();
        r.drain(), r.end("lone_drained");
    }
    // 像素宽高比：输入类型里说的、码流说的、码流没说的
    how.aspect_x = 16, how.aspect_y = 11, play("aspects_said", "aspects", how), play("square_said", "square", how), how = How();
    // 排干以后不冲，从半路接着给：前面几幅靠的画在上一段里
    for (const char *which : { "keys", "open" })
        for (const bool broken : { false, true }) {
            const Stream &s = stream(which);
            const unsigned from = !strcmp(which, "open") ? 7 : 1;
            Session r;
            begin(r);
            for (unsigned i = 0; i < s.count; i++) r.feed(s, s.cut[i], s.cut[i + 1], 1000 + 400000 * s.shown[i], 400000), r.take();
            r.drain();
            for (unsigned i = from; i < s.count; i++) r.feed(s, s.cut[i], s.cut[i + 1], 90000000 + 400000 * s.shown[i], 400000, broken && i == from), r.take();
            r.drain(), r.end(text("resume_%s%s", which, broken ? "_marked" : ""));
        }
}
static void kinds()
{
    How how;
    for (const Stream &s : streams)
        if (!strncmp(s.name, "matrix_", 7)) play(s.name, s.name, how);
    how.wide = how.high = 64, play("same_full", "full", how);                 // 一样大，别的不同（全范围）
    how.wide = 112, how.high = 64, play("coded_crop", "crop", how);           // 说的是没裁的大小
    how.wide = 100, how.high = 58, play("shown_crop", "crop", how), how = How(); // 说的是裁过的大小
    how.stride = 128, play("stride", "order", how), how = How();
    how.lasts = false, play("no_length", "order", how), how.sized = false, play("bare_no_length", "order", how), play("bare_crop_no_length", "crop", how), how.sized = true, play("crop_no_length", "crop", how), how.timed = false, play("crop_untimed", "crop", how), how = How();
    // 没给长度的听谁的：类型里写 50 帧、码流里写 25 帧；两幅隔 0.1 秒；什么都没写
    how.lasts = false, how.rate = 50, play("fast_no_length", "order", how), how.timed = false, play("fast_untimed", "order", how), how = How();
    how.lasts = false, how.step = 1000000, play("wide_no_length", "order", how), how = How();
    how.timed = false, how.sized = false, play("bare_crop_untimed", "crop", how), how = How();
    how.timed_every = 3, play("some_times", "plain", how), how = How();
    how.lasts = false, how.uneven = 50000, play("uneven_no_length", "order", how), how = How();
    how.wide = how.high = 64, play("same_matrix", "matrix_smpte170m", how), play("same_rate", "keys", how), how = How();
    how.sub = &MFVideoFormat_YV12, play("yv12", "crop", how);
    how.sub = &MFVideoFormat_IYUV, play("iyuv", "crop", how);
    how.sub = &MFVideoFormat_I420, play("i420", "crop", how);
    how.sub = &MFVideoFormat_YUY2, play("yuy2", "crop", how);
}

// 交给它一个 D3D11 设备：带不带「放视频用」的标志、软件渲染的设备支不支持
static void devices()
{
    for (UINT flags : { 0u, (UINT)D3D11_CREATE_DEVICE_VIDEO_SUPPORT }) {
        const std::string name = flags ? "info_device_video" : "device_plain";
        ID3D11Device *device = NULL;
        ID3D11VideoDevice *video = NULL;
        IMFDXGIDeviceManager *manager = NULL;
        UINT token = 0, supports = 0, profiles = 0;
        HRESULT hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, flags | D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &device, NULL, NULL);
        line("info_" + name, "%08lx", hr);
        if (FAILED(hr)) continue;
        hr = device->QueryInterface(IID_PPV_ARGS(&video));
        device->CheckFormatSupport(DXGI_FORMAT_NV12, &supports);
        if (video) profiles = video->GetVideoDecoderProfileCount(), video->Release();
        line("info_" + name + "_caps", "video=%08lx profiles=%u nv12=%08x", hr, profiles, supports);
        ID3D10Multithread *threads = NULL;
        if (SUCCEEDED(device->QueryInterface(IID_ID3D10Multithread, (void **)&threads))) threads->SetMultithreadProtected(TRUE), threads->Release();
        MFCreateDXGIDeviceManager(&token, &manager), manager->ResetDevice(device, token);
        How how;
        how.manager = manager;
        play(name, "order", how);
        manager->Release(), device->Release();
    }
    Decoder d;
    IMFSample *not_one = sample_of("x", 1);
    line("manager_wrong", "%08lx", d->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)(IUnknown *)not_one)), not_one->Release();
}

// 每一块单独一个进程：一块崩了，别的照样答
int main(int count, char **args)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (count < 2) {
        std::vector<std::string> parts = { "fresh", "codec" };
        for (const auto &m : messages) parts.push_back(m.name);
        for (const char *one : { "inputs", "outputs", "plays", "ways", "hurry", "again", "times", "kinds", "devices" }) parts.push_back(one);
        char self[MAX_PATH];
        GetModuleFileNameA(NULL, self, MAX_PATH);
        for (const std::string &part : parts) {
            std::string command = std::string("\"") + self + "\" " + part;
            STARTUPINFOA start = {};
            PROCESS_INFORMATION child = {};
            DWORD code = 0;
            start.cb = sizeof start;
            if (!CreateProcessA(NULL, &command[0], NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) return 1;
            if (WaitForSingleObject(child.hProcess, 40000) == WAIT_TIMEOUT) TerminateProcess(child.hProcess, 0x102);
            WaitForSingleObject(child.hProcess, INFINITE), GetExitCodeProcess(child.hProcess, &code);
            CloseHandle(child.hThread), CloseHandle(child.hProcess);
            if (code) line("crash_" + part, "%08lx", code);
        }
        line("done", "1");
        return 0;
    }
    const std::string part = args[1];
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    const HRESULT hr = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    if (part == "fresh") line("startup", "%08lx", hr), fresh();
    message(part);
    if (part == "codec") codec();
    if (part == "inputs") input_types();
    if (part == "outputs") output_types();
    if (part == "plays") plays();
    if (part == "ways") ways();
    if (part == "hurry") hurry();
    if (part == "again") again();
    if (part == "times") times();
    if (part == "kinds") kinds();
    if (part == "devices") devices();
    fflush(stdout);
    // 真 Windows 的解码器自己开的线程还在时收尾偶尔会卡，不等它
    TerminateProcess(GetCurrentProcess(), 0);
}
