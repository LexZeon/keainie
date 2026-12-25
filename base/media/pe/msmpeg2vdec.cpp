// SPDX-License-Identifier: MIT
// Keainie 自己写的 H.264 解码器，Windows 那一半：媒体框架里的 CLSID_CMSH264DecoderMFT。画面在 Mac 那一半解（../unix/decode.mm）。
// 该怎么答照微软公开的文档（https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder 、
// https://learn.microsoft.com/en-us/windows/win32/medfound/basic-mft-processing-model ）和 tools/media-probe/h264.cpp 问真 Windows 得来的。
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <codecapi.h>
#include <strmif.h>
#include <wmcodecdsp.h>
#include <algorithm>
#include <cstdio>
#include <iterator>
#include <new>
#include "../kvid.h"

// 过桥照 Wine 的 unix 库那套办法，和 base/d3d12/pe/common.h 里的一样
extern "C" NTSTATUS NTAPI NtQueryVirtualMemory(HANDLE, LPCVOID, int, PVOID, SIZE_T, SIZE_T *);

namespace {
typedef NTSTATUS(WINAPI *Dispatcher)(uint64_t, unsigned, void *);
uint64_t table;
Dispatcher *dispatch;
LONG objects;

// 答 false：没接上 Mac 那一半
bool call(unsigned code, void *args) { return table && (*dispatch)(table, code, args) >= 0; }

// CODECAPI_AVLowLatencyMode，和 MF_LOW_LATENCY 同一个号
const GUID low_latency = { 0x9c27891a, 0xed7a, 0x40e1, { 0x88, 0xe8, 0xb2, 0x27, 0x27, 0xa0, 0x24, 0xee } };
const GUID *const outputs[] = { &MFVideoFormat_NV12, &MFVideoFormat_YV12, &MFVideoFormat_IYUV, &MFVideoFormat_I420, &MFVideoFormat_YUY2 };
const kvid_layout layouts[] = { KVID_NV12, KVID_YV12, KVID_I420, KVID_I420, KVID_YUY2 };
const MFT_REGISTER_TYPE_INFO taken[] = { { MFMediaType_Video, MFVideoFormat_H264 }, { MFMediaType_Video, MFVideoFormat_H264_ES } };

// 码流说的样子里，变了就要换输出格式的那些
struct Look {
    UINT32 wide = 1920, high = 1080, left = 0, top = 0, shown_wide = 1920, shown_high = 1080, aspect_x = 1, aspect_y = 1, full = 0, matrix = 0;
    bool operator==(const Look &o) const
    {
        return wide == o.wide && high == o.high && left == o.left && top == o.top && shown_wide == o.shown_wide && shown_high == o.shown_high && aspect_x == o.aspect_x && aspect_y == o.aspect_y && full == o.full && matrix == o.matrix;
    }
};

// 码流里的颜色矩阵编号（H.264 附录 E 表 E-5）换成 Media Foundation 的；2 是没说
UINT32 matrix_of(UINT32 said, UINT32 before)
{
    switch (said) {
    case 1: return MFVideoTransferMatrix_BT709;
    case 5: case 6: return MFVideoTransferMatrix_BT601;
    case 7: return MFVideoTransferMatrix_SMPTE240M;
    case 2: return before;
    default: return 0;
    }
}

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

struct Decoder final : IMFTransform, ICodecAPI {
    LONG refs = 1;
    CRITICAL_SECTION lock;
    IMFAttributes *attributes = NULL, *out_attributes = NULL;
    IMFMediaType *input = NULL, *output = NULL;
    uint64_t stream = 0;
    Look look;             // 现在说好的样子
    bool told = false;     // 码流说过了（说好的样子是从它来的）
    kvid_layout layout = KVID_NV12;
    kvid_pull held = {};   // 拿到了、还没给出去的那一幅
    bool changing = false; // 说了要换格式，等程序重设输出类型
    LONGLONG shown = KVID_NONE; // 上一幅什么时候放
    bool counting = false, drained = false; // counting：没说时间的已经从 0 数起了
    LONGLONG next = 0, length = 333667, gap = 0; // gap：没说放多久的，上一幅照时间差算出来多久

