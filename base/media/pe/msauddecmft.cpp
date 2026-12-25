// SPDX-License-Identifier: MIT
// Keainie 自己写的 AAC 解码器，Windows 那一半：媒体框架里的 CLSID_CMSAACDecMFT，64 位和 32 位的程序各编一份。声音在 Mac 那一半解（../unix/aac.cpp）。
// 该怎么答照微软公开的文档（https://learn.microsoft.com/en-us/windows/win32/medfound/aac-decoder 、
// https://learn.microsoft.com/en-us/windows/win32/medfound/basic-mft-processing-model ）和 tools/media-probe/aac.cpp 问真 Windows 得来的；
// 括号里写的英文名字是那份题里的哪一行。
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mmreg.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <new>
#include "../aac.h"
#include "../kaud.h"

// 过桥照 Wine 的 unix 库那套办法，和 msmpeg2vdec.cpp 一样
extern "C" NTSTATUS NTAPI NtQueryVirtualMemory(HANDLE, LPCVOID, int, PVOID, SIZE_T, SIZE_T *);

namespace {
typedef NTSTATUS(WINAPI *Dispatcher)(uint64_t, unsigned, void *);
uint64_t table;
Dispatcher *dispatch;
LONG objects;

// 答 false：没接上 Mac 那一半
bool call(unsigned code, void *args) { return table && (*dispatch)(table, code, args) >= 0; }
uint64_t address(const void *p) { return (uint64_t)(uintptr_t)p; }

const GUID raw_aac = { WAVE_FORMAT_RAW_AAC1, 0x0000, 0x0010, { 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71 } }; // MEDIASUBTYPE_RAW_AAC1
// 收的几种，次序照真 Windows 的（input_type_*）。它还列一种装在 LOAS 里的（payload 3），我们没做，不列、也不收
const struct { const GUID *sub; UINT32 payload; } taken[] = { { &MFAudioFormat_AAC, 0 }, { &raw_aac, 0 }, { &MFAudioFormat_AAC, 1 }, { &MFAudioFormat_ADTS, 0 } };

constexpr LONGLONG none = INT64_MIN; // 没说什么时候
constexpr DWORD room_wanted = KAUD_MOST_FRAMES * KAUD_MOST_CHANNELS * sizeof(float);

UINT32 mask_of(UINT32 channels)
{
    static const UINT32 masks[] = { 0, 0x4, 0x3, 0x7, 0x107, 0x37, 0x3f }; // SPEAKER_* 那几位拼的
    return channels <= 6 ? masks[channels] : 0;
}
// 出来的声音什么样
struct Shape {
    UINT32 rate = 0, channels = 0, mask = 0;
    bool same(const Shape &o) const { return rate == o.rate && channels == o.channels; }
};

struct Guard {
    CRITICAL_SECTION *lock;
    explicit Guard(CRITICAL_SECTION *l) : lock(l) { EnterCriticalSection(l); }
    ~Guard() { LeaveCriticalSection(lock); }
};
template <class T> void drop(T *&p)
{
    if (p) p->Release();
    p = NULL;
}
// 能长大的一段字节；要不到内存答 false，原来的还在。data 是还剩的从哪起：从前头扔的时候只挪这个数，不够地方了再把剩下的搬到头上，
// 不然一份里装着几万帧的，每帧都搬一遍后面所有的
struct Bytes {
    BYTE *base = NULL, *data = NULL;
    size_t size = 0, room = 0; // room：从 base 起一共多大
    ~Bytes() { free(base); }
    bool add(const BYTE *from, size_t bytes)
    {
        if (!size) data = base;
        const size_t gone = (size_t)(data - base);
        if (bytes > room - gone - size) {
            if (bytes <= room - size && size <= gone) memcpy(base, data, size); // 剩下的比扔掉的少才搬：搬的总数不超过扔的
            else {
                const size_t want = std::max(size + bytes, size * 2);
                BYTE *bigger = want < bytes ? NULL : (BYTE *)malloc(want);
                if (!bigger) return false;
                if (size) memcpy(bigger, data, size);
                free(base), base = bigger, room = want;
            }
            data = base;
        }
        if (bytes) memcpy(data + size, from, bytes);
        size += bytes;
        return true;
    }
    void skip(size_t bytes) { data += bytes, size -= bytes; }
};
// 解出来的一帧
struct Heard {
    float at[KAUD_MOST_FRAMES * KAUD_MOST_CHANNELS];
    UINT32 frames = 0;
    bool broken = false; // 给它的那份样本上写着「和前面接不上」
};

struct Decoder final : IMFTransform {
    LONG refs = 1;
    CRITICAL_SECTION lock;
    IMFAttributes *attributes = NULL;
    IMFMediaType *input = NULL, *output = NULL;
    bool headed = false;    // 每帧带着 ADTS 的头
    aac::Config config;     // 流的配置；带头的换了头就跟着换
    Shape told, heard, out; // 跟程序说的原样是哪样；流里真是哪样；程序挑了哪样
    bool floating = false;