    Decoder() { InitializeCriticalSection(&lock), InterlockedIncrement(&objects); }
    ~Decoder()
    {
        forget();
        kvid_handle h = { stream, 0 };
        if (stream) call(KVID_CLOSE, &h);
        drop(attributes), drop(out_attributes), drop(input), drop(output);
        DeleteCriticalSection(&lock), InterlockedDecrement(&objects);
    }
    HRESULT start()
    {
        kvid_open open = {};
        HRESULT hr = MFCreateAttributes(&attributes, 9);
        if (SUCCEEDED(hr)) hr = MFCreateAttributes(&out_attributes, 0);
        if (FAILED(hr)) return hr;
        attributes->SetUINT32(MF_SA_D3D_AWARE, 1), attributes->SetUINT32(MF_SA_D3D11_AWARE, 1), attributes->SetUINT32(low_latency, 0), attributes->SetUINT32(MFT_DECODER_EXPOSE_OUTPUT_TYPES_IN_NATIVE_ORDER, 0);
        attributes->SetUINT32(CODECAPI_AVDecVideoAcceleration_H264, 1), attributes->SetUINT32(CODECAPI_AVDecVideoThumbnailGenerationMode, 0), attributes->SetUINT32(CODECAPI_AVDecVideoMaxCodedWidth, 8192);
        attributes->SetUINT32(CODECAPI_AVDecVideoMaxCodedHeight, 4320), attributes->SetUINT32(CODECAPI_AVDecNumWorkerThreads, 0xffffffff);
        if (!call(KVID_OPEN, &open)) return E_FAIL;
        stream = open.stream;
        return S_OK;
    }
    void forget()
    {
        kvid_handle h = { stream, held.picture };
        if (held.picture) call(KVID_DROP, &h);
        held = {};
    }

    // IUnknown
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (iid == IID_IUnknown || iid == IID_IMFTransform) *out = static_cast<IMFTransform *>(this);
        else if (iid == IID_ICodecAPI) *out = static_cast<ICodecAPI *>(this);
        else return E_NOINTERFACE;
        AddRef();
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
        info->dwFlags = MFT_INPUT_STREAM_WHOLE_SAMPLES | MFT_INPUT_STREAM_SINGLE_SAMPLE_PER_BUFFER | MFT_INPUT_STREAM_FIXED_SAMPLE_SIZE, info->cbSize = 4096;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetOutputStreamInfo(DWORD id, MFT_OUTPUT_STREAM_INFO *info) override
    {
        if (!info) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        info->dwFlags = MFT_OUTPUT_STREAM_WHOLE_SAMPLES | MFT_OUTPUT_STREAM_SINGLE_SAMPLE_PER_BUFFER | MFT_OUTPUT_STREAM_FIXED_SAMPLE_SIZE;
        info->cbSize = input ? look.wide * look.high * 2 : 1920 * 1088 * 2, info->cbAlignment = 0;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetAttributes(IMFAttributes **out) override
    {
        if (!out) return E_POINTER;
        (*out = attributes)->AddRef();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetInputStreamAttributes(DWORD, IMFAttributes **) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetOutputStreamAttributes(DWORD id, IMFAttributes **out) override
    {
        if (!out) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        (*out = out_attributes)->AddRef();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DeleteInputStream(DWORD) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE AddInputStreams(DWORD, DWORD *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetInputAvailableType(DWORD id, DWORD index, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        if (index >= std::size(taken)) return MF_E_NO_MORE_TYPES;
        const HRESULT hr = MFCreateMediaType(out);
        if (SUCCEEDED(hr)) (*out)->SetGUID(MF_MT_MAJOR_TYPE, taken[index].guidMajorType), (*out)->SetGUID(MF_MT_SUBTYPE, taken[index].guidSubtype);
        return hr;
    }
    HRESULT STDMETHODCALLTYPE GetOutputAvailableType(DWORD id, DWORD index, IMFMediaType **out) override
    {
        if (!out) return E_POINTER;
        *out = NULL;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        if (index >= std::size(outputs)) return MF_E_NO_MORE_TYPES;
        IMFMediaType *type = NULL;
        const HRESULT hr = MFCreateMediaType(&type);
        if (FAILED(hr)) return hr;
        const bool pairs = *outputs[index] == MFVideoFormat_YUY2;
        // 输入类型里说了的照抄，码流说过的盖上去
        static const GUID *const kept[] = { &MF_MT_VIDEO_PRIMARIES, &MF_MT_TRANSFER_FUNCTION, &MF_MT_VIDEO_CHROMA_SITING, &MF_MT_VIDEO_LIGHTING, &MF_MT_VIDEO_NOMINAL_RANGE, &MF_MT_YUV_MATRIX, &MF_MT_INTERLACE_MODE, &MF_MT_VIDEO_ROTATION };
        type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive), type->SetUINT32(MF_MT_VIDEO_ROTATION, 0);
        for (const GUID *key : kept) {
            UINT32 value;
            if (SUCCEEDED(input->GetUINT32(*key, &value))) type->SetUINT32(*key, value);
        }
        UINT32 up = 30000, down = 1001;
        MFGetAttributeRatio(input, MF_MT_FRAME_RATE, &up, &down);
        type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), type->SetGUID(MF_MT_SUBTYPE, *outputs[index]);
        MFSetAttributeSize(type, MF_MT_FRAME_SIZE, look.wide, look.high), MFSetAttributeRatio(type, MF_MT_FRAME_RATE, up, down), MFSetAttributeRatio(type, MF_MT_PIXEL_ASPECT_RATIO, look.aspect_x, look.aspect_y);
        type->SetUINT32(MF_MT_DEFAULT_STRIDE, look.wide * (pairs ? 2 : 1)), type->SetUINT32(MF_MT_SAMPLE_SIZE, pairs ? look.wide * look.high * 2 : look.wide * look.high * 3 / 2);
        type->SetUINT32(MF_MT_FIXED_SIZE_SAMPLES, 1), type->SetUINT32(MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
        if (told) {
            MFVideoArea area = {};
            area.OffsetX.value = (short)look.left, area.OffsetY.value = (short)look.top, area.Area.cx = (LONG)look.shown_wide, area.Area.cy = (LONG)look.shown_high;
            for (const GUID *key : { &MF_MT_GEOMETRIC_APERTURE, &MF_MT_MINIMUM_DISPLAY_APERTURE, &MF_MT_PAN_SCAN_APERTURE }) type->SetBlob(*key, (const UINT8 *)&area, sizeof area);
            type->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, look.full ? MFNominalRange_0_255 : MFNominalRange_16_235);
            if (look.matrix) type->SetUINT32(MF_MT_YUV_MATRIX, look.matrix);
        }
        *out = type;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetInputType(DWORD id, IMFMediaType *type, DWORD flags) override
    {
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        if (flags & ~(DWORD)MFT_SET_TYPE_TEST_ONLY) return E_INVALIDARG;
        if (!type) { // 清掉；说好的输出还留着
            if (flags & MFT_SET_TYPE_TEST_ONLY) return S_OK;
            Guard hold(&lock);
            drop(input), reset();
            return S_OK;
        }
        GUID major = {}, sub = {};
        if (FAILED(type->GetGUID(MF_MT_MAJOR_TYPE, &major)) || FAILED(type->GetGUID(MF_MT_SUBTYPE, &sub))) return MF_E_ATTRIBUTENOTFOUND;
        if (major != MFMediaType_Video || (sub != MFVideoFormat_H264 && sub != MFVideoFormat_H264_ES)) return MF_E_INVALIDMEDIATYPE;
        if (flags & MFT_SET_TYPE_TEST_ONLY) return S_OK;
        Guard hold(&lock);
        IMFMediaType *mine = NULL;
        HRESULT hr = MFCreateMediaType(&mine);
        if (SUCCEEDED(hr)) hr = type->CopyAllItems(mine);
        if (FAILED(hr)) {
            drop(mine);
            return hr;
        }
        Look now;
        UINT32 x = 0, y = 0;
        if (FAILED(MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &x, &y)) || !x || !y) x = 1920, y = 1080;
        now.wide = now.shown_wide = (x + 1) & ~1u, now.high = now.shown_high = (y + 1) & ~1u;
        MFSetAttributeSize(mine, MF_MT_FRAME_SIZE, now.wide, now.high);
        if (SUCCEEDED(MFGetAttributeRatio(type, MF_MT_PIXEL_ASPECT_RATIO, &x, &y)) && x && y) now.aspect_x = x, now.aspect_y = y;
        now.full = MFGetAttributeUINT32(type, MF_MT_VIDEO_NOMINAL_RANGE, 0) == MFNominalRange_0_255, now.matrix = MFGetAttributeUINT32(type, MF_MT_YUV_MATRIX, 0);
        static const struct { const GUID *key; UINT32 value; } filled[] = { { &MF_MT_ALL_SAMPLES_INDEPENDENT, 0 }, { &MF_MT_AVG_BIT_ERROR_RATE, 0 }, { &MF_MT_COMPRESSED, 1 }, { &MF_MT_DEFAULT_STRIDE, 0 }, { &MF_MT_FIXED_SIZE_SAMPLES, 0 } };
        for (const auto &f : filled)
            if (FAILED(mine->GetItem(*f.key, NULL))) mine->SetUINT32(*f.key, f.value);
        drop(input), input = mine;
        // 换了输入，说好的输出就不算了；攒着的画也不要了
        drop(output), look = now, told = changing = false, reset();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetOutputType(DWORD id, IMFMediaType *type, DWORD flags) override
    {
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        if (flags & ~(DWORD)MFT_SET_TYPE_TEST_ONLY) return E_INVALIDARG;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        if (!type) {
            if (!(flags & MFT_SET_TYPE_TEST_ONLY)) drop(output);
            return S_OK;
        }
        GUID major = {}, sub = {};
        UINT32 x = 0, y = 0;
        if (FAILED(type->GetGUID(MF_MT_MAJOR_TYPE, &major)) || FAILED(type->GetGUID(MF_MT_SUBTYPE, &sub)) || FAILED(MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &x, &y))) return MF_E_ATTRIBUTENOTFOUND;
        size_t which = 0;
        while (which < std::size(outputs) && *outputs[which] != sub) which++;
        if (major != MFMediaType_Video || which == std::size(outputs) || x != look.wide || y != look.high) return MF_E_INVALIDMEDIATYPE;
        if (flags & MFT_SET_TYPE_TEST_ONLY) return S_OK;
        // 真 Windows 往程序给的那一份里添这两样，留的也是那一份
        type->SetUINT32(MF_MT_AVG_BIT_ERROR_RATE, 0), type->SetUINT32(MF_MT_COMPRESSED, 0);
        type->AddRef(), drop(output), output = type;
        layout = layouts[which], changing = false;
        UINT32 up = 0, down = 0;
        if (FAILED(MFGetAttributeRatio(type, MF_MT_FRAME_RATE, &up, &down)) || !up || !down)
            if (FAILED(MFGetAttributeRatio(input, MF_MT_FRAME_RATE, &up, &down)) || !up || !down) up = 30000, down = 1001;
        length = (LONGLONG)((10000000ull * down + up / 2) / up);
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
    bool ready()
    {
        kvid_handle h = { stream, 0 };
        return held.picture || (call(KVID_READY, &h) && h.value);
    }
    HRESULT STDMETHODCALLTYPE GetInputStatus(DWORD id, DWORD *flags) override
    {
        if (!flags) return E_POINTER;
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET;
        *flags = output && ready() ? 0 : MFT_INPUT_STATUS_ACCEPT_DATA;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetOutputStatus(DWORD *flags) override
    {
        if (!flags) return E_POINTER;
        Guard hold(&lock);
        if (!input || !output) return MF_E_TRANSFORM_TYPE_NOT_SET;
        *flags = ready() ? MFT_OUTPUT_STATUS_SAMPLE_READY : 0;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetOutputBounds(LONGLONG, LONGLONG) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE ProcessEvent(DWORD, IMFMediaEvent *) override { return E_NOTIMPL; }
    void reset()
    {
        kvid_handle h = { stream, 0 };
        forget(), call(KVID_FLUSH, &h), next = gap = 0, shown = KVID_NONE, counting = drained = false;
    }
    HRESULT STDMETHODCALLTYPE ProcessMessage(MFT_MESSAGE_TYPE message, ULONG_PTR param) override
    {
        Guard hold(&lock);
        kvid_handle h = { stream, 0 };
        switch (message) {
        case MFT_MESSAGE_SET_D3D_MANAGER:
            // 真 Windows：设备不会解视频（没有 ID3D11VideoDevice），或者给的不是设备管理器，都答「没有这种接口」，接着用内存里的样本。
            // 我们还不能把画直接解进程序的纹理，一律这么答：文档说程序该退回软件解码那条路
            return param ? E_NOINTERFACE : S_OK;
        case MFT_MESSAGE_COMMAND_FLUSH: reset(); break;
        case MFT_MESSAGE_COMMAND_DRAIN: call(KVID_DRAIN, &h), drained = true; break;
        default: break;
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE ProcessInput(DWORD id, IMFSample *sample, DWORD flags) override
    {
        if (id) return MF_E_INVALIDSTREAMNUMBER;
        if (!sample) return E_POINTER;
        if (flags) return E_INVALIDARG;
        Guard hold(&lock);
        if (!input) return MF_E_TRANSFORM_TYPE_NOT_SET; // 输出还没挑好也收，真 Windows 就是这样
        if (output && ready()) return MF_E_NOTACCEPTING;
        if (drained) drained = false, gap = 0, shown = KVID_NONE, counting = false, next = 0; // 排干以后是新的一段：和前一段隔多久不算数，没说时间的又从 0 数起
        IMFMediaBuffer *buffer = NULL;
        BYTE *data = NULL;
        DWORD bytes = 0;
        HRESULT hr = sample->ConvertToContiguousBuffer(&buffer);
        if (FAILED(hr)) return hr;
        if (SUCCEEDED(hr = buffer->Lock(&data, NULL, &bytes))) {
            LONGLONG time = KVID_NONE, lasts = KVID_NONE;
            GUID sub = {};
            if (FAILED(sample->GetSampleTime(&time))) time = KVID_NONE;
            if (FAILED(sample->GetSampleDuration(&lasts))) lasts = KVID_NONE;
            input->GetGUID(MF_MT_SUBTYPE, &sub);
            // 说是整幅的，真 Windows 切碎了给也照样解：平常都当切碎的，晚一幅出；程序说了要快（MF_LOW_LATENCY）才当整的，给完就解
            const bool whole = sub == MFVideoFormat_H264 && MFGetAttributeUINT32(attributes, low_latency, 0);
            kvid_push push = { stream, (uint64_t)(uintptr_t)data, (uint32_t)bytes, !whole, time, lasts };
            if (!call(KVID_PUSH, &push)) hr = E_FAIL;
            buffer->Unlock();
        }
        buffer->Release();
        return hr;
    }
    HRESULT STDMETHODCALLTYPE ProcessOutput(DWORD flags, DWORD count, MFT_OUTPUT_DATA_BUFFER *into, DWORD *status) override
    {
        if (!into || !status) return E_POINTER;
        if (count != 1 || flags & ~(DWORD)MFT_PROCESS_OUTPUT_DISCARD_WHEN_NO_BUFFER) return E_INVALIDARG;
        *status = 0;
        Guard hold(&lock);
        if (!input || !output) return MF_E_TRANSFORM_TYPE_NOT_SET;
        if (!held.picture) {
            held.stream = stream;
            if (!call(KVID_PULL, &held) || !held.picture) return MF_E_TRANSFORM_NEED_MORE_INPUT;
        }
        Look now;
        now.wide = held.wide, now.high = held.high, now.left = held.left, now.top = held.top, now.shown_wide = held.shown_wide, now.shown_high = held.shown_high;
        // 码流没说的宽高比、颜色矩阵，沿用前一段的（真 Windows 的 aspects）；头一段前面是输入类型里说的
        const bool said = held.aspect_x && held.aspect_y;
        now.aspect_x = said ? held.aspect_x : look.aspect_x, now.aspect_y = said ? held.aspect_y : look.aspect_y, now.full = held.full_range;
        now.matrix = matrix_of(held.matrix, look.matrix);
        if (!(now == look) || changing) {
            look = now, told = changing = true;
            into->dwStatus = MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE, *status = MFT_PROCESS_OUTPUT_STATUS_NEW_STREAMS;
            return MF_E_TRANSFORM_STREAM_CHANGE;
        }
        if (!into->pSample) return E_INVALIDARG; // 说了没地方放就扔掉的（DISCARD_WHEN_NO_BUFFER）也一样，画还留着
        IMFMediaBuffer *buffer = NULL;
        BYTE *data = NULL;
        DWORD room = 0;
        const DWORD need = layout == KVID_YUY2 ? look.wide * look.high * 2 : look.wide * look.high * 3 / 2;
        HRESULT hr = into->pSample->GetBufferByIndex(0, &buffer);
        if (FAILED(hr)) return hr;
        if (SUCCEEDED(hr = buffer->Lock(&data, &room, NULL))) {
            kvid_copy copy = { held.picture, (uint64_t)(uintptr_t)data, room, (uint32_t)layout, look.wide * (layout == KVID_YUY2 ? 2 : 1), 0 };
            if (room < need) hr = MF_E_BUFFERTOOSMALL;
            else if (!call(KVID_COPY, &copy) || !copy.bytes) hr = E_FAIL;
            buffer->Unlock();
            if (SUCCEEDED(hr)) hr = buffer->SetCurrentLength(copy.bytes);
        }
        buffer->Release();
        if (FAILED(hr)) return hr;
        // 没说放多久的：说了什么时候放，就看下一幅；还没有下一幅，看和上一幅隔多久；都不知道才照帧率
        const bool timed = held.time != KVID_NONE;
        const LONGLONG early = held.following != KVID_NONE ? held.time : shown, late = held.following != KVID_NONE ? held.following : held.time;
        const ULONGLONG apart = (ULONGLONG)late - (ULONGLONG)early; // 坏文件里的时间能差出 63 位去
        if (timed && early != KVID_NONE && late > early && apart <= INT64_MAX) gap = (LONGLONG)apart;
        if (timed) shown = held.time;
        const LONGLONG time = timed ? held.time : next, lasts = held.lasts > 0 ? held.lasts : timed && gap ? gap : length;
        // 没说时间的从 0 数起：前面说过的不算数，数起来以后说的才算（真 Windows 的 first_only、first_two）
        if (!timed) counting = true;
        if (counting) next = (LONGLONG)((ULONGLONG)time + (ULONGLONG)lasts);
        into->pSample->SetSampleTime(time), into->pSample->SetSampleDuration(lasts);
        into->pSample->SetUINT32(MFSampleExtension_CleanPoint, held.clean != 0), into->pSample->SetUINT32(MFSampleExtension_Interlaced, held.field != 0), into->pSample->SetUINT32(MFSampleExtension_Discontinuity, 0);
        forget();
        return S_OK;
    }

    // ICodecAPI：开关都在属性里，两边改的是同一份
    static bool known(const GUID *api)
    {
        return api && (*api == low_latency || *api == CODECAPI_AVDecVideoAcceleration_H264 || *api == CODECAPI_AVDecVideoThumbnailGenerationMode || *api == CODECAPI_AVDecVideoMaxCodedWidth || *api == CODECAPI_AVDecVideoMaxCodedHeight ||
                       *api == CODECAPI_AVDecNumWorkerThreads);
    }
    HRESULT STDMETHODCALLTYPE IsSupported(const GUID *api) override { return known(api) ? S_OK : E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE IsModifiable(const GUID *api) override { return known(api) ? S_OK : S_FALSE; }
    HRESULT STDMETHODCALLTYPE GetParameterRange(const GUID *, VARIANT *, VARIANT *, VARIANT *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetParameterValues(const GUID *, VARIANT **, ULONG *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetDefaultValue(const GUID *, VARIANT *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetValue(const GUID *api, VARIANT *value) override
    {
        if (!known(api)) return E_NOTIMPL;
        if (!value) return E_POINTER;
        value->vt = *api == CODECAPI_AVDecNumWorkerThreads ? VT_I4 : VT_UI4, value->ulVal = MFGetAttributeUINT32(attributes, *api, 0);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetValue(const GUID *api, VARIANT *value) override
    {
        if (!known(api)) return E_NOTIMPL;
        if (!value) return E_POINTER;
        switch (value->vt) {
        case VT_UI4: case VT_I4: return attributes->SetUINT32(*api, value->ulVal);
        case VT_BOOL: return attributes->SetUINT32(*api, value->boolVal != 0);
        default: return E_INVALIDARG;
        }
    }
    HRESULT STDMETHODCALLTYPE RegisterForEvent(const GUID *, LONG_PTR) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE UnregisterForEvent(const GUID *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetAllDefaults() override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetValueWithNotify(const GUID *, VARIANT *, GUID **, ULONG *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetAllDefaultsWithNotify(GUID **, ULONG *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetAllSettings(IStream *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetAllSettings(IStream *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetAllSettingsWithNotify(IStream *, GUID **, ULONG *) override { return E_NOTIMPL; }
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

const WCHAR class_key[] = L"CLSID\\{62CE7E72-4C71-4D20-B15D-452831A87D9D}";
} // namespace

extern "C" HRESULT STDMETHODCALLTYPE DllGetClassObject(REFCLSID clsid, REFIID iid, void **out)
{
    if (!out) return E_POINTER;
    *out = NULL;
    return clsid == CLSID_CMSH264DecoderMFT ? factory.QueryInterface(iid, out) : CLASS_E_CLASSNOTAVAILABLE;
}
extern "C" HRESULT STDMETHODCALLTYPE DllCanUnloadNow() { return objects ? S_FALSE : S_OK; }

// 新建环境时登记：COM 的类，和媒体框架的解码器表
extern "C" HRESULT STDMETHODCALLTYPE DllRegisterServer()
{
    static const WCHAR name[] = L"CMSH264DecoderMFT", file[] = L"C:\\windows\\system32\\msmpeg2vdec.dll", both[] = L"Both";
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
    MFT_REGISTER_TYPE_INFO in[2], out[std::size(outputs)];
    std::copy(std::begin(taken), std::end(taken), in);
    for (size_t i = 0; i < std::size(outputs); i++) out[i] = { MFMediaType_Video, *outputs[i] };
    WCHAR shown[] = L"Microsoft H264 Video Decoder MFT"; // 程序有按这个名字找的
    return MFTRegister(CLSID_CMSH264DecoderMFT, MFT_CATEGORY_VIDEO_DECODER, shown, MFT_ENUM_FLAG_SYNCMFT, 2, in, (UINT32)std::size(out), out, NULL);
}
extern "C" HRESULT STDMETHODCALLTYPE DllUnregisterServer()
{
    RegDeleteTreeW(HKEY_CLASSES_ROOT, class_key);
    return MFTUnregister(CLSID_CMSH264DecoderMFT);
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