    uint64_t stream = 0; // Mac 那一半的解码器；没有好的一帧以前随时重开
    UINT32 kind = 0;     // 照哪种开的：KAUD_*
    UINT32 opened = 0;   // 它一格出几个声道
    bool checked = false; // 流里真是哪样已经知道，和挑的输出也对过了
    bool known = false;   // 开着的这个解出过好的一帧：heard 就是流里真的那样

    // 手上还没解的一份；带头的是攒着的一串，里头可能有好几帧、半帧
    Bytes data;
    bool given = false, empty = false; // given：刚收下、还没看过；empty：它一个字节都没有，取的时候答错，一直占着，要冲掉才走（empty_input）
    bool given_broken = false;         // 样本上写着「和前面接不上」
    LONGLONG given_time = none;
    UINT32 before = 0;    // 带头的：收下它的时候，前面有几帧还没交
    bool synced = false;  // 攒着的那一串正好从一帧的头上开始

    // 解好的晚一帧才交：held 是等着交的，fresh 是刚解的
    Heard *held = NULL, *fresh = NULL;
    bool holding = false;
    bool draining = false; // 说了后面没有了，held 不用再等
    bool drained = false;  // 排干以后没冲过，解码器还停在末尾：再给就先出一帧尾巴，再排不出东西（again_drain、drain_twice）
    Bytes last;            // 最近一帧好的，后面坏了拿它补
    unsigned patched = 0;  // 连着补了几份
    LONGLONG stamp = 0, next = 0; // stamp：前一份样本说的时候；next：照前一份往下数的时候
    bool stamped = false;
    bool looked = true; // 这以后又来取、又什么都没有的，才在 dwStatus 里写「没有样本」

    Decoder() { InitializeCriticalSection(&lock), InterlockedIncrement(&objects); }
    ~Decoder()
    {
        shut(), delete held, delete fresh;
        drop(attributes), drop(input), drop(output);
        DeleteCriticalSection(&lock), InterlockedDecrement(&objects);
    }
    HRESULT start()
    {
        held = new (std::nothrow) Heard, fresh = new (std::nothrow) Heard;
        if (!held || !fresh) return E_OUTOFMEMORY;
        const HRESULT hr = MFCreateAttributes(&attributes, 3);
        if (FAILED(hr)) return hr;
        attributes->SetUINT32(CODECAPI_AVDecAudioDualMono, eAVDecAudioDualMono_IsNotDualMono), attributes->SetUINT32(CODECAPI_AVDecAudioDualMonoReproMode, eAVDecAudioDualMonoReproMode_LEFT_MONO);
        attributes->SetUINT32(MFT_SUPPORT_DYNAMIC_FORMAT_CHANGE, 0);
        return table ? S_OK : E_FAIL;
    }
    void shut()
    {
        kaud_handle h = { stream };
        if (stream) call(KAUD_CLOSE, &h);
        stream = 0, checked = known = false;
    }
    // 后面的当从头来；手上那一份、说过的时候都留着（change_*）
    void restart()
    {
        kaud_handle h = { stream };
        if (stream) call(KAUD_RESET, &h);
        holding = draining = drained = false, patched = 0, last.size = 0;
    }
    void flush()
    {
        restart(), given = empty = given_broken = synced = stamped = false, looked = true, data.size = 0, stamp = next = 0, given_time = none;
    }

    // IUnknown
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (iid == IID_IMFAttributes) return attributes->QueryInterface(iid, out); // 真 Windows 直接问得到（faces）
        if (iid != IID_IUnknown && iid != IID_IMFTransform) return E_NOINTERFACE;
        *out = static_cast<IMFTransform *>(this), AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return (ULONG)InterlockedIncrement(&refs); }
    ULONG STDMETHODCALLTYPE Release() override
    {
        const ULONG left = (ULONG)InterlockedDecrement(&refs);
        if (!left) delete this;
        return left;
    }

    // IMFTransform
    HRESULT STDMETHODCALLTYPE GetStreamLimits(DWORD *in_least, DWORD *in_most, DWORD *out_least, DWORD *out_most) override
    {
        if (!in_least || !in_most || !out_least || !out_most) return E_POINTER;
        *in_least = *in_most = *out_least = *out_most = 1;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetStreamCount(DWORD *in, DWORD *out) override
    {
        if (!in || !out) return E_POINTER;
        *in = *out = 1;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetStreamIDs(DWORD, DWORD *, DWORD, DWORD *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetInputStreamInfo(DWORD id, MFT_INPUT_STREAM_INFO *info) override
    {
        if (!info) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        *info = {};
        info->dwFlags = MFT_INPUT_STREAM_WHOLE_SAMPLES | MFT_INPUT_STREAM_SINGLE_SAMPLE_PER_BUFFER | MFT_INPUT_STREAM_FIXED_SAMPLE_SIZE | MFT_INPUT_STREAM_HOLDS_BUFFERS;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetOutputStreamInfo(DWORD id, MFT_OUTPUT_STREAM_INFO *info) override
    {
        if (!info) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        *info = { MFT_OUTPUT_STREAM_WHOLE_SAMPLES, room_wanted, 0 };
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetAttributes(IMFAttributes **out) override
    {
        if (!out) return E_POINTER;
        (*out = attributes)->AddRef();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetInputStreamAttributes(DWORD, IMFAttributes **) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetOutputStreamAttributes(DWORD, IMFAttributes **) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE DeleteInputStream(DWORD) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE AddInputStreams(DWORD, DWORD *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetInputAvailableType(DWORD id, DWORD index, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        if (index >= std::size(taken)) return MF_E_NO_MORE_TYPES;
        const HRESULT hr = sound(*taken[index].sub, { 48000, 6, 0 }, 32, true, out);
        if (FAILED(hr) || *taken[index].sub != MFAudioFormat_AAC) return hr;
        const BYTE info[12] = { (BYTE)taken[index].payload }; // HEAACWAVEINFO 里 WAVEFORMATEX 后面的那一段
        (*out)->SetUINT32(MF_MT_AAC_PAYLOAD_TYPE, taken[index].payload), (*out)->SetUINT32(MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0);
        return (*out)->SetBlob(MF_MT_USER_DATA, info, sizeof info);
    }
    static HRESULT sound(const GUID &sub, const Shape &shape, UINT32 bits, bool plain, IMFMediaType **out)
    {
        IMFMediaType *type = NULL;
        const HRESULT hr = MFCreateMediaType(&type);
        if (FAILED(hr)) return hr;
        const UINT32 block = shape.channels * bits / 8;
        type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Audio), type->SetGUID(MF_MT_SUBTYPE, sub);
        type->SetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, shape.rate), type->SetUINT32(MF_MT_AUDIO_NUM_CHANNELS, shape.channels), type->SetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, bits);
        type->SetUINT32(MF_MT_AUDIO_BLOCK_ALIGNMENT, block), type->SetUINT32(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, shape.rate * block);
        if (plain) type->SetUINT32(MF_MT_AUDIO_PREFER_WAVEFORMATEX, 1);
        else type->SetUINT32(MF_MT_AUDIO_CHANNEL_MASK, shape.mask);
        *out = type;
        return S_OK;
    }
    // 先是原样的，浮点在前；多于两个声道的，后面还有折成立体声的（output_*_*）
    HRESULT STDMETHODCALLTYPE GetOutputAvailableType(DWORD id, DWORD index, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        if (index >= (told.channels > 2 ? 4u : 2u)) return MF_E_NO_MORE_TYPES;
        const Shape shape = index < 2 ? told : Shape{ told.rate, 2, 0 };
        const HRESULT hr = index % 2 ? sound(MFAudioFormat_PCM, shape, 16, shape.channels <= 2, out) : sound(MFAudioFormat_Float, shape, 32, shape.channels <= 2, out);
        return SUCCEEDED(hr) ? (*out)->SetUINT32(MF_MT_ALL_SAMPLES_INDEPENDENT, 1) : hr;
    }
    static HRESULT audio(IMFMediaType *type, GUID &sub)
    {
        GUID major = {};
        UINT32 count = 0;
        if (SUCCEEDED(type->GetCount(&count)) && !count) return E_INVALIDARG; // 什么都没写的（input_odd、output_odd）
        if (FAILED(type->GetGUID(MF_MT_MAJOR_TYPE, &major)) || major != MFMediaType_Audio || FAILED(type->GetGUID(MF_MT_SUBTYPE, &sub))) return MF_E_INVALIDMEDIATYPE;
        return S_OK;
    }
    // 看得懂就把流的配置、原样写出来
    static HRESULT understand(IMFMediaType *type, bool &headed, aac::Config &config, Shape &shape)
    {
        GUID sub = {};
        BYTE blob[1024];
        UINT32 bytes = 0, payload = 0, skip = 0;
        const HRESULT hr = audio(type, sub);
        if (FAILED(hr)) return hr;
        if (FAILED(type->GetBlobSize(MF_MT_USER_DATA, &bytes))) bytes = 0;
        if (bytes > sizeof blob || (bytes && FAILED(type->GetBlob(MF_MT_USER_DATA, blob, sizeof blob, NULL)))) return MF_E_INVALIDMEDIATYPE;
        if (sub == MFAudioFormat_AAC) { // 前面 12 个字节是 HEAACWAVEINFO 的尾巴，头两个字节说怎么装的
            if (bytes < 12) return MF_E_INVALIDMEDIATYPE;
            payload = MFGetAttributeUINT32(type, MF_MT_AAC_PAYLOAD_TYPE, blob[0] | blob[1] << 8), skip = 12;
            if (payload > 1) return MF_E_INVALIDMEDIATYPE;
        } else if (sub == MFAudioFormat_ADTS) payload = 1, skip = std::min<UINT32>(bytes, 12);
        else if (sub != raw_aac || !bytes) return MF_E_INVALIDMEDIATYPE;
        headed = payload == 1;

        const UINT32 rate = MFGetAttributeUINT32(type, MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000);
        UINT32 channels = MFGetAttributeUINT32(type, MF_MT_AUDIO_NUM_CHANNELS, 0), mask = 0;
        if (!channels) channels = 2; // 没说的当两个，不看配置里写的（input_channels_config_1_unsaid）
        if (channels > 6) return MF_E_INVALIDMEDIATYPE;
        shape = { rate, channels, mask_of(channels) };
        if (SUCCEEDED(type->GetUINT32(MF_MT_AUDIO_CHANNEL_MASK, &mask)) && mask) {
            if (mask != (channels == 4 ? 0x33 : shape.mask)) return MF_E_INVALIDMEDIATYPE; // 四声道列出来的是 0x107，收的却是 0x33（input_mask_four_*）
            shape.mask = mask;
        }
        if (bytes > skip) { // 有配置的，采样率听配置的
            if (!aac::parse(blob + skip, bytes - skip, config)) return MF_E_INVALIDMEDIATYPE;
            shape.rate = aac::rates[config.rate];
            // 核心不到 24000 赫兹的，多半暗含着 SBR：先照翻倍说，等见着头一帧再改口（play_r22050）
            if (config.sbr || shape.rate <= 24000) shape.rate = config.sbr ? config.full : shape.rate * 2, shape.channels = std::max(channels, 2u), shape.mask = channels == 1 ? 0 : shape.mask;
        } else {
            config = {}, config.channels = channels;
            while (config.rate < aac::rate_count && aac::rates[config.rate] != rate) config.rate++;
            if (config.rate == aac::rate_count) return MF_E_INVALIDMEDIATYPE;
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetInputType(DWORD id, IMFMediaType *type, DWORD flags) override
    {
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        const bool only_test = flags & MFT_SET_TYPE_TEST_ONLY; // 别的标志不管（input_odd）
        if (!type) {
            Guard hold(&lock);
            if (!only_test) drop(input), shut(), flush(); // 挑好的输出还问得到（clear_input）
            return S_OK;
        }
        bool with_head = false;
        aac::Config said;
        Shape shape;
        IMFMediaType *copy = NULL;
        HRESULT hr = understand(type, with_head, said, shape);
        if (FAILED(hr) || only_test) return hr;
        if (FAILED(hr = MFCreateMediaType(&copy))) return hr;
        if (FAILED(hr = type->CopyAllItems(copy))) return copy->Release(), hr;
        Guard hold(&lock);
        // 输出要重挑；解好没交的扔掉，手上那一份、说过的时候还留着（change_*）
        drop(input), drop(output), shut(), restart(), synced = false;
        input = copy, headed = with_head, config = said, told = shape;
        return S_OK;
    }
    // 照 WAVEFORMATEX 那一套比：没带掩码、说了要不带扩展的，或者两个声道以内的 16 位整数，是不带扩展的；别的带扩展（output_float_*、output_pcm_*）
    HRESULT allows(IMFMediaType *type, bool &is_float, Shape &shape) const
    {
        GUID sub = {};
        UINT32 mask = 0;
        const HRESULT hr = audio(type, sub);
        if (FAILED(hr)) return hr;
        is_float = sub == MFAudioFormat_Float;
        shape = { MFGetAttributeUINT32(type, MF_MT_AUDIO_SAMPLES_PER_SECOND, 0), MFGetAttributeUINT32(type, MF_MT_AUDIO_NUM_CHANNELS, 0), 0 };
        if ((!is_float && sub != MFAudioFormat_PCM) || MFGetAttributeUINT32(type, MF_MT_AUDIO_BITS_PER_SAMPLE, 0) != (is_float ? 32 : 16)) return MF_E_INVALIDMEDIATYPE;
        if (shape.rate != told.rate || (shape.channels != told.channels && (shape.channels != 2 || told.channels < 2))) return MF_E_INVALIDMEDIATYPE;
        const bool masked = SUCCEEDED(type->GetUINT32(MF_MT_AUDIO_CHANNEL_MASK, &mask)), plain = !masked && (MFGetAttributeUINT32(type, MF_MT_AUDIO_PREFER_WAVEFORMATEX, 0) || (!is_float && shape.channels <= 2));
        shape.mask = shape.channels > 2 ? told.mask : mask_of(shape.channels);
        if (plain ? shape.channels > 2 : is_float && shape.channels <= 2) return MF_E_INVALIDMEDIATYPE;
        return masked && mask != shape.mask ? MF_E_INVALIDMEDIATYPE : S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetOutputType(DWORD id, IMFMediaType *type, DWORD flags) override
    {
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        const bool only_test = flags & MFT_SET_TYPE_TEST_ONLY;
        Guard hold(&lock);
        if (!type) {
            if (!only_test) drop(output);
            return S_OK;
        }
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        bool is_float = false;
        Shape shape;
        IMFMediaType *copy = NULL;
        HRESULT hr = allows(type, is_float, shape);
        if (FAILED(hr) || only_test) return hr;
        if (FAILED(hr = MFCreateMediaType(&copy))) return hr;
        if (FAILED(hr = type->CopyAllItems(copy))) return copy->Release(), hr;
        // 换了采样率、几个声道，解好没交的就不要了，流里真是哪样也重新对一遍（rechoose_*）；只换位数的接着出（change_output_*）
        if (!shape.same(out)) restart(), checked = false;
        drop(output), output = copy, out = shape, floating = is_float;
        return S_OK;
    }
    static HRESULT current(IMFMediaType *type, IMFMediaType **out)
    {
        *out = NULL;
        if (!type) return MF_E_TRANSFORM_TYPE_NOT_SET;
        const HRESULT hr = MFCreateMediaType(out);
        return SUCCEEDED(hr) ? type->CopyAllItems(*out) : hr;
    }
    HRESULT STDMETHODCALLTYPE GetInputCurrentType(DWORD id, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        return current(input, out);
    }
    HRESULT STDMETHODCALLTYPE GetOutputCurrentType(DWORD id, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        return current(output, out);
    }
    HRESULT STDMETHODCALLTYPE GetInputStatus(DWORD id, DWORD *flags) override
    {
        if (!flags) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        *flags = busy() || (draining && holding) ? 0 : MFT_INPUT_STATUS_ACCEPT_DATA;
        return S_OK;
    }
    // 手上有东西就答有，不管够不够出一份（feed_once 头一帧）
    HRESULT STDMETHODCALLTYPE GetOutputStatus(DWORD *flags) override
    {
        if (!flags) return E_POINTER;
        Guard hold(&lock);
        if (!input || !output) return MF_E_TRANSFORM_TYPE_NOT_SET;
        *flags = busy() || (draining && holding) ? MFT_OUTPUT_STATUS_SAMPLE_READY : 0;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetOutputBounds(LONGLONG, LONGLONG) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE ProcessEvent(DWORD, IMFMediaEvent *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE ProcessMessage(MFT_MESSAGE_TYPE message, ULONG_PTR) override
    {
        Guard hold(&lock);
        if (message == MFT_MESSAGE_COMMAND_FLUSH) flush();
        // 排过一回、没冲过的，再排什么也不出（drain_twice）
        if (message == MFT_MESSAGE_COMMAND_DRAIN) draining = !drained && (holding || busy()), looked = false;
        return S_OK; // 别的都答好，不认得的也一样（fresh_*）
    }

    // 手上有没解的：不带头的是一份，带头的是攒着的里头还有整帧
    bool busy() const
    {
        aac::Header head;
        size_t junk = 0;
        return given || (headed && whole(head, junk));
    }
    // 攒着的那一串里下一帧从哪起：junk 是前面该扔的。答 false 是还不够一帧
    bool whole(aac::Header &head, size_t &junk) const
    {
        for (junk = 0; data.size - junk >= aac::header_bytes; junk++) {
            const BYTE *at = data.data + junk;
            if (!aac::parse(at, head)) continue;
            const size_t left = data.size - junk;
            if (head.size > left) return false;
            // 半路上找着的头，后面跟着的也得是头才信
            if ((synced && !junk) || left - head.size < 2 || (at[head.size] == 0xff && (at[head.size + 1] & 0xf6) == 0xf0)) return true;
        }
        return false;
    }

    HRESULT STDMETHODCALLTYPE ProcessInput(DWORD id, IMFSample *sample, DWORD) override
    {
        if (!sample) return E_INVALIDARG;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET; // 输出还没挑好也收（pick_later）
        if (busy() || (draining && holding)) return MF_E_NOTACCEPTING;
        IMFMediaBuffer *buffer = NULL;
        BYTE *from = NULL;
        DWORD bytes = 0;
        if (!headed) data.size = 0;
        const size_t had = data.size;
        // 没有块的也收下，取的时候再说坏了（wrong_ways）
        if (SUCCEEDED(sample->ConvertToContiguousBuffer(&buffer))) {
            HRESULT hr = buffer->Lock(&from, NULL, &bytes);
            if (SUCCEEDED(hr)) hr = data.add(from, bytes) ? S_OK : E_OUTOFMEMORY, buffer->Unlock();
            buffer->Release();
            if (FAILED(hr)) return hr;
        }
        LONGLONG time = none;
        const bool timed = SUCCEEDED(sample->GetSampleTime(&time));
        if (timed || !headed) given_time = timed ? time : none, before = (holding || drained) + (synced && had);
        given = true, empty = !bytes, given_broken = MFGetAttributeUINT32(sample, MFSampleExtension_Discontinuity, 0) != 0 || given_broken;
        return S_OK;
    }
    LONGLONG length(UINT32 frames) const { return out.rate ? (frames * 10000000ll + out.rate / 2) / out.rate : 0; }

    // 照现在的配置开一个；implied：流里暗含着 SBR
    bool open(bool implied)
    {
        const UINT32 rate = aac::rates[config.rate];
        if (!config.channels || config.channels > 6) return false; // 声道写在流里的（PCE）、七个以上的没做
        kind = (config.sbr ? config.full == rate * 2 : implied) ? config.channels == 1 ? KAUD_PS : KAUD_SBR : KAUD_LC; // 一个声道的总当可能有 PS，出两个（play_he_mono）
        kaud_open a = { 0, config.rate, config.channels, kind, 0 };
        if (!call(KAUD_OPEN, &a) || !a.stream) return false;
        stream = a.stream, opened = a.out;
        heard = { kind == KAUD_LC ? rate : rate * 2, opened, opened == told.channels ? told.mask : mask_of(opened) };
        return true;
    }
    // 好的一帧里头，暗含的 SBR 有没有和开的时候不一样了：不带头的只会从没有变成有，带头的两边都会（mixed_*）
    bool turned(const BYTE *frame, size_t bytes)
    {
        if (config.sbr || aac::rates[config.rate] > 24000 || (kind != KAUD_LC && !headed)) return false;
        kaud_sniff look = { address(frame), (uint32_t)bytes, config.rate, config.channels, 0 };
        return call(KAUD_SNIFF, &look) && (look.found != 0) != (kind != KAUD_LC);
    }
    // 解一帧放进 fresh；bytes 是 0：没有声音的一帧
    bool decode(const BYTE *frame, size_t bytes)
    {
        kaud_decode a = { stream, address(frame), address(fresh->at), (uint32_t)bytes, 0 };
        fresh->frames = call(KAUD_DECODE, &a) ? a.frames : 0, fresh->broken = false;
        return fresh->frames != 0;
    }
    static void quiet(Heard *one, UINT32 frames, UINT32 channels) { one->frames = frames, one->broken = false, std::fill(one->at, one->at + frames * channels, 0.f); }

    enum Turn {
        Dropped, // 这一帧当没给过
        Kept,    // 在 fresh 里，还没有能交的
        Ready,   // held 能交了，fresh 接着等
        Last,    // held 能交了，后面从头来
        Changed, // 要程序重挑输出；这一帧没动，挑好了再来
    };
    // 声道不一样，可是挑的正好是真的那样，就不用改口（play_stereo_said_six_down）
    bool differs() const { return heard.rate != out.rate || (heard.channels != told.channels && heard.channels != out.channels); }
    // 手上的一帧（去了头的）
    Turn turn(const BYTE *frame, size_t bytes)
    {
        if (drained && !holding && stream) decode(NULL, 0), std::swap(held, fresh), holding = held->frames != 0; // 排干以后的那一帧尾巴
        // 半路改挑过、解码器还开着的：流里是什么早知道了，不合的先改口。不关了重开，前一帧的窗形要留着（rechoose_up_sound）
        if (stream && !checked && known && differs()) return told = heard, drop(output), Changed;
        // 有 SBR 的，里头一个声道也没有的一帧当没给过（broken_he_ones、broken_he_fill_end）；没有 SBR 的、只有一个字节的照坏的补（broken_ones、broken_he_only_end）
        if (stream && kind != KAUD_LC && bytes > 1 && aac::empty(frame, bytes)) return Dropped;
        if (!bytes || (!stream && !open(false)) || !decode(frame, bytes)) {
            // 头一帧好的还没来，坏的就当没有（broken_first_*）
            if (!checked || !holding) return Dropped;
            // 后面坏了的补一帧，时间不断。真 Windows 怎么补的没有公开说法，解出来像照前一帧的频谱再来一遍，连着坏就一份比一份轻，
            // 第七份压到没有（fade_*）。这儿拿前一帧再解，响度照那边量到的往下压
            static const float down[] = { 1, 1, .5f, .37f, .27f, .19f, .13f, 0 };
            constexpr unsigned most = sizeof down / sizeof *down - 1;
            if (patched == most || (!(patched + 1 < most && last.size && decode(last.data, last.size)) && !decode(NULL, 0))) quiet(fresh, held->frames, opened);
            const UINT32 all = fresh->frames * opened;
            for (UINT32 i = 0; patched && patched < most && i < all; i++) fresh->at[i] *= down[patched] + (down[patched + 1] - down[patched]) * (float)i / (float)all;
            patched = std::min(patched + 1, most);
            return Ready;
        }
        if (turned(frame, bytes)) {
            const bool now = kind == KAUD_LC;
            if (shut(), !open(now) || !decode(frame, bytes)) return shut(), Dropped;
        }
        if (!checked) {
            // 流里真的和说好的不一样：先改口（play_r22050、play_mono_said_two）
            if (differs()) return shut(), told = heard, drop(output), Changed;
            checked = known = true;
        }
        patched = 0, last.size = 0, last.add(frame, bytes);
        if (drained && !holding) quiet(held, fresh->frames, opened), holding = true; // 半路换了样子的，尾巴没处解了
        return holding ? Ready : Kept;
    }
    // 样本上写着「和前面接不上」的，标在它那一帧上；写在头一帧上的，真 Windows 标在第二份上（times_marked_first、adts_marked_*）
    void mark(Turn now)
    {
        if (now != Kept) fresh->broken = given_broken, given_broken = false;
    }
    // 不带头的：手上那一份就是一帧
    Turn bare(LONGLONG &time)
    {
        const Turn now = turn(data.data, data.size);
        if (now == Changed) return now;
        const bool timed = given_time != none;
        given = false, time = timed ? stamp : next, mark(now);
        // 说了时候的：交了一份的记下来，留给下一份；没交的，头一回才记（times_*、change_*）
        if (timed && now != Dropped && (now == Ready || !stamped)) next = stamp = given_time, stamped = true;
        return now;
    }
    // 带头的：攒着的里头的下一帧。前面调过 whole
    Turn with_head(const aac::Header &head, size_t junk, LONGLONG &time)
    {
        if (junk) data.skip(junk);
        synced = true;
        if (head.rate != config.rate || head.channels != config.channels) {
            const bool halfway = checked;
            shut(), config = {}, config.rate = head.rate, config.channels = head.channels;
            if (halfway) { // 半路换了样子：等着的交出去，这一帧不要，后面从头来（adts_to_*）
                data.skip(head.size), last.size = 0;
                if (!holding) return Dropped;
                return time = heads(), Last;
            }
        }
        const Turn now = turn(data.data + head.head, head.kind == 2 && head.blocks == 1 ? head.size - head.head : 0); // 不是 LC 的、一帧里装着好几块的没做，当坏的
        if (now == Changed) return now;
        data.skip(head.size), mark(now);
        if (now == Ready) time = heads();
        return now;
    }
    // 带头的这一份什么时候：样本说的是它开头的时候，那以前还有几帧没交就往回数几帧；没说的接着数（adts_pieces_*、adts_pairs）
    LONGLONG heads()
    {
        const LONGLONG time = given_time != none ? given_time - length(held->frames) * before : next;
        return given_time = none, time;
    }

    // 交一份：held 里的写进程序的样本
    HRESULT hand(IMFSample *sample, LONGLONG time)
    {
        IMFMediaBuffer *buffer = NULL;
        BYTE *to = NULL;
        const LONGLONG lasts = length(held->frames);
        next = time + lasts;
        HRESULT hr = sample->GetBufferByIndex(0, &buffer);
        if (FAILED(hr)) return hr;
        if (SUCCEEDED(hr = buffer->Lock(&to, NULL, NULL))) {
            write(to), buffer->Unlock();
            hr = buffer->SetCurrentLength(held->frames * out.channels * (floating ? 4 : 2));
        }
        buffer->Release();
        if (FAILED(hr)) return hr;
        sample->SetSampleTime(time), sample->SetSampleDuration(lasts), sample->SetUINT32(MFSampleExtension_CleanPoint, 1);
        if (held->broken) sample->SetUINT32(MFSampleExtension_Discontinuity, 1);
        return S_OK;
    }
    void write(BYTE *to) const
    {
        // 折成立体声：中间的、后面的乘 0.707 加进来，低音不要，也不往下压（拿真 Windows 的原样和折好的求出来的系数，剩下不到百分之一格）
        const UINT32 from = opened, n = out.channels;
        const float *at = held->at, side = .707f;
        for (UINT32 i = 0; i < held->frames; i++, at += from) {
            float folded[KAUD_MOST_CHANNELS] = {}; // 挑的比流里的多不会走到这儿（turn 里先改口），走到了也只是多出几个没声音的
            const float *now = at;
            if (from != n) {
                const float middle = at[2] * side, left = from == 3 ? 0 : from == 4 ? at[3] : at[from - 2], right = from == 3 ? 0 : at[from - 1];
                folded[0] = at[0] + middle + left * side, folded[1] = at[1] + middle + right * side, now = folded;
            }
            if (floating) memcpy(to, now, n * 4), to += n * 4;
            else
                for (UINT32 c = 0; c < n; c++, to += 2) {
                    const float full = std::min(32767.f, std::max(-32768.f, now[c] * 32768));
                    const short value = (short)(full + (full < 0 ? -.5f : .5f)); // 四舍五入，正好半格的往离零远的那边（pcm_*）
                    memcpy(to, &value, 2);
                }
        }
    }

    HRESULT nothing(MFT_OUTPUT_DATA_BUFFER *into)
    {
        if (looked) into->dwStatus = MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE;
        return looked = true, MF_E_TRANSFORM_NEED_MORE_INPUT;
    }
    HRESULT STDMETHODCALLTYPE ProcessOutput(DWORD, DWORD count, MFT_OUTPUT_DATA_BUFFER *into, DWORD *status) override
    {
        if (!into || !status) return E_POINTER;
        if (count != 1) return E_INVALIDARG;
        if (into->dwStreamID) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        *status = into->dwStatus = 0;
        if (!input || !output) return MF_E_TRANSFORM_TYPE_NOT_SET;
        if (!into->pSample) return E_INVALIDARG;
        DWORD buffers = 0, room = 0;
        IMFMediaBuffer *buffer = NULL;
        // 样本里要正好一块；不是的，手上的东西还在（odd_samples）
        if (FAILED(into->pSample->GetBufferCount(&buffers)) || buffers != 1 || FAILED(into->pSample->GetBufferByIndex(0, &buffer))) return E_FAIL;
        buffer->GetMaxLength(&room), buffer->Release();
        if (given && empty) return E_FAIL;

        Turn now = Dropped;
        LONGLONG time = 0;
        if (given) looked = false;
        for (;;) {
            aac::Header head;
            size_t junk = 0;
            const bool some = headed ? whole(head, junk) : given;
            if (headed) given = false;
            if (!some) {
                if (junk) data.skip(junk), synced = false;
                break;
            }
            now = headed ? with_head(head, junk, time) : bare(time);
            if (now == Kept) std::swap(held, fresh), holding = true;
            if (now > Kept) break;
        }
        if (now == Changed) return into->dwStatus = MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE, *status = 0, MF_E_TRANSFORM_STREAM_CHANGE;
        const bool rest = now <= Kept && draining && holding; // 后面没有了，等着的那一份
        if (now <= Kept) draining = false;
        if (now <= Kept && !rest) return nothing(into);
        // 地方不够写最大的一份：真 Windows 答还要，解好的就没了，后面从头来（room_*）
        if (room < room_wanted) return flush(), nothing(into), looked = false, MF_E_TRANSFORM_NEED_MORE_INPUT;
        if (rest) time = headed ? heads() : next;
        const HRESULT hr = hand(into->pSample, time);
        // 带头的总说后面可能还有，不带头的从来不说（adts_*、feed_once）
        looked = !headed || rest;
        if (!looked) into->dwStatus = MFT_OUTPUT_DATA_BUFFER_INCOMPLETE;
        if (now == Ready) std::swap(held, fresh), holding = true;
        else holding = false, drained = true;
        return hr;
    }
};

struct Factory final : IClassFactory {
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (iid != IID_IUnknown && iid != IID_IClassFactory) return E_NOINTERFACE;
        return *out = this, AddRef(), S_OK;
    }
    // 只有这一个，不放掉；有人拿着就算进 objects，不然 COM 收没人用的 dll 时把它一起收走，再拿它造就崩（DllCanUnloadNow 的文档，factory_*_held）
    ULONG STDMETHODCALLTYPE AddRef() override { return (ULONG)InterlockedIncrement(&objects); }
    ULONG STDMETHODCALLTYPE Release() override { return (ULONG)InterlockedDecrement(&objects); }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown *outer, REFIID iid, void **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (outer) return CLASS_E_NOAGGREGATION;
        Decoder *made = new (std::nothrow) Decoder;
        if (!made) return E_OUTOFMEMORY;
        HRESULT hr = made->start();
        if (SUCCEEDED(hr)) hr = made->QueryInterface(iid, out);
        made->Release();
        return hr;
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL on) override
    {
        on ? InterlockedIncrement(&objects) : InterlockedDecrement(&objects);
        return S_OK;
    }
} factory;

const WCHAR class_key[] = L"CLSID\\{32D186A7-218F-4C75-8876-DD77273A8999}";
} // namespace

extern "C" HRESULT STDMETHODCALLTYPE DllGetClassObject(REFCLSID clsid, REFIID iid, void **out)
{
    if (!out) return E_POINTER;
    *out = NULL;
    return clsid == CLSID_CMSAACDecMFT ? factory.QueryInterface(iid, out) : CLASS_E_CLASSNOTAVAILABLE;
}
extern "C" HRESULT STDMETHODCALLTYPE DllCanUnloadNow() { return objects ? S_FALSE : S_OK; }

// 新建环境时登记：COM 的类，和媒体框架的解码器表。32 位的那一份登记在 32 位的那一半里，路径写的也是 system32，系统自己转到 syswow64
extern "C" HRESULT STDMETHODCALLTYPE DllRegisterServer()
{
    static const WCHAR name[] = L"Microsoft AAC Audio Decoder MFT", file[] = L"C:\\windows\\system32\\msauddecmft.dll", both[] = L"Both";
    HKEY key, server;
    if (RegCreateKeyExW(HKEY_CLASSES_ROOT, class_key, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) return E_FAIL;
    LONG wrong = RegSetValueExW(key, NULL, 0, REG_SZ, (const BYTE *)name, sizeof name);
    if (!wrong) wrong = RegCreateKeyExW(key, L"InprocServer32", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &server, NULL);
    if (!wrong) {
        wrong = RegSetValueExW(server, NULL, 0, REG_SZ, (const BYTE *)file, sizeof file);
        if (!wrong) wrong = RegSetValueExW(server, L"ThreadingModel", 0, REG_SZ, (const BYTE *)both, sizeof both);
        RegCloseKey(server);
    }
    RegCloseKey(key);
    if (wrong) return E_FAIL;
    // 名字和两张类型表照真 Windows 的（registered）；程序有按名字找的
    MFT_REGISTER_TYPE_INFO in[] = { { MFMediaType_Audio, MFAudioFormat_AAC }, { MFMediaType_Audio, raw_aac }, { MFMediaType_Audio, MFAudioFormat_ADTS } }, out[] = { { MFMediaType_Audio, MFAudioFormat_Float }, { MFMediaType_Audio, MFAudioFormat_PCM } };
    WCHAR shown[std::size(name)];
    std::copy(std::begin(name), std::end(name), shown);
    return MFTRegister(CLSID_CMSAACDecMFT, MFT_CATEGORY_AUDIO_DECODER, shown, MFT_ENUM_FLAG_SYNCMFT, (UINT32)std::size(in), in, (UINT32)std::size(out), out, NULL);
}
extern "C" HRESULT STDMETHODCALLTYPE DllUnregisterServer()
{
    RegDeleteTreeW(HKEY_CLASSES_ROOT, class_key);
    return MFTUnregister(CLSID_CMSAACDecMFT);
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void *)
{
    if (why != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(self);
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    dispatch = ntdll ? (Dispatcher *)(void *)GetProcAddress(ntdll, "__wine_unix_call_dispatcher") : NULL;
    if (!dispatch || NtQueryVirtualMemory(GetCurrentProcess(), self, 1000, &table, sizeof table, NULL) < 0) table = 0;
    return TRUE;
}
