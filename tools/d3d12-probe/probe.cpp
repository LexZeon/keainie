// SPDX-License-Identifier: MIT
// 最小的 D3D12 程序（里程碑 M7b：自己写 D3D12 → Metal）：问设备能建到哪一级、支持哪些功能，再走一遍最短的画图路：
// 命令队列、命令列表、围栏，把一张 64x64 的渲染目标清成一个颜色，拷到回读缓冲里读出一个像素。
// 每样打一行 `D3D12/<名字>\t<值>`，真 Windows（CI 上是 WARP 软件适配器）、默认运行时、DXMT 测试版、我们自己的实现都跑它，逐行比。
// 依据只有公开文档：Direct3D 12 的参考（D3D12CreateDevice、ID3D12Device::CheckFeatureSupport、D3D12_FEATURE 各项的结构）。
// 功能那些行是显卡的事，每台机器不一样，比的是「游戏要的那几样有没有」；清屏和回读那几行每台机器都该一样。
//
// 编：tools/d3d12-probe/build.sh <放哪>        跑：d3d12-probe.exe [--warp]（--warp 只用软件适配器）
//     d3d12-probe.exe --long <z> [再待几毫秒]：只在本机用，交一个要 GPU 做很久的算，测「GPU 卡住的保险」（tools/d3d12-probe/hang.sh）
#include <algorithm>
#include <chrono>
#include <array>
#include <functional>
#include <map>
#include <string>
#include <vector>
#include <initializer_list>
#include <windows.h>
#include <d3d10_1.h>
#include <d3d11.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "shaders/triangle_dxil.h"
#include "shaders/quad_dxil.h"
#include "shaders/compute_dxil.h"
#include "shaders/flow_dxil.h"
#include "shaders/shared_dxil.h"
#include "shaders/bits_dxil.h"
#include "shaders/pixel_dxil.h"
#include "shaders/atoms_dxil.h"
#include "shaders/loops_dxil.h"
#include "shaders/heap_dxil.h"
#include "shaders/cmp_dxil.h"
#include "shaders/unset_dxil.h"
#include "shaders/samples_dxil.h"
#include "shaders/many_dxil.h"
#include "shaders/cross_dxil.h"
#include "shaders/fresh_dxil.h"
#include "shaders/args_dxil.h"
#include "shaders/viewports_dxil.h"
#include "shaders/tess_dxil.h"
#include "shaders/tess_dxbc.h"
#include "shaders/strip_dxil.h"
#include "shaders/wavesize_dxil.h"
#include "shaders/rw_dxil.h"
#include "shaders/ids_dxil.h"
#include "shaders/spot_dxil.h"
#include "shaders/early_dxil.h"
#include "shaders/divide_dxil.h"
#include "shaders/precise_dxil.h"
#include "shaders/order_dxil.h"
#include "shaders/keep_dxil.h"
#include "shaders/share_dxil.h"
#include "shaders/cas_dxil.h"
#include "shaders/across_dxil.h"
#include "shaders/pack_dxil.h"
#include "shaders/strict_dxil.h"
#include "shaders/typed_dxil.h"
#include "shaders/use_dxil.h"
#include "shaders/line_dxil.h"
#include "shaders/planes_dxil.h"
#include "shaders/wash_dxil.h"
#include "shaders/line_up_dxil.h"
#include "shaders/gs_dxil.h"
#include "shaders/arrays_dxil.h"
#include "shaders/usual_dxil.h"
#include "shaders/mask_dxil.h"
#include "shaders/atomics_wait_dxil.h"
#include "shaders/copied_dxbc.h"
#include "shaders/copied_dxil.h"
#include "shaders/edge_dxil.h"
#include "shaders/shapes_dxil.h"
#include "shaders/others_dxil.h"
#include "shaders/edge_dxbc.h"

__attribute__((format(printf, 2, 3))) static void line(const char *name, const char *format, ...)
{
    va_list args;
    va_start(args, format);
    printf("D3D12/%s\t", name);
    vprintf(format, args);
    printf("\n");
    fflush(stdout);
    va_end(args);
}

template <typename T> static HRESULT ask(ID3D12Device *device, D3D12_FEATURE which, T &data)
{
    return device->CheckFeatureSupport(which, &data, sizeof(data));
}

static void features(ID3D12Device *device)
{
    static const D3D_FEATURE_LEVEL levels[] = { D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0,
                                                D3D_FEATURE_LEVEL_12_1, D3D_FEATURE_LEVEL_12_2 };
    D3D12_FEATURE_DATA_FEATURE_LEVELS fl = { 5, levels, (D3D_FEATURE_LEVEL)0 };
    HRESULT hr = ask(device, D3D12_FEATURE_FEATURE_LEVELS, fl);
    line("feature_level_max", "hr=%08lx max=%x", hr, fl.MaxSupportedFeatureLevel);

    // 文档：给的 HighestShaderModel 比运行库认识的还新就答 E_INVALIDARG，程序要一级一级往下问
    static const D3D_SHADER_MODEL models[] = { D3D_SHADER_MODEL_6_7, D3D_SHADER_MODEL_6_6, D3D_SHADER_MODEL_6_5,
                                               D3D_SHADER_MODEL_6_0, D3D_SHADER_MODEL_5_1 };
    for (D3D_SHADER_MODEL m : models) {
        D3D12_FEATURE_DATA_SHADER_MODEL sm = { m };
        hr = ask(device, D3D12_FEATURE_SHADER_MODEL, sm);
        char name[32];
        snprintf(name, sizeof name, "shader_model_ask_%x", m);
        line(name, "hr=%08lx got=%x", hr, sm.HighestShaderModel);
    }
    D3D12_FEATURE_DATA_ROOT_SIGNATURE rs = { D3D_ROOT_SIGNATURE_VERSION_1_1 };
    hr = ask(device, D3D12_FEATURE_ROOT_SIGNATURE, rs);
    line("root_signature", "hr=%08lx got=%x", hr, rs.HighestVersion);

    D3D12_FEATURE_DATA_D3D12_OPTIONS o = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS, o);
    line("options", "hr=%08lx double=%d logicop=%d minprec=%x tiled=%d binding=%d psstencil=%d typeduav=%d rov=%d conservative=%d heap=%d",
         hr, o.DoublePrecisionFloatShaderOps, o.OutputMergerLogicOp, o.MinPrecisionSupport, o.TiledResourcesTier,
         o.ResourceBindingTier, o.PSSpecifiedStencilRefSupported, o.TypedUAVLoadAdditionalFormats, o.ROVsSupported,
         o.ConservativeRasterizationTier, o.ResourceHeapTier);
    D3D12_FEATURE_DATA_D3D12_OPTIONS1 o1 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS1, o1);
    line("options1", "hr=%08lx waveops=%d lanes=%u-%u int64=%d", hr, o1.WaveOps, o1.WaveLaneCountMin, o1.WaveLaneCountMax,
         o1.Int64ShaderOps);
    D3D12_FEATURE_DATA_D3D12_OPTIONS2 o2 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS2, o2);
    line("options2", "hr=%08lx depthbounds=%d samplepos=%d", hr, o2.DepthBoundsTestSupported, o2.ProgrammableSamplePositionsTier);
    D3D12_FEATURE_DATA_D3D12_OPTIONS3 o3 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS3, o3);
    line("options3", "hr=%08lx copytimestamps=%d casting=%d writeimmediate=%x viewinstancing=%d barycentrics=%d", hr,
         o3.CopyQueueTimestampQueriesSupported, o3.CastingFullyTypedFormatSupported, o3.WriteBufferImmediateSupportFlags,
         o3.ViewInstancingTier, o3.BarycentricsSupported);
    D3D12_FEATURE_DATA_D3D12_OPTIONS4 o4 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS4, o4);
    line("options4", "hr=%08lx msaa64k=%d sharedcompat=%d native16=%d", hr, o4.MSAA64KBAlignedTextureSupported,
         o4.SharedResourceCompatibilityTier, o4.Native16BitShaderOpsSupported);
    D3D12_FEATURE_DATA_D3D12_OPTIONS5 o5 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS5, o5);
    line("options5", "hr=%08lx srvtiled3=%d renderpasses=%d raytracing=%d", hr, o5.SRVOnlyTiledResourceTier3, o5.RenderPassesTier,
         o5.RaytracingTier);
    D3D12_FEATURE_DATA_D3D12_OPTIONS6 o6 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS6, o6);
    line("options6", "hr=%08lx vrs=%d background=%d", hr, o6.VariableShadingRateTier, o6.BackgroundProcessingSupported);
    D3D12_FEATURE_DATA_D3D12_OPTIONS7 o7 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS7, o7);
    line("options7", "hr=%08lx mesh=%d samplerfeedback=%d", hr, o7.MeshShaderTier, o7.SamplerFeedbackTier);
    D3D12_FEATURE_DATA_D3D12_OPTIONS9 o9 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS9, o9);
    line("options9", "hr=%08lx atomic64typed=%d atomic64shared=%d wavemm=%d", hr, o9.AtomicInt64OnTypedResourceSupported,
         o9.AtomicInt64OnGroupSharedSupported, o9.WaveMMATier);
    D3D12_FEATURE_DATA_D3D12_OPTIONS11 o11 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS11, o11);
    line("options11", "hr=%08lx atomic64heap=%d", hr, o11.AtomicInt64OnDescriptorHeapResourceSupported);
    D3D12_FEATURE_DATA_D3D12_OPTIONS12 o12 = {};
    hr = ask(device, D3D12_FEATURE_D3D12_OPTIONS12, o12);
    line("options12", "hr=%08lx enhancedbarriers=%d relaxedcasting=%d", hr, o12.EnhancedBarriersSupported,
         o12.RelaxedFormatCastingSupported);
    D3D12_FEATURE_DATA_ARCHITECTURE1 arch = {};
    hr = ask(device, D3D12_FEATURE_ARCHITECTURE1, arch);
    line("architecture1", "hr=%08lx tile=%d uma=%d coherent=%d isolatedmmu=%d", hr, arch.TileBasedRenderer, arch.UMA,
         arch.CacheCoherentUMA, arch.IsolatedMMU);
    D3D12_FEATURE_DATA_GPU_VIRTUAL_ADDRESS_SUPPORT va = {};
    hr = ask(device, D3D12_FEATURE_GPU_VIRTUAL_ADDRESS_SUPPORT, va);
    line("virtual_address", "hr=%08lx resource=%u process=%u", hr, va.MaxGPUVirtualAddressBitsPerResource,
         va.MaxGPUVirtualAddressBitsPerProcess);
    D3D12_FEATURE_DATA_FORMAT_SUPPORT fmt = { DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
    hr = ask(device, D3D12_FEATURE_FORMAT_SUPPORT, fmt);
    line("format_rgba8", "hr=%08lx rendertarget=%d texture2d=%d", hr, !!(fmt.Support1 & D3D12_FORMAT_SUPPORT1_RENDER_TARGET),
         !!(fmt.Support1 & D3D12_FORMAT_SUPPORT1_TEXTURE2D));
}

// 最短的画图路：清一张渲染目标，拷到回读缓冲，读 (5,7) 那个像素
static void clear_and_read_back(ID3D12Device *device)
{
    ID3D12CommandQueue *queue = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Fence *fence = NULL;
    ID3D12Resource *target = NULL, *readback = NULL;
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_COMMAND_QUEUE_DESC queue_desc = {};
    queue_desc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    HRESULT hr = device->CreateCommandQueue(&queue_desc, IID_PPV_ARGS(&queue));
    line("queue", "hr=%08lx", hr);
    if (FAILED(hr)) return;
    {
        // 时钟：频率、校准（GPU 时间戳和 CPU 的 QueryPerformanceCounter 同一刻各读一个）。数每台机器不一样，只比答什么、CPU 那个落没落在前后两次 QPC 之间、两次校准是不是往前走
        UINT64 frequency = 0, gpu1 = 0, cpu1 = 0, gpu2 = 0, cpu2 = 0;
        LARGE_INTEGER before, after, qpc_frequency;
        QueryPerformanceFrequency(&qpc_frequency);
        HRESULT hr_frequency = queue->GetTimestampFrequency(&frequency);
        QueryPerformanceCounter(&before);
        HRESULT hr_calibration = queue->GetClockCalibration(&gpu1, &cpu1);
        QueryPerformanceCounter(&after);
        Sleep(20);
        queue->GetClockCalibration(&gpu2, &cpu2);
        // 不问空指针：上次问显存预算给空指针，真 Windows 直接崩了
        line("clock", "frequency=%08lx positive=%d calibration=%08lx cpu_inside=%d forward=%d", hr_frequency, frequency > 0, hr_calibration,
             cpu1 >= (UINT64)before.QuadPart && cpu1 <= (UINT64)after.QuadPart, gpu2 > gpu1 && cpu2 > cpu1);
        line("info_clock", "frequency=%llu qpc=%lld gpu_step=%llu cpu_step=%llu", (unsigned long long)frequency, (long long)qpc_frequency.QuadPart,
             (unsigned long long)(gpu2 - gpu1), (unsigned long long)(cpu2 - cpu1));
    }
    hr = device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator));
    line("allocator", "hr=%08lx", hr);
    if (FAILED(hr)) return;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, NULL, IID_PPV_ARGS(&list));
    line("list", "hr=%08lx", hr);
    if (FAILED(hr)) return;
    hr = device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence));
    line("fence", "hr=%08lx completed=%llu", hr, SUCCEEDED(hr) ? fence->GetCompletedValue() : 0ull);
    if (FAILED(hr)) return;

    D3D12_HEAP_PROPERTIES default_heap = {}, readback_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    readback_heap.Type = D3D12_HEAP_TYPE_READBACK;
    D3D12_RESOURCE_DESC texture = {};
    texture.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    texture.Width = 64;
    texture.Height = 64;
    texture.DepthOrArraySize = 1;
    texture.MipLevels = 1;
    texture.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    texture.SampleDesc.Count = 1;
    texture.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    const float colour[4] = { 0.25f, 0.5f, 0.75f, 1.0f };
    D3D12_CLEAR_VALUE clear = {};
    clear.Format = texture.Format;
    memcpy(clear.Color, colour, sizeof colour);
    hr = device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &texture, D3D12_RESOURCE_STATE_RENDER_TARGET, &clear,
                                         IID_PPV_ARGS(&target));
    line("target", "hr=%08lx", hr);
    if (FAILED(hr)) return;

    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    UINT rows = 0;
    UINT64 row_size = 0, total = 0;
    device->GetCopyableFootprints(&texture, 0, 1, 0, &footprint, &rows, &row_size, &total);
    line("footprint", "offset=%llu pitch=%u rows=%u rowsize=%llu total=%llu", footprint.Offset, footprint.Footprint.RowPitch, rows,
         row_size, total);
    D3D12_RESOURCE_DESC buffer = {};
    buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    buffer.Width = total;
    buffer.Height = 1;
    buffer.DepthOrArraySize = 1;
    buffer.MipLevels = 1;
    buffer.SampleDesc.Count = 1;
    buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    hr = device->CreateCommittedResource(&readback_heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, NULL,
                                         IID_PPV_ARGS(&readback));
    line("readback", "hr=%08lx", hr);
    if (FAILED(hr)) return;

    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    hr = device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    line("rtv_heap", "hr=%08lx increment=%u", hr, device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV));
    if (FAILED(hr)) return;
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);

    list->ClearRenderTargetView(rtv, colour, 0, NULL);
    D3D12_RESOURCE_BARRIER barrier = {};
    barrier.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    barrier.Transition.pResource = target;
    barrier.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_RENDER_TARGET;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1, &barrier);
    D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = footprint;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    line("close", "hr=%08lx", hr);
    ID3D12CommandList *lists[] = { list };
    queue->ExecuteCommandLists(1, lists);
    hr = queue->Signal(fence, 1);
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    HRESULT hr2 = fence->SetEventOnCompletion(1, done);
    DWORD waited = WaitForSingleObject(done, 10000);
    line("fence_wait", "signal=%08lx event=%08lx wait=%lu completed=%llu", hr, hr2, waited, fence->GetCompletedValue());

    BYTE *bytes = NULL;
    D3D12_RANGE range = { 0, (SIZE_T)total };
    hr = readback->Map(0, &range, (void **)&bytes);
    if (SUCCEEDED(hr) && bytes) {
        const BYTE *p = bytes + footprint.Offset + 7 * footprint.Footprint.RowPitch + 5 * 4;
        line("pixel", "hr=%08lx rgba=%u,%u,%u,%u", hr, p[0], p[1], p[2], p[3]);
        D3D12_RANGE none = { 0, 0 };
        readback->Unmap(0, &none);
    } else {
        line("pixel", "hr=%08lx", hr);
    }
    line("device_removed", "%08lx", device->GetDeviceRemovedReason());
    CloseHandle(done);
    heap->Release();
    readback->Release();
    target->Release();
    fence->Release();
    list->Release();
    allocator->Release();
    queue->Release();
}

// 用 DXIL 着色器画一个三角形（里程碑 M7b 第 ② 关）：空的根签名、输入布局两项（位置 3 个浮点、颜色 4 个浮点）、管线状态，
// 64x64 清成黑色，三个顶点红绿蓝，读几个点的像素和盖到的像素数。着色器是 shaders/triangle.hlsl 在真 Windows 上用 dxc 编的
// 根签名序列化出来的确切字节（十六进制），三种：空的、带表格常量描述符静态采样器的 1.0、同样内容的 1.1。
// 再问两样：校验码改一个字节、内容改一个字节以后 CreateRootSignature 认不认
static void hex_line(const char *name, HRESULT hr, ID3DBlob *blob)
{
    static char text[8192];
    size_t used = 0;
    const unsigned char *bytes = blob ? (const unsigned char *)blob->GetBufferPointer() : NULL;
    size_t size = blob ? blob->GetBufferSize() : 0;
    for (size_t i = 0; i < size && used + 3 < sizeof text; i++) used += snprintf(text + used, sizeof text - used, "%02x", bytes[i]);
    text[used] = 0;
    line(name, "hr=%08lx bytes=%u %s", hr, (unsigned)size, text);
}

static void root_signature_bytes(ID3D12Device *device)
{
    ID3DBlob *blob = NULL, *errors = NULL;
    D3D12_ROOT_SIGNATURE_DESC empty = {};
    empty.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = D3D12SerializeRootSignature(&empty, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors);
    hex_line("rootsig_empty", hr, blob);
    if (blob) {
        // 校验码在第 4～19 字节；flags 是最后 4 个字节
        size_t size = blob->GetBufferSize();
        unsigned char *copy = (unsigned char *)malloc(size);
        ID3D12RootSignature *root = NULL;
        memcpy(copy, blob->GetBufferPointer(), size);
        copy[4] ^= 1;
        HRESULT bad_hash = device->CreateRootSignature(0, copy, size, IID_PPV_ARGS(&root));
        if (root) root->Release(), root = NULL;
        memcpy(copy, blob->GetBufferPointer(), size);
        copy[size - 4] ^= 2;
        HRESULT bad_body = device->CreateRootSignature(0, copy, size, IID_PPV_ARGS(&root));
        if (root) root->Release(), root = NULL;
        HRESULT short_one = device->CreateRootSignature(0, blob->GetBufferPointer(), size - 4, IID_PPV_ARGS(&root));
        if (root) root->Release(), root = NULL;
        line("rootsig_check", "bad_hash=%08lx bad_body=%08lx short=%08lx", bad_hash, bad_body, short_one);
        free(copy);
        blob->Release(), blob = NULL;
    }
    if (errors) errors->Release(), errors = NULL;

    D3D12_DESCRIPTOR_RANGE ranges[2] = {};
    ranges[0].RangeType = D3D12_DESCRIPTOR_RANGE_TYPE_CBV;
    ranges[0].NumDescriptors = 1;
    ranges[0].BaseShaderRegister = 0;
    ranges[0].OffsetInDescriptorsFromTableStart = 0;
    ranges[1].RangeType = D3D12_DESCRIPTOR_RANGE_TYPE_SRV;
    ranges[1].NumDescriptors = 4;
    ranges[1].BaseShaderRegister = 0;
    ranges[1].RegisterSpace = 1;
    ranges[1].OffsetInDescriptorsFromTableStart = D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND;
    D3D12_ROOT_PARAMETER params[3] = {};
    params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[0].DescriptorTable.NumDescriptorRanges = 2;
    params[0].DescriptorTable.pDescriptorRanges = ranges;
    params[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
    params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
    params[1].Constants.ShaderRegister = 1;
    params[1].Constants.Num32BitValues = 4;
    params[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
    params[2].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV;
    params[2].Descriptor.ShaderRegister = 2;
    params[2].ShaderVisibility = D3D12_SHADER_VISIBILITY_VERTEX;
    D3D12_STATIC_SAMPLER_DESC sampler = {};
    sampler.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
    sampler.AddressU = sampler.AddressV = sampler.AddressW = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
    sampler.MaxAnisotropy = 1;
    sampler.ComparisonFunc = D3D12_COMPARISON_FUNC_NEVER;
    sampler.BorderColor = D3D12_STATIC_BORDER_COLOR_OPAQUE_BLACK;
    sampler.MaxLOD = D3D12_FLOAT32_MAX;
    sampler.ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
    D3D12_ROOT_SIGNATURE_DESC full = {};
    full.NumParameters = 3;
    full.pParameters = params;
    full.NumStaticSamplers = 1;
    full.pStaticSamplers = &sampler;
    full.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    hr = D3D12SerializeRootSignature(&full, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors);
    hex_line("rootsig_full10", hr, blob);
    if (blob) {
        ID3D12RootSignature *root = NULL;
        HRESULT made = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
        line("rootsig_full10_create", "hr=%08lx", made);
        if (root) root->Release();
        blob->Release(), blob = NULL;
    }
    if (errors) errors->Release(), errors = NULL;

    D3D12_DESCRIPTOR_RANGE1 ranges1[2] = {};
    for (int i = 0; i < 2; i++) {
        ranges1[i].RangeType = ranges[i].RangeType;
        ranges1[i].NumDescriptors = ranges[i].NumDescriptors;
        ranges1[i].BaseShaderRegister = ranges[i].BaseShaderRegister;
        ranges1[i].RegisterSpace = ranges[i].RegisterSpace;
        ranges1[i].OffsetInDescriptorsFromTableStart = ranges[i].OffsetInDescriptorsFromTableStart;
    }
    ranges1[1].Flags = D3D12_DESCRIPTOR_RANGE_FLAG_DATA_STATIC;
    D3D12_ROOT_PARAMETER1 params1[3] = {};
    params1[0].ParameterType = params[0].ParameterType;
    params1[0].DescriptorTable.NumDescriptorRanges = 2;
    params1[0].DescriptorTable.pDescriptorRanges = ranges1;
    params1[0].ShaderVisibility = params[0].ShaderVisibility;
    params1[1].ParameterType = params[1].ParameterType;
    params1[1].Constants = params[1].Constants;
    params1[1].ShaderVisibility = params[1].ShaderVisibility;
    params1[2].ParameterType = params[2].ParameterType;
    params1[2].Descriptor.ShaderRegister = 2;
    params1[2].Descriptor.Flags = D3D12_ROOT_DESCRIPTOR_FLAG_DATA_STATIC_WHILE_SET_AT_EXECUTE;
    params1[2].ShaderVisibility = params[2].ShaderVisibility;
    D3D12_VERSIONED_ROOT_SIGNATURE_DESC versioned = {};
    versioned.Version = D3D_ROOT_SIGNATURE_VERSION_1_1;
    versioned.Desc_1_1.NumParameters = 3;
    versioned.Desc_1_1.pParameters = params1;
    versioned.Desc_1_1.NumStaticSamplers = 1;
    versioned.Desc_1_1.pStaticSamplers = &sampler;
    versioned.Desc_1_1.Flags = full.Flags;
    hr = D3D12SerializeVersionedRootSignature(&versioned, &blob, &errors);
    hex_line("rootsig_full11", hr, blob);
    if (blob) blob->Release();
    if (errors) errors->Release();
}

static void draw_triangle(ID3D12Device *device)
{
    ID3D12CommandQueue *queue = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Fence *fence = NULL;
    ID3D12Resource *target = NULL, *readback = NULL, *vertices = NULL;
    ID3D12DescriptorHeap *heap = NULL;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3DBlob *blob = NULL, *errors = NULL;
    D3D12_COMMAND_QUEUE_DESC queue_desc = {};
    queue_desc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    if (FAILED(device->CreateCommandQueue(&queue_desc, IID_PPV_ARGS(&queue))) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator))) ||
        FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) {
        line("triangle_setup", "failed");
        return;
    }
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors);
    HRESULT hr2 = blob ? device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root)) : E_FAIL;
    line("triangle_root", "serialize=%08lx bytes=%u create=%08lx", hr, blob ? (unsigned)blob->GetBufferSize() : 0u, hr2);
    if (FAILED(hr2)) return;

    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
    pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    line("triangle_pipeline", "hr=%08lx", hr);
    if (FAILED(hr)) return;

    D3D12_HEAP_PROPERTIES default_heap = {}, upload_heap = {}, readback_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    upload_heap.Type = D3D12_HEAP_TYPE_UPLOAD;
    readback_heap.Type = D3D12_HEAP_TYPE_READBACK;
    const float data[3][7] = {
        { -0.5f, -0.5f, 0.0f, 1.0f, 0.0f, 0.0f, 1.0f },
        { 0.0f, 0.5f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f },
        { 0.5f, -0.5f, 0.0f, 0.0f, 0.0f, 1.0f, 1.0f },
    };
    D3D12_RESOURCE_DESC buffer = {};
    buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    buffer.Width = sizeof data;
    buffer.Height = 1;
    buffer.DepthOrArraySize = 1;
    buffer.MipLevels = 1;
    buffer.SampleDesc.Count = 1;
    buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    hr = device->CreateCommittedResource(&upload_heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&vertices));
    void *mapped = NULL;
    if (SUCCEEDED(hr)) hr = vertices->Map(0, NULL, &mapped);
    if (FAILED(hr) || !mapped) {
        line("triangle_vertices", "hr=%08lx", hr);
        return;
    }
    memcpy(mapped, data, sizeof data);
    vertices->Unmap(0, NULL);

    D3D12_RESOURCE_DESC texture = {};
    texture.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    texture.Width = 64;
    texture.Height = 64;
    texture.DepthOrArraySize = 1;
    texture.MipLevels = 1;
    texture.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    texture.SampleDesc.Count = 1;
    texture.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    hr = device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &texture, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&target));
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    UINT64 total = 0;
    device->GetCopyableFootprints(&texture, 0, 1, 0, &footprint, NULL, NULL, &total);
    buffer.Width = total;
    hr2 = device->CreateCommittedResource(&readback_heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&readback));
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    HRESULT hr3 = device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    if (FAILED(hr) || FAILED(hr2) || FAILED(hr3)) {
        line("triangle_resources", "target=%08lx readback=%08lx heap=%08lx", hr, hr2, hr3);
        return;
    }
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);

    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, pipeline, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("triangle_list", "hr=%08lx", hr);
        return;
    }
    const float black[4] = { 0.0f, 0.0f, 0.0f, 1.0f };
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
    list->SetGraphicsRootSignature(root);
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->IASetVertexBuffers(0, 1, &view);
    list->DrawInstanced(3, 1, 0, 0);
    D3D12_RESOURCE_BARRIER barrier = {};
    barrier.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    barrier.Transition.pResource = target;
    barrier.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_RENDER_TARGET;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1, &barrier);
    D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = footprint;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    ID3D12CommandList *lists[] = { list };
    queue->ExecuteCommandLists(1, lists);
    queue->Signal(fence, 1);
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    fence->SetEventOnCompletion(1, done);
    DWORD waited = WaitForSingleObject(done, 10000);
    BYTE *bytes = NULL;
    hr2 = readback->Map(0, NULL, (void **)&bytes);
    if (SUCCEEDED(hr2) && bytes) {
        // 盖到的像素数看光栅化的规则（左上规则）；几个点看插值
        unsigned covered = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) {
                const BYTE *p = bytes + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
                if (p[0] || p[1] || p[2]) covered++;
            }
        line("triangle_draw", "close=%08lx wait=%lu covered=%u removed=%08lx", hr, waited, covered, device->GetDeviceRemovedReason());
        static const int points[][2] = { { 32, 32 }, { 32, 40 }, { 20, 46 }, { 32, 20 }, { 44, 46 }, { 5, 5 }, { 16, 47 }, { 47, 47 } };
        char said[400] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + footprint.Offset + point[1] * footprint.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s(%d,%d)=%u,%u,%u,%u", used ? " " : "", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line("triangle_pixels", "%s", said);
        readback->Unmap(0, NULL);
    } else {
        line("triangle_draw", "close=%08lx map=%08lx", hr, hr2);
    }
    CloseHandle(done);
    list->Release();
    heap->Release();
    readback->Release();
    target->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
    blob->Release();
    if (errors) errors->Release();
    fence->Release();
    allocator->Release();
    queue->Release();
}

// ---- 绑资源：根常量、描述符表里的纹理、静态采样器（画方块），根 UAV 加计算着色器（写缓冲） ----
// 两题共用的：一条队列、一个分配器、一个围栏，交了等完
struct Submit {
    ID3D12CommandQueue *queue = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12Fence *fence = NULL;
    UINT64 value = 0;
    bool open(ID3D12Device *device, D3D12_COMMAND_LIST_TYPE type)
    {
        D3D12_COMMAND_QUEUE_DESC desc = {};
        desc.Type = type;
        return SUCCEEDED(device->CreateCommandQueue(&desc, IID_PPV_ARGS(&queue))) &&
               SUCCEEDED(device->CreateCommandAllocator(type, IID_PPV_ARGS(&allocator))) &&
               SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)));
    }
    DWORD run(ID3D12GraphicsCommandList *list)
    {
        ID3D12CommandList *lists[] = { list };
        queue->ExecuteCommandLists(1, lists);
        queue->Signal(fence, ++value);
        HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
        fence->SetEventOnCompletion(value, done);
        DWORD waited = WaitForSingleObject(done, 10000);
        CloseHandle(done);
        return waited;
    }
    void finish() // 等前面交的都做完（交换链要放掉、要改大小以前）
    {
        HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
        queue->Signal(fence, ++value);
        fence->SetEventOnCompletion(value, done);
        WaitForSingleObject(done, 10000);
        CloseHandle(done);
    }
    ~Submit()
    {
        if (fence) fence->Release();
        if (allocator) allocator->Release();
        if (queue) queue->Release();
    }
};

static ID3D12Resource *make_buffer(ID3D12Device *device, D3D12_HEAP_TYPE heap, UINT64 size, D3D12_RESOURCE_FLAGS flags, D3D12_RESOURCE_STATES state)
{
    D3D12_HEAP_PROPERTIES properties = {};
    properties.Type = heap;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width = size;
    desc.Height = 1;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.SampleDesc.Count = 1;
    desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    desc.Flags = flags;
    ID3D12Resource *made = NULL;
    device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, state, NULL, IID_PPV_ARGS(&made));
    return made;
}

static ID3D12Resource *make_texture(ID3D12Device *device, UINT size, D3D12_RESOURCE_FLAGS flags, D3D12_RESOURCE_STATES state)
{
    D3D12_HEAP_PROPERTIES properties = {};
    properties.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = size;
    desc.Height = size;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Flags = flags;
    ID3D12Resource *made = NULL;
    device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, state, NULL, IID_PPV_ARGS(&made));
    return made;
}

static void barrier(ID3D12GraphicsCommandList *list, ID3D12Resource *resource, D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after)
{
    D3D12_RESOURCE_BARRIER b = {};
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = resource;
    b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = before;
    b.Transition.StateAfter = after;
    list->ResourceBarrier(1, &b);
}

// 4x4 的纹理，像素 (x,y) = (64x, 64y, 200, 255)；根常量给颜色 (0.5, 1, 1, 1)，点采样、夹边。方块盖住 -0.75～0.75，
// 64x64 黑底上数盖到的像素、读几个点。纹理和颜色都挑了乘出来正好是整数的，各家取整不会不一样
static void draw_quad(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("quad_setup", "failed");
        return;
    }
    // 根签名写在着色器里：直接拿着色器的字节建（文档：CreateRootSignature 认带根签名段的着色器）
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, quad_ps_dxil, sizeof quad_ps_dxil, IID_PPV_ARGS(&root));
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { quad_vs_dxil, sizeof quad_vs_dxil };
    pso.PS = { quad_ps_dxil, sizeof quad_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("quad_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }

    ID3D12Resource *picture = make_texture(device, 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    D3D12_RESOURCE_DESC target_desc = target ? target->GetDesc() : D3D12_RESOURCE_DESC{};
    D3D12_RESOURCE_DESC picture_desc = picture ? picture->GetDesc() : D3D12_RESOURCE_DESC{};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT up = {}, down = {};
    UINT64 up_total = 0, down_total = 0;
    device->GetCopyableFootprints(&picture_desc, 0, 1, 0, &up, NULL, NULL, &up_total);
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &down, NULL, NULL, &down_total);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, up_total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, down_total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL, *srv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    heap_desc.NumDescriptors = 4;
    heap_desc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&srv_heap));
    BYTE *mapped = NULL;
    if (!picture || !target || !upload || !readback || !rtv_heap || !srv_heap || FAILED(upload->Map(0, NULL, (void **)&mapped))) {
        line("quad_resources", "failed");
        return;
    }
    for (UINT y = 0; y < 4; y++)
        for (UINT x = 0; x < 4; x++) {
            BYTE *p = mapped + up.Offset + y * up.Footprint.RowPitch + x * 4;
            p[0] = (BYTE)(64 * x), p[1] = (BYTE)(64 * y), p[2] = 200, p[3] = 255;
        }
    upload->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    // 表从描述符堆的第 2 格起（不是第 0 格），看表的起点是不是按格子算；表里第 0 格是着色器不用的 CBV 范围，纹理在第 1 格，也就是堆的第 3 格
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    D3D12_CPU_DESCRIPTOR_HANDLE srv = srv_heap->GetCPUDescriptorHandleForHeapStart();
    srv.ptr += 3 * step;
    D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
    view.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    view.Texture2D.MipLevels = 1;
    device->CreateShaderResourceView(picture, &view, srv);
    D3D12_GPU_DESCRIPTOR_HANDLE table = srv_heap->GetGPUDescriptorHandleForHeapStart();
    table.ptr += 2 * step;

    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("quad_list", "hr=%08lx", hr);
        return;
    }
    D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
    from.pResource = upload;
    from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    from.PlacedFootprint = up;
    to.pResource = picture;
    to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    const float black[4] = { 0.0f, 0.0f, 0.0f, 1.0f };
    const float tint[4] = { 0.5f, 1.0f, 1.0f, 1.0f };
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->SetGraphicsRootSignature(root);
    list->SetDescriptorHeaps(1, &srv_heap);
    list->SetGraphicsRoot32BitConstants(0, 4, tint, 0);
    list->SetGraphicsRootDescriptorTable(1, table);
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    list->DrawInstanced(4, 1, 0, 0);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    from = {};
    to = {};
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = down;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    hr2 = readback->Map(0, NULL, (void **)&bytes);
    if (SUCCEEDED(hr2) && bytes) {
        unsigned covered = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) {
                const BYTE *p = bytes + down.Offset + y * down.Footprint.RowPitch + x * 4;
                if (p[0] || p[1] || p[2]) covered++;
            }
        line("quad_draw", "close=%08lx wait=%lu covered=%u removed=%08lx", hr, waited, covered, device->GetDeviceRemovedReason());
        static const int points[][2] = { { 9, 9 }, { 20, 9 }, { 33, 20 }, { 54, 9 }, { 9, 54 }, { 54, 54 }, { 31, 32 }, { 4, 4 } };
        char said[400] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + down.Offset + point[1] * down.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s(%d,%d)=%u,%u,%u,%u", used ? " " : "", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line("quad_pixels", "%s", said);
        readback->Unmap(0, NULL);
    } else {
        line("quad_draw", "close=%08lx map=%08lx", hr, hr2);
    }
    list->Release();
    srv_heap->Release();
    rtv_heap->Release();
    readback->Release();
    upload->Release();
    target->Release();
    picture->Release();
    pipeline->Release();
    root->Release();
}

// 着色器声明了、程序没给的资源，这一回不碰就照样画、照样算；没有渲染目标也能画（unset.hlsl，v5-63）。
// 根描述符 u0 space999 设成 0、描述符表指向从来没写过的一格，use 是 0 两样都不碰：
//   ① 4x4 的目标上画一个盖满的三角形，像素该是 (64,128,191,255)；② 不设渲染目标，像素着色器往 result[0] 每个像素加 1，4x4 的视口该是 16；
//   ③ 一组 4 个线程往 result[1..4] 写 0x600d0 起的数。
static void shader_unset(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("unset_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, unset_cs_dxil, sizeof unset_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { unset_vs_dxil, sizeof unset_vs_dxil };
    pso.PS = { unset_ps_dxil, sizeof unset_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *draw = NULL, *count = NULL, *compute = NULL;
    HRESULT hr_draw = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&draw)) : E_FAIL;
    pso.PS = { unset_count_dxil, sizeof unset_count_dxil };
    pso.NumRenderTargets = 0;
    pso.RTVFormats[0] = DXGI_FORMAT_UNKNOWN;
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = 0;
    HRESULT hr_count = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&count)) : E_FAIL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC cpso = {};
    cpso.pRootSignature = root;
    cpso.CS = { unset_cs_dxil, sizeof unset_cs_dxil };
    HRESULT hr_compute = root ? device->CreateComputePipelineState(&cpso, IID_PPV_ARGS(&compute)) : E_FAIL;
    line("unset_pipelines", "root=%08lx draw=%08lx count=%08lx compute=%08lx", hr, hr_draw, hr_count, hr_compute);
    if (!draw || !count || !compute) return;

    ID3D12Resource *target = make_texture(device, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12Resource *result = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *zeros = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    D3D12_RESOURCE_DESC target_desc = target ? target->GetDesc() : D3D12_RESOURCE_DESC{};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT down = {};
    UINT64 down_total = 0;
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &down, NULL, NULL, &down_total);
    ID3D12Resource *pixels = make_buffer(device, D3D12_HEAP_TYPE_READBACK, down_total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *numbers = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL, *srv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    heap_desc.NumDescriptors = 4;
    heap_desc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&srv_heap));
    BYTE *mapped = NULL;
    if (!target || !result || !zeros || !pixels || !numbers || !rtv_heap || !srv_heap || FAILED(zeros->Map(0, NULL, (void **)&mapped))) {
        line("unset_resources", "failed");
        return;
    }
    memset(mapped, 0, 256);
    zeros->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    D3D12_GPU_DESCRIPTOR_HANDLE table = srv_heap->GetGPUDescriptorHandleForHeapStart();
    table.ptr += 2 * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV); // 这一格从来没写过

    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, draw, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("unset_list", "hr=%08lx", hr);
        return;
    }
    list->CopyBufferRegion(result, 0, zeros, 0, 256);
    barrier(list, result, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    const float black[4] = { 0.0f, 0.0f, 0.0f, 1.0f };
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 4, 4 };
    list->SetGraphicsRootSignature(root);
    list->SetDescriptorHeaps(1, &srv_heap);
    list->SetGraphicsRoot32BitConstant(0, 0, 0);
    list->SetGraphicsRootUnorderedAccessView(1, 0);
    list->SetGraphicsRootDescriptorTable(2, table);
    list->SetGraphicsRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 1, 0, 0);
    list->OMSetRenderTargets(0, NULL, FALSE, NULL);
    list->SetPipelineState(count);
    list->DrawInstanced(3, 1, 0, 0);
    list->SetComputeRootSignature(root);
    list->SetPipelineState(compute);
    list->SetComputeRoot32BitConstant(0, 0, 0);
    list->SetComputeRootUnorderedAccessView(1, 0);
    list->SetComputeRootDescriptorTable(2, table);
    list->SetComputeRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
    list->Dispatch(1, 1, 1);
    barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(numbers, 0, result, 0, 256);
    D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    to.pResource = pixels;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = down;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    UINT *values = NULL;
    HRESULT hr_pixels = pixels->Map(0, NULL, (void **)&bytes), hr_numbers = numbers->Map(0, NULL, (void **)&values);
    if (SUCCEEDED(hr_pixels) && SUCCEEDED(hr_numbers) && bytes && values) {
        const BYTE *a = bytes + down.Offset, *b = bytes + down.Offset + 3 * down.Footprint.RowPitch + 3 * 4;
        line("unset_draw", "close=%08lx wait=%lu (0,0)=%u,%u,%u,%u (3,3)=%u,%u,%u,%u removed=%08lx", hr, waited, a[0], a[1], a[2], a[3], b[0], b[1], b[2],
             b[3], device->GetDeviceRemovedReason());
        line("unset_no_target", "pixels=%u", values[0]);
        line("unset_dispatch", "%x %x %x %x", values[1], values[2], values[3], values[4]);
    } else {
        line("unset_draw", "close=%08lx map=%08lx %08lx", hr, hr_pixels, hr_numbers);
    }
    if (bytes) pixels->Unmap(0, NULL);
    if (values) numbers->Unmap(0, NULL);
    list->Release();
    srv_heap->Release();
    rtv_heap->Release();
    numbers->Release();
    pixels->Release();
    zeros->Release();
    result->Release();
    target->Release();
    compute->Release();
    count->Release();
    draw->Release();
    root->Release();
}

static D3D12_RESOURCE_DESC texture_desc(D3D12_RESOURCE_DIMENSION dimension, DXGI_FORMAT format, UINT64 width, UINT height, UINT16 depth, UINT16 mips, D3D12_RESOURCE_FLAGS flags);
static ID3D12Resource *make_resource(ID3D12Device *device, const D3D12_RESOURCE_DESC &desc, D3D12_RESOURCE_STATES state, HRESULT *result);

// 表里留着已经放掉的资源的描述符：着色器声明了、这一回不去读（unset.hlsl 的 use 是 0），照样算（v5-69）。
// 引擎换关卡时大批放资源，描述符堆里的旧格子没人清。放掉以后再建一批小缓冲，好让原来的内存被别人占上。
// 最后一行：建一张 4 MB 的图、给着色器建视图、放掉，来 20 回，显存占用回没回去（多出不到 16 MB 算回去了）
static void freed_views(ID3D12Device *device)
{
    static const struct Case {
        const char *name;
        DXGI_FORMAT resource, view;
        bool deep, buffer;
        UINT mip;
    } cases[] = {
        { "freed_whole", DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, false, false, 0 },
        { "freed_mip", DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, false, false, 1 },
        { "freed_depth", DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_FLOAT, true, false, 0 },
        { "freed_buffer", DXGI_FORMAT_UNKNOWN, DXGI_FORMAT_R32_FLOAT, false, true, 0 }, // 描述符是类型缓冲，着色器要的是纹理：反正不读
    };
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *compute = NULL;
    ID3D12DescriptorHeap *shown = NULL;
    HRESULT hr = device->CreateRootSignature(0, unset_cs_dxil, sizeof unset_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { unset_cs_dxil, sizeof unset_cs_dxil };
    if (root) device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&compute));
    D3D12_DESCRIPTOR_HEAP_DESC heap = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 8, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&shown));
    if (!compute || !shown) {
        line("freed_setup", "root=%08lx failed", hr);
        return;
    }
    const UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    auto view_of = [&](const Case &c, UINT size, UINT slot) { // 建资源、写描述符、放掉资源
        D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.resource, size, size, 1, c.mip + 1,
                                                c.deep ? D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL : D3D12_RESOURCE_FLAG_NONE);
        ID3D12Resource *one = c.buffer ? make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON)
                                       : make_resource(device, desc, D3D12_RESOURCE_STATE_COMMON, NULL);
        if (!one) return false;
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = c.view;
        view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        if (c.buffer) {
            view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
            view.Buffer.NumElements = 64;
        } else {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
            view.Texture2D.MostDetailedMip = c.mip;
            view.Texture2D.MipLevels = 1;
        }
        D3D12_CPU_DESCRIPTOR_HANDLE to = shown->GetCPUDescriptorHandleForHeapStart();
        to.ptr += slot * step;
        device->CreateShaderResourceView(one, &view, to);
        one->Release();
        return true;
    };
    for (const Case &c : cases) {
        Submit gpu;
        const UINT slot = (UINT)(&c - cases);
        ID3D12Resource *result = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        ID3D12Resource *numbers = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        ID3D12Resource *others[32] = {};
        ID3D12GraphicsCommandList *list = NULL;
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !result || !numbers || !view_of(c, 16, slot) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, compute, IID_PPV_ARGS(&list)))) {
            line(c.name, "setup failed");
            continue;
        }
        for (UINT i = 0; i < 32; i++) others[i] = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256 << (i % 6), D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        D3D12_GPU_DESCRIPTOR_HANDLE table = shown->GetGPUDescriptorHandleForHeapStart();
        table.ptr += slot * step;
        list->SetDescriptorHeaps(1, &shown);
        list->SetComputeRootSignature(root);
        list->SetComputeRoot32BitConstant(0, 0, 0);
        list->SetComputeRootUnorderedAccessView(1, 0);
        list->SetComputeRootDescriptorTable(2, table);
        list->SetComputeRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(numbers, 0, result, 0, 256);
        hr = list->Close();
        const DWORD waited = gpu.run(list);
        const UINT *v = NULL;
        if (SUCCEEDED(numbers->Map(0, NULL, (void **)&v)) && v) {
            line(c.name, "close=%08lx wait=%lu %x %x %x %x removed=%08lx", hr, waited, v[1], v[2], v[3], v[4], device->GetDeviceRemovedReason());
            numbers->Unmap(0, NULL);
        }
        for (ID3D12Resource *one : others)
            if (one) one->Release();
        list->Release();
        numbers->Release();
        result->Release();
    }
    IDXGIFactory4 *factory = NULL;
    IDXGIAdapter3 *adapter = NULL;
    DXGI_QUERY_VIDEO_MEMORY_INFO before = {}, after = {};
    if (SUCCEEDED(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory))) && SUCCEEDED(factory->EnumAdapterByLuid(device->GetAdapterLuid(), IID_PPV_ARGS(&adapter))) &&
        SUCCEEDED(adapter->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &before))) {
        bool made = true;
        for (UINT i = 0; i < 20; i++) made = view_of(cases[1 + i % 2], 1024, 6) && made; // 一回看一级、一回看深度
        adapter->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &after);
        line("freed_memory", "made=%d back=%d", made, after.CurrentUsage < before.CurrentUsage + (16u << 20));
        // 几层的深度，一回整个看、一回只看一级：视图又分单张的、数组的两种样子，都要还
        made = true;
        for (UINT i = 0; i < 20; i++) {
            D3D12_HEAP_PROPERTIES heap = {};
            heap.Type = D3D12_HEAP_TYPE_DEFAULT;
            const D3D12_RESOURCE_DESC layers = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_TYPELESS, 1024, 1024, 2, 2, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
            D3D12_CLEAR_VALUE clear = {};
            clear.Format = DXGI_FORMAT_D32_FLOAT;
            ID3D12Resource *one = NULL;
            made = SUCCEEDED(device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &layers, D3D12_RESOURCE_STATE_COMMON, &clear, IID_PPV_ARGS(&one))) && made;
            if (!one) continue;
            D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
            view.Format = DXGI_FORMAT_R32_FLOAT, view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY, view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            view.Texture2DArray.MipLevels = i % 2 ? 1 : 2, view.Texture2DArray.ArraySize = 2;
            D3D12_CPU_DESCRIPTOR_HANDLE to = shown->GetCPUDescriptorHandleForHeapStart();
            to.ptr += 6 * step;
            device->CreateShaderResourceView(one, &view, to);
            one->Release();
        }
        adapter->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &before);
        line("freed_layers", "made=%d back=%d", made, before.CurrentUsage < after.CurrentUsage + (16u << 20));
        // 缓冲：三种内存各建几个，能映射的映射、写一下，挂上三种描述符，再放掉。前面的线程上一直没有「自动释放池」，被随手放进去过的就还不了
        made = true;
        for (UINT i = 0; i < 24; i++) {
            D3D12_HEAP_PROPERTIES heap = {};
            heap.Type = i % 3 == 0 ? D3D12_HEAP_TYPE_DEFAULT : i % 3 == 1 ? D3D12_HEAP_TYPE_UPLOAD : D3D12_HEAP_TYPE_READBACK;
            D3D12_RESOURCE_DESC bytes = {};
            bytes.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER, bytes.Width = 8u << 20, bytes.Height = bytes.DepthOrArraySize = bytes.MipLevels = 1, bytes.SampleDesc.Count = 1;
            bytes.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR, bytes.Flags = i % 3 ? D3D12_RESOURCE_FLAG_NONE : D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            ID3D12Resource *one = NULL;
            made = SUCCEEDED(device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &bytes, i % 3 == 0 ? D3D12_RESOURCE_STATE_COMMON : i % 3 == 1 ? D3D12_RESOURCE_STATE_GENERIC_READ : D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&one))) && made;
            if (!one) continue;
            void *at = NULL;
            if (i % 3 && SUCCEEDED(one->Map(0, NULL, &at)) && at) memset(at, 1, 8u << 20), one->Unmap(0, NULL);
            D3D12_CPU_DESCRIPTOR_HANDLE to = shown->GetCPUDescriptorHandleForHeapStart();
            to.ptr += 6 * step;
            D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
            view.Format = DXGI_FORMAT_R32_FLOAT, view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            view.Buffer.NumElements = 1024;
            if (i % 3 != 2) device->CreateShaderResourceView(one, &view, to);
            const D3D12_CONSTANT_BUFFER_VIEW_DESC numbers = { one->GetGPUVirtualAddress(), 256 };
            if (i % 3 != 2) device->CreateConstantBufferView(&numbers, to);
            D3D12_UNORDERED_ACCESS_VIEW_DESC write = {};
            write.Format = DXGI_FORMAT_R32_FLOAT, write.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, write.Buffer.NumElements = 1024;
            if (i % 3 == 0) device->CreateUnorderedAccessView(one, NULL, &write, to);
            one->Release();
        }
        adapter->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &after);
        line("freed_buffers", "made=%d back=%d", made, after.CurrentUsage < before.CurrentUsage + (24u << 20));
    } else {
        line("freed_memory", "no adapter");
    }
    if (adapter) adapter->Release();
    if (factory) factory->Release();
    shown->Release();
    compute->Release();
    root->Release();
}

// 几何着色器（gs.hlsl）：直通加层号画到两层的纹理数组、点扩成四边形（带索引）、按常量循环出三角形加 [instance(2)]；读回几个像素。
// 最后一个：顶点缓冲视图只有 4 个顶点，索引指到第 5 个（过了界，输入装配读到 0：位置在正中、颜色是 0）
static void shader_geometry(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("gs_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, gs_vs_dxil, sizeof gs_vs_dxil, IID_PPV_ARGS(&root));
    const D3D12_INPUT_ELEMENT_DESC elements[2] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 8, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { gs_vs_dxil, sizeof gs_vs_dxil };
    pso.PS = { gs_ps_dxil, sizeof gs_ps_dxil };
    pso.InputLayout = { elements, 2 };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *layer = NULL, *quad = NULL, *loop = NULL;
    pso.GS = { gs_layer_dxil, sizeof gs_layer_dxil };
    HRESULT hr_layer = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&layer)) : E_FAIL;
    pso.GS = { gs_loop_dxil, sizeof gs_loop_dxil };
    HRESULT hr_loop = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&loop)) : E_FAIL;
    pso.GS = { gs_quad_dxil, sizeof gs_quad_dxil };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT;
    HRESULT hr_quad = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&quad)) : E_FAIL;
    line("gs_pipelines", "root=%08lx layer=%08lx quad=%08lx loop=%08lx", hr, hr_layer, hr_quad, hr_loop);
    if (!layer || !quad || !loop) {
        if (layer) layer->Release();
        if (quad) quad->Release();
        if (loop) loop->Release();
        if (root) root->Release();
        return;
    }

    // 顶点：位置两个浮点、颜色四个字节，一个 12 字节；最后是两个 16 位的索引。都从第 12 个字节起（顶点缓冲视图不在缓冲开头）
    struct Vertex { float x, y; UINT color; };
    const Vertex vertices[8] = {
        { -1, -1, 0xff0000ffu }, { -1, 3, 0xff0000ffu }, { 3, -1, 0xff0000ffu },     // 盖满的大三角形，红
        { 0.5f, -0.5f, 0xff00ff00u }, { -0.5f, 0.5f, 0xff0000ffu },                  // 两个点：绿、红
        { -1, 1, 0xff0000ffu }, { 0, 1, 0xff0000ffu }, { -1, 0, 0xff0000ffu },       // 左上角的小三角形
    };
    const UINT16 indices[2] = { 1, 0 };
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    D3D12_HEAP_PROPERTIES heap = {};
    heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = 4;
    desc.Height = 4;
    desc.DepthOrArraySize = 2;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    ID3D12Resource *layers = NULL;
    device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&layers));
    ID3D12Resource *quads = make_texture(device, 8, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12Resource *loops = make_texture(device, 8, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12Resource *bounds = make_texture(device, 8, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12Resource *pixels = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 2048 * 5, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 4;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    BYTE *mapped = NULL;
    if (!upload || !layers || !quads || !loops || !bounds || !pixels || !rtv_heap || FAILED(upload->Map(0, NULL, (void **)&mapped))) {
        line("gs_resources", "failed");
        return;
    }
    memset(mapped, 0, 256);
    memcpy(mapped + 12, vertices, sizeof vertices);
    memcpy(mapped + 12 + sizeof vertices, indices, sizeof indices);
    upload->Unmap(0, NULL);
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv[4];
    ID3D12Resource *targets[4] = { layers, quads, loops, bounds };
    for (int i = 0; i < 4; i++) {
        rtv[i] = rtv_heap->GetCPUDescriptorHandleForHeapStart();
        rtv[i].ptr += i * step;
        device->CreateRenderTargetView(targets[i], NULL, rtv[i]);
    }
    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, layer, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("gs_list", "hr=%08lx", hr);
        return;
    }
    const float clear[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
    D3D12_VERTEX_BUFFER_VIEW vb = { upload->GetGPUVirtualAddress() + 12, (UINT)sizeof vertices, (UINT)sizeof(Vertex) };
    D3D12_INDEX_BUFFER_VIEW ib = { upload->GetGPUVirtualAddress() + 12 + sizeof vertices, (UINT)sizeof indices, DXGI_FORMAT_R16_UINT };
    list->SetGraphicsRootSignature(root);
    list->SetGraphicsRoot32BitConstant(0, 2, 0);
    list->IASetVertexBuffers(0, 1, &vb);
    list->IASetIndexBuffer(&ib);
    for (int i = 0; i < 4; i++) list->ClearRenderTargetView(rtv[i], clear, 0, NULL);
    D3D12_VIEWPORT small = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f }, big = { 0.0f, 0.0f, 8.0f, 8.0f, 0.0f, 1.0f };
    D3D12_RECT small_rect = { 0, 0, 4, 4 }, big_rect = { 0, 0, 8, 8 };
    list->RSSetViewports(1, &small);
    list->RSSetScissorRects(1, &small_rect);
    list->OMSetRenderTargets(1, &rtv[0], FALSE, NULL);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 2, 0, 0);
    list->RSSetViewports(1, &big);
    list->RSSetScissorRects(1, &big_rect);
    list->OMSetRenderTargets(1, &rtv[1], FALSE, NULL);
    list->SetPipelineState(quad);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_POINTLIST);
    list->DrawIndexedInstanced(2, 1, 0, 3, 0);
    list->OMSetRenderTargets(1, &rtv[2], FALSE, NULL);
    list->SetPipelineState(loop);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 1, 5, 0);
    D3D12_VERTEX_BUFFER_VIEW short_vb = vb;
    short_vb.SizeInBytes = 4 * sizeof(Vertex);
    list->IASetVertexBuffers(0, 1, &short_vb);
    list->OMSetRenderTargets(1, &rtv[3], FALSE, NULL);
    list->SetPipelineState(quad);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_POINTLIST);
    list->DrawIndexedInstanced(2, 1, 0, 3, 0);
    // 五块拷回：两层、四边形、循环、过界，各占 2048 字节
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT down[5] = {};
    for (int i = 0; i < 5; i++) {
        ID3D12Resource *from_resource = i < 2 ? layers : targets[i - 1];
        D3D12_RESOURCE_DESC d = from_resource->GetDesc();
        device->GetCopyableFootprints(&d, i < 2 ? i : 0, 1, 2048 * i, &down[i], NULL, NULL, NULL);
        if (i != 1) barrier(list, from_resource, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = from_resource;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        from.SubresourceIndex = i < 2 ? i : 0;
        to.pResource = pixels;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = down[i];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    HRESULT hr_map = pixels->Map(0, NULL, (void **)&bytes);
    auto at = [&](int i, int x, int y) { return bytes + down[i].Offset + y * down[i].Footprint.RowPitch + x * 4; };
    char text[5][200];
    // (3,1)：每个三角形后面不断开条带的话，多出来的三角形会盖到这里
    const int spots[5][6][2] = { { { 1, 1 }, { 3, 3 } }, { { 1, 1 } }, { { 1, 1 }, { 6, 6 }, { 6, 1 } }, { { 0, 0 }, { 4, 0 }, { 0, 4 }, { 4, 4 }, { 3, 3 }, { 3, 1 } },
                                 { { 2, 2 }, { 6, 6 }, { 0, 0 } } };
    const int count[5] = { 2, 1, 3, 6, 3 };
    if (SUCCEEDED(hr_map) && bytes) {
        for (int i = 0; i < 5; i++) {
            text[i][0] = 0;
            for (int k = 0; k < count[i]; k++) {
                const BYTE *p = at(i, spots[i][k][0], spots[i][k][1]);
                size_t used = strlen(text[i]);
                snprintf(text[i] + used, sizeof text[i] - used, "%s(%d,%d)=%u,%u,%u,%u", k ? " " : "", spots[i][k][0], spots[i][k][1], p[0], p[1], p[2], p[3]);
            }
        }
        line("gs_layer", "close=%08lx wait=%lu layer0 %s layer1 %s", hr, waited, text[0], text[1]);
        line("gs_quad", "%s", text[2]);
        line("gs_loop", "%s", text[3]);
        line("gs_bounds", "%s removed=%08lx", text[4], device->GetDeviceRemovedReason());
        pixels->Unmap(0, NULL);
    } else {
        line("gs_layer", "close=%08lx map=%08lx", hr, hr_map);
    }
    list->Release();
    rtv_heap->Release();
    pixels->Release();
    bounds->Release();
    loops->Release();
    quads->Release();
    layers->Release();
    upload->Release();
    loop->Release();
    quad->Release();
    layer->Release();
    root->Release();
}

// 几何着色器按层号画到哪里（gs.hlsl 的 vs_main、gs_layer、ps_main：实例号当层号，像素的 a 是 0.5 + 层号 * 0.25）。
// 一个盖满的红三角形画 4 个实例（层号 0 到 3）：
//   volume       4 层深的 3D 纹理，视图看整个：四层各一个实例
//   volume_view  3D 纹理的视图只看第 1、2 层（FirstWSlice=1, WSize=2）：层号 2、3 过了界
//   over         两层的纹理数组：层号 2、3 过了界
//   array_view   两层的纹理数组，视图只看第 1 层（FirstArraySlice=1, ArraySize=1），画 2 个实例：层号 1 过了界
//   depth        两层的颜色数组加两层的深度数组（第 0 层清成 1、第 1 层清成 0，比较是 LESS，z 是 0）：只有第 0 层画得上
static void shader_layers(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("layers_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, gs_vs_dxil, sizeof gs_vs_dxil, IID_PPV_ARGS(&root));
    const D3D12_INPUT_ELEMENT_DESC elements[2] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 8, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { gs_vs_dxil, sizeof gs_vs_dxil };
    pso.GS = { gs_layer_dxil, sizeof gs_layer_dxil };
    pso.PS = { gs_ps_dxil, sizeof gs_ps_dxil };
    pso.InputLayout = { elements, 2 };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *plain = NULL, *tested = NULL;
    HRESULT hr_plain = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&plain)) : E_FAIL;
    pso.DepthStencilState.DepthEnable = TRUE;
    pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
    pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
    HRESULT hr_tested = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&tested)) : E_FAIL;
    line("layers_pipelines", "root=%08lx plain=%08lx depth=%08lx", hr, hr_plain, hr_tested);
    if (!plain || !tested) {
        if (plain) plain->Release();
        if (tested) tested->Release();
        if (root) root->Release();
        return;
    }
    struct Vertex { float x, y; UINT color; };
    const Vertex vertices[3] = { { -1, -1, 0xff0000ffu }, { -1, 3, 0xff0000ffu }, { 3, -1, 0xff0000ffu } };
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    D3D12_HEAP_PROPERTIES heap = {};
    heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Width = 4;
    desc.Height = 4;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    // 0、1 是 3D 纹理（4 层深），2、3、5 是两层的数组；4 是两层的深度数组
    ID3D12Resource *textures[6] = {};
    for (int i = 0; i < 6; i++) {
        if (i == 4) continue;
        desc.Dimension = i < 2 ? D3D12_RESOURCE_DIMENSION_TEXTURE3D : D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        desc.DepthOrArraySize = i < 2 ? 4 : 2;
        device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&textures[i]));
    }
    desc.Format = DXGI_FORMAT_D32_FLOAT;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    D3D12_CLEAR_VALUE depth_clear = {};
    depth_clear.Format = DXGI_FORMAT_D32_FLOAT;
    depth_clear.DepthStencil.Depth = 1.0f;
    device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_DEPTH_WRITE, &depth_clear, IID_PPV_ARGS(&textures[4]));
    ID3D12Resource *pixels = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4096 * 5, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL, *dsv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 7;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
    heap_desc.NumDescriptors = 3;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&dsv_heap));
    BYTE *mapped = NULL;
    bool ok = upload && pixels && rtv_heap && dsv_heap;
    for (int i = 0; i < 6; i++) ok = ok && textures[i];
    if (!ok || FAILED(upload->Map(0, NULL, (void **)&mapped))) {
        line("layers_resources", "failed");
        return;
    }
    memset(mapped, 0, 256);
    memcpy(mapped, vertices, sizeof vertices);
    upload->Unmap(0, NULL);
    // 渲染目标视图：0 到 3 是四张纹理的整个；4 是第 1 张（3D）只看第 1、2 层；5 是第 5 张（数组）的整个，6 是它只看第 1 层
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv[7], dsv[3];
    for (int i = 0; i < 7; i++) {
        rtv[i] = rtv_heap->GetCPUDescriptorHandleForHeapStart();
        rtv[i].ptr += i * step;
    }
    for (int i = 0; i < 4; i++) device->CreateRenderTargetView(textures[i], NULL, rtv[i]);
    D3D12_RENDER_TARGET_VIEW_DESC part = {};
    part.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    part.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE3D;
    part.Texture3D.FirstWSlice = 1;
    part.Texture3D.WSize = 2;
    device->CreateRenderTargetView(textures[1], &part, rtv[4]);
    device->CreateRenderTargetView(textures[5], NULL, rtv[5]);
    D3D12_RENDER_TARGET_VIEW_DESC one = {};
    one.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    one.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
    one.Texture2DArray.FirstArraySlice = 1;
    one.Texture2DArray.ArraySize = 1;
    device->CreateRenderTargetView(textures[5], &one, rtv[6]);
    // 深度视图：0 是两层一起，1、2 是单独的第 0、1 层（清的时候用）
    step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV);
    for (int i = 0; i < 3; i++) {
        dsv[i] = dsv_heap->GetCPUDescriptorHandleForHeapStart();
        dsv[i].ptr += i * step;
        D3D12_DEPTH_STENCIL_VIEW_DESC d = {};
        d.Format = DXGI_FORMAT_D32_FLOAT;
        d.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
        d.Texture2DArray.FirstArraySlice = i ? i - 1 : 0;
        d.Texture2DArray.ArraySize = i ? 1 : 2;
        device->CreateDepthStencilView(textures[4], &d, dsv[i]);
    }
    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, plain, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("layers_list", "hr=%08lx", hr);
        return;
    }
    const float clear[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
    D3D12_VERTEX_BUFFER_VIEW vb = { upload->GetGPUVirtualAddress(), (UINT)sizeof vertices, (UINT)sizeof(Vertex) };
    D3D12_VIEWPORT view = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f };
    D3D12_RECT rect = { 0, 0, 4, 4 };
    list->SetGraphicsRootSignature(root);
    list->SetGraphicsRoot32BitConstant(0, 1, 0);
    list->IASetVertexBuffers(0, 1, &vb);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->RSSetViewports(1, &view);
    list->RSSetScissorRects(1, &rect);
    for (int i = 0; i < 4; i++) list->ClearRenderTargetView(rtv[i], clear, 0, NULL);
    list->ClearRenderTargetView(rtv[5], clear, 0, NULL);
    list->ClearDepthStencilView(dsv[1], D3D12_CLEAR_FLAG_DEPTH, 1.0f, 0, 0, NULL);
    list->ClearDepthStencilView(dsv[2], D3D12_CLEAR_FLAG_DEPTH, 0.0f, 0, 0, NULL);
    const int order[3] = { 0, 4, 2 }; // 3D 整个、3D 的一部分、数组
    for (int i = 0; i < 3; i++) {
        list->OMSetRenderTargets(1, &rtv[order[i]], FALSE, NULL);
        list->DrawInstanced(3, 4, 0, 0);
    }
    // 数组的视图只看第 1 层：层号 0 画到第 1 层，层号 1 过了界也画到第 1 层
    list->OMSetRenderTargets(1, &rtv[6], FALSE, NULL);
    list->DrawInstanced(3, 2, 0, 0);
    list->SetPipelineState(tested);
    list->OMSetRenderTargets(1, &rtv[3], FALSE, &dsv[0]);
    list->DrawInstanced(3, 2, 0, 0);
    // 拷回：3D 纹理一次拷整块（一层挨一层），数组一层一个子资源。每张纹理占 4096 字节
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT down[5][2] = {};
    for (int i = 0; i < 5; i++) {
        ID3D12Resource *source = textures[i == 4 ? 5 : i];
        D3D12_RESOURCE_DESC d = source->GetDesc();
        barrier(list, source, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        for (int layer = 0; layer < (i < 2 ? 1 : 2); layer++) {
            device->GetCopyableFootprints(&d, layer, 1, 4096 * i + 2048 * layer, &down[i][layer], NULL, NULL, NULL);
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = source;
            from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            from.SubresourceIndex = layer;
            to.pResource = pixels;
            to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            to.PlacedFootprint = down[i][layer];
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        }
    }
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    HRESULT hr_map = pixels->Map(0, NULL, (void **)&bytes);
    if (SUCCEEDED(hr_map) && bytes) {
        char text[5][200];
        for (int i = 0; i < 5; i++) {
            text[i][0] = 0;
            for (int layer = 0; layer < (i < 2 ? 4 : 2); layer++) {
                // 每层读 (1,1)。3D 纹理的第 z 层在整块里往后 z 个「行距乘高」
                const D3D12_PLACED_SUBRESOURCE_FOOTPRINT &f = down[i][i < 2 ? 0 : layer];
                const BYTE *p = bytes + f.Offset + (i < 2 ? layer * f.Footprint.RowPitch * f.Footprint.Height : 0) + f.Footprint.RowPitch + 4;
                size_t used = strlen(text[i]);
                snprintf(text[i] + used, sizeof text[i] - used, "%s%d=%u,%u,%u,%u", layer ? " " : "", layer, p[0], p[1], p[2], p[3]);
            }
        }
        line("layers_volume", "close=%08lx wait=%lu pitch=%u depth=%u %s", hr, waited, down[0][0].Footprint.RowPitch, down[0][0].Footprint.Depth, text[0]);
        line("layers_volume_view", "%s", text[1]);
        line("layers_over", "%s", text[2]);
        line("layers_depth", "%s", text[3]);
        line("layers_array_view", "%s removed=%08lx", text[4], device->GetDeviceRemovedReason());
        pixels->Unmap(0, NULL);
    } else {
        line("layers_volume", "close=%08lx map=%08lx", hr, hr_map);
    }
    list->Release();
    dsv_heap->Release();
    rtv_heap->Release();
    pixels->Release();
    for (int i = 0; i < 6; i++) textures[i]->Release();
    upload->Release();
    tested->Release();
    plain->Release();
    root->Release();
}

// 计算着色器：2 组、每组 64 个线程，每个往 UAV 缓冲写 (线程号 * 3 + 7) ^ ((组号 << 16) | 组内号)，拷回来读
static void compute_write(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("compute_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, compute_cs_dxil, sizeof compute_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { compute_cs_dxil, sizeof compute_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("compute_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    const UINT count = 128;
    ID3D12Resource *output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, count * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                                         D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, count * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (!output || !readback || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("compute_resources", "failed");
        return;
    }
    const UINT params[2] = { 3, 7 };
    list->SetComputeRootSignature(root);
    list->SetComputeRoot32BitConstants(0, 2, params, 0);
    list->SetComputeRootUnorderedAccessView(1, output->GetGPUVirtualAddress());
    list->Dispatch(2, 1, 1);
    barrier(list, output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, output, 0, count * 4);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    UINT *values = NULL;
    hr2 = readback->Map(0, NULL, (void **)&values);
    if (SUCCEEDED(hr2) && values) {
        UINT sum = 0, mixed = 0;
        for (UINT i = 0; i < count; i++) sum += values[i], mixed = mixed * 31 + values[i];
        line("compute_write", "close=%08lx wait=%lu [0]=%u [1]=%u [63]=%u [64]=%u [127]=%u sum=%u mixed=%08x removed=%08lx", hr, waited, values[0], values[1],
             values[63], values[64], values[127], sum, mixed, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    } else {
        line("compute_write", "close=%08lx map=%08lx", hr, hr2);
    }
    list->Release();
    readback->Release();
    output->Release();
    pipeline->Release();
    root->Release();
}

// 计算调用夹在两个时间戳中间，同一个命令列表里（引擎的 GPU 计时就是这样包每一步的）：算出来的要和 compute_write 一样，时间戳不是 0、后一个不比前一个早。
// v5-60：我们原来采时间戳的做法，在一个命令列表里跟在计算调用后面时整批命令都丢，以前没有这道题所以没发现
static void compute_timed(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("compute_timed", "setup failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, compute_cs_dxil, sizeof compute_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { compute_cs_dxil, sizeof compute_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    if (SUCCEEDED(hr)) hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline));
    D3D12_QUERY_HEAP_DESC heap_desc = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 4, 0 };
    ID3D12QueryHeap *timestamps = NULL;
    if (SUCCEEDED(hr)) hr = device->CreateQueryHeap(&heap_desc, IID_PPV_ARGS(&timestamps));
    const UINT count = 128;
    ID3D12Resource *output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, count * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                                         D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, count * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *times = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (FAILED(hr) || !output || !readback || !times ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("compute_timed", "setup failed hr=%08lx", hr);
        return;
    }
    const UINT params[2] = { 3, 7 };
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
    list->SetComputeRootSignature(root);
    list->SetComputeRoot32BitConstants(0, 2, params, 0);
    list->SetComputeRootUnorderedAccessView(1, output->GetGPUVirtualAddress());
    list->Dispatch(1, 1, 1);
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
    list->Dispatch(2, 1, 1);
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 2);
    barrier(list, output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, output, 0, count * 4);
    list->ResolveQueryData(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 3, times, 0);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    UINT *values = NULL;
    UINT64 *t = NULL;
    HRESULT hr2 = readback->Map(0, NULL, (void **)&values);
    HRESULT hr3 = times->Map(0, NULL, (void **)&t);
    if (SUCCEEDED(hr2) && values && SUCCEEDED(hr3) && t) {
        UINT sum = 0, mixed = 0;
        for (UINT i = 0; i < count; i++) sum += values[i], mixed = mixed * 31 + values[i];
        line("compute_timed", "close=%08lx wait=%lu [0]=%u [63]=%u [64]=%u [127]=%u sum=%u mixed=%08x nonzero=%d forward=%d removed=%08lx", hr, waited, values[0],
             values[63], values[64], values[127], sum, mixed, t[0] != 0 && t[1] != 0 && t[2] != 0, t[1] >= t[0] && t[2] >= t[1], device->GetDeviceRemovedReason());
    } else {
        line("compute_timed", "close=%08lx map=%08lx times=%08lx", hr, hr2, hr3);
    }
    if (values) readback->Unmap(0, NULL);
    if (t) times->Unmap(0, NULL);
    list->Release();
    times->Release();
    readback->Release();
    output->Release();
    timestamps->Release();
    pipeline->Release();
    root->Release();
}

// ---- 着色器翻译第二批（shaders/flow.hlsl）：流程控制、6.6 的句柄、数学、打包、原始缓冲、写纹理 ----
static UINT fnv(const void *bytes, size_t size, UINT hash = 2166136261u)
{
    for (size_t i = 0; i < size; i++) hash = (hash ^ ((const unsigned char *)bytes)[i]) * 16777619u;
    return hash;
}
static void shader_flow(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, flow_cs_dxil, sizeof flow_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { flow_cs_dxil, sizeof flow_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("flow_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    const UINT count = 64;
    ID3D12Resource *input = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, count * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, count * 16, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, count * 16 + 8 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *image = make_texture(device, 8, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    ID3D12GraphicsCommandList *list = NULL;
    if (!input || !output || !readback || !image || !heap ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("flow_resources", "failed");
        return;
    }
    UINT *in = NULL;
    input->Map(0, NULL, (void **)&in);
    for (UINT i = 0; i < count; i++) in[i] = i * 3;
    input->Unmap(0, NULL);
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    uav.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
    device->CreateUnorderedAccessView(image, NULL, &uav, heap->GetCPUDescriptorHandleForHeapStart());
    const UINT params[2] = { 3, 12345 };
    list->SetDescriptorHeaps(1, &heap);
    list->SetComputeRootSignature(root);
    list->SetComputeRoot32BitConstants(0, 2, params, 0);
    list->SetComputeRootShaderResourceView(1, input->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(2, output->GetGPUVirtualAddress());
    list->SetComputeRootDescriptorTable(3, heap->GetGPUDescriptorHandleForHeapStart());
    list->Dispatch(1, 1, 1);
    barrier(list, output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, image, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, output, 0, count * 16);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint.Offset = count * 16;
    to.PlacedFootprint.Footprint = { DXGI_FORMAT_R8G8B8A8_UNORM, 8, 8, 1, 256 };
    from.pResource = image;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    unsigned char *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        const UINT *v = (const UINT *)bytes;
        line("flow_values", "close=%08lx wait=%lu hash=%08x [0]=%08x,%08x,%08x,%08x [1]=%08x,%08x,%08x,%08x [6]=%08x,%08x,%08x,%08x [63]=%08x,%08x,%08x,%08x",
             hr, waited, fnv(bytes, count * 16), v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[24], v[25], v[26], v[27], v[252], v[253], v[254], v[255]);
        UINT image_hash = 2166136261u;
        for (UINT row = 0; row < 8; row++) image_hash = fnv(bytes + count * 16 + row * 256, 32, image_hash);
        const unsigned char *p = bytes + count * 16 + 2 * 256 + 3 * 4;
        line("flow_image", "hash=%08x (3,2)=%u,%u,%u,%u removed=%08lx", image_hash, p[0], p[1], p[2], p[3], device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    heap->Release();
    image->Release();
    readback->Release();
    output->Release();
    input->Release();
    pipeline->Release();
    root->Release();
}

// 组内共享内存、同步、每个线程的数组、常量表（shaders/shared.hlsl）：两组各 64 个线程，读回 128 个 uint4
static void shader_shared(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, shared_cs_dxil, sizeof shared_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { shared_cs_dxil, sizeof shared_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("shared_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    const UINT count = 128;
    ID3D12Resource *output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, count * 16, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, count * 16, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (!output || !readback || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("shared_resources", "failed");
        return;
    }
    list->SetComputeRootSignature(root);
    list->SetComputeRoot32BitConstant(0, 5, 0);
    list->SetComputeRootUnorderedAccessView(1, output->GetGPUVirtualAddress());
    list->Dispatch(2, 1, 1);
    barrier(list, output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, output, 0, count * 16);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    unsigned char *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        const UINT *v = (const UINT *)bytes;
        line("shared_values", "close=%08lx wait=%lu hash=%08x [0]=%08x,%08x,%08x,%08x [9]=%08x,%08x,%08x,%08x [63]=%08x,%08x,%08x,%08x [64]=%08x,%08x,%08x,%08x [127]=%08x,%08x,%08x,%08x removed=%08lx",
             hr, waited, fnv(bytes, count * 16), v[0], v[1], v[2], v[3], v[36], v[37], v[38], v[39], v[252], v[253], v[254], v[255], v[256], v[257], v[258], v[259],
             v[508], v[509], v[510], v[511], device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    readback->Release();
    output->Release();
    pipeline->Release();
    root->Release();
}

// 设备是谁（文档 D3D12CreateDevice：同一块显卡上已经有设备，再建答同一个；ID3D12DeviceChild::GetDevice 给回建它的设备）。
// 再问：子对象拿不拿设备的引用（建一个围栏前后设备的引用数差几）、要错接口答什么
static void device_identity(ID3D12Device *device, IDXGIAdapter *adapter)
{
    auto refs = [&]() -> long {
        ULONG n = device->AddRef();
        device->Release();
        return (long)n - 1;
    };
    long before = refs();
    ID3D12Device *again = NULL;
    HRESULT hr_again = D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&again));
    long with_again = refs();
    ID3D12Fence *fence = NULL;
    device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence));
    long with_fence = refs();
    ID3D12Device *from = NULL;
    ID3D12Device5 *from5 = NULL;
    IUnknown *wrong = (IUnknown *)(uintptr_t)1;
    HRESULT hr_get = fence ? fence->GetDevice(IID_PPV_ARGS(&from)) : E_FAIL;
    HRESULT hr_get5 = fence ? fence->GetDevice(IID_PPV_ARGS(&from5)) : E_FAIL;
    HRESULT hr_wrong = fence ? fence->GetDevice(__uuidof(IDXGIFactory), (void **)&wrong) : E_FAIL;
    line("device_identity", "again=%08lx same=%d again_ref=%ld child_ref=%ld get=%08lx get_same=%d get5=%08lx get5_same=%d wrong=%08lx wrong_out=%d",
         hr_again, again == device, with_again - before, with_fence - with_again, hr_get, (void *)from == (void *)device, hr_get5,
         (void *)from5 == (void *)device, hr_wrong, wrong == NULL);
    if (from) from->Release();
    if (from5) from5->Release();
    if (fence) fence->Release();
    if (again) again->Release();
}

// 类型缓冲、缓冲上的原子、位运算、波运算（shaders/bits.hlsl）：一组 64 个线程。类型缓冲的视图故意不从 16 字节对齐的地方起
static D3D12_SHADER_RESOURCE_VIEW_DESC typed_srv(DXGI_FORMAT format, UINT64 first, UINT count)
{
    D3D12_SHADER_RESOURCE_VIEW_DESC desc = {};
    desc.Format = format;
    desc.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    desc.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    desc.Buffer.FirstElement = first;
    desc.Buffer.NumElements = count;
    return desc;
}
static void shader_bits(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, bits_cs_dxil, sizeof bits_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { bits_cs_dxil, sizeof bits_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("bits_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    // 输入放一个上传堆的缓冲里：颜色（RGBA8）从第 0 字节、窄整数（R16_UINT）从第 64 字节、半浮点对（R16G16_FLOAT）从第 128 字节
    ID3D12Resource *input = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *written = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 80 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *counters = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 32, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 512 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    const UINT back = 80 * 4 + 32 + 512 * 4;
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, back, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 6, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *in = NULL;
    if (!input || !written || !counters || !results || !readback || !heap || FAILED(input->Map(0, NULL, (void **)&in)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("bits_resources", "failed");
        return;
    }
    memset(in, 0, 256);
    for (UINT k = 0; k < 5; k++) in[k * 4] = (BYTE)(k * 40 + 5), in[k * 4 + 1] = 9, in[k * 4 + 2] = 17, in[k * 4 + 3] = (BYTE)(250 - k * 20);
    for (UINT k = 0; k < 11; k++) ((USHORT *)(in + 64))[k] = (USHORT)(1000 + k * 7);
    static const USHORT halves[8] = { 0x3e00, 0x0000, 0x4100, 0xc080, 0x4300, 0xc480, 0x4480, 0xc6c0 }; // (1.5, 0) (2.5, -2.25) (3.5, -4.5) (4.5, -6.75)
    memcpy(in + 128, halves, sizeof halves);
    input->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE at = heap->GetCPUDescriptorHandleForHeapStart();
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    D3D12_SHADER_RESOURCE_VIEW_DESC srv = typed_srv(DXGI_FORMAT_R8G8B8A8_UNORM, 1, 4); // 从第 4 字节起
    device->CreateShaderResourceView(input, &srv, at);
    at.ptr += step;
    srv = typed_srv(DXGI_FORMAT_R16_UINT, 32 + 3, 8); // 从第 70 字节起
    device->CreateShaderResourceView(input, &srv, at);
    at.ptr += step;
    srv = typed_srv(DXGI_FORMAT_R16G16_FLOAT, 32, 4);
    device->CreateShaderResourceView(input, &srv, at);
    at.ptr += step;
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.Format = DXGI_FORMAT_R32_UINT;
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.FirstElement = 2;
    uav.Buffer.NumElements = 64;
    device->CreateUnorderedAccessView(written, NULL, &uav, at);
    at.ptr += step;
    uav.Format = DXGI_FORMAT_R32_TYPELESS;
    uav.Buffer.FirstElement = 0;
    uav.Buffer.NumElements = 8;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    device->CreateUnorderedAccessView(counters, NULL, &uav, at);
    at.ptr += step;
    uav.Format = DXGI_FORMAT_UNKNOWN;
    uav.Buffer.NumElements = 512;
    uav.Buffer.StructureByteStride = 4;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_NONE;
    device->CreateUnorderedAccessView(results, NULL, &uav, at);
    list->SetDescriptorHeaps(1, &heap);
    list->SetComputeRootSignature(root);
    list->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
    list->Dispatch(1, 1, 1);
    barrier(list, written, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, counters, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, written, 0, 80 * 4);
    list->CopyBufferRegion(readback, 80 * 4, counters, 0, 32);
    list->CopyBufferRegion(readback, 80 * 4 + 32, results, 0, 512 * 4);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    UINT *v = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        const UINT *c = v + 80, *r = v + 88;
        line("bits_typed", "close=%08lx wait=%lu written=%08x [0]=%u [2]=%u [3]=%u [65]=%u [66]=%u r0=%08x,%08x,%08x,%08x,%08x r1=%08x,%08x,%08x,%08x", hr, waited,
             fnv(v, 80 * 4), v[0], v[2], v[3], v[65], v[66], r[0], r[8], r[16], r[24], r[7 * 8], r[1], r[9], r[17], r[25]);
        line("bits_atomic", "count=%u max=%u or=%08x sum=%u min=%d", c[0], c[1], c[2], c[3], (int)c[4]);
        UINT ops = 2166136261u, waves = 0xffffffffu, tags = 0;
        for (UINT i = 0; i < 64; i++) {
            ops = fnv(r + i * 8 + 2, 12, ops);
            waves &= r[i * 8 + 5];
            tags += r[i * 8 + 7] == (0x5eed0000u | i);
        }
        line("bits_ops", "hash=%08x [0]=%08x,%08x,%08x [1]=%08x,%08x,%08x [63]=%08x,%08x,%08x", ops, r[2], r[3], r[4], r[10], r[11], r[12], r[63 * 8 + 2],
             r[63 * 8 + 3], r[63 * 8 + 4]);
        line("bits_wave", "all=%03x tags=%u removed=%08lx", waves, tags, device->GetDeviceRemovedReason());
        line("info_wave_lanes", "%u", r[6]); // 一组几个线程各家显卡不一样，不比
        readback->Unmap(0, NULL);
    }
    list->Release();
    heap->Release();
    readback->Release();
    results->Release();
    counters->Release();
    written->Release();
    input->Release();
    pipeline->Release();
    root->Release();
}

// 剪裁距离、正反面、丢弃像素、写深度、带偏移的采样、导数（shaders/pixel.hlsl）。64x64，深度清成 1、「小于」，顶点的 z 都是 0.9，
// 深度由像素着色器照顶点颜色的蓝色写。左半边：先画一个正面的方块（深度 0.5），再在左上画一个反面的（0.25），写深度对的话反面的盖上去；
// 右半边：一个正面的方块（0.75），右下再画一个透明度 0 的反面方块（0.1），丢弃对的话还是正面。最左边八分之一被剪裁距离剪掉。
// 颜色：红是正面 1、反面 0.5，绿是第 1 级 mip（偏 3），蓝、透明度是 x、y 方向的导数
static void shader_pixel(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, pixel_ps_dxil, sizeof pixel_ps_dxil, IID_PPV_ARGS(&root));
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { pixel_vs_dxil, sizeof pixel_vs_dxil };
    pso.PS = { pixel_ps_dxil, sizeof pixel_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.DepthStencilState.DepthEnable = TRUE;
    pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("pixel_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    // 方块 (左, 上, 右, 下, 深度, 透明度, 反面)：正面是顺时针（默认 FrontCounterClockwise = FALSE）
    static const float quads[4][7] = {
        { -1.0f, 1.0f, 0.0f, -1.0f, 0.5f, 1.0f, 0 },
        { -1.0f, 1.0f, 0.0f, 0.0f, 0.25f, 1.0f, 1 },
        { 0.0f, 1.0f, 1.0f, -1.0f, 0.75f, 1.0f, 0 },
        { 0.0f, 0.0f, 1.0f, -1.0f, 0.1f, 0.0f, 1 },
    };
    float data[24][7];
    for (UINT q = 0; q < 4; q++) {
        const float *k = quads[q];
        float corners[4][2] = { { k[0], k[1] }, { k[2], k[1] }, { k[2], k[3] }, { k[0], k[3] } }; // 左上、右上、右下、左下：顺时针
        static const int cw[6] = { 0, 1, 2, 0, 2, 3 }, ccw[6] = { 0, 2, 1, 0, 3, 2 };
        for (UINT i = 0; i < 6; i++) {
            const float *p = corners[k[6] ? ccw[i] : cw[i]];
            float vertex[7] = { p[0], p[1], 0.9f, 0.0f, 0.0f, k[4], k[5] };
            memcpy(data[q * 6 + i], vertex, sizeof vertex);
        }
    }
    ID3D12Resource *vertices = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof data, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = 64;
    desc.Height = 64;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_D32_FLOAT;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    D3D12_CLEAR_VALUE depth_clear = {};
    depth_clear.Format = DXGI_FORMAT_D32_FLOAT;
    depth_clear.DepthStencil.Depth = 1.0f;
    ID3D12Resource *depth = NULL, *picture = NULL;
    device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_DEPTH_WRITE, &depth_clear, IID_PPV_ARGS(&depth));
    desc.Width = desc.Height = 16;
    desc.MipLevels = 5;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&picture));
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT mips[5] = {}, down = {};
    UINT rows[5] = {};
    UINT64 up_total = 0, down_total = 0;
    device->GetCopyableFootprints(&desc, 0, 5, 0, mips, rows, NULL, &up_total);
    D3D12_RESOURCE_DESC target_desc = target ? target->GetDesc() : D3D12_RESOURCE_DESC{};
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &down, NULL, NULL, &down_total);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, up_total ? up_total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, down_total ? down_total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL, *dsv_heap = NULL, *srv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&dsv_heap));
    heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&srv_heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *mapped = NULL, *vmapped = NULL;
    if (!vertices || !target || !depth || !picture || !upload || !readback || !rtv_heap || !dsv_heap || !srv_heap || FAILED(upload->Map(0, NULL, (void **)&mapped)) ||
        FAILED(vertices->Map(0, NULL, (void **)&vmapped)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("pixel_resources", "failed");
        return;
    }
    memcpy(vmapped, data, sizeof data);
    vertices->Unmap(0, NULL);
    for (UINT k = 0; k < 5; k++)
        for (UINT y = 0; y < rows[k]; y++)
            for (UINT x = 0; x < mips[k].Footprint.Width; x++) {
                BYTE *p = mapped + mips[k].Offset + y * mips[k].Footprint.RowPitch + x * 4;
                p[0] = (BYTE)(k * 50), p[1] = (BYTE)(k * 50 + 10), p[2] = 0, p[3] = 255;
            }
    upload->Unmap(0, NULL);
    for (UINT k = 0; k < 5; k++) {
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = picture;
        to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.SubresourceIndex = k;
        from.pResource = upload;
        from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        from.PlacedFootprint = mips[k];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    device->CreateShaderResourceView(picture, NULL, srv_heap->GetCPUDescriptorHandleForHeapStart());
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart(), dsv = dsv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    device->CreateDepthStencilView(depth, NULL, dsv);
    const float black[4] = { 0, 0, 0, 0 };
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1.0f, 0, 0, NULL);
    list->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
    list->SetDescriptorHeaps(1, &srv_heap);
    list->SetGraphicsRootSignature(root);
    list->SetGraphicsRootDescriptorTable(0, srv_heap->GetGPUDescriptorHandleForHeapStart());
    D3D12_VIEWPORT viewport = { 0, 0, 64, 64, 0, 1 };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, 28 };
    list->IASetVertexBuffers(0, 1, &view);
    list->DrawInstanced(24, 1, 0, 0);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = down;
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        UINT empty = 0, front = 0, back_ = 0, other = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) {
                BYTE r = bytes[down.Offset + y * down.Footprint.RowPitch + x * 4];
                (r == 0 ? empty : r == 255 ? front : r == 128 ? back_ : other)++;
            }
        line("pixel_count", "close=%08lx wait=%lu empty=%u front=%u back=%u other=%u", hr, waited, empty, front, back_, other);
        static const int points[][2] = { { 4, 10 }, { 7, 10 }, { 8, 10 }, { 20, 10 }, { 20, 50 }, { 40, 10 }, { 40, 50 }, { 63, 63 } };
        char said[400] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + down.Offset + point[1] * down.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s(%d,%d)=%u,%u,%u,%u", used ? " " : "", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line("pixel_points", "%s removed=%08lx", said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    srv_heap->Release();
    dsv_heap->Release();
    rtv_heap->Release();
    readback->Release();
    upload->Release();
    picture->Release();
    depth->Release();
    target->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
}

// 16x16、五级 mip 的纹理，第 k 级每个像素都是 (k * 50, k * 50 + 10, 0, 255)：建好、录拷贝进去的命令、转成着色器读。上传缓冲交给调用的放
static ID3D12Resource *mip_picture(ID3D12Device *device, ID3D12GraphicsCommandList *list, ID3D12Resource **upload_out)
{
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = 16;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 5;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    ID3D12Resource *picture = NULL;
    *upload_out = NULL;
    if (FAILED(device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&picture)))) return NULL;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT mips[5] = {};
    UINT rows[5] = {};
    UINT64 total = 0;
    device->GetCopyableFootprints(&desc, 0, 5, 0, mips, rows, NULL, &total);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, total ? total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    BYTE *mapped = NULL;
    if (!upload || FAILED(upload->Map(0, NULL, (void **)&mapped))) {
        picture->Release();
        if (upload) upload->Release();
        return NULL;
    }
    for (UINT k = 0; k < 5; k++)
        for (UINT y = 0; y < rows[k]; y++)
            for (UINT x = 0; x < mips[k].Footprint.Width; x++) {
                BYTE *p = mapped + mips[k].Offset + y * mips[k].Footprint.RowPitch + x * 4;
                p[0] = (BYTE)(k * 50), p[1] = (BYTE)(k * 50 + 10), p[2] = 0, p[3] = 255;
            }
    upload->Unmap(0, NULL);
    for (UINT k = 0; k < 5; k++) {
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = picture;
        to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.SubresourceIndex = k;
        from.pResource = upload;
        from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        from.PlacedFootprint = mips[k];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    *upload_out = upload;
    return picture;
}

// 纹理、类型缓冲、组内共享内存上的原子，不带同步的栅栏，数投票的位数，带梯度的采样，问尺寸（shaders/atoms.hlsl 的计算着色器）：一组 64 个线程
static void shader_atoms(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, atoms_cs_dxil, sizeof atoms_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { atoms_cs_dxil, sizeof atoms_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("atoms_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = 8;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32_UINT;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    ID3D12Resource *grid = NULL;
    device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&grid));
    ID3D12Resource *signed_ = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 7 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 512 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *grid_upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 8 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    const UINT back = 8 * 256 + 7 * 4 + 512 * 4;
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, back, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 4, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *up = NULL;
    if (!grid || !signed_ || !results || !grid_upload || !readback || !heap || FAILED(grid_upload->Map(0, NULL, (void **)&up)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("atoms_resources", "failed");
        return;
    }
    for (UINT y = 0; y < 8; y++)
        for (UINT x = 0; x < 8; x++) ((UINT *)(up + y * 256))[x] = (x + 8 * y) * 1000;
    grid_upload->Unmap(0, NULL);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = grid;
    to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    from.pResource = grid_upload;
    from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    from.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, 8, 8, 1, 256 };
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    barrier(list, grid, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *picture_upload = NULL;
    ID3D12Resource *picture = mip_picture(device, list, &picture_upload);
    if (!picture) {
        line("atoms_resources", "picture");
        return;
    }
    D3D12_CPU_DESCRIPTOR_HANDLE at = heap->GetCPUDescriptorHandleForHeapStart();
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    device->CreateUnorderedAccessView(grid, NULL, NULL, at);
    at.ptr += step;
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.Format = DXGI_FORMAT_R32_SINT;
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.FirstElement = 1;
    uav.Buffer.NumElements = 6;
    device->CreateUnorderedAccessView(signed_, NULL, &uav, at);
    at.ptr += step;
    uav.Format = DXGI_FORMAT_UNKNOWN;
    uav.Buffer.FirstElement = 0;
    uav.Buffer.NumElements = 512;
    uav.Buffer.StructureByteStride = 4;
    device->CreateUnorderedAccessView(results, NULL, &uav, at);
    at.ptr += step;
    device->CreateShaderResourceView(picture, NULL, at);
    list->SetDescriptorHeaps(1, &heap);
    list->SetComputeRootSignature(root);
    list->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
    list->Dispatch(1, 1, 1);
    barrier(list, grid, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, signed_, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION down = {}, src = {};
    down.pResource = readback;
    down.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    down.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, 8, 8, 1, 256 };
    src.pResource = grid;
    src.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&down, 0, 0, 0, &src, NULL);
    list->CopyBufferRegion(readback, 8 * 256, signed_, 0, 7 * 4);
    list->CopyBufferRegion(readback, 8 * 256 + 7 * 4, results, 0, 512 * 4);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        auto cell = [&](UINT x, UINT y) { return ((const UINT *)(bytes + y * 256))[x]; };
        const int *sv = (const int *)(bytes + 8 * 256);
        const UINT *r = (const UINT *)(bytes + 8 * 256 + 7 * 4);
        UINT grid_hash = 2166136261u;
        for (UINT y = 0; y < 8; y++) grid_hash = fnv(bytes + y * 256, 32, grid_hash);
        line("atoms_grid", "close=%08lx wait=%lu hash=%08x or=%08x,%08x max=%u,%u add=%u,%u olds=%u,%u swap=%u,%u cas=%u,%u,%u,%u", hr, waited, grid_hash, cell(0, 1),
             cell(7, 1), cell(0, 2), cell(7, 2), cell(0, 3), cell(7, 3), cell(0, 4), cell(7, 4), cell(0, 5), cell(7, 5), cell(0, 6), cell(1, 6), cell(6, 6), cell(7, 6));
        char said[300] = "";
        for (UINT i = 0; i < 8; i++) {
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s%u/%u", i ? "," : "", r[i * 4 + 3], r[i * 4 + 2]);
        }
        line("atoms_returned", "swap/cas=%s", said);
        line("atoms_signed", "%d,%d,%d,%d,%d,%d,%d shared=%u,%u,%u", sv[0], sv[1], sv[2], sv[3], sv[4], sv[5], sv[6], r[400], r[401], r[402]);
        UINT flags = 0xffffffffu, misc = 0;
        for (UINT i = 0; i < 64; i++) {
            flags &= r[256 + i * 2] & 0xff;
            misc = fnv(&r[256 + i * 2], 8, misc ? misc : 2166136261u);
        }
        line("atoms_misc", "flags=%x sampled=%u dims=%08x hash=%08x removed=%08lx", flags, r[256] >> 8, r[257], misc, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    heap->Release();
    picture->Release();
    picture_upload->Release();
    readback->Release();
    grid_upload->Release();
    results->Release();
    signed_->Release();
    grid->Release();
    pipeline->Release();
    root->Release();
}

// 四个一组读邻居（shaders/atoms.hlsl 的像素着色器，顶点着色器借 pixel.hlsl 的）：64x64 整个盖满，每个像素读左右、上下、对角的邻居
static void shader_quad(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, pixel_ps_dxil, sizeof pixel_ps_dxil, IID_PPV_ARGS(&root));
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { pixel_vs_dxil, sizeof pixel_vs_dxil };
    pso.PS = { atoms_ps_dxil, sizeof atoms_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("quadop_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    // 剪裁距离是 x + 0.75：整个画面从 x = -0.75 起才有，左边八分之一空着
    static const float data[6][7] = {
        { -1, 1, 0.5f, 0, 0, 0, 1 }, { 1, 1, 0.5f, 0, 0, 0, 1 }, { 1, -1, 0.5f, 0, 0, 0, 1 },
        { -1, 1, 0.5f, 0, 0, 0, 1 }, { 1, -1, 0.5f, 0, 0, 0, 1 }, { -1, -1, 0.5f, 0, 0, 0, 1 },
    };
    ID3D12Resource *vertices = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof data, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    D3D12_RESOURCE_DESC target_desc = target ? target->GetDesc() : D3D12_RESOURCE_DESC{};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT down = {};
    UINT64 down_total = 0;
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &down, NULL, NULL, &down_total);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, down_total ? down_total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *vmapped = NULL;
    if (!vertices || !target || !readback || !rtv_heap || FAILED(vertices->Map(0, NULL, (void **)&vmapped)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("quadop_resources", "failed");
        return;
    }
    memcpy(vmapped, data, sizeof data);
    vertices->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    const float black[4] = { 0, 0, 0, 0 };
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->SetGraphicsRootSignature(root);
    D3D12_VIEWPORT viewport = { 0, 0, 64, 64, 0, 1 };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, 28 };
    list->IASetVertexBuffers(0, 1, &view);
    list->DrawInstanced(6, 1, 0, 0);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = down;
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        UINT hash = 2166136261u;
        for (UINT y = 0; y < 64; y++) hash = fnv(bytes + down.Offset + y * down.Footprint.RowPitch, 256, hash);
        static const int points[][2] = { { 8, 0 }, { 9, 0 }, { 8, 1 }, { 9, 1 }, { 21, 10 }, { 40, 33 }, { 4, 4 } };
        char said[300] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + down.Offset + point[1] * down.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s(%d,%d)=%u,%u,%u,%u", used ? " " : "", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line("quadop_pixels", "close=%08lx wait=%lu hash=%08x %s removed=%08lx", hr, waited, hash, said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    rtv_heap->Release();
    readback->Release();
    target->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
}

// 好几个出口的循环、缓冲问尺寸、Gather、unorm 纹理读写、计算着色器求导、16 位整数、局部数组换类型（shaders/loops.hlsl 的计算着色器）
// 着色器模型 6.6 的无绑定资源（shaders/heap.hlsl）：各种资源从描述符堆里按下标取，下标从根常量来（base 3、采样器 1，不从 0 起）
static void shader_heap(ID3D12Device *device)
{
    D3D12_FEATURE_DATA_SHADER_MODEL model = { D3D_SHADER_MODEL_6_6 };
    D3D12_FEATURE_DATA_D3D12_OPTIONS options = {};
    device->CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, &model, sizeof model);
    device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, &options, sizeof options);
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, heap_cs_dxil, sizeof heap_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { heap_cs_dxil, sizeof heap_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    // 着色器模型、绑定档按显卡不一样（ours.sh 不比 shader_model、options 那些行），记在 info_ 行里
    line("info_heap_features", "model=%x tier=%d", model.HighestShaderModel >= D3D_SHADER_MODEL_6_6 ? 0x66 : model.HighestShaderModel, options.ResourceBindingTier);
    line("heap_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    // 纹理：0 colour 4x4、1 integers 4x2（R32_UINT）、2 layers 2x2 两层、3 volume 2x2x2、4 cube 1x1 六面、5 colour2 2x2、6 canvas 4x2（可写，R32G32B32A32_FLOAT）、7 marks 8x2（可写，R32_UINT）
    struct Shape {
        D3D12_RESOURCE_DIMENSION dimension;
        UINT width, height, depth;
        DXGI_FORMAT format;
        bool writable;
    } shapes[8] = {
        { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 4, 4, 1, DXGI_FORMAT_R8G8B8A8_UNORM, false },     { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 4, 2, 1, DXGI_FORMAT_R32_UINT, false },
        { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 2, 2, 2, DXGI_FORMAT_R8G8B8A8_UNORM, false },     { D3D12_RESOURCE_DIMENSION_TEXTURE3D, 2, 2, 2, DXGI_FORMAT_R8G8B8A8_UNORM, false },
        { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 1, 1, 6, DXGI_FORMAT_R8G8B8A8_UNORM, false },     { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 2, 2, 1, DXGI_FORMAT_R8G8B8A8_UNORM, false },
        { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 4, 2, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, true }, { D3D12_RESOURCE_DIMENSION_TEXTURE2D, 8, 2, 1, DXGI_FORMAT_R32_UINT, true },
    };
    ID3D12Resource *textures[8] = {};
    bool made = true;
    for (int i = 0; i < 8; i++) {
        D3D12_RESOURCE_DESC desc = {};
        desc.Dimension = shapes[i].dimension;
        desc.Width = shapes[i].width;
        desc.Height = shapes[i].height;
        desc.DepthOrArraySize = (UINT16)shapes[i].depth;
        desc.MipLevels = 1;
        desc.Format = shapes[i].format;
        desc.SampleDesc.Count = 1;
        desc.Flags = shapes[i].writable ? D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS : D3D12_RESOURCE_FLAG_NONE;
        if (FAILED(device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&textures[i])))) made = false;
    }
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 160 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *work = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *source = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 16384, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 2560, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL, *samplers = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 24, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, 3, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&samplers));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *up = NULL;
    if (!made || !results || !work || !source || !upload || !readback || !heap || !samplers || FAILED(upload->Map(0, NULL, (void **)&up)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("heap_resources", "failed");
        return;
    }
    memset(up, 0, 16384);
    // 上传区的摆法：每张纹理的每一层（立方体每一面）一块 512 字节、行距 256；8192 起是 source 的内容
    UINT spot = 0;
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    from.pResource = upload;
    from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    for (int i = 0; i < 8; i++) {
        bool volume = shapes[i].dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        UINT pieces = volume ? 1 : shapes[i].depth, bytes = shapes[i].format == DXGI_FORMAT_R32G32B32A32_FLOAT ? 16 : 4;
        for (UINT k = 0; k < pieces; k++) {
            UINT slices = volume ? shapes[i].depth : 1;
            for (UINT z = 0; z < slices; z++)
                for (UINT y = 0; y < shapes[i].height; y++)
                    for (UINT x = 0; x < shapes[i].width; x++) {
                        BYTE *p = up + spot + z * 512 + y * 256 + x * bytes;
                        UINT n = i * 64 + (k + z) * 16 + y * 4 + x + 1;
                        if (shapes[i].format == DXGI_FORMAT_R32_UINT) *(UINT *)p = i == 7 ? 0 : 1000 + n * 7;
                        else if (bytes == 4) p[0] = (BYTE)(n * 37), p[1] = (BYTE)(n * 11 + 5), p[2] = (BYTE)(255 - n * 13), p[3] = (BYTE)(100 + n * 3);
                    }
            from.PlacedFootprint.Offset = spot;
            from.PlacedFootprint.Footprint = { shapes[i].format, shapes[i].width, shapes[i].height, slices, 256 };
            to.pResource = textures[i];
            to.SubresourceIndex = k;
            if (i != 6) list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
            spot += 512 * slices;
        }
    }
    // source：4 起类型缓冲（R8G8B8A8_UNORM，从第 1 个起，不在 16 字节对齐处）；64 起原始缓冲；128 起结构缓冲 Pair；256 起常量缓冲
    BYTE *src = up + 8192;
    for (UINT i = 0; i < 64; i++) src[i] = (BYTE)(i * 29 + 3);
    for (UINT i = 0; i < 12; i++) ((UINT *)(src + 64))[i] = 0x01000000u * i + 0x111u * (i + 1);
    for (UINT i = 0; i < 5; i++) ((UINT *)(src + 128))[i * 2] = 70 + i * 9, ((float *)(src + 128))[i * 2 + 1] = 0.5f + (float)i;
    float scale[4] = { 1.5f, 2.25f, -3.0f, 0.125f };
    UINT flags[4] = { 7, 8, 0x5a5a, 10 };
    memcpy(src + 256, scale, 16);
    memcpy(src + 272, flags, 16);
    upload->Unmap(0, NULL);
    list->CopyBufferRegion(source, 0, upload, 8192, 1024);
    list->CopyBufferRegion(work, 0, upload, 9216, 256); // 清 0
    for (int i = 0; i < 8; i++)
        if (i != 6)
            barrier(list, textures[i], D3D12_RESOURCE_STATE_COPY_DEST,
                    shapes[i].writable ? D3D12_RESOURCE_STATE_UNORDERED_ACCESS : D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    barrier(list, textures[6], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    barrier(list, source, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    barrier(list, work, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    // 描述符：从第 3 格起照 heap.hlsl 的摆法；前三格放别的东西，确认下标真的加了 base
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    D3D12_CPU_DESCRIPTOR_HANDLE start = heap->GetCPUDescriptorHandleForHeapStart();
    auto at = [&](UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ start.ptr + (SIZE_T)(3 + i) * step }; };
    for (UINT i = 0; i < 3; i++) device->CreateShaderResourceView(textures[5], NULL, D3D12_CPU_DESCRIPTOR_HANDLE{ start.ptr + (SIZE_T)i * step });
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.NumElements = 160;
    uav.Buffer.StructureByteStride = 4;
    device->CreateUnorderedAccessView(results, NULL, &uav, at(0));
    D3D12_SHADER_RESOURCE_VIEW_DESC srv = {};
    srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    device->CreateShaderResourceView(textures[0], NULL, at(1));
    device->CreateShaderResourceView(textures[1], NULL, at(2));
    device->CreateUnorderedAccessView(textures[6], NULL, NULL, at(3));
    srv.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
    srv.Texture2DArray.MipLevels = 1;
    srv.Texture2DArray.ArraySize = 2;
    device->CreateShaderResourceView(textures[2], &srv, at(4));
    srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D;
    srv.Texture3D.MipLevels = 1;
    device->CreateShaderResourceView(textures[3], &srv, at(5));
    srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBE;
    srv.TextureCube.MipLevels = 1;
    device->CreateShaderResourceView(textures[4], &srv, at(6));
    srv.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    srv.Buffer = {}; // 共用体：前面纹理的字段别留进来
    srv.Buffer.FirstElement = 1;
    srv.Buffer.NumElements = 8;
    device->CreateShaderResourceView(source, &srv, at(7));
    uav.Format = DXGI_FORMAT_R32_UINT;
    uav.Buffer.FirstElement = 3;
    uav.Buffer.NumElements = 2;
    uav.Buffer.StructureByteStride = 0;
    device->CreateUnorderedAccessView(work, NULL, &uav, at(8));
    srv.Format = DXGI_FORMAT_R32_TYPELESS;
    srv.Buffer.FirstElement = 16;
    srv.Buffer.NumElements = 12;
    srv.Buffer.Flags = D3D12_BUFFER_SRV_FLAG_RAW;
    device->CreateShaderResourceView(source, &srv, at(9));
    uav.Format = DXGI_FORMAT_R32_TYPELESS;
    uav.Buffer.FirstElement = 16;
    uav.Buffer.NumElements = 16;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    device->CreateUnorderedAccessView(work, NULL, &uav, at(10));
    srv.Format = DXGI_FORMAT_UNKNOWN;
    srv.Buffer.FirstElement = 16;
    srv.Buffer.NumElements = 5;
    srv.Buffer.StructureByteStride = 8;
    srv.Buffer.Flags = D3D12_BUFFER_SRV_FLAG_NONE;
    device->CreateShaderResourceView(source, &srv, at(11));
    D3D12_CONSTANT_BUFFER_VIEW_DESC cbv = { source->GetGPUVirtualAddress() + 256, 256 };
    device->CreateConstantBufferView(&cbv, at(12));
    device->CreateUnorderedAccessView(textures[7], NULL, NULL, at(13));
    device->CreateShaderResourceView(textures[5], NULL, at(14));
    // 空描述符：资源给 NULL，视图描述照常给
    D3D12_SHADER_RESOURCE_VIEW_DESC none = {};
    none.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    none.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    none.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    none.Texture2D.MipLevels = 1;
    device->CreateShaderResourceView(NULL, &none, at(15));
    none = {};
    none.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    none.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    none.Buffer.NumElements = 8;
    none.Buffer.StructureByteStride = 8;
    device->CreateShaderResourceView(NULL, &none, at(16));
    none.Format = DXGI_FORMAT_R32G32B32A32_FLOAT;
    none.Buffer.StructureByteStride = 0;
    device->CreateShaderResourceView(NULL, &none, at(17));
    // 采样器：0 线性（不该用到）、1 点采样夹边、2 线性夹边
    D3D12_SAMPLER_DESC sampler = {};
    sampler.AddressU = sampler.AddressV = sampler.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
    sampler.MaxLOD = D3D12_FLOAT32_MAX;
    D3D12_CPU_DESCRIPTOR_HANDLE sampler_at = samplers->GetCPUDescriptorHandleForHeapStart();
    UINT sampler_step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
    sampler.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
    device->CreateSampler(&sampler, sampler_at);
    sampler.Filter = D3D12_FILTER_MIN_MAG_MIP_POINT;
    device->CreateSampler(&sampler, D3D12_CPU_DESCRIPTOR_HANDLE{ sampler_at.ptr + sampler_step });
    sampler.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
    device->CreateSampler(&sampler, D3D12_CPU_DESCRIPTOR_HANDLE{ sampler_at.ptr + 2 * sampler_step });
    ID3D12DescriptorHeap *both[2] = { heap, samplers };
    list->SetDescriptorHeaps(2, both);
    list->SetComputeRootSignature(root);
    UINT pick[4] = { 3, 1, 0, 0 };
    list->SetComputeRoot32BitConstants(0, 4, pick, 0);
    list->Dispatch(1, 1, 1);
    barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, work, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, textures[6], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, textures[7], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, results, 0, 640);
    list->CopyBufferRegion(readback, 640, work, 0, 256);
    D3D12_TEXTURE_COPY_LOCATION back = {}, tex = {};
    back.pResource = readback;
    back.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    tex.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    back.PlacedFootprint.Offset = 1536;
    back.PlacedFootprint.Footprint = { DXGI_FORMAT_R32G32B32A32_FLOAT, 4, 2, 1, 256 };
    tex.pResource = textures[6];
    list->CopyTextureRegion(&back, 0, 0, 0, &tex, NULL);
    back.PlacedFootprint.Offset = 2048;
    back.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, 8, 2, 1, 256 };
    tex.pResource = textures[7];
    list->CopyTextureRegion(&back, 0, 0, 0, &tex, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *r = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&r)) && r) {
        // 每个线程 20 个数（heap.hlsl）：按第几个数分开算摘要，哪一类错了一眼看得出
        auto column = [&](UINT k) {
            UINT h = 2166136261u;
            for (UINT t = 0; t < 8; t++) h = fnv(&r[t * 20 + k], 4, h);
            return h;
        };
        auto cell = [&](UINT t, UINT k) { return r[t * 20 + k]; };
        line("heap_textures", "close=%08lx wait=%lu load=%08x uint=%08x sample=%08x array=%08x volume=%08x cube=%08x t1=%08x,%08x,%08x,%08x,%08x,%08x", hr, waited, column(0),
             column(1), column(2), column(3), column(4), column(5), cell(1, 0), cell(1, 1), cell(1, 2), cell(1, 3), cell(1, 4), cell(1, 5));
        line("heap_buffers", "typed=%08x raw=%08x pairs=%08x cbuffer=%08x t3=%08x,%08x,%08x,%08x", column(6), column(7), column(8), column(9), cell(3, 6), cell(3, 7), cell(3, 8), cell(3, 9));
        line("heap_more", "dims=%08x linear=%08x either=%08x t0=%08x,%08x t1=%08x,%08x", column(10), column(11), column(12), cell(0, 10), cell(0, 11), cell(1, 11), cell(1, 12));
        UINT seen = 0;
        for (UINT t = 0; t < 8; t++) seen |= cell(t, 15) < 32 ? 1u << cell(t, 15) : 0x80000000u;
        line("heap_exchange", "raw=%08x texture=%08x t5=%08x,%08x same_address=%08x", column(13), column(14), cell(5, 13), cell(5, 14), seen);
        line("heap_null", "texture=%08x pairs=%08x typed=%08x ran=%08x t2=%08x,%08x,%08x,%08x", column(16), column(17), column(18), column(19), cell(2, 16), cell(2, 17),
             cell(2, 18), cell(2, 19));
        const UINT *w = r + 160;
        line("heap_writes", "work=%08x typed=%u,%u raw=%u,%u,%u canvas=%08x marks=%08x m=%08x,%08x,%08x,%08x", fnv(w, 256), w[3], w[4], w[16], w[23], w[24], fnv(r + 448, 64, fnv(r + 384, 64)),
             fnv(r + 512, 32) ^ fnv(r + 576, 32), r[512], r[513], r[514], r[576 + 5]);
        readback->Unmap(0, NULL);
    }
    list->Release();
    samplers->Release();
    heap->Release();
    readback->Release();
    upload->Release();
    source->Release();
    work->Release();
    results->Release();
    for (int i = 0; i < 8; i++) textures[i]->Release();
    pipeline->Release();
    root->Release();
}

// 比较采样（cmp.hlsl）：深度纹理是 R32_TYPELESS 带深度模板标志，着色器看它是 R32_FLOAT；三个静态比较采样器；再加 64 位原始缓冲、结构缓冲的读写
static void shader_compare(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, cmp_cs_dxil, sizeof cmp_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { cmp_cs_dxil, sizeof cmp_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("cmp_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = 4;
    desc.Height = 4;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32_TYPELESS;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    ID3D12Resource *depth = NULL;
    HRESULT made = device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&depth));
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 96 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *out = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *wide = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 5, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *up = NULL;
    line("cmp_depth", "create=%08lx", made);
    if (FAILED(made) || !results || !out || !wide || !upload || !readback || !heap || FAILED(upload->Map(0, NULL, (void **)&up)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("cmp_resources", "failed");
        return;
    }
    memset(up, 0, 4096);
    // 0 起深度纹理 4x4（行距 256）：第 i 个是 i * 0.37 的小数部分；2048 起 32 个 64 位数
    for (UINT i = 0; i < 16; i++) {
        float d = (float)(i * 37 % 100) / 100.0f;
        memcpy(up + (i / 4) * 256 + (i % 4) * 4, &d, 4);
    }
    for (UINT i = 0; i < 32; i++) {
        UINT64 x = 0x0123456789abcdefull * (i + 1) + (0xfedcba9876543210ull >> (i % 13));
        memcpy(up + 2048 + i * 8, &x, 8);
    }
    upload->Unmap(0, NULL);
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    device->GetCopyableFootprints(&desc, 0, 1, 0, &footprint, NULL, NULL, NULL);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    from.pResource = upload;
    from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    from.PlacedFootprint = footprint;
    from.PlacedFootprint.Offset = 0;
    from.PlacedFootprint.Footprint.RowPitch = 256;
    to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    to.pResource = depth;
    to.SubresourceIndex = 0;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    list->CopyBufferRegion(wide, 0, upload, 2048, 256);
    list->CopyBufferRegion(out, 0, upload, 3072, 256); // 清 0
    barrier(list, depth, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    barrier(list, wide, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    barrier(list, out, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    D3D12_CPU_DESCRIPTOR_HANDLE start = heap->GetCPUDescriptorHandleForHeapStart();
    auto at = [&](UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ start.ptr + (SIZE_T)i * step }; };
    D3D12_SHADER_RESOURCE_VIEW_DESC srv = {};
    srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    srv.Format = DXGI_FORMAT_R32_FLOAT;
    srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    srv.Texture2D.MipLevels = 1;
    device->CreateShaderResourceView(depth, &srv, at(0));
    srv = {};
    srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    srv.Format = DXGI_FORMAT_R32_TYPELESS;
    srv.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    srv.Buffer.NumElements = 64;
    srv.Buffer.Flags = D3D12_BUFFER_SRV_FLAG_RAW;
    device->CreateShaderResourceView(wide, &srv, at(1));
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.NumElements = 96;
    uav.Buffer.StructureByteStride = 4;
    device->CreateUnorderedAccessView(results, NULL, &uav, at(2));
    uav.Format = DXGI_FORMAT_R32_TYPELESS;
    uav.Buffer.NumElements = 32;
    uav.Buffer.StructureByteStride = 0;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    device->CreateUnorderedAccessView(out, NULL, &uav, at(3));
    uav.Format = DXGI_FORMAT_UNKNOWN;
    uav.Buffer.FirstElement = 16; // out 的后 128 字节
    uav.Buffer.NumElements = 8;
    uav.Buffer.StructureByteStride = 8;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_NONE;
    device->CreateUnorderedAccessView(out, NULL, &uav, at(4));
    ID3D12DescriptorHeap *heaps[1] = { heap };
    list->SetDescriptorHeaps(1, heaps);
    list->SetComputeRootSignature(root);
    list->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
    list->Dispatch(1, 1, 1);
    barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, results, 0, 384);
    list->CopyBufferRegion(readback, 512, out, 0, 256);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *r = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&r)) && r) {
        // 每个线程 12 个数（cmp.hlsl）：按第几个数分开算摘要
        auto column = [&](UINT k) {
            UINT h = 2166136261u;
            for (UINT t = 0; t < 8; t++) h = fnv(&r[t * 12 + k], 4, h);
            return h;
        };
        auto cell = [&](UINT t, UINT k) { return r[t * 12 + k]; };
        line("cmp_point", "close=%08lx wait=%lu less=%08x offset=%08x above=%08x below=%08x t5=%08x,%08x,%08x,%08x", hr, waited, column(0), column(4), column(5), column(6),
             cell(5, 0), cell(5, 4), cell(5, 5), cell(5, 6));
        // 线性过滤的结果按 1/256 四舍五入再比：规范只保证至少 8 位小数精度，过滤单元各家不一样（WARP 把坐标小数截到 1/256、权重精确；
        // 苹果 GPU 坐标落在格点上权重也差一点，0.34375 答 0.34387），逐位比只是在比某一家的实现（v5-58）
        auto step256 = [&](UINT t, UINT k) {
            float v;
            memcpy(&v, &r[t * 12 + k], 4);
            return (UINT)(v * 256.0f + 0.5f);
        };
        auto column256 = [&](UINT k) {
            UINT h = 2166136261u;
            for (UINT t = 0; t < 8; t++) {
                UINT q = step256(t, k);
                h = fnv(&q, 4, h);
            }
            return h;
        };
        line("cmp_linear", "middle=%08x uneven=%08x offset=%08x outside=%08x t2=%u,%u,%u,%u(/256)", column256(1), column256(2), column256(7), column256(8),
             step256(2, 1), step256(2, 2), step256(2, 7), step256(2, 8));
        line("cmp_wrap", "greater=%08x t=%08x,%08x,%08x,%08x", column(3), cell(0, 3), cell(1, 3), cell(6, 3), cell(7, 3));
        line("cmp_wide", "c=%08x out=%08x pairs=%08x t3=%08x,%08x ran=%08x", column(9) ^ column(10), fnv(r + 128, 128), fnv(r + 160, 64), cell(3, 9), cell(3, 10), column(11));
        readback->Unmap(0, NULL);
    }
    list->Release();
    heap->Release();
    readback->Release();
    upload->Release();
    wide->Release();
    out->Release();
    results->Release();
    depth->Release();
    pipeline->Release();
    root->Release();
}

static void shader_loops(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, loops_cs_dxil, sizeof loops_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { loops_cs_dxil, sizeof loops_cs_dxil };
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    pso.CS = { loops_line_dxil, sizeof loops_line_dxil };
    ID3D12PipelineState *line_pipeline = NULL, *more_pipeline = NULL;
    HRESULT hr3 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&line_pipeline)) : E_FAIL;
    pso.CS = { loops_more_dxil, sizeof loops_more_dxil };
    HRESULT hr4 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&more_pipeline)) : E_FAIL;
    line("loops_pipeline", "root=%08lx pipeline=%08lx line=%08lx more=%08lx", hr, hr2, hr3, hr4);
    if (!pipeline || !line_pipeline || !more_pipeline) {
        if (pipeline) pipeline->Release();
        if (line_pipeline) line_pipeline->Release();
        if (more_pipeline) more_pipeline->Release();
        if (root) root->Release();
        return;
    }
    const UINT words = 944;
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = 4;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    ID3D12Resource *picture = NULL, *colours = NULL;
    device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&picture));
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, NULL, IID_PPV_ARGS(&colours));
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, words * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *source = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 4 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, words * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 5, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *up = NULL;
    if (!picture || !colours || !results || !source || !upload || !readback || !heap || FAILED(upload->Map(0, NULL, (void **)&up)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("loops_resources", "failed");
        return;
    }
    for (UINT y = 0; y < 4; y++)
        for (UINT x = 0; x < 4; x++) {
            BYTE *p = up + y * 256 + x * 4;
            p[0] = (BYTE)(x * 60), p[1] = (BYTE)(y * 60), p[2] = (BYTE)(x * 16 + y * 4), p[3] = (BYTE)(200 + x + y * 4);
        }
    upload->Unmap(0, NULL);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = picture;
    to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    from.pResource = upload;
    from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    from.PlacedFootprint.Footprint = { DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 1, 256 };
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    D3D12_CPU_DESCRIPTOR_HANDLE at = heap->GetCPUDescriptorHandleForHeapStart();
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.Format = DXGI_FORMAT_UNKNOWN;
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.NumElements = words;
    uav.Buffer.StructureByteStride = 4;
    device->CreateUnorderedAccessView(results, NULL, &uav, at);
    at.ptr += step;
    device->CreateUnorderedAccessView(colours, NULL, NULL, at);
    at.ptr += step;
    D3D12_SHADER_RESOURCE_VIEW_DESC srv = {};
    srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    srv.Format = DXGI_FORMAT_UNKNOWN;
    srv.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    srv.Buffer.FirstElement = 2;
    srv.Buffer.NumElements = 5;
    srv.Buffer.StructureByteStride = 8;
    device->CreateShaderResourceView(source, &srv, at);
    at.ptr += step;
    srv.Format = DXGI_FORMAT_R32_TYPELESS;
    srv.Buffer.FirstElement = 4;
    srv.Buffer.NumElements = 9;
    srv.Buffer.StructureByteStride = 0;
    srv.Buffer.Flags = D3D12_BUFFER_SRV_FLAG_RAW;
    device->CreateShaderResourceView(source, &srv, at);
    at.ptr += step;
    device->CreateShaderResourceView(picture, NULL, at);
    list->SetDescriptorHeaps(1, &heap);
    list->SetComputeRootSignature(root);
    list->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
    list->Dispatch(1, 1, 1);
    list->SetPipelineState(line_pipeline);
    list->Dispatch(1, 1, 1);
    list->SetPipelineState(more_pipeline);
    list->Dispatch(1, 1, 1);
    barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, results, 0, words * 4);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *r = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&r)) && r) {
        // 每个线程 12 个数：0、1 循环，2 尺寸，3 到 6 Gather，7 unorm，8 求导，9、10 16 位，11 换类型；768 起是循环出口写的，832 起是两层循环里 return 的
        auto hash_of = [&](UINT first, UINT count) {
            UINT h = 2166136261u;
            for (UINT i = 0; i < 64; i++) h = fnv(&r[i * 12 + first], count * 4, h);
            return h;
        };
        line("loops_flow", "close=%08lx wait=%lu hash=%08x exits=%08x returns=%08x t0=%u,%u t5=%u,%u t50=%u,%u exit5=%u ret50=%u ret3=%u", hr, waited, hash_of(0, 2),
             fnv(&r[768], 64 * 4), fnv(&r[832], 64 * 4), r[0], r[1], r[60], r[61], r[600], r[601], r[768 + 5], r[832 + 50], r[832 + 3]);
        line("loops_dims", "t0=%08x t63=%08x", r[2], r[63 * 12 + 2]);
        line("loops_gather", "hash=%08x t0=%08x,%08x,%08x,%08x t5=%08x,%08x,%08x,%08x t15=%08x,%08x,%08x,%08x", hash_of(3, 4), r[3], r[4], r[5], r[6], r[63], r[64], r[65],
             r[66], r[183], r[184], r[185], r[186]);
        line("loops_unorm", "hash=%08x t0=%08x t7=%08x t14=%08x", hash_of(7, 1), r[7], r[7 * 12 + 7], r[14 * 12 + 7]);
        line("loops_deriv", "hash=%08x t0=%08x t1=%08x t9=%08x t18=%08x", hash_of(8, 1), r[8], r[12 + 8], r[9 * 12 + 8], r[18 * 12 + 8]);
        line("loops_half", "hash=%08x t1=%08x,%08x t20=%08x,%08x t63=%08x,%08x", hash_of(9, 2), r[12 + 9], r[12 + 10], r[240 + 9], r[240 + 10], r[756 + 9], r[756 + 10]);
        line("loops_recast", "hash=%08x t0=%08x t9=%08x removed=%08lx", hash_of(11, 1), r[11], r[9 * 12 + 11], device->GetDeviceRemovedReason());
        line("loops_line", "hash=%08x t0=%08x t1=%08x t2=%08x t3=%08x t6=%08x", fnv(&r[896], 16 * 4), r[896], r[897], r[898], r[899], r[902]);
        char kinds[16 * 3 + 1] = "";
        for (UINT i = 0; i < 16; i++) snprintf(kinds + i * 3, 4, "%02x%s", r[912 + i * 2], i < 15 ? "," : "");
        line("loops_specials", "%s", kinds);
        line("loops_offset", "hash=%08x t0=%08x t3=%08x", fnv(&r[913], 31 * 4), r[913], r[919]);
        readback->Unmap(0, NULL);
    }
    list->Release();
    heap->Release();
    readback->Release();
    upload->Release();
    source->Release();
    results->Release();
    colours->Release();
    picture->Release();
    more_pipeline->Release();
    line_pipeline->Release();
    pipeline->Release();
    root->Release();
}

// 签名里一项占三行（shaders/loops.hlsl 的顶点、像素着色器）：两个三角形各读、各多写不同的行
static void shader_arrays(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, loops_vs_dxil, sizeof loops_vs_dxil, IID_PPV_ARGS(&root));
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        // 故意放在第 17 号槽（D3D12 有 32 个输入槽）
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 17, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 17, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { loops_vs_dxil, sizeof loops_vs_dxil };
    pso.PS = { loops_ps_dxil, sizeof loops_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr2 = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("arrays_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    // 左上的三角形读第 1 行、多写第 0 行；右下的读第 0 行、多写第 2 行
    static const float data[6][7] = {
        { -1, 1, 0.5f, 1, 0, 0, 1 }, { 1, 1, 0.5f, 1, 0, 0, 1 }, { -1, -1, 0.5f, 1, 0, 0, 1 },
        { 1, 1, 0.5f, 0, 2, 0, 1 }, { 1, -1, 0.5f, 0, 2, 0, 1 }, { -1, -1, 0.5f, 0, 2, 0, 1 },
    };
    ID3D12Resource *vertices = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof data, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    D3D12_RESOURCE_DESC target_desc = target ? target->GetDesc() : D3D12_RESOURCE_DESC{};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT down = {};
    UINT64 down_total = 0;
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &down, NULL, NULL, &down_total);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, down_total ? down_total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    ID3D12GraphicsCommandList *list = NULL;
    BYTE *vmapped = NULL;
    if (!vertices || !target || !readback || !rtv_heap || FAILED(vertices->Map(0, NULL, (void **)&vmapped)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("arrays_resources", "failed");
        return;
    }
    memcpy(vmapped, data, sizeof data);
    vertices->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    const float black[4] = { 0, 0, 0, 0 };
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->SetGraphicsRootSignature(root);
    D3D12_VIEWPORT viewport = { 0, 0, 64, 64, 0, 1 };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, 28 };
    list->IASetVertexBuffers(17, 1, &view);
    list->DrawInstanced(6, 1, 0, 0);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
    to.pResource = readback;
    to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    to.PlacedFootprint = down;
    from.pResource = target;
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        UINT hash = 2166136261u;
        for (UINT y = 0; y < 64; y++) hash = fnv(bytes + down.Offset + y * down.Footprint.RowPitch, 256, hash);
        static const int points[][2] = { { 8, 8 }, { 56, 56 }, { 40, 10 }, { 10, 40 } };
        char said[300] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + down.Offset + point[1] * down.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, "%s(%d,%d)=%u,%u,%u,%u", used ? " " : "", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line("arrays_pixels", "close=%08lx wait=%lu hash=%08x %s removed=%08lx", hr, waited, hash, said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    rtv_heap->Release();
    readback->Release();
    target->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
}

// ---- 交换链（文档：IDXGIFactory2::CreateSwapChainForHwnd、DXGI_SWAP_CHAIN_DESC1、IDXGISwapChain3、翻转模型）----
// 窗口只建不显示。问：允许撕裂答什么；宽高给 0 时取多大；哪些建法不认（给设备不给队列、只要 1 个缓冲、旧的 bitblt 模式、sRGB 格式）；
// 后备缓冲是什么样的资源、序号怎么轮、Present 和 TEST 答什么；还拿着缓冲时改大小答什么，放掉以后呢；清屏以后读回后备缓冲
static LRESULT CALLBACK probe_window_proc(HWND window, UINT message, WPARAM w, LPARAM l) { return DefWindowProcW(window, message, w, l); }

static void swap_chain(ID3D12Device *device, IDXGIFactory4 *factory)
{
    IDXGIFactory5 *factory5 = NULL;
    BOOL tearing = -1;
    UINT16 small = 0;
    HRESULT hr_tearing = E_NOINTERFACE, hr_small = E_NOINTERFACE;
    if (SUCCEEDED(factory->QueryInterface(IID_PPV_ARGS(&factory5)))) {
        hr_tearing = factory5->CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, &tearing, sizeof tearing);
        hr_small = factory5->CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, &small, sizeof small);
        factory5->Release();
    }
    line("swap_tearing", "hr=%08lx allow=%d small=%08lx", hr_tearing, tearing, hr_small);

    WNDCLASSW window_class = {};
    window_class.lpfnWndProc = probe_window_proc;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"keainie-probe-swap";
    RegisterClassW(&window_class);
    RECT frame = { 0, 0, 160, 90 };
    AdjustWindowRect(&frame, WS_OVERLAPPEDWINDOW, FALSE);
    HWND window = CreateWindowExW(0, window_class.lpszClassName, L"keainie probe", WS_OVERLAPPEDWINDOW, 0, 0, frame.right - frame.left, frame.bottom - frame.top,
                                  NULL, NULL, window_class.hInstance, NULL);
    RECT client = {};
    GetClientRect(window, &client);
    Submit gpu;
    if (!window || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("swap_setup", "window=%d", window != NULL);
        return;
    }
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.Scaling = DXGI_SCALING_STRETCH;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    auto attempt = [&](IUnknown *owner, DXGI_SWAP_CHAIN_DESC1 d) -> HRESULT {
        IDXGISwapChain1 *made = NULL;
        HRESULT hr = factory->CreateSwapChainForHwnd(owner, window, &d, NULL, NULL, &made);
        if (made) made->Release();
        return hr;
    };
    DXGI_SWAP_CHAIN_DESC1 one = desc, blt = desc, srgb = desc;
    one.BufferCount = 1;
    blt.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
    srgb.Format = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
    HRESULT hr_device = attempt(device, desc), hr_one = attempt(gpu.queue, one), hr_blt = attempt(gpu.queue, blt), hr_srgb = attempt(gpu.queue, srgb);
    line("swap_rules", "device=%08lx one=%08lx blt=%08lx srgb=%08lx", hr_device, hr_one, hr_blt, hr_srgb);

    IDXGISwapChain1 *chain1 = NULL;
    HRESULT hr = factory->CreateSwapChainForHwnd(gpu.queue, window, &desc, NULL, NULL, &chain1);
    IDXGISwapChain3 *chain = NULL;
    if (chain1) chain1->QueryInterface(IID_PPV_ARGS(&chain));
    HRESULT hr_twice = attempt(gpu.queue, desc);
    DXGI_SWAP_CHAIN_DESC1 got = {};
    if (chain) chain->GetDesc1(&got);
    line("swap_create", "hr=%08lx chain3=%d twice=%08lx client=%ldx%ld size=%ux%u count=%u format=%u swap=%u", hr, chain != NULL, hr_twice, client.right, client.bottom,
         got.Width, got.Height, got.BufferCount, got.Format, got.SwapEffect);
    if (!chain) {
        if (chain1) chain1->Release();
        DestroyWindow(window);
        return;
    }
    ID3D12Resource *buffer[2] = {}, *again = NULL, *third = NULL;
    HRESULT hr0 = chain->GetBuffer(0, IID_PPV_ARGS(&buffer[0])), hr1 = chain->GetBuffer(1, IID_PPV_ARGS(&buffer[1])), hr2 = chain->GetBuffer(2, IID_PPV_ARGS(&third));
    chain->GetBuffer(0, IID_PPV_ARGS(&again));
    D3D12_RESOURCE_DESC b = {};
    D3D12_HEAP_PROPERTIES heap = {};
    D3D12_HEAP_FLAGS heap_flags = D3D12_HEAP_FLAG_NONE;
    HRESULT hr_heap = E_FAIL;
    if (buffer[0]) {
        b = buffer[0]->GetDesc();
        hr_heap = buffer[0]->GetHeapProperties(&heap, &heap_flags);
    }
    line("swap_buffers", "hr0=%08lx hr1=%08lx hr2=%08lx same=%d differ=%d dim=%u %llux%u layers=%u mips=%u format=%u flags=%x heap=%08lx/%u index=%u", hr0, hr1, hr2,
         again == buffer[0], buffer[0] != buffer[1], b.Dimension, (unsigned long long)b.Width, b.Height, b.DepthOrArraySize, b.MipLevels, b.Format, b.Flags, hr_heap,
         heap.Type, chain->GetCurrentBackBufferIndex());
    if (again) again->Release();
    if (third) third->Release();

    // 清后备缓冲 0、读回一个像素，再交出去
    const UINT pitch = 768;
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, pitch * 90, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC rtv_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&rtv_desc, IID_PPV_ARGS(&rtv));
    ID3D12GraphicsCommandList *list = NULL;
    unsigned pixel[4] = {};
    HRESULT hr_present = E_FAIL, hr_test = E_FAIL, hr_again = E_FAIL;
    UINT index_present = 99, index_test = 99, index_again = 99;
    if (buffer[0] && readback && rtv &&
        SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        device->CreateRenderTargetView(buffer[0], NULL, rtv->GetCPUDescriptorHandleForHeapStart());
        barrier(list, buffer[0], D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
        const float color[4] = { 0.25f, 0.5f, 0.75f, 1.0f };
        list->ClearRenderTargetView(rtv->GetCPUDescriptorHandleForHeapStart(), color, 0, NULL);
        barrier(list, buffer[0], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = readback;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint.Footprint = { DXGI_FORMAT_R8G8B8A8_UNORM, got.Width, got.Height, 1, pitch };
        from.pResource = buffer[0];
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        barrier(list, buffer[0], D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_PRESENT);
        list->Close();
        gpu.run(list);
        unsigned char *bytes = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&bytes)) && bytes) {
            for (int k = 0; k < 4; k++) pixel[k] = bytes[5 * pitch + 5 * 4 + k];
            readback->Unmap(0, NULL);
        }
        hr_present = chain->Present(1, 0);
        index_present = chain->GetCurrentBackBufferIndex();
        hr_test = chain->Present(0, DXGI_PRESENT_TEST);
        index_test = chain->GetCurrentBackBufferIndex();
        hr_again = chain->Present(0, 0);
        index_again = chain->GetCurrentBackBufferIndex();
    }
    line("swap_present", "pixel=%u,%u,%u,%u present=%08lx index=%u test=%08lx index_test=%u again=%08lx index_again=%u", pixel[0], pixel[1], pixel[2], pixel[3],
         hr_present, index_present, hr_test, index_test, hr_again, index_again);
    // 数交了几回、问上一回什么时候上的屏、交代 HDR 的亮度
    {
        UINT last = 99, last_test = 99, last_again = 99;
        DXGI_FRAME_STATISTICS stats = {};
        const HRESULT hr_last = chain->GetLastPresentCount(&last);
        chain->Present(0, DXGI_PRESENT_TEST), chain->GetLastPresentCount(&last_test);
        chain->Present(0, 0), chain->Present(0, 0), chain->GetLastPresentCount(&last_again);
        const HRESULT hr_stats = chain->GetFrameStatistics(&stats);
        line("swap_counts", "%08lx %u test=%u again=%u", hr_last, last, last_test, last_again);
        line("info_swap_stats", "%08lx count=%u refresh=%u sync=%u qpc=%d gpu=%d", hr_stats, stats.PresentCount, stats.PresentRefreshCount, stats.SyncRefreshCount, stats.SyncQPCTime.QuadPart != 0, stats.SyncGPUTime.QuadPart != 0);
        IDXGISwapChain4 *chain4 = NULL;
        if (SUCCEEDED(chain->QueryInterface(IID_PPV_ARGS(&chain4)))) {
            DXGI_HDR_METADATA_HDR10 hdr = { { 34000, 16000 }, { 13250, 34500 }, { 7500, 3000 }, { 15635, 16450 }, 1000, 1, 800, 400 };
            const HRESULT none = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_NONE, 0, NULL), none_size = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_NONE, sizeof hdr, &hdr), good = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof hdr, &hdr),
                          less = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof hdr - 4, &hdr), more = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof hdr + 4, &hdr), null = chain4->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof hdr, NULL),
                          strange = chain4->SetHDRMetaData((DXGI_HDR_METADATA_TYPE)7, sizeof hdr, &hdr);
            line("swap_hdr", "none=%08lx none_size=%08lx hdr10=%08lx less=%08lx more=%08lx null=%08lx strange=%08lx", none, none_size, good, less, more, null, strange);
            chain4->Release();
        }
    }

    // 改大小：还拿着缓冲时、放掉以后
    HRESULT hr_busy = chain->ResizeBuffers(0, 100, 50, DXGI_FORMAT_UNKNOWN, 0);
    for (ID3D12Resource *&each : buffer)
        if (each) each->Release(), each = NULL;
    gpu.queue->Signal(gpu.fence, ++gpu.value);
    HANDLE idle = CreateEventW(NULL, FALSE, FALSE, NULL);
    gpu.fence->SetEventOnCompletion(gpu.value, idle);
    WaitForSingleObject(idle, 10000);
    chain->Present(0, 0); // 序号走到 1，看改完回不回 0
    UINT index_before = chain->GetCurrentBackBufferIndex();
    gpu.queue->Signal(gpu.fence, ++gpu.value);
    gpu.fence->SetEventOnCompletion(gpu.value, idle);
    WaitForSingleObject(idle, 10000);
    CloseHandle(idle);
    HRESULT hr_resize = chain->ResizeBuffers(0, 100, 50, DXGI_FORMAT_UNKNOWN, 0);
    DXGI_SWAP_CHAIN_DESC1 resized = {};
    chain->GetDesc1(&resized);
    UINT index_resized = chain->GetCurrentBackBufferIndex();
    ID3D12Resource *fresh = NULL;
    D3D12_RESOURCE_DESC fresh_desc = {};
    if (SUCCEEDED(chain->GetBuffer(0, IID_PPV_ARGS(&fresh)))) {
        fresh_desc = fresh->GetDesc();
        fresh->Release();
    }
    line("swap_resize", "busy=%08lx resize=%08lx size=%ux%u count=%u before=%u index=%u buffer=%llux%u", hr_busy, hr_resize, resized.Width, resized.Height,
         resized.BufferCount, index_before, index_resized, (unsigned long long)fresh_desc.Width, fresh_desc.Height);
    // 改缓冲个数和格式：3 个 B8G8R8A8，第 3 个拿得到、格式跟着变；个数 1 不认；sRGB 不认
    HRESULT hr_count = chain->ResizeBuffers(3, 0, 0, DXGI_FORMAT_B8G8R8A8_UNORM, 0);
    DXGI_SWAP_CHAIN_DESC1 counted = {};
    chain->GetDesc1(&counted);
    ID3D12Resource *buf3 = NULL;
    HRESULT hr_buf3 = chain->GetBuffer(2, IID_PPV_ARGS(&buf3));
    D3D12_RESOURCE_DESC buf3_desc = {};
    if (buf3) buf3_desc = buf3->GetDesc(), buf3->Release();
    HRESULT hr_count1 = chain->ResizeBuffers(1, 0, 0, DXGI_FORMAT_UNKNOWN, 0);
    HRESULT hr_count_srgb = chain->ResizeBuffers(0, 0, 0, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, 0);
    chain->GetDesc1(&resized);
    line("swap_resize_count", "hr=%08lx count=%u format=%u size=%ux%u third=%08lx %llux%u format=%u one=%08lx srgb=%08lx after=%u/%u", hr_count, counted.BufferCount,
         counted.Format, counted.Width, counted.Height, hr_buf3, (unsigned long long)buf3_desc.Width, buf3_desc.Height, buf3_desc.Format, hr_count1, hr_count_srgb,
         resized.BufferCount, resized.Format);
    BOOL fullscreen = -1;
    HRESULT hr_full = chain->GetFullscreenState(&fullscreen, NULL);
    ID3D12CommandQueue *owner = NULL;
    HRESULT hr_owner = chain->GetDevice(IID_PPV_ARGS(&owner));
    line("swap_misc", "fullscreen=%08lx/%d get_device=%08lx same_queue=%d", hr_full, fullscreen, hr_owner, owner == gpu.queue);
    if (owner) owner->Release();
    // GetDevice 拿别的接口问（程序常拿 D3D10、D3D11、D3D12 的设备挨个问，看交换链是哪一种的）
    IUnknown *asked = NULL;
    auto ask_device = [&](REFIID iid, void **same_as) -> HRESULT {
        asked = (IUnknown *)(uintptr_t)1;
        HRESULT hr = chain->GetDevice(iid, (void **)&asked);
        if (same_as) *same_as = asked;
        return hr;
    };
    void *got12 = NULL, *got_unknown = NULL;
    HRESULT hr12 = ask_device(__uuidof(ID3D12Device), &got12);
    bool same12 = got12 == (void *)device, null12 = got12 == NULL;
    if (SUCCEEDED(hr12) && got12) ((IUnknown *)got12)->Release();
    HRESULT hr_unknown = ask_device(__uuidof(IUnknown), &got_unknown);
    bool null_unknown = got_unknown == NULL;
    IUnknown *unknown_queue = NULL;
    gpu.queue->QueryInterface(IID_PPV_ARGS(&unknown_queue));
    bool unknown_is_queue = got_unknown && got_unknown == (void *)unknown_queue;
    if (unknown_queue) unknown_queue->Release();
    if (SUCCEEDED(hr_unknown) && got_unknown) ((IUnknown *)got_unknown)->Release();
    static const GUID d3d11_device = { 0xdb6f6ddb, 0xac77, 0x4e88, { 0x82, 0x53, 0x81, 0x9d, 0xf9, 0xbb, 0xf1, 0x40 } };
    static const GUID d3d10_device = { 0x9b7e4c0f, 0x342c, 0x4106, { 0xa1, 0x9f, 0x4f, 0x27, 0x04, 0xf6, 0x89, 0xf0 } };
    void *got11 = NULL, *got10 = NULL;
    HRESULT hr11 = ask_device(d3d11_device, &got11), hr10 = ask_device(d3d10_device, &got10);
    line("swap_get_device", "d3d12=%08lx same=%d null=%d unknown=%08lx null=%d is_queue=%d d3d11=%08lx null=%d d3d10=%08lx null=%d", hr12, same12, null12, hr_unknown,
         null_unknown, unknown_is_queue, hr11, got11 == NULL, hr10, got10 == NULL);
    DXGI_SWAP_CHAIN_DESC old = {};
    HRESULT hr_old = chain->GetDesc(&old);
    line("swap_desc", "hr=%08lx %ux%u refresh=%u/%u format=%u scanline=%u scaling=%u samples=%u/%u usage=%x count=%u window=%d windowed=%d swap=%u flags=%x", hr_old,
         old.BufferDesc.Width, old.BufferDesc.Height, old.BufferDesc.RefreshRate.Numerator, old.BufferDesc.RefreshRate.Denominator, old.BufferDesc.Format,
         old.BufferDesc.ScanlineOrdering, old.BufferDesc.Scaling, old.SampleDesc.Count, old.SampleDesc.Quality, old.BufferUsage, old.BufferCount, old.OutputWindow == window,
         old.Windowed, old.SwapEffect, old.Flags);
    if (list) list->Release();
    if (rtv) rtv->Release();
    if (readback) readback->Release();
    chain->Release();
    chain1->Release();
    DestroyWindow(window);
}

// 覆盖层（Steam 的、录屏的）把上屏、改大小、建交换链这几个函数开头几个字节改成跳去它那里。里层的函数让外层的直接调到，它的钩子就套着进两回：
// Steam 的覆盖层在 ResizeBuffers1 里又碰到一次 ResizeBuffers，把刚记下的东西放掉，头一次上屏就读空指针（影之刃零从 Steam 里开，v5-74）。
// 办法和覆盖层一样：给一个函数开头写上「直接返回暗号」，调另一个，看暗号回不回得来（1 是套着的）
static void swap_hook(ID3D12Device *device, IDXGIFactory4 *factory)
{
    WNDCLASSW window_class = {};
    window_class.lpfnWndProc = DefWindowProcW;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"keainie_probe_hook";
    RegisterClassW(&window_class);
    HWND window = CreateWindowExW(0, window_class.lpszClassName, L"keainie probe", WS_OVERLAPPEDWINDOW, 40, 30, 320, 200, NULL, NULL, window_class.hInstance, NULL);
    Submit gpu;
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    desc.Width = 160, desc.Height = 90;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    DXGI_SWAP_CHAIN_DESC old = {};
    old.BufferDesc.Width = 160, old.BufferDesc.Height = 90;
    old.BufferDesc.Format = desc.Format;
    old.SampleDesc.Count = 1;
    old.BufferUsage = desc.BufferUsage;
    old.BufferCount = 2;
    old.OutputWindow = window;
    old.Windowed = TRUE;
    old.SwapEffect = desc.SwapEffect;
    IDXGISwapChain1 *chain = NULL;
    IDXGISwapChain3 *chain3 = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? factory->CreateSwapChainForHwnd(gpu.queue, window, &desc, NULL, NULL, &chain) : E_FAIL;
    if (!chain || FAILED(chain->QueryInterface(IID_PPV_ARGS(&chain3)))) {
        line("swap_hook", "setup hr=%08lx", hr);
        if (chain) chain->Release();
        if (window) DestroyWindow(window);
        return;
    }
    const HRESULT token = 0x5a5a0001;
    auto method = [](IUnknown *object, UINT slot) { return (*(BYTE ***)object)[slot]; };
    auto nested = [&](BYTE *inner, auto outer) { // 给 inner 打上补丁，outer 答的是不是暗号
        const BYTE patch[6] = { 0xb8, 0x01, 0x00, 0x5a, 0x5a, 0xc3 }; // mov eax, 暗号; ret
        BYTE was[sizeof patch];
        DWORD protection = 0;
        if (!VirtualProtect(inner, sizeof patch, PAGE_EXECUTE_READWRITE, &protection)) return 9;
        memcpy(was, inner, sizeof patch);
        memcpy(inner, patch, sizeof patch);
        FlushInstructionCache(GetCurrentProcess(), inner, sizeof patch);
        const HRESULT got = outer();
        memcpy(inner, was, sizeof patch);
        VirtualProtect(inner, sizeof patch, protection, &protection);
        FlushInstructionCache(GetCurrentProcess(), inner, sizeof patch);
        return (int)(got == token);
    };
    enum { CREATE = 10, CREATE_HWND = 15, PRESENT = 8, RESIZE = 13, PRESENT1 = 22, RESIZE1 = 39 }; // 虚表里第几个（dxgi1_4.h 的次序）
    DXGI_PRESENT_PARAMETERS whole = {};
    const UINT nodes[2] = { 0, 0 };
    IUnknown *const queues[2] = { gpu.queue, gpu.queue };
    auto present = [&] { return chain3->Present(0, 0); };
    auto present1 = [&] { return chain3->Present1(0, 0, &whole); };
    auto resize = [&] { return chain3->ResizeBuffers(2, 160, 90, DXGI_FORMAT_UNKNOWN, 0); };
    auto resize1 = [&] { return chain3->ResizeBuffers1(2, 160, 90, DXGI_FORMAT_UNKNOWN, 0, nodes, queues); };
    const int self = nested(method(chain3, PRESENT), present); // 补丁真打上了（是 1）
    const int in_present1 = nested(method(chain3, PRESENT), present1), in_present = nested(method(chain3, PRESENT1), present);
    gpu.finish();
    const int in_resize1 = nested(method(chain3, RESIZE), resize1), in_resize = nested(method(chain3, RESIZE1), resize);
    HRESULT hr_present = present(), hr_present1 = present1();
    gpu.finish();
    HRESULT hr_resize = resize(), hr_resize1 = resize1();
    line("swap_hook", "self=%d present1_present=%d present_present1=%d resize1_resize=%d resize_resize1=%d after=%08lx/%08lx/%08lx/%08lx", self, in_present1, in_present, in_resize1,
         in_resize, hr_present, hr_present1, hr_resize, hr_resize1);
    chain3->Release();
    chain->Release();
    gpu.finish();
    // 建交换链的两个
    IDXGISwapChain *made = NULL;
    IDXGISwapChain1 *made1 = NULL;
    HRESULT hr_old = E_FAIL, hr_hwnd = E_FAIL; // 没建成的也答不是暗号，要一起看
    const int in_create = nested(method(factory, CREATE_HWND), [&] { return hr_old = factory->CreateSwapChain(gpu.queue, &old, &made); });
    if (made) made->Release();
    gpu.finish();
    const int in_hwnd = nested(method(factory, CREATE), [&] { return hr_hwnd = factory->CreateSwapChainForHwnd(gpu.queue, window, &desc, NULL, NULL, &made1); });
    if (made1) made1->Release();
    gpu.finish();
    // 建工厂的三个
    HMODULE dxgi = GetModuleHandleW(L"dxgi.dll");
    BYTE *make = (BYTE *)(void *)GetProcAddress(dxgi, "CreateDXGIFactory"), *make1 = (BYTE *)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1"),
         *make2 = (BYTE *)(void *)GetProcAddress(dxgi, "CreateDXGIFactory2");
    typedef HRESULT(WINAPI * make_fn)(REFIID, void **);
    auto plain = [&](BYTE *which) {
        IDXGIFactory *one = NULL; // CreateDXGIFactory 只肯给最老的这个（下面 factory_old）
        HRESULT hr = ((make_fn)(void *)which)(__uuidof(IDXGIFactory), (void **)&one);
        if (one && hr == S_OK) one->Release();
        return hr;
    };
    const int in_make = nested(make2, [&] { return plain(make); }), in_make1 = nested(make2, [&] { return plain(make1); }), make_make1 = nested(make1, [&] { return plain(make); });
    line("swap_hook_make", "create_hwnd=%d hwnd_create=%d factory_2=%d factory1_2=%d factory_1=%d made=%08lx/%08lx/%08lx/%08lx", in_create, in_hwnd, in_make, in_make1, make_make1,
         hr_old, hr_hwnd, plain(make), plain(make1));
    // CreateDXGIFactory 建的老工厂：直接要新接口给不给、建出来再问给不给，它列出来的显卡呢
    IUnknown *ask[5] = {};
    IDXGIFactory *old_factory = NULL;
    IDXGIAdapter *old_adapter = NULL;
    const HRESULT direct = ((make_fn)(void *)make)(__uuidof(IDXGIFactory1), (void **)&ask[0]);
    ((make_fn)(void *)make)(__uuidof(IDXGIFactory), (void **)&old_factory);
    HRESULT asked[4] = { E_FAIL, E_FAIL, E_FAIL, E_FAIL };
    if (old_factory) {
        asked[0] = old_factory->QueryInterface(__uuidof(IDXGIFactory1), (void **)&ask[1]);
        asked[1] = old_factory->QueryInterface(__uuidof(IDXGIFactory2), (void **)&ask[2]);
        asked[2] = old_factory->QueryInterface(__uuidof(IDXGIFactory4), (void **)&ask[3]);
        if (SUCCEEDED(old_factory->EnumAdapters(0, &old_adapter))) asked[3] = old_adapter->QueryInterface(__uuidof(IDXGIAdapter1), (void **)&ask[4]);
    }
    line("factory_old", "direct1=%08lx query1=%08lx query2=%08lx query4=%08lx adapter1=%08lx", direct, asked[0], asked[1], asked[2], asked[3]);
    for (IUnknown *one : ask)
        if (one) one->Release();
    if (old_adapter) old_adapter->Release();
    if (old_factory) old_factory->Release();
    // 开头认不认得出来：Steam 的覆盖层只认几种机器码，认不得就挂不上。我们的每个都以「什么都不做」的 8 字节打头（mingw 的 ms_hook_prologue，Wine 也用它）
    const BYTE start[8] = { 0x48, 0x8d, 0xa4, 0x24, 0, 0, 0, 0 };
    UINT known = 0, all = 0;
    for (UINT slot = 7; slot < 25; slot++) all++, known += !memcmp(method(factory, slot), start, sizeof start);
    IDXGISwapChain1 *again = NULL;
    if (SUCCEEDED(factory->CreateSwapChainForHwnd(gpu.queue, window, &desc, NULL, NULL, &again))) {
        IDXGISwapChain4 *last = NULL;
        if (SUCCEEDED(again->QueryInterface(IID_PPV_ARGS(&last)))) {
            for (UINT slot = 7; slot < 41; slot++) all++, known += !memcmp(method(last, slot), start, sizeof start);
            last->Release();
        }
        again->Release();
    }
    for (UINT slot = 8; slot < 19; slot++) all++, known += !memcmp(method(gpu.queue, slot), start, sizeof start);
    for (BYTE *one : { make, make1, make2 }) all++, known += !memcmp(one, start, sizeof start);
    line("info_hook_start", "known=%u all=%u", known, all);
    DestroyWindow(window);
}

// 独占全屏（IDXGISwapChain::SetFullscreenState，v5-70）：切过去、问状态、不改缓冲就上屏、改了再上屏、切回来，窗口回到原来的地方没有。
// 用户在游戏里选了「Fullscreen」，我们答「没做」，引擎就一遍遍重试、再也不上屏。CI 的真 Windows 没接显示器，切进去那几行答「不支持」，
// 所以是 info_，不和它比；ours.sh 照公开文档核对我们的（切进去、盖满屏幕、状态答全屏、切回来窗口回原处）
static void swap_full(ID3D12Device *device, IDXGIFactory4 *factory)
{
    WNDCLASSW window_class = {};
    window_class.lpfnWndProc = DefWindowProcW;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"keainie_probe_full";
    RegisterClassW(&window_class);
    HWND window = CreateWindowExW(0, window_class.lpszClassName, L"keainie probe", WS_OVERLAPPEDWINDOW, 40, 30, 320, 200, NULL, NULL, window_class.hInstance, NULL);
    ShowWindow(window, SW_SHOWNOACTIVATE);
    auto pump = [] {
        MSG message;
        for (UINT i = 0; i < 20; i++) {
            while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&message);
            Sleep(5);
        }
    };
    pump();
    RECT before = {}, now = {}, client = {};
    GetWindowRect(window, &before);
    const LONG style = GetWindowLongW(window, GWL_STYLE) & ~WS_VISIBLE;
    Submit gpu;
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    desc.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH;
    IDXGISwapChain1 *chain = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? factory->CreateSwapChainForHwnd(gpu.queue, window, &desc, NULL, NULL, &chain) : E_FAIL;
    if (!chain) {
        line("swap_full", "setup hr=%08lx", hr);
        if (window) DestroyWindow(window);
        return;
    }
    auto windowed = [&] {
        DXGI_SWAP_CHAIN_DESC old = {};
        chain->GetDesc(&old);
        return (int)old.Windowed;
    };
    // 问状态：是不是全屏，有没有给出是哪个显示器
    auto state = [&](char *out) {
        BOOL full = -1;
        IDXGIOutput *output = (IDXGIOutput *)(uintptr_t)1;
        HRESULT hr = chain->GetFullscreenState(&full, &output);
        wsprintfA(out, "%08lx/%d/%d", hr, full, output == (IDXGIOutput *)(uintptr_t)1 ? 9 : output != NULL);
        if (SUCCEEDED(hr) && output && output != (IDXGIOutput *)(uintptr_t)1) output->Release();
    };
    auto fits = [&](bool screen) { // 窗口占没占满屏幕、回没回到原来的地方；客户区和后备缓冲一样大不一样
        GetWindowRect(window, &now);
        GetClientRect(window, &client);
        if (!screen) return (int)EqualRect(&now, &before);
        return (int)(now.right - now.left == GetSystemMetrics(SM_CXSCREEN) && now.bottom - now.top == GetSystemMetrics(SM_CYSCREEN));
    };
    char at_first[32], entered[32], twice_state[32], left[32];
    state(at_first);
    HRESULT hr_first = chain->Present(0, 0);
    HRESULT hr_enter = chain->SetFullscreenState(TRUE, NULL);
    pump();
    state(entered);
    const int windowed_in = windowed(), covers = fits(true);
    HRESULT hr_stale = chain->Present(0, 0);
    HRESULT hr_resize = chain->ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, desc.Flags);
    DXGI_SWAP_CHAIN_DESC1 sized = {};
    chain->GetDesc1(&sized);
    HRESULT hr_shown = chain->Present(1, 0);
    line("info_swap_full_enter", "before=%s present=%08lx set=%08lx after=%s windowed=%d covers=%d stale=%08lx resize=%08lx screen_size=%d present=%08lx", at_first, hr_first, hr_enter, entered,
         windowed_in, covers, hr_stale, hr_resize, (int)sized.Width == GetSystemMetrics(SM_CXSCREEN) && (int)sized.Height == GetSystemMetrics(SM_CYSCREEN), hr_shown);
    IDXGIOutput *output = NULL;
    HRESULT hr_output = chain->GetContainingOutput(&output);
    HRESULT hr_twice = chain->SetFullscreenState(TRUE, output);
    pump();
    state(twice_state);
    HRESULT hr_bad = chain->SetFullscreenState(FALSE, output); // 文档：FALSE 时 pTarget 得是 NULL
    pump();
    char bad_state[32];
    state(bad_state);
    HRESULT hr_leave = chain->SetFullscreenState(FALSE, NULL);
    pump();
    state(left);
    const int windowed_out = windowed(), home = fits(false), same_style = (GetWindowLongW(window, GWL_STYLE) & ~WS_VISIBLE) == style;
    HRESULT hr_stale_out = chain->Present(0, 0);
    HRESULT hr_resize_out = chain->ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, desc.Flags);
    HRESULT hr_shown_out = chain->Present(1, 0);
    line("info_swap_full_twice", "output=%08lx set=%08lx after=%s", hr_output, hr_twice, twice_state);
    line("swap_full_leave", "with_target=%08lx/%s set=%08lx after=%s windowed=%d home=%d style=%d stale=%08lx resize=%08lx present=%08lx", hr_bad, bad_state, hr_leave, left, windowed_out, home,
         same_style, hr_stale_out, hr_resize_out, hr_shown_out);
    DXGI_MODE_DESC mode = {};
    mode.Width = 256, mode.Height = 144;
    HRESULT hr_target = chain->ResizeTarget(&mode), hr_null = chain->ResizeTarget(NULL);
    pump();
    fits(false);
    line("swap_full_target", "hr=%08lx null=%08lx client=%ldx%ld moved=%d", hr_target, hr_null, client.right, client.bottom, now.left != before.left || now.top != before.top);
    if (output) output->Release();
    chain->Release();
    DestroyWindow(window);
}

// ---- 堆和放在堆里的资源 ----
// 程序（虚幻引擎的资源池就是）先建一大块堆，再把缓冲、纹理一个个放进去。问：建堆答什么、堆自己说多大多齐；
// 资源要占多大多齐（GetResourceAllocationInfo）；放进去的缓冲能不能 Map、纹理能不能拷进拷出；放歪了（偏移不齐、超出堆）答什么
static void heap_placed(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("heap_setup", "failed");
        return;
    }
    const UINT64 block = 65536;
    D3D12_HEAP_DESC heap_desc = {};
    heap_desc.SizeInBytes = 4 * block;
    heap_desc.Properties.Type = D3D12_HEAP_TYPE_UPLOAD;
    heap_desc.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    ID3D12Heap *upload = NULL, *textures = NULL, *readback = NULL;
    HRESULT hr_upload = device->CreateHeap(&heap_desc, IID_PPV_ARGS(&upload));
    heap_desc.Properties.Type = D3D12_HEAP_TYPE_READBACK;
    HRESULT hr_readback = device->CreateHeap(&heap_desc, IID_PPV_ARGS(&readback));
    heap_desc.Properties.Type = D3D12_HEAP_TYPE_DEFAULT;
    heap_desc.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES;
    HRESULT hr_textures = device->CreateHeap(&heap_desc, IID_PPV_ARGS(&textures));
    // 大小不是 64K 的整数倍、对齐写 0：堆自己说的大小和对齐是多少
    heap_desc.SizeInBytes = 100000;
    heap_desc.Properties.Type = D3D12_HEAP_TYPE_UPLOAD;
    heap_desc.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    ID3D12Heap *odd = NULL;
    HRESULT hr_odd = device->CreateHeap(&heap_desc, IID_PPV_ARGS(&odd));
    D3D12_HEAP_DESC said = {}, said_odd = {};
    if (upload) said = upload->GetDesc();
    if (odd) said_odd = odd->GetDesc();
    line("heap_create", "upload=%08lx readback=%08lx textures=%08lx size=%llu align=%llu type=%d flags=%x odd=%08lx odd_size=%llu odd_align=%llu", hr_upload,
         hr_readback, hr_textures, (unsigned long long)said.SizeInBytes, (unsigned long long)said.Alignment, (int)said.Properties.Type, (unsigned)said.Flags,
         hr_odd, (unsigned long long)said_odd.SizeInBytes, (unsigned long long)said_odd.Alignment);
    if (odd) odd->Release();
    if (FAILED(hr_upload) || FAILED(hr_readback) || FAILED(hr_textures)) return;

    D3D12_RESOURCE_DESC buffer = {};
    buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    buffer.Width = 5000;
    buffer.Height = 1;
    buffer.DepthOrArraySize = 1;
    buffer.MipLevels = 1;
    buffer.SampleDesc.Count = 1;
    buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    D3D12_RESOURCE_DESC texture = {};
    texture.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    texture.Width = 16;
    texture.Height = 16;
    texture.DepthOrArraySize = 1;
    texture.MipLevels = 1;
    texture.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    texture.SampleDesc.Count = 1;
    D3D12_RESOURCE_DESC big = texture;
    big.Width = big.Height = 256;
    D3D12_RESOURCE_ALLOCATION_INFO need_buffer = device->GetResourceAllocationInfo(0, 1, &buffer);
    D3D12_RESOURCE_ALLOCATION_INFO need_texture = device->GetResourceAllocationInfo(0, 1, &texture);
    D3D12_RESOURCE_ALLOCATION_INFO need_big = device->GetResourceAllocationInfo(0, 1, &big);
    line("heap_need", "buffer5000=%llu/%llu texture16=%llu/%llu texture256=%llu/%llu", (unsigned long long)need_buffer.SizeInBytes,
         (unsigned long long)need_buffer.Alignment, (unsigned long long)need_texture.SizeInBytes, (unsigned long long)need_texture.Alignment,
         (unsigned long long)need_big.SizeInBytes, (unsigned long long)need_big.Alignment);

    // 放歪了：偏移不是 64K 的倍数、放到堆外面、纹理放进只许缓冲的堆
    ID3D12Resource *wrong = NULL;
    HRESULT hr_misaligned = device->CreatePlacedResource(upload, 100, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&wrong));
    if (wrong) wrong->Release(), wrong = NULL;
    HRESULT hr_outside = device->CreatePlacedResource(upload, 4 * block, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&wrong));
    if (wrong) wrong->Release(), wrong = NULL;
    HRESULT hr_kind = device->CreatePlacedResource(upload, 0, &texture, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&wrong));
    if (wrong) wrong->Release(), wrong = NULL;
    line("heap_wrong", "misaligned=%08lx outside=%08lx texture_in_buffer_heap=%08lx", hr_misaligned, hr_outside, hr_kind);

    // 放对的：上传堆第 1 块放一个缓冲，纹理堆第 2 块放一张 16x16，回读堆第 3 块放一个缓冲
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    UINT64 total = 0;
    device->GetCopyableFootprints(&texture, 0, 1, 0, &footprint, NULL, NULL, &total);
    buffer.Width = total;
    ID3D12Resource *source = NULL, *picture = NULL, *back = NULL;
    HRESULT hr_source = device->CreatePlacedResource(upload, block, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&source));
    HRESULT hr_picture = device->CreatePlacedResource(textures, 2 * block, &texture, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&picture));
    HRESULT hr_back = device->CreatePlacedResource(readback, 3 * block, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&back));
    D3D12_HEAP_PROPERTIES where = {};
    D3D12_HEAP_FLAGS where_flags = D3D12_HEAP_FLAG_NONE;
    HRESULT hr_where = picture ? picture->GetHeapProperties(&where, &where_flags) : E_FAIL;
    line("heap_place", "buffer=%08lx texture=%08lx readback=%08lx texture_heap=%08lx type=%d flags=%x", hr_source, hr_picture, hr_back, hr_where,
         (int)where.Type, (unsigned)where_flags);
    if (FAILED(hr_source) || FAILED(hr_picture) || FAILED(hr_back)) return;

    // 放在同一处的共用内存，放在别处的不共用：上传堆第 2 块放甲、乙两个缓冲，第 3 块放丙；先写甲、丙，再写乙，读甲、丙
    D3D12_RESOURCE_DESC small = buffer;
    small.Width = 256;
    ID3D12Resource *first = NULL, *second = NULL, *third = NULL;
    HRESULT hr_alias = device->CreatePlacedResource(upload, 2 * block, &small, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&first));
    if (SUCCEEDED(hr_alias)) hr_alias = device->CreatePlacedResource(upload, 2 * block, &small, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&second));
    if (SUCCEEDED(hr_alias)) hr_alias = device->CreatePlacedResource(upload, 3 * block, &small, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&third));
    UINT *a = NULL, *b = NULL, *c = NULL;
    if (SUCCEEDED(hr_alias)) hr_alias = first->Map(0, NULL, (void **)&a);
    if (SUCCEEDED(hr_alias)) hr_alias = second->Map(0, NULL, (void **)&b);
    if (SUCCEEDED(hr_alias)) hr_alias = third->Map(0, NULL, (void **)&c);
    if (SUCCEEDED(hr_alias) && a && b && c) {
        a[0] = 0x11111111, c[0] = 0x33333333;
        b[0] = 0x22222222;
        line("heap_alias", "create=%08lx first=%08x third=%08x", hr_alias, a[0], c[0]);
    } else {
        line("heap_alias", "create=%08lx", hr_alias);
    }
    if (first) first->Release();
    if (second) second->Release();
    if (third) third->Release();

    BYTE *mapped = NULL;
    HRESULT hr = source->Map(0, NULL, (void **)&mapped);
    if (FAILED(hr) || !mapped) {
        line("heap_copy", "map=%08lx", hr);
        return;
    }
    for (UINT y = 0; y < 16; y++)
        for (UINT x = 0; x < 16; x++) {
            BYTE *p = mapped + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
            p[0] = (BYTE)(x * 16), p[1] = (BYTE)(y * 16), p[2] = (BYTE)(x ^ y), p[3] = 255;
        }
    source->Unmap(0, NULL);
    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("heap_copy", "list=%08lx", hr);
        return;
    }
    D3D12_TEXTURE_COPY_LOCATION in_buffer = {}, in_texture = {}, out_buffer = {};
    in_buffer.pResource = source;
    in_buffer.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    in_buffer.PlacedFootprint = footprint;
    in_texture.pResource = picture;
    in_texture.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    out_buffer.pResource = back;
    out_buffer.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    out_buffer.PlacedFootprint = footprint;
    list->CopyTextureRegion(&in_texture, 0, 0, 0, &in_buffer, NULL);
    barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyTextureRegion(&out_buffer, 0, 0, 0, &in_texture, NULL);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    BYTE *bytes = NULL;
    HRESULT hr2 = back->Map(0, NULL, (void **)&bytes);
    if (SUCCEEDED(hr2) && bytes) {
        unsigned sum = 0;
        for (UINT y = 0; y < 16; y++)
            for (UINT x = 0; x < 16; x++) {
                const BYTE *p = bytes + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
                sum = sum * 31 + p[0] + p[1] * 3u + p[2] * 7u + p[3] * 11u;
            }
        const BYTE *a = bytes + footprint.Offset + 5 * footprint.Footprint.RowPitch + 3 * 4;
        const BYTE *b = bytes + footprint.Offset + 15 * footprint.Footprint.RowPitch + 15 * 4;
        line("heap_copy", "close=%08lx wait=%lu (3,5)=%u,%u,%u,%u (15,15)=%u,%u,%u,%u mixed=%08x removed=%08lx", hr, waited, a[0], a[1], a[2], a[3], b[0],
             b[1], b[2], b[3], sum, device->GetDeviceRemovedReason());
        back->Unmap(0, NULL);
    } else {
        line("heap_copy", "close=%08lx map=%08lx", hr, hr2);
    }
    list->Release();
    back->Release();
    picture->Release();
    source->Release();
    readback->Release();
    textures->Release();
    upload->Release();
}

// ---- 深度 ----
// 两个三角形：甲是画三角形那题的（红绿蓝，z = 0.25），乙大一圈、全白、z = 0.75，把甲整个包在里面。先画甲再画乙：
// 深度测试对的话乙盖不住甲。四遍：清成 1 用「小于」（甲乙都在）；清成 0.5 用「小于」（只剩甲）；清成 0.5 用「大于」不写深度（只剩乙）；
// 清成 0.25 用「小于」（甲正好相等，都不画）
static void draw_depth(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("depth_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    ID3DBlob *blob = NULL;
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
    if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
    if (FAILED(hr)) {
        line("depth_pipeline", "root=%08lx", hr);
        return;
    }
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
    pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.DepthStencilState.DepthEnable = TRUE;
    pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *less = NULL, *greater = NULL;
    hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&less));
    pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO;
    pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_GREATER;
    HRESULT hr2 = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&greater));
    line("depth_pipeline", "less=%08lx greater=%08lx", hr, hr2);
    if (FAILED(hr) || FAILED(hr2)) return;

    const float data[6][7] = {
        { -0.5f, -0.5f, 0.25f, 1.0f, 0.0f, 0.0f, 1.0f }, { 0.0f, 0.5f, 0.25f, 0.0f, 1.0f, 0.0f, 1.0f }, { 0.5f, -0.5f, 0.25f, 0.0f, 0.0f, 1.0f, 1.0f },
        { -0.9f, -0.9f, 0.75f, 1.0f, 1.0f, 1.0f, 1.0f }, { 0.0f, 0.9f, 0.75f, 1.0f, 1.0f, 1.0f, 1.0f }, { 0.9f, -0.9f, 0.75f, 1.0f, 1.0f, 1.0f, 1.0f },
    };
    ID3D12Resource *vertices = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof data, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    D3D12_HEAP_PROPERTIES default_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC depth_desc = {};
    depth_desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    depth_desc.Width = 64;
    depth_desc.Height = 64;
    depth_desc.DepthOrArraySize = 1;
    depth_desc.MipLevels = 1;
    depth_desc.Format = DXGI_FORMAT_D32_FLOAT;
    depth_desc.SampleDesc.Count = 1;
    depth_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    D3D12_CLEAR_VALUE depth_clear = {};
    depth_clear.Format = DXGI_FORMAT_D32_FLOAT;
    depth_clear.DepthStencil.Depth = 1.0f;
    ID3D12Resource *depth = NULL;
    hr = device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &depth_desc, D3D12_RESOURCE_STATE_DEPTH_WRITE, &depth_clear, IID_PPV_ARGS(&depth));
    D3D12_RESOURCE_DESC target_desc = {};
    if (target) target_desc = target->GetDesc();
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    UINT64 total = 0;
    device->GetCopyableFootprints(&target_desc, 0, 1, 0, &footprint, NULL, NULL, &total);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, total ? total : 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL, *dsv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
    hr2 = device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&dsv_heap));
    if (!vertices || !target || !depth || !readback || !rtv_heap || !dsv_heap) {
        line("depth_resources", "depth=%08lx dsv_heap=%08lx", hr, hr2);
        return;
    }
    void *mapped = NULL;
    if (FAILED(vertices->Map(0, NULL, &mapped)) || !mapped) return;
    memcpy(mapped, data, sizeof data);
    vertices->Unmap(0, NULL);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart(), dsv = dsv_heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    device->CreateDepthStencilView(depth, NULL, dsv);

    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, less, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("depth_list", "hr=%08lx", hr);
        return;
    }
    static const struct {
        const char *name;
        float clear;
        bool use_greater;
    } passes[] = { { "depth_less", 1.0f, false }, { "depth_half", 0.5f, false }, { "depth_greater", 0.5f, true }, { "depth_equal", 0.25f, false } };
    // 第四遍清成 0.25，甲正好也在 0.25：「小于」不算过，甲乙都不画
    for (size_t i = 0; i < 4; i++) {
        if (i) {
            gpu.allocator->Reset();
            list->Reset(gpu.allocator, less);
            barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        }
        const float black[4] = { 0.0f, 0.0f, 0.0f, 1.0f };
        D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
        D3D12_RECT scissor = { 0, 0, 64, 64 };
        D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
        list->SetGraphicsRootSignature(root);
        if (passes[i].use_greater) list->SetPipelineState(greater);
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
        list->ClearRenderTargetView(rtv, black, 0, NULL);
        list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, passes[i].clear, 0, 0, NULL);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->IASetVertexBuffers(0, 1, &view);
        list->DrawInstanced(3, 1, 0, 0);
        list->DrawInstanced(3, 1, 3, 0);
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = target;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.pResource = readback;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = footprint;
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        hr = list->Close();
        DWORD waited = gpu.run(list);
        BYTE *bytes = NULL;
        hr2 = readback->Map(0, NULL, (void **)&bytes);
        if (FAILED(hr2) || !bytes) {
            line(passes[i].name, "close=%08lx map=%08lx", hr, hr2);
            continue;
        }
        unsigned covered = 0, white = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) {
                const BYTE *p = bytes + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
                if (p[0] || p[1] || p[2]) covered++;
                if (p[0] == 255 && p[1] == 255 && p[2] == 255) white++;
            }
        static const int points[][2] = { { 32, 32 }, { 20, 46 }, { 32, 10 }, { 32, 55 }, { 10, 58 }, { 2, 2 } };
        char said[400] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + footprint.Offset + point[1] * footprint.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, " (%d,%d)=%u,%u,%u,%u", point[0], point[1], p[0], p[1], p[2], p[3]);
        }
        line(passes[i].name, "close=%08lx wait=%lu covered=%u white=%u%s removed=%08lx", hr, waited, covered, white, said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    list->Release();
    dsv_heap->Release();
    rtv_heap->Release();
    readback->Release();
    depth->Release();
    target->Release();
    vertices->Release();
    greater->Release();
    less->Release();
    root->Release();
    blob->Release();
}

// ---- 带索引的绘制、间接绘制、间接计算 ----
// 画三角形那套着色器，64x64 黑底。顶点 4 个（方块的四个角，红绿蓝白），后面再放 4 个（往右上挪、全是黄）。
// 读回后数盖到的像素和几个点；每遍清一次
struct Canvas {
    ID3D12Resource *target = NULL, *readback = NULL;
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = {};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint = {};
    bool open(ID3D12Device *device)
    {
        target = make_texture(device, 64, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
        if (!target) return false;
        D3D12_RESOURCE_DESC desc = target->GetDesc();
        UINT64 total = 0;
        device->GetCopyableFootprints(&desc, 0, 1, 0, &footprint, NULL, NULL, &total);
        readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
        heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
        heap_desc.NumDescriptors = 1;
        if (!readback || FAILED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap)))) return false;
        rtv = heap->GetCPUDescriptorHandleForHeapStart();
        device->CreateRenderTargetView(target, NULL, rtv);
        return true;
    }
    void begin(ID3D12GraphicsCommandList *list)
    {
        const float black[4] = { 0.0f, 0.0f, 0.0f, 1.0f };
        D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
        D3D12_RECT scissor = { 0, 0, 64, 64 };
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
        list->ClearRenderTargetView(rtv, black, 0, NULL);
    }
    void end(ID3D12GraphicsCommandList *list)
    {
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = target;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.pResource = readback;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = footprint;
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    }
    void report(ID3D12Device *device, const char *name, HRESULT closed, DWORD waited)
    {
        BYTE *bytes = NULL;
        HRESULT hr = readback->Map(0, NULL, (void **)&bytes);
        if (FAILED(hr) || !bytes) {
            line(name, "close=%08lx map=%08lx", closed, hr);
            return;
        }
        unsigned covered = 0, yellow = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) {
                const BYTE *p = bytes + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
                if (p[0] || p[1] || p[2]) covered++;
                if (p[0] == 255 && p[1] == 255 && p[2] == 0) yellow++;
            }
        static const int points[][2] = { { 20, 44 }, { 44, 44 }, { 20, 20 }, { 44, 20 }, { 32, 32 }, { 60, 4 } };
        char said[400] = "";
        for (const auto &point : points) {
            const BYTE *p = bytes + footprint.Offset + point[1] * footprint.Footprint.RowPitch + point[0] * 4;
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, " (%d,%d)=%u,%u,%u", point[0], point[1], p[0], p[1], p[2]);
        }
        line(name, "close=%08lx wait=%lu covered=%u yellow=%u%s removed=%08lx", closed, waited, covered, yellow, said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    }
    ~Canvas()
    {
        if (heap) heap->Release();
        if (readback) readback->Release();
        if (target) target->Release();
    }
};

static ID3D12Resource *upload_bytes(ID3D12Device *device, const void *data, UINT64 size)
{
    ID3D12Resource *made = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, size, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    void *mapped = NULL;
    if (made && SUCCEEDED(made->Map(0, NULL, &mapped)) && mapped) {
        memcpy(mapped, data, (size_t)size);
        made->Unmap(0, NULL);
    }
    return made;
}

static void draw_indexed_and_indirect(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device)) {
        line("indexed_setup", "failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    ID3DBlob *blob = NULL;
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
    if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
    pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    if (SUCCEEDED(hr)) hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    if (FAILED(hr)) {
        line("indexed_setup", "pipeline=%08lx", hr);
        return;
    }
    // 左下四分之一 (-0.75..-0.0625) 一个方块，四个角红绿蓝白；后四个顶点同样大小放在右上，全黄
    const float data[8][7] = {
        { -0.75f, -0.75f, 0, 1, 0, 0, 1 },     { -0.0625f, -0.75f, 0, 0, 1, 0, 1 }, { -0.75f, -0.0625f, 0, 0, 0, 1, 1 }, { -0.0625f, -0.0625f, 0, 1, 1, 1, 1 },
        { 0.0625f, 0.0625f, 0, 1, 1, 0, 1 },   { 0.75f, 0.0625f, 0, 1, 1, 0, 1 },   { 0.0625f, 0.75f, 0, 1, 1, 0, 1 },   { 0.75f, 0.75f, 0, 1, 1, 0, 1 },
    };
    const UINT16 short_indices[] = { 9, 9, 0, 1, 2, 2, 1, 3 };   // 前两个不用：从第 2 个起画
    const UINT32 long_indices[] = { 0, 1, 2, 2, 1, 3, 77, 77 };  // 后两个不用；基准顶点 4：画到右上那块
    ID3D12Resource *vertices = upload_bytes(device, data, sizeof data);
    ID3D12Resource *shorts = upload_bytes(device, short_indices, sizeof short_indices);
    ID3D12Resource *longs = upload_bytes(device, long_indices, sizeof long_indices);
    // 间接的参数：画（D3D12_DRAW_ARGUMENTS）一条 16 字节，带索引画（D3D12_DRAW_INDEXED_ARGUMENTS）一条 20 字节，步长 24 留 4 字节空
    const UINT32 draw_args[] = { 3, 1, 0, 0,  3, 1, 4, 0 };                     // 第一条：顶点 0..2（左下块的一半），第二条：顶点 4..6（右上块的一半）
    const UINT32 indexed_args[] = { 6, 1, 0, 4, 0, 0xdead,  6, 1, 0, 0, 0, 0xbeef }; // 第一条：基准顶点 4（右上），第二条：左下
    const UINT32 counts[] = { 1, 0, 9 };
    ID3D12Resource *draws = upload_bytes(device, draw_args, sizeof draw_args);
    ID3D12Resource *indexeds = upload_bytes(device, indexed_args, sizeof indexed_args);
    ID3D12Resource *count = upload_bytes(device, counts, sizeof counts);
    if (!vertices || !shorts || !longs || !draws || !indexeds || !count) {
        line("indexed_setup", "buffers failed");
        return;
    }

    // 命令签名：真 Windows 认什么
    D3D12_INDIRECT_ARGUMENT_DESC draw_arg = {}, indexed_arg = {}, dispatch_arg = {}, constant_arg = {};
    draw_arg.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW;
    indexed_arg.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED;
    dispatch_arg.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH;
    constant_arg.Type = D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT;
    constant_arg.Constant.RootParameterIndex = 0;
    constant_arg.Constant.Num32BitValuesToSet = 1;
    D3D12_COMMAND_SIGNATURE_DESC sig = {};
    ID3D12CommandSignature *draw_sig = NULL, *indexed_sig = NULL, *wrong = NULL;
    sig.ByteStride = 16;
    sig.NumArgumentDescs = 1;
    sig.pArgumentDescs = &draw_arg;
    HRESULT hr_draw = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&draw_sig));
    sig.ByteStride = 24;
    sig.pArgumentDescs = &indexed_arg;
    HRESULT hr_indexed = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&indexed_sig));
    sig.ByteStride = 12;  // 比参数（20 字节）短
    HRESULT hr_short = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&wrong));
    if (wrong) wrong->Release(), wrong = NULL;
    sig.ByteStride = 22;  // 不是 4 的倍数
    HRESULT hr_odd = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&wrong));
    if (wrong) wrong->Release(), wrong = NULL;
    D3D12_INDIRECT_ARGUMENT_DESC two[2] = { constant_arg, dispatch_arg };
    sig.ByteStride = 16;
    sig.NumArgumentDescs = 2;
    sig.pArgumentDescs = two;
    HRESULT hr_no_root = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&wrong));  // 改根常量却不给根签名
    if (wrong) wrong->Release(), wrong = NULL;
    D3D12_INDIRECT_ARGUMENT_DESC reversed[2] = { dispatch_arg, draw_arg };
    sig.pArgumentDescs = reversed;
    sig.ByteStride = 28;
    HRESULT hr_two_draws = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&wrong));  // 两个画或算
    if (wrong) wrong->Release(), wrong = NULL;
    line("indirect_signature", "draw=%08lx indexed=%08lx short=%08lx odd=%08lx no_root=%08lx two=%08lx", hr_draw, hr_indexed, hr_short, hr_odd, hr_no_root,
         hr_two_draws);
    if (FAILED(hr_draw) || FAILED(hr_indexed)) return;

    ID3D12GraphicsCommandList *list = NULL;
    hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list));
    if (FAILED(hr)) {
        line("indexed_list", "hr=%08lx", hr);
        return;
    }
    D3D12_VERTEX_BUFFER_VIEW all = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
    D3D12_INDEX_BUFFER_VIEW short_view = { shorts->GetGPUVirtualAddress(), (UINT)sizeof short_indices, DXGI_FORMAT_R16_UINT };
    D3D12_INDEX_BUFFER_VIEW long_view = { longs->GetGPUVirtualAddress(), (UINT)sizeof long_indices, DXGI_FORMAT_R32_UINT };
    // 每遍：清、画、拷回读，交了等完再读
    for (int pass = 0; pass < 6; pass++) {
        if (pass) {
            gpu.allocator->Reset();
            list->Reset(gpu.allocator, pipeline);
        }
        list->SetGraphicsRootSignature(root);
        canvas.begin(list);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        const char *name = "";
        switch (pass) {
        case 0: // 16 位索引，从第 2 个索引起画 6 个：左下块
            name = "indexed_short";
            list->IASetVertexBuffers(0, 1, &all);
            list->IASetIndexBuffer(&short_view);
            list->DrawIndexedInstanced(6, 1, 2, 0, 0);
            break;
        case 1: // 32 位索引，基准顶点 4：右上块（黄）；再用基准顶点 0 画一遍左下
            name = "indexed_long";
            list->IASetVertexBuffers(0, 1, &all);
            list->IASetIndexBuffer(&long_view);
            list->DrawIndexedInstanced(6, 1, 0, 4, 0);
            list->DrawIndexedInstanced(3, 1, 0, 0, 0);
            break;
        case 2: // 间接画两条，不带计数：左下、右上各一个三角形
            name = "indirect_draw";
            list->IASetVertexBuffers(0, 1, &all);
            list->ExecuteIndirect(draw_sig, 2, draws, 0, NULL, 0);
            break;
        case 3: // 间接带索引画，计数缓冲说 1：只画第一条（右上）
            name = "indirect_indexed_count";
            list->IASetVertexBuffers(0, 1, &all);
            list->IASetIndexBuffer(&long_view);
            list->ExecuteIndirect(indexed_sig, 2, indexeds, 0, count, 0);
            break;
        case 4: // 计数说 0：什么都不画
            name = "indirect_indexed_zero";
            list->IASetVertexBuffers(0, 1, &all);
            list->IASetIndexBuffer(&long_view);
            list->ExecuteIndirect(indexed_sig, 2, indexeds, 0, count, 4);
            break;
        default: // 计数说 9、最多 2：两条都画（右上、左下）
            name = "indirect_indexed_clamp";
            list->IASetVertexBuffers(0, 1, &all);
            list->IASetIndexBuffer(&long_view);
            list->ExecuteIndirect(indexed_sig, 2, indexeds, 0, count, 8);
            break;
        }
        canvas.end(list);
        hr = list->Close();
        DWORD waited = gpu.run(list);
        canvas.report(device, name, hr, waited);
    }
    list->Release();
    indexed_sig->Release();
    draw_sig->Release();
    count->Release();
    indexeds->Release();
    draws->Release();
    longs->Release();
    shorts->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
    blob->Release();
}

// 间接计算：计算那题的着色器（根常量 2 个、根 UAV），命令签名只有 DISPATCH。四个输出缓冲各 128 个数：
// ---- 查询堆：遮挡（数像素）、二值遮挡、时间戳，解析到缓冲 ----
// 画法和带索引那题一样：左下方块两个三角形 484 个像素，一个三角形 231 个
// 围栏在 CPU 上等（文档「ID3D12Fence::SetEventOnCompletion」：事件给 NULL 是等到那个值才回来）：
// 另一个线程过一会儿推围栏，这边先拿空事件等；再挂 100 个事件（各等一个值），推到 60 时看前 60 个亮了、后面的没亮，推到 100 看全亮
struct FenceLater {
    ID3D12Fence *fence;
    UINT64 value;
};
// ---- 管线状态流（ID3D12Device2::CreatePipelineState）和混合 ----
// 流是一串子对象：每个开头 4 字节的类型，后面跟着那个类型的结构（按它自己的对齐放），整个子对象凑到指针大小（文档 D3D12_PIPELINE_STATE_STREAM_DESC）
struct Stream {
    alignas(8) BYTE bytes[2048];
    size_t used = 0;
    template <class T> void add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type, const T &value)
    {
        size_t at = (used + 7) & ~(size_t)7;
        memcpy(bytes + at, &type, 4);
        size_t inner = (at + 4 + alignof(T) - 1) & ~(alignof(T) - 1);
        memcpy(bytes + inner, &value, sizeof value);
        used = (inner + sizeof value + 7) & ~(size_t)7;
    }
};
static const D3D12_INPUT_ELEMENT_DESC colour_layout[] = {
    { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
};
// 只给根签名、两个着色器、输入布局、图元类型、渲染目标格式，别的都靠默认值
static void minimal_graphics(Stream &stream, ID3D12RootSignature *root)
{
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root);
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, D3D12_SHADER_BYTECODE{ triangle_vs_dxil, sizeof triangle_vs_dxil });
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, D3D12_SHADER_BYTECODE{ triangle_ps_dxil, sizeof triangle_ps_dxil });
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT, D3D12_INPUT_LAYOUT_DESC{ colour_layout, 2 });
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE);
    D3D12_RT_FORMAT_ARRAY formats = {};
    formats.NumRenderTargets = 1;
    formats.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, formats);
}
static HRESULT make_from_stream(ID3D12Device2 *device, const Stream &stream, size_t size, ID3D12PipelineState **out)
{
    D3D12_PIPELINE_STATE_STREAM_DESC desc = { size, (void *)stream.bytes };
    return device->CreatePipelineState(&desc, IID_PPV_ARGS(out));
}
static void pipeline_stream(ID3D12Device *plain)
{
    ID3D12Device2 *device = NULL;
    HRESULT hr_device2 = plain->QueryInterface(IID_PPV_ARGS(&device));
    if (FAILED(hr_device2)) {
        line("stream_rules", "device2=%08lx", hr_device2);
        return;
    }
    ID3D12RootSignature *root = NULL, *compute_root = NULL;
    ID3DBlob *blob = NULL;
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
    if (SUCCEEDED(hr)) hr = plain->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
    if (SUCCEEDED(hr)) hr = plain->CreateRootSignature(0, compute_cs_dxil, sizeof compute_cs_dxil, IID_PPV_ARGS(&compute_root));
    if (FAILED(hr)) {
        line("stream_rules", "root=%08lx", hr);
        device->Release();
        return;
    }
    ID3D12PipelineState *graphics = NULL, *scratch = NULL;
    Stream minimal;
    minimal_graphics(minimal, root);
    HRESULT hr_graphics = make_from_stream(device, minimal, minimal.used, &graphics);
    ID3D12PipelineState *as_state = NULL;
    HRESULT hr_qi = graphics ? graphics->QueryInterface(IID_PPV_ARGS(&as_state)) : E_FAIL;
    if (as_state) as_state->Release();
    auto attempt = [&](const Stream &stream, size_t size) -> HRESULT {
        scratch = NULL;
        HRESULT got = make_from_stream(device, stream, size, &scratch);
        if (scratch) scratch->Release();
        return got;
    };
    Stream compute;
    compute.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, compute_root);
    compute.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, D3D12_SHADER_BYTECODE{ compute_cs_dxil, sizeof compute_cs_dxil });
    HRESULT hr_compute = attempt(compute, compute.used);
    Stream root_only;
    root_only.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root);
    HRESULT hr_empty = attempt(root_only, 0);
    HRESULT hr_root_only = attempt(root_only, root_only.used);
    Stream both = minimal;
    both.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, D3D12_SHADER_BYTECODE{ compute_cs_dxil, sizeof compute_cs_dxil });
    HRESULT hr_both = attempt(both, both.used);
    Stream twice = minimal;
    twice.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, D3D12_SHADER_BYTECODE{ triangle_vs_dxil, sizeof triangle_vs_dxil });
    HRESULT hr_twice = attempt(twice, twice.used);
    Stream unknown = minimal;
    unknown.add((D3D12_PIPELINE_STATE_SUBOBJECT_TYPE)0x7f, (UINT)0);
    HRESULT hr_unknown = attempt(unknown, unknown.used);
    Stream node = minimal;
    node.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK, (UINT)2);
    HRESULT hr_node = attempt(node, node.used);
    Stream node1 = minimal;
    node1.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK, (UINT)1);
    HRESULT hr_node1 = attempt(node1, node1.used);
    HRESULT hr_cut = attempt(minimal, minimal.used - 8); // 最后一个子对象（渲染目标格式）少了 8 字节
    HRESULT hr_cut_header = attempt(minimal, minimal.used - 36); // 只剩最后那个的 4 字节类型
    HRESULT hr_cut_type = attempt(minimal, minimal.used - 38);   // 最后那个的类型也只给了一半
    Stream no_vs;
    no_vs.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root);
    no_vs.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, D3D12_SHADER_BYTECODE{ triangle_ps_dxil, sizeof triangle_ps_dxil });
    HRESULT hr_no_vs = attempt(no_vs, no_vs.used);
    Stream flagged = minimal;
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS, D3D12_PIPELINE_STATE_FLAG_NONE);
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, (UINT)0xffffffff);
    D3D12_DEPTH_STENCIL_DESC1 depth1 = {};
    depth1.DepthEnable = FALSE;
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, depth1);
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT, DXGI_FORMAT_UNKNOWN);
    DXGI_SAMPLE_DESC one = { 1, 0 };
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC, one);
    flagged.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_IB_STRIP_CUT_VALUE, D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED);
    HRESULT hr_full = attempt(flagged, flagged.used);
    Stream bad_flags = minimal;
    bad_flags.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS, (D3D12_PIPELINE_STATE_FLAGS)0x100);
    HRESULT hr_bad_flags = attempt(bad_flags, bad_flags.used);
    Stream debug_flags = minimal;
    debug_flags.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS, D3D12_PIPELINE_STATE_FLAG_DEBUG);
    HRESULT hr_debug_flags = attempt(debug_flags, debug_flags.used);
    line("stream_rules", "graphics=%08lx qi=%08lx compute=%08lx empty=%08lx root_only=%08lx both=%08lx twice=%08lx unknown=%08lx node2=%08lx node1=%08lx cut=%08lx no_vs=%08lx "
         "full=%08lx bad_flags=%08lx",
         hr_graphics, hr_qi, hr_compute, hr_empty, hr_root_only, hr_both, hr_twice, hr_unknown, hr_node, hr_node1, hr_cut, hr_no_vs, hr_full, hr_bad_flags);
    line("stream_rules2", "cut_header=%08lx cut_type=%08lx debug_flags=%08lx", hr_cut_header, hr_cut_type, hr_debug_flags);

    // 拿只给了最少几样的流画：左边一个三角形顺时针、右边一个逆时针（屏幕上看），看默认剔不剔、默认写不写全部颜色
    Submit gpu;
    Canvas canvas;
    ID3D12GraphicsCommandList *list = NULL;
    if (!graphics || !gpu.open(plain, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(plain) ||
        FAILED(plain->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, graphics, IID_PPV_ARGS(&list)))) {
        line("stream_draw", "setup failed");
    } else {
        const float data[6][7] = {
            { -0.9f, -0.5f, 0.5f, 1, 0, 0, 1 }, { -0.5f, 0.5f, 0.5f, 1, 0, 0, 1 }, { -0.1f, -0.5f, 0.5f, 1, 0, 0, 1 },
            { 0.1f, -0.5f, 0.5f, 0, 1, 0, 1 }, { 0.9f, -0.5f, 0.5f, 0, 1, 0, 1 }, { 0.5f, 0.5f, 0.5f, 0, 1, 0, 1 },
        };
        ID3D12Resource *vertices = upload_bytes(plain, data, sizeof data);
        D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
        list->SetGraphicsRootSignature(root);
        canvas.begin(list);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->IASetVertexBuffers(0, 1, &view);
        list->DrawInstanced(6, 1, 0, 0);
        canvas.end(list);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        canvas.report(plain, "stream_draw", closed, waited);
        list->Release();
        vertices->Release();
    }

    // 混合：底色清成 (0.2, 0.4, 0.6, 0.5)，画一个盖满中间的三角形，颜色 (0.8, 0.6, 0.4, 0.5)，每种混合法读中间一个点
    struct Mode {
        const char *name;
        D3D12_BLEND src, dst;
        D3D12_BLEND_OP op;
        D3D12_BLEND src_alpha, dst_alpha;
        D3D12_BLEND_OP op_alpha;
        UINT8 mask;
        bool enable;
        bool skip_factor = false;
        float base_alpha = 0.5f; // 底色的透明度
    };
    static const Mode modes[] = {
        { "alpha", D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD, D3D12_BLEND_ONE, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, 15, true },
        { "add", D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD, D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD, 15, true },
        { "revsub", D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_REV_SUBTRACT, D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_SUBTRACT, 15, true },
        { "min", D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_MIN, D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_MAX, 15, true },
        { "factor", D3D12_BLEND_BLEND_FACTOR, D3D12_BLEND_INV_BLEND_FACTOR, D3D12_BLEND_OP_ADD, D3D12_BLEND_ONE, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, 15, true },
        { "dest", D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_DEST_COLOR, D3D12_BLEND_OP_ADD, D3D12_BLEND_INV_DEST_ALPHA, D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_OP_ADD, 15, true },
        { "saturate", D3D12_BLEND_SRC_ALPHA_SAT, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, D3D12_BLEND_ONE, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, 15, true },
        { "mask", D3D12_BLEND_ONE, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, D3D12_BLEND_ONE, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, D3D12_COLOR_WRITE_ENABLE_RED | D3D12_COLOR_WRITE_ENABLE_ALPHA, false },
        // 不调 OMSetBlendFactor：命令列表开头的混合因子是多少
        { "nofactor", D3D12_BLEND_BLEND_FACTOR, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, D3D12_BLEND_BLEND_FACTOR, D3D12_BLEND_ZERO, D3D12_BLEND_OP_ADD, 15, true, true },
        // 底色透明度 0.25、画的 0.5：分得出源透明度和目标透明度
        { "alpha_base", D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD, D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD, 15, true, false, 0.25f },
    };
    char said[900] = "";
    HRESULT first_failure = S_OK;
    for (const Mode &mode : modes) {
        Stream stream;
        minimal_graphics(stream, root);
        D3D12_BLEND_DESC blend = {};
        D3D12_RENDER_TARGET_BLEND_DESC &rt = blend.RenderTarget[0];
        rt.BlendEnable = mode.enable;
        rt.SrcBlend = mode.src, rt.DestBlend = mode.dst, rt.BlendOp = mode.op;
        rt.SrcBlendAlpha = mode.src_alpha, rt.DestBlendAlpha = mode.dst_alpha, rt.BlendOpAlpha = mode.op_alpha;
        rt.LogicOp = D3D12_LOGIC_OP_NOOP;
        rt.RenderTargetWriteMask = mode.mask;
        stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, blend);
        D3D12_RASTERIZER_DESC raster = {};
        raster.FillMode = D3D12_FILL_MODE_SOLID;
        raster.CullMode = D3D12_CULL_MODE_NONE;
        raster.DepthClipEnable = TRUE;
        stream.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, raster);
        ID3D12PipelineState *state = NULL;
        HRESULT made = make_from_stream(device, stream, stream.used, &state);
        size_t used = strlen(said);
        if (FAILED(made)) {
            snprintf(said + used, sizeof said - used, " %s=%08lx", mode.name, made);
            if (SUCCEEDED(first_failure)) first_failure = made;
            continue;
        }
        Submit run;
        Canvas paper;
        ID3D12GraphicsCommandList *blend_list = NULL;
        if (!run.open(plain, D3D12_COMMAND_LIST_TYPE_DIRECT) || !paper.open(plain) ||
            FAILED(plain->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, run.allocator, state, IID_PPV_ARGS(&blend_list)))) {
            snprintf(said + used, sizeof said - used, " %s=setup", mode.name);
            state->Release();
            continue;
        }
        const float data[3][7] = { { -1, -1, 0.5f, 0.8f, 0.6f, 0.4f, 0.5f }, { 0, 3, 0.5f, 0.8f, 0.6f, 0.4f, 0.5f }, { 3, -1, 0.5f, 0.8f, 0.6f, 0.4f, 0.5f } };
        ID3D12Resource *vertices = upload_bytes(plain, data, sizeof data);
        D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
        D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
        D3D12_RECT scissor = { 0, 0, 64, 64 };
        const float base[4] = { 0.2f, 0.4f, 0.6f, mode.base_alpha }, factor[4] = { 0.25f, 0.5f, 0.75f, 1.0f };
        blend_list->SetGraphicsRootSignature(root);
        blend_list->RSSetViewports(1, &viewport);
        blend_list->RSSetScissorRects(1, &scissor);
        blend_list->OMSetRenderTargets(1, &paper.rtv, FALSE, NULL);
        blend_list->ClearRenderTargetView(paper.rtv, base, 0, NULL);
        if (!mode.skip_factor) blend_list->OMSetBlendFactor(factor);
        blend_list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        blend_list->IASetVertexBuffers(0, 1, &view);
        blend_list->DrawInstanced(3, 1, 0, 0);
        paper.end(blend_list);
        blend_list->Close();
        run.run(blend_list);
        BYTE *bytes = NULL;
        if (SUCCEEDED(paper.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
            const BYTE *p = bytes + paper.footprint.Offset + 32 * paper.footprint.Footprint.RowPitch + 32 * 4;
            snprintf(said + used, sizeof said - used, " %s=%u,%u,%u,%u", mode.name, p[0], p[1], p[2], p[3]);
            paper.readback->Unmap(0, NULL);
        }
        blend_list->Release();
        vertices->Release();
        state->Release();
    }
    line("stream_blend", "%s removed=%08lx", said + 1, plain->GetDeviceRemovedReason());
    if (graphics) graphics->Release();
    compute_root->Release();
    root->Release();
    blob->Release();
    device->Release();
}

static DWORD __stdcall fence_later(void *raw)
{
    FenceLater *later = (FenceLater *)raw;
    Sleep(200);
    later->fence->Signal(later->value);
    return 0;
}
static void fence_waits(ID3D12Device *device)
{
    ID3D12Fence *fence = NULL;
    if (FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) return;
    FenceLater later = { fence, 5 };
    HANDLE thread = CreateThread(NULL, 0, fence_later, &later, 0, NULL);
    DWORD start = GetTickCount();
    HRESULT hr_null = fence->SetEventOnCompletion(5, NULL);
    DWORD waited = GetTickCount() - start;
    UINT64 after = fence->GetCompletedValue();
    WaitForSingleObject(thread, INFINITE);
    CloseHandle(thread);
    HRESULT hr_reached = fence->SetEventOnCompletion(3, NULL); // 已经到了：马上回来
    HANDLE events[100];
    HRESULT hr_many = S_OK;
    for (int i = 0; i < 100; i++) {
        events[i] = CreateEventW(NULL, TRUE, FALSE, NULL);
        HRESULT hr = fence->SetEventOnCompletion(6 + i, events[i]);
        if (FAILED(hr)) hr_many = hr;
    }
    fence->Signal(65); // 等 6..65 的那 60 个该亮
    int lit = 0, early = 0;
    for (int i = 0; i < 100; i++) {
        bool on = WaitForSingleObject(events[i], 0) == WAIT_OBJECT_0;
        if (on && i < 60) lit++;
        if (on && i >= 60) early++;
    }
    fence->Signal(105);
    int all = 0;
    for (int i = 0; i < 100; i++) {
        all += WaitForSingleObject(events[i], 0) == WAIT_OBJECT_0;
        CloseHandle(events[i]);
    }
    line("fence_waits", "null=%08lx waited=%d after=%llu reached=%08lx many=%08lx lit=%d early=%d all=%d", hr_null, waited >= 100,
         (unsigned long long)after, hr_reached, hr_many, lit, early, all);
    fence->Release();
}

// 私有数据（文档「ID3D12Object::SetPrivateData」「GetPrivateData」「SetPrivateDataInterface」「SetName」）和找回显卡
// （「ID3D12Device::GetAdapterLuid」「IDXGIFactory4::EnumAdapterByLuid」）
static const GUID probe_guid_a = { 0x6b1f0c11, 0x2d3e, 0x4f50, { 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7, 0xf8 } };
static const GUID probe_guid_b = { 0x6b1f0c12, 0x2d3e, 0x4f50, { 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7, 0xf8 } };
static const GUID probe_guid_c = { 0x6b1f0c13, 0x2d3e, 0x4f50, { 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7, 0xf8 } };
// 调试名存在哪个 GUID 下（公开 SDK 的 d3dcommon.h 里叫 WKPDID_D3DDebugObjectNameW）：拿 SetName 以后读回来对过
static const GUID probe_debug_name = { 0x4cca5fd8, 0x921f, 0x42c8, { 0x85, 0x66, 0x70, 0xca, 0xf2, 0xa9, 0xb7, 0x41 } };
static void private_data(ID3D12Device *device, IDXGIFactory4 *factory, IDXGIAdapter1 *adapter)
{
    ID3D12Fence *fence = NULL, *other = NULL;
    if (FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) return;
    if (FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&other)))) return;
    const unsigned char bytes[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
    HRESULT hr_set = fence->SetPrivateData(probe_guid_a, 8, bytes);
    UINT size_ask = 0;
    HRESULT hr_ask = fence->GetPrivateData(probe_guid_a, &size_ask, NULL);
    unsigned char got[16] = {};
    UINT size_small = 4;
    HRESULT hr_small = fence->GetPrivateData(probe_guid_a, &size_small, got);
    int small_untouched = got[0] == 0;
    UINT size_big = 16;
    HRESULT hr_big = fence->GetPrivateData(probe_guid_a, &size_big, got);
    int same = !memcmp(got, bytes, 8);
    UINT size_missing = 16;
    HRESULT hr_missing = fence->GetPrivateData(probe_guid_b, &size_missing, got);
    HRESULT hr_again = fence->SetPrivateData(probe_guid_a, 3, bytes + 4); // 同一个 GUID 再设：换成新的
    UINT size_again = 16;
    fence->GetPrivateData(probe_guid_a, &size_again, got);
    int replaced = size_again == 3 && got[0] == 5;
    HRESULT hr_remove = fence->SetPrivateData(probe_guid_a, 0, NULL);
    UINT size_removed = 16;
    HRESULT hr_removed = fence->GetPrivateData(probe_guid_a, &size_removed, got);
    line("private_data", "set=%08lx ask=%08lx/%u small=%08lx/%u untouched=%d big=%08lx/%u same=%d missing=%08lx/%u again=%08lx replaced=%d remove=%08lx removed=%08lx/%u",
         hr_set, hr_ask, size_ask, hr_small, size_small, small_untouched, hr_big, size_big, same, hr_missing, size_missing, hr_again, replaced, hr_remove,
         hr_removed, size_removed);

    HRESULT hr_name = fence->SetName(L"abc");
    UINT size_name = 0;
    HRESULT hr_name_ask = fence->GetPrivateData(probe_debug_name, &size_name, NULL);
    wchar_t name[8] = {};
    UINT size_name_read = sizeof name;
    fence->GetPrivateData(probe_debug_name, &size_name_read, name);
    // 接口：存的时候 AddRef，读出来再 AddRef，换掉或者对象没了才 Release
    other->AddRef();
    ULONG refs_before = other->Release();
    HRESULT hr_iface = fence->SetPrivateDataInterface(probe_guid_c, other);
    other->AddRef();
    ULONG refs_stored = other->Release();
    IUnknown *back = NULL;
    UINT size_iface = sizeof back;
    HRESULT hr_iface_get = fence->GetPrivateData(probe_guid_c, &size_iface, &back);
    other->AddRef();
    ULONG refs_read = other->Release();
    int same_object = back == (IUnknown *)other;
    if (back) back->Release();
    fence->SetPrivateData(probe_guid_c, 0, NULL);
    other->AddRef();
    ULONG refs_cleared = other->Release();
    line("private_name", "name=%08lx ask=%08lx/%u read=%ls iface=%08lx get=%08lx/%u same=%d refs=%lu,%lu,%lu,%lu", hr_name, hr_name_ask, size_name, name, hr_iface,
         hr_iface_get, size_iface, same_object, refs_before, refs_stored, refs_read, refs_cleared);
    // 对象没了，存着的接口跟着 Release
    fence->SetPrivateDataInterface(probe_guid_c, other);
    fence->Release();
    other->AddRef();
    ULONG refs_after_owner = other->Release();
    other->Release();

    DXGI_ADAPTER_DESC1 desc = {};
    adapter->GetDesc1(&desc);
    LUID luid = device->GetAdapterLuid();
    IDXGIAdapter1 *found = NULL;
    HRESULT hr_found = factory->EnumAdapterByLuid(luid, IID_PPV_ARGS(&found));
    DXGI_ADAPTER_DESC1 found_desc = {};
    if (found) found->GetDesc1(&found_desc);
    LUID wrong = { desc.AdapterLuid.LowPart ^ 0x5a5a5a5a, desc.AdapterLuid.HighPart ^ 0x1234 };
    IDXGIAdapter1 *none = (IDXGIAdapter1 *)1;
    HRESULT hr_wrong = factory->EnumAdapterByLuid(wrong, IID_PPV_ARGS(&none));
    line("adapter_luid", "same=%d found=%08lx found_same=%d wrong=%08lx wrong_out=%d owner_gone=%lu", luid.LowPart == desc.AdapterLuid.LowPart && luid.HighPart == desc.AdapterLuid.HighPart,
         hr_found, found && found_desc.AdapterLuid.LowPart == luid.LowPart && found_desc.AdapterLuid.HighPart == luid.HighPart, hr_wrong, none == NULL,
         refs_after_owner);
    // 显卡认哪些设备接口（IDXGIAdapter::CheckInterfaceSupport）：文档说只问得了 D3D10 的；版本号是驱动的，每台不同，只看给没给
    struct { const char *name; GUID iid; } asked[] = { { "dxgi", __uuidof(IDXGIDevice) }, { "d3d10", __uuidof(ID3D10Device) }, { "d3d10_1", __uuidof(ID3D10Device1) },
                                                       { "d3d11", __uuidof(ID3D11Device) }, { "d3d12", __uuidof(ID3D12Device) } };
    for (const auto &one : asked) {
        LARGE_INTEGER version;
        version.QuadPart = 0;
        HRESULT got = adapter->CheckInterfaceSupport(one.iid, &version), quiet = adapter->CheckInterfaceSupport(one.iid, NULL);
        char name[40];
        snprintf(name, sizeof name, "adapter_interface_%s", one.name);
        line(name, "hr=%08lx version=%d quiet=%08lx", got, version.QuadPart != 0, quiet);
    }
    if (found) found->Release();
}

// 队列在 GPU 上等围栏（文档「ID3D12CommandQueue::Wait」）：调用马上回来，排在后面的活等围栏到了值才做
static UINT64 wait_fence(ID3D12Fence *fence, UINT64 value, DWORD ms)
{
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    fence->SetEventOnCompletion(value, done);
    WaitForSingleObject(done, ms);
    CloseHandle(done);
    return fence->GetCompletedValue();
}
static void queue_wait(ID3D12Device *device)
{
    Submit a, b;
    if (!a.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !b.open(device, D3D12_COMMAND_LIST_TYPE_COPY)) return;
    ID3D12Fence *gate = NULL, *second = NULL;
    device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&gate));
    device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&second));
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!gate || !second || !upload || !readback) return;
    unsigned char *up = NULL, *back = NULL;
    upload->Map(0, NULL, (void **)&up);
    memset(up, 0x11, 256);
    readback->Map(0, NULL, (void **)&back);
    memset(back, 0, 256);
    ID3D12GraphicsCommandList *list = NULL;
    device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, a.allocator, NULL, IID_PPV_ARGS(&list));
    list->CopyBufferRegion(readback, 0, upload, 0, 256);
    list->Close();
    ID3D12CommandList *lists[] = { list };

    HRESULT hr_wait = a.queue->Wait(gate, 1);
    a.queue->ExecuteCommandLists(1, lists);
    a.queue->Signal(a.fence, 1);
    Sleep(200);
    UINT64 early = a.fence->GetCompletedValue();
    int copied_early = back[0] != 0;
    gate->Signal(1);
    UINT64 after = wait_fence(a.fence, 1, 5000);
    int copied = back[0] == 0x11 && back[255] == 0x11;

    // 别的队列推：拷贝队列推 gate 到 2，这条队列等 2
    a.queue->Wait(gate, 2);
    a.queue->Signal(a.fence, 2);
    b.queue->Signal(gate, 2);
    UINT64 cross = wait_fence(a.fence, 2, 5000);
    // 已经到了的值：不用等
    a.queue->Wait(gate, 1);
    a.queue->Signal(a.fence, 3);
    UINT64 reached = wait_fence(a.fence, 3, 5000);
    // 两个等叠着：gate 到了还得等 second
    a.queue->Wait(gate, 3);
    a.queue->Wait(second, 1);
    a.queue->Signal(a.fence, 4);
    gate->Signal(3);
    Sleep(200);
    UINT64 middle = a.fence->GetCompletedValue();
    second->Signal(1);
    UINT64 stacked = wait_fence(a.fence, 4, 5000);
    line("queue_wait", "wait=%08lx early=%llu copied_early=%d after=%llu copied=%d cross=%llu reached=%llu middle=%llu stacked=%llu", hr_wait,
         (unsigned long long)early, copied_early, (unsigned long long)after, copied, (unsigned long long)cross, (unsigned long long)reached,
         (unsigned long long)middle, (unsigned long long)stacked);

    // 程序的线程上交 200 次加推 200 次花多久（只看不比：每台机器不一样）
    LARGE_INTEGER frequency, start, end;
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&start);
    for (UINT64 i = 0; i < 200; i++) {
        a.queue->ExecuteCommandLists(1, lists);
        a.queue->Signal(a.fence, 5 + i);
    }
    QueryPerformanceCounter(&end);
    UINT64 last = wait_fence(a.fence, 204, 10000);
    line("info_queue_timing", "submit_and_signal_200=%lluus done=%d", (unsigned long long)((end.QuadPart - start.QuadPart) * 1000000 / frequency.QuadPart), last == 204);
    list->Release();
    upload->Release();
    readback->Release();
    gate->Release();
    second->Release();
}

static void queries(ID3D12Device *device)
{
    D3D12_QUERY_HEAP_DESC desc = {};
    ID3D12QueryHeap *timestamps = NULL, *occlusion = NULL, *statistics = NULL, *empty = NULL;
    desc.Type = D3D12_QUERY_HEAP_TYPE_TIMESTAMP;
    desc.Count = 4;
    HRESULT hr_ts = device->CreateQueryHeap(&desc, IID_PPV_ARGS(&timestamps));
    desc.Type = D3D12_QUERY_HEAP_TYPE_OCCLUSION;
    HRESULT hr_occ = device->CreateQueryHeap(&desc, IID_PPV_ARGS(&occlusion));
    desc.Type = D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS;
    desc.Count = 1;
    HRESULT hr_stat = device->CreateQueryHeap(&desc, IID_PPV_ARGS(&statistics));
    desc.Type = D3D12_QUERY_HEAP_TYPE_OCCLUSION;
    desc.Count = 0;
    HRESULT hr_empty = device->CreateQueryHeap(&desc, IID_PPV_ARGS(&empty));
    if (empty) empty->Release();
    line("query_heaps", "timestamp=%08lx occlusion=%08lx statistics=%08lx empty=%08lx", hr_ts, hr_occ, hr_stat, hr_empty);
    if (statistics) statistics->Release();
    if (!timestamps || !occlusion) return;

    Submit gpu;
    Canvas canvas;
    ID3D12RootSignature *root = NULL;
    ID3DBlob *blob = NULL;
    ID3D12PipelineState *pipeline = NULL;
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && canvas.open(device) ? S_OK : E_FAIL;
    if (SUCCEEDED(hr)) hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
    if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
    pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    if (SUCCEEDED(hr)) hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    const float data[4][7] = {
        { -0.75f, -0.75f, 0, 1, 0, 0, 1 }, { -0.0625f, -0.75f, 0, 0, 1, 0, 1 }, { -0.75f, -0.0625f, 0, 0, 0, 1, 1 }, { -0.0625f, -0.0625f, 0, 1, 1, 1, 1 },
    };
    const UINT16 indices[] = { 0, 1, 2, 2, 1, 3 };
    ID3D12Resource *vertices = SUCCEEDED(hr) ? upload_bytes(device, data, sizeof data) : NULL;
    ID3D12Resource *index = SUCCEEDED(hr) ? upload_bytes(device, indices, sizeof indices) : NULL;
    ID3D12Resource *results = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 128, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (FAILED(hr) || !vertices || !index || !results ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("query_setup", "failed hr=%08lx", hr);
        return;
    }
    D3D12_VERTEX_BUFFER_VIEW vb = { vertices->GetGPUVirtualAddress(), (UINT)sizeof data, (UINT)sizeof data[0] };
    D3D12_INDEX_BUFFER_VIEW ib = { index->GetGPUVirtualAddress(), (UINT)sizeof indices, DXGI_FORMAT_R16_UINT };
    auto prepare = [&]() {
        list->SetGraphicsRootSignature(root);
        canvas.begin(list);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->IASetVertexBuffers(0, 1, &vb);
        list->IASetIndexBuffer(&ib);
    };
    // 第一遍：时间戳 0；遮挡 0 画方块；二值 1 画方块；遮挡 2、二值 3 什么都不画；时间戳 1
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
    prepare();
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0);
    list->DrawIndexedInstanced(6, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0);
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 1);
    list->DrawIndexedInstanced(6, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 1);
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 3);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 3);
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
    canvas.end(list);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, results, 0);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 1, 1, results, 8);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2, 1, results, 16);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 3, 1, results, 24);
    list->ResolveQueryData(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, results, 32);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    // 第二遍（重用同一个堆）：遮挡 0 画一个三角形；遮挡 1 画方块、换一次渲染目标、再画一个三角形（一个查询跨两次设渲染目标）
    gpu.allocator->Reset();
    list->Reset(gpu.allocator, pipeline);
    prepare();
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0);
    list->DrawIndexedInstanced(3, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0);
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 1);
    list->DrawIndexedInstanced(6, 1, 0, 0, 0);
    list->OMSetRenderTargets(1, &canvas.rtv, FALSE, NULL);
    list->DrawIndexedInstanced(3, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 1);
    list->EndQuery(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 2);
    canvas.end(list);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 0, 2, results, 48);
    list->ResolveQueryData(timestamps, D3D12_QUERY_TYPE_TIMESTAMP, 2, 1, results, 64);
    HRESULT closed2 = list->Close();
    DWORD waited2 = gpu.run(list);
    UINT64 *v = NULL;
    HRESULT hr_map = results->Map(0, NULL, (void **)&v);
    if (SUCCEEDED(hr_map) && v) {
        line("query_occlusion", "close=%08lx wait=%lu square=%llu binary=%llu nothing=%llu binary_nothing=%llu", closed, waited, (unsigned long long)v[0],
             (unsigned long long)v[1], (unsigned long long)v[2], (unsigned long long)v[3]);
        line("query_again", "close=%08lx wait=%lu triangle=%llu across_targets=%llu removed=%08lx", closed2, waited2, (unsigned long long)v[6],
             (unsigned long long)v[7], device->GetDeviceRemovedReason());
        UINT64 frequency = 0;
        gpu.queue->GetTimestampFrequency(&frequency);
        // 时间戳：不是 0、往前走、两遍之间（隔着一次等待）也往前走，差多少换成微秒看是不是在 0～1 秒里
        double micro = frequency ? (double)(v[8] - v[4]) * 1e6 / (double)frequency : -1;
        line("query_timestamps", "nonzero=%d forward=%d later=%d within_second=%d", v[4] != 0, v[5] >= v[4], v[8] > v[5], micro >= 0 && micro < 1e6);
        results->Unmap(0, NULL);
    } else {
        line("query_occlusion", "map=%08lx", hr_map);
    }
    // 大堆：8192 个时间戳（游戏建的就是这么大），在第 4100 个和最后一个上采，解析成两段
    ID3D12QueryHeap *big = NULL;
    D3D12_QUERY_HEAP_DESC big_desc = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 8192, 0 };
    HRESULT hr_big = device->CreateQueryHeap(&big_desc, IID_PPV_ARGS(&big));
    if (big) {
        gpu.allocator->Reset();
        list->Reset(gpu.allocator, pipeline);
        list->EndQuery(big, D3D12_QUERY_TYPE_TIMESTAMP, 4095);
        list->EndQuery(big, D3D12_QUERY_TYPE_TIMESTAMP, 4100);
        prepare();
        list->DrawIndexedInstanced(6, 1, 0, 0, 0);
        list->EndQuery(big, D3D12_QUERY_TYPE_TIMESTAMP, 4096);
        list->EndQuery(big, D3D12_QUERY_TYPE_TIMESTAMP, 8191);
        canvas.end(list);
        list->ResolveQueryData(big, D3D12_QUERY_TYPE_TIMESTAMP, 4100, 1, results, 80);
        list->ResolveQueryData(big, D3D12_QUERY_TYPE_TIMESTAMP, 8191, 1, results, 88);
        list->ResolveQueryData(big, D3D12_QUERY_TYPE_TIMESTAMP, 4095, 2, results, 96); // 跨 4096 那条缝
        list->Close();
        gpu.run(list);
        if (SUCCEEDED(results->Map(0, NULL, (void **)&v)) && v) {
            line("query_big", "create=%08lx nonzero=%d forward=%d across=%d", hr_big, v[10] != 0, v[11] >= v[10], v[12] != 0 && v[13] >= v[12]);
            results->Unmap(0, NULL);
        }
        big->Release();
    } else {
        line("query_big", "create=%08lx", hr_big);
    }
    // 查过一遍、没解析又用同一格再查（v5-70）：只算最后一遍。先在一条列表里查、不解析，下一条列表同一格再查；再在一条列表里同一格连查两遍
    gpu.allocator->Reset();
    list->Reset(gpu.allocator, pipeline);
    prepare();
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    list->DrawIndexedInstanced(6, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    canvas.end(list);
    HRESULT closed3 = list->Close();
    DWORD waited3 = gpu.run(list);
    gpu.allocator->Reset();
    list->Reset(gpu.allocator, pipeline);
    prepare();
    list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    list->DrawIndexedInstanced(3, 1, 0, 0, 0);
    list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2);
    for (UINT i = 0; i < 2; i++) {
        list->BeginQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 3);
        list->DrawIndexedInstanced(i ? 3 : 6, 1, 0, 0, 0);
        list->EndQuery(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 3);
    }
    canvas.end(list);
    list->ResolveQueryData(occlusion, D3D12_QUERY_TYPE_OCCLUSION, 2, 2, results, 112);
    HRESULT closed4 = list->Close();
    DWORD waited4 = gpu.run(list);
    if (SUCCEEDED(results->Map(0, NULL, (void **)&v)) && v) {
        line("query_unresolved", "close=%08lx,%08lx wait=%lu,%lu next_list=%llu same_list=%llu", closed3, closed4, waited3, waited4, (unsigned long long)v[14], (unsigned long long)v[15]);
        results->Unmap(0, NULL);
    }
    list->Release();
    results->Release();
    index->Release();
    vertices->Release();
    pipeline->Release();
    root->Release();
    blob->Release();
    occlusion->Release();
    timestamps->Release();
}

// 不带计数画两条（1 组、2 组：都写满）；计数 1（只有 1 组：后 64 个还是 0）；计数 0（全 0）；计数 9 最多 1（只有第一条）
static void dispatch_indirect(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("indirect_dispatch", "setup failed");
        return;
    }
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr = device->CreateRootSignature(0, compute_cs_dxil, sizeof compute_cs_dxil, IID_PPV_ARGS(&root));
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { compute_cs_dxil, sizeof compute_cs_dxil };
    if (SUCCEEDED(hr)) hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline));
    D3D12_INDIRECT_ARGUMENT_DESC arg = {};
    arg.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH;
    D3D12_COMMAND_SIGNATURE_DESC sig_desc = {};
    sig_desc.ByteStride = 16;
    sig_desc.NumArgumentDescs = 1;
    sig_desc.pArgumentDescs = &arg;
    ID3D12CommandSignature *sig = NULL;
    HRESULT hr_sig = SUCCEEDED(hr) ? device->CreateCommandSignature(&sig_desc, NULL, IID_PPV_ARGS(&sig)) : E_FAIL;
    if (FAILED(hr) || FAILED(hr_sig)) {
        line("indirect_dispatch", "pipeline=%08lx signature=%08lx", hr, hr_sig);
        return;
    }
    const UINT32 args[] = { 1, 1, 1, 0, 2, 1, 1, 0 };
    const UINT32 counts[] = { 1, 0, 9 };
    ID3D12Resource *arguments = upload_bytes(device, args, sizeof args);
    ID3D12Resource *count = upload_bytes(device, counts, sizeof counts);
    const UINT values = 128;
    ID3D12Resource *outputs[4] = {}, *readback = NULL;
    for (auto &output : outputs)
        output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, values * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4 * values * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *zeros = NULL;
    {
        static UINT32 nothing[128];
        zeros = upload_bytes(device, nothing, sizeof nothing);
    }
    ID3D12GraphicsCommandList *list = NULL;
    if (!arguments || !count || !outputs[0] || !outputs[1] || !outputs[2] || !outputs[3] || !readback || !zeros ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("indirect_dispatch", "resources failed");
        return;
    }
    const UINT constants[2] = { 3, 7 };
    for (int i = 0; i < 4; i++) {
        // 先清成 0（默认堆的内容不保证是 0）
        barrier(list, outputs[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
        list->CopyBufferRegion(outputs[i], 0, zeros, 0, values * 4);
        barrier(list, outputs[i], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        list->SetComputeRootSignature(root);
        list->SetComputeRoot32BitConstants(0, 2, constants, 0);
        list->SetComputeRootUnorderedAccessView(1, outputs[i]->GetGPUVirtualAddress());
        switch (i) {
        case 0: list->ExecuteIndirect(sig, 2, arguments, 0, NULL, 0); break;
        case 1: list->ExecuteIndirect(sig, 2, arguments, 0, count, 0); break;
        case 2: list->ExecuteIndirect(sig, 2, arguments, 0, count, 4); break;
        default: list->ExecuteIndirect(sig, 1, arguments, 0, count, 8); break;
        }
        barrier(list, outputs[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, i * values * 4, outputs[i], 0, values * 4);
    }
    hr = list->Close();
    DWORD waited = gpu.run(list);
    UINT32 *v = NULL;
    HRESULT hr2 = readback->Map(0, NULL, (void **)&v);
    if (SUCCEEDED(hr2) && v) {
        char said[400] = "";
        static const char *names[] = { "all", "count1", "count0", "max1" };
        for (int i = 0; i < 4; i++) {
            const UINT32 *o = v + i * values;
            UINT32 sum = 0;
            for (UINT k = 0; k < values; k++) sum += o[k];
            size_t used = strlen(said);
            snprintf(said + used, sizeof said - used, " %s:[0]=%u,[64]=%u,sum=%u", names[i], o[0], o[64], sum);
        }
        line("indirect_dispatch", "close=%08lx wait=%lu%s removed=%08lx", hr, waited, said, device->GetDeviceRemovedReason());
        readback->Unmap(0, NULL);
    } else {
        line("indirect_dispatch", "close=%08lx map=%08lx", hr, hr2);
    }
    list->Release();
    zeros->Release();
    readback->Release();
    for (auto &output : outputs) output->Release();
    count->Release();
    arguments->Release();
    sig->Release();
    pipeline->Release();
    root->Release();
}

// ---- 格式和纹理形状：拷贝摆法、无类型纹理换格式的视图、块压缩来回拷、三维、数组、一维 ----
static D3D12_RESOURCE_DESC texture_desc(D3D12_RESOURCE_DIMENSION dimension, DXGI_FORMAT format, UINT64 width, UINT height, UINT16 depth, UINT16 mips,
                                        D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE)
{
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = dimension;
    desc.Width = width;
    desc.Height = height;
    desc.DepthOrArraySize = depth;
    desc.MipLevels = mips;
    desc.Format = format;
    desc.SampleDesc.Count = 1;
    desc.Flags = flags;
    return desc;
}

static ID3D12Resource *make_resource(ID3D12Device *device, const D3D12_RESOURCE_DESC &desc, D3D12_RESOURCE_STATES state, HRESULT *result = NULL)
{
    D3D12_HEAP_PROPERTIES properties = {};
    properties.Type = D3D12_HEAP_TYPE_DEFAULT;
    ID3D12Resource *made = NULL;
    HRESULT hr = device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, state, NULL, IID_PPV_ARGS(&made));
    if (result) *result = hr;
    return made;
}

static void footprints(ID3D12Device *device)
{
    static const struct {
        const char *name;
        D3D12_RESOURCE_DIMENSION dimension;
        DXGI_FORMAT format;
        UINT64 width;
        UINT height;
        UINT16 depth, mips;
    } cases[] = {
        { "bc1", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC1_UNORM, 100, 30, 1, 2 },
        { "bc7", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC7_UNORM, 100, 30, 1, 2 },
        { "bc4_small", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC4_UNORM, 8, 8, 1, 4 },
        { "rgba16f", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16G16B16A16_FLOAT, 100, 30, 1, 2 },
        { "r11g11b10", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R11G11B10_FLOAT, 100, 30, 1, 1 },
        { "r8", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8_UNORM, 100, 30, 1, 2 },
        { "rgba32f", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_FLOAT, 7, 3, 1, 1 },
        { "typeless", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_TYPELESS, 100, 30, 1, 1 },
        { "volume", D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R8G8B8A8_UNORM, 20, 10, 5, 2 },
        { "array", D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 3, 2 },
        { "line", D3D12_RESOURCE_DIMENSION_TEXTURE1D, DXGI_FORMAT_R8G8B8A8_UNORM, 50, 1, 2, 1 },
    };
    for (const auto &c : cases) {
        D3D12_RESOURCE_DESC desc = texture_desc(c.dimension, c.format, c.width, c.height, c.depth, c.mips);
        UINT count = c.mips * (c.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 1 : c.depth);
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT layouts[8] = {};
        UINT rows[8] = {};
        UINT64 sizes[8] = {}, total = 0;
        device->GetCopyableFootprints(&desc, 0, count, 0, layouts, rows, sizes, &total);
        char said[900] = "";
        for (UINT i = 0; i < count; i++) {
            size_t used = strlen(said);
            const D3D12_SUBRESOURCE_FOOTPRINT &f = layouts[i].Footprint;
            snprintf(said + used, sizeof said - used, "%s%llu:%ux%ux%u/%u/%u/%llu", i ? " " : "", (unsigned long long)layouts[i].Offset, f.Width, f.Height, f.Depth,
                     f.RowPitch, rows[i], (unsigned long long)sizes[i]);
        }
        char name[48];
        snprintf(name, sizeof name, "footprint_%s", c.name);
        line(name, "%s total=%llu", said, (unsigned long long)total);
    }
    // 从中间一个子资源起问（数组第 2 层的 mip 1），基准偏移 1000
    D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 3, 2);
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT layout = {};
    UINT64 total = 0;
    device->GetCopyableFootprints(&desc, 3, 1, 1000, &layout, NULL, NULL, &total);
    line("footprint_middle", "offset=%llu %ux%u pitch=%u total=%llu", (unsigned long long)layout.Offset, layout.Footprint.Width, layout.Footprint.Height,
         layout.Footprint.RowPitch, (unsigned long long)total);
}

// 一个纹理的几个子资源：按 GetCopyableFootprints 摆进上传缓冲（每个字节照 value(子资源, 层或片, 行, 字节) 填），拷进纹理
struct Staged {
    ID3D12Resource *buffer = NULL;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT layouts[8] = {};
    UINT rows[8] = {};
    UINT64 sizes[8] = {}, total = 0;
    UINT first = 0, count = 0;
    BYTE *mapped = NULL;
    ~Staged()
    {
        if (buffer) buffer->Release();
    }
    BYTE *at(UINT i, UINT z, UINT row) { return mapped + layouts[i].Offset + ((UINT64)z * rows[i] + row) * layouts[i].Footprint.RowPitch; }
};

template <typename Value> static bool stage_upload(ID3D12Device *device, ID3D12GraphicsCommandList *list, ID3D12Resource *texture, UINT first, UINT count, Staged &staged, Value value)
{
    D3D12_RESOURCE_DESC desc = texture->GetDesc();
    staged.first = first;
    staged.count = count;
    device->GetCopyableFootprints(&desc, first, count, 0, staged.layouts, staged.rows, staged.sizes, &staged.total);
    staged.buffer = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, staged.total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    if (!staged.buffer || FAILED(staged.buffer->Map(0, NULL, (void **)&staged.mapped)) || !staged.mapped) return false;
    for (UINT i = 0; i < count; i++)
        for (UINT z = 0; z < staged.layouts[i].Footprint.Depth; z++)
            for (UINT r = 0; r < staged.rows[i]; r++)
                for (UINT64 b = 0; b < staged.sizes[i]; b++) staged.at(i, z, r)[b] = value(first + i, z, r, (UINT)b);
    staged.buffer->Unmap(0, NULL);
    staged.mapped = NULL;
    for (UINT i = 0; i < count; i++) {
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = texture;
        to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.SubresourceIndex = first + i;
        from.pResource = staged.buffer;
        from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        from.PlacedFootprint = staged.layouts[i];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    return true;
}

static bool stage_readback(ID3D12Device *device, ID3D12GraphicsCommandList *list, ID3D12Resource *texture, UINT first, UINT count, Staged &staged)
{
    D3D12_RESOURCE_DESC desc = texture->GetDesc();
    staged.first = first;
    staged.count = count;
    device->GetCopyableFootprints(&desc, first, count, 0, staged.layouts, staged.rows, staged.sizes, &staged.total);
    staged.buffer = make_buffer(device, D3D12_HEAP_TYPE_READBACK, staged.total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!staged.buffer) return false;
    for (UINT i = 0; i < count; i++) {
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        from.pResource = texture;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        from.SubresourceIndex = first + i;
        to.pResource = staged.buffer;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = staged.layouts[i];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    return true;
}

// 读回来的和填进去的比：每个子资源一样的字节数（只比每行有内容的部分）
template <typename Value> static unsigned count_same(Staged &staged, Value value)
{
    unsigned same = 0, all = 0;
    if (FAILED(staged.buffer->Map(0, NULL, (void **)&staged.mapped)) || !staged.mapped) return ~0u;
    for (UINT i = 0; i < staged.count; i++)
        for (UINT z = 0; z < staged.layouts[i].Footprint.Depth; z++)
            for (UINT r = 0; r < staged.rows[i]; r++)
                for (UINT64 b = 0; b < staged.sizes[i]; b++, all++) same += staged.at(i, z, r)[b] == value(staged.first + i, z, r, (UINT)b);
    staged.buffer->Unmap(0, NULL);
    staged.mapped = NULL;
    return all - same;
}

// ---- 清可读写视图（ClearUnorderedAccessViewUint、ClearUnorderedAccessViewFloat）：缓冲的一段、纹理的一级、几层、几片、几块矩形 ----
// 资源先整个填成 0xEE，清完读回来，看清到了哪里、写进去的是什么字节。文档「ID3D12GraphicsCommandList::ClearUnorderedAccessViewUint」：
// 整数照各分量的位数取低位，不换格式；无类型和结构缓冲只用头一个数
struct ClearHeaps {
    ID3D12DescriptorHeap *shown = NULL, *plain = NULL;
    UINT step = 0;
    bool open(ID3D12Device *device, UINT count)
    {
        D3D12_DESCRIPTOR_HEAP_DESC desc = {};
        desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        desc.NumDescriptors = count;
        if (FAILED(device->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&plain)))) return false;
        desc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
        step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        return SUCCEEDED(device->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&shown)));
    }
    D3D12_CPU_DESCRIPTOR_HANDLE cpu(UINT i)
    {
        D3D12_CPU_DESCRIPTOR_HANDLE at = plain->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * step;
        return at;
    }
    D3D12_GPU_DESCRIPTOR_HANDLE gpu(UINT i)
    {
        D3D12_GPU_DESCRIPTOR_HANDLE at = shown->GetGPUDescriptorHandleForHeapStart();
        at.ptr += (UINT64)i * step;
        return at;
    }
    void view(ID3D12Device *device, UINT i, ID3D12Resource *resource, const D3D12_UNORDERED_ACCESS_VIEW_DESC &desc)
    {
        D3D12_CPU_DESCRIPTOR_HANDLE at = shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * step;
        device->CreateUnorderedAccessView(resource, NULL, &desc, at);
        device->CreateUnorderedAccessView(resource, NULL, &desc, cpu(i));
    }
    ~ClearHeaps()
    {
        if (shown) shown->Release();
        if (plain) plain->Release();
    }
};

// 十张可读写纹理（rw.hlsl，v5-67）：Metal 一个函数直接绑最多 8 张可读写纹理，D3D12 没这个限制。纹理 i 的第 x 列先放 0x1000*i + x + 1，
// 双数号的做原子「或」、单数号的读了乘一个数加列号再写，读回来每张 4 个数
static void compute_many_rw(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, rw_cs_dxil, sizeof rw_cs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { rw_cs_dxil, sizeof rw_cs_dxil };
    HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
    line("rw10_pipeline", "root=%08lx pipeline=%08lx", hr, hr2);
    if (!pipeline) {
        if (root) root->Release();
        return;
    }
    const UINT count = 10, pitch = 256;
    ID3D12Resource *textures[count] = {};
    D3D12_HEAP_PROPERTIES properties = {};
    properties.Type = D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = 4;
    desc.Height = 1;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32_UINT;
    desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    bool ok = true;
    for (UINT i = 0; i < count; i++)
        ok &= SUCCEEDED(device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&textures[i])));
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, count * pitch, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, count * pitch, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    heap_desc.NumDescriptors = count;
    heap_desc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
    ok = ok && upload && readback && SUCCEEDED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap)));
    UINT *mapped = NULL;
    if (ok && SUCCEEDED(upload->Map(0, NULL, (void **)&mapped))) {
        for (UINT i = 0; i < count; i++)
            for (UINT x = 0; x < 4; x++) mapped[i * pitch / 4 + x] = 0x1000 * i + x + 1;
        upload->Unmap(0, NULL);
    } else {
        ok = false;
    }
    ID3D12GraphicsCommandList *list = NULL;
    if (!ok || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("rw10_resources", "failed");
    } else {
        UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        D3D12_CPU_DESCRIPTOR_HANDLE cpu = heap->GetCPUDescriptorHandleForHeapStart();
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        for (UINT i = 0; i < count; i++) {
            device->CreateUnorderedAccessView(textures[i], NULL, &view, cpu);
            cpu.ptr += step;
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = upload;
            from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            from.PlacedFootprint.Offset = i * pitch;
            from.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, 4, 1, 1, pitch };
            to.pResource = textures[i];
            to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
            barrier(list, textures[i], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        }
        list->SetComputeRootSignature(root);
        list->SetDescriptorHeaps(1, &heap);
        list->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
        list->Dispatch(1, 1, 1);
        for (UINT i = 0; i < count; i++) {
            barrier(list, textures[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = textures[i];
            from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            to.pResource = readback;
            to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            to.PlacedFootprint.Offset = i * pitch;
            to.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, 4, 1, 1, pitch };
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        }
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        const UINT *values = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&values)) && values) {
            char said[600] = "";
            for (UINT i = 0; i < count; i++) {
                size_t used = strlen(said);
                const UINT *v = values + i * pitch / 4;
                snprintf(said + used, sizeof said - used, " t%u=%x,%x,%x,%x", i, v[0], v[1], v[2], v[3]);
            }
            line("rw10", "close=%08lx wait=%lu%s removed=%08lx", closed, waited, said, device->GetDeviceRemovedReason());
            readback->Unmap(0, NULL);
        } else {
            line("rw10", "close=%08lx wait=%lu map failed", closed, waited);
        }
        list->Release();
    }
    if (heap) heap->Release();
    if (readback) readback->Release();
    if (upload) upload->Release();
    for (ID3D12Resource *t : textures)
        if (t) t->Release();
    pipeline->Release();
    root->Release();
}

// 着色器读到的顶点号、实例号（ids.hlsl，v5-67）：起始顶点、基础顶点、起始实例不是 0 时算不算进去；直接画、间接画、带几何着色器的各问一遍。
// 索引缓冲是 0 1 2 10 11 12，带索引的都从第 3 个索引画起。每次画 2 个实例，像素着色器记领头顶点的号
static void vertex_numbers(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, ids_vs_dxil, sizeof ids_vs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { ids_vs_dxil, sizeof ids_vs_dxil };
    pso.PS = { ids_ps_dxil, sizeof ids_ps_dxil };
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *plain = NULL, *geometry = NULL;
    HRESULT hr_plain = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&plain)) : E_FAIL;
    pso.GS = { ids_gs_dxil, sizeof ids_gs_dxil };
    HRESULT hr_geometry = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&geometry)) : E_FAIL;
    D3D12_INDIRECT_ARGUMENT_DESC argument = {};
    D3D12_COMMAND_SIGNATURE_DESC sig = {};
    sig.NumArgumentDescs = 1;
    sig.pArgumentDescs = &argument;
    ID3D12CommandSignature *draw_sig = NULL, *indexed_sig = NULL;
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW;
    sig.ByteStride = 16;
    HRESULT hr_draw = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&draw_sig));
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED;
    sig.ByteStride = 20;
    HRESULT hr_indexed = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&indexed_sig));
    line("ids_setup", "root=%08lx plain=%08lx geometry=%08lx draw=%08lx indexed=%08lx", hr, hr_plain, hr_geometry, hr_draw, hr_indexed);
    if (!plain || !geometry || !draw_sig || !indexed_sig) return;

    static const char *const names[] = { "zero", "draw", "indexed", "indexed_minus", "indirect_draw", "indirect_indexed", "gs_draw", "gs_indexed" };
    const UINT cases = 8, each = 256;
    ID3D12Resource *result = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, cases * each, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *upload = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, cases * each, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    BYTE *mapped = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    if (!result || !upload || !readback || FAILED(upload->Map(0, NULL, (void **)&mapped)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, plain, IID_PPV_ARGS(&list)))) {
        line("ids_resources", "failed");
        return;
    }
    // 上传缓冲：头 2048 字节是 0（清结果用），2048 起是索引，2304 起是两条间接参数
    static const UINT indices[6] = { 0, 1, 2, 10, 11, 12 };
    static const UINT draw_args[4] = { 3, 2, 5, 7 }, indexed_args[5] = { 3, 2, 3, 100, 7 };
    memset(mapped, 0, 4096);
    memcpy(mapped + 2048, indices, sizeof indices);
    memcpy(mapped + 2304, draw_args, sizeof draw_args);
    memcpy(mapped + 2320, indexed_args, sizeof indexed_args);
    upload->Unmap(0, NULL);
    list->CopyBufferRegion(result, 0, upload, 0, cases * each);
    barrier(list, result, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 4, 4 };
    D3D12_INDEX_BUFFER_VIEW view = { upload->GetGPUVirtualAddress() + 2048, sizeof indices, DXGI_FORMAT_R32_UINT };
    list->SetGraphicsRootSignature(root);
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->IASetIndexBuffer(&view);
    for (UINT i = 0; i < cases; i++) {
        list->SetGraphicsRootUnorderedAccessView(0, result->GetGPUVirtualAddress() + i * each);
        if (i == 6) list->SetPipelineState(geometry);
        switch (i) {
        case 0: list->DrawInstanced(3, 2, 0, 0); break;
        case 1: case 6: list->DrawInstanced(3, 2, 5, 7); break;
        case 2: case 7: list->DrawIndexedInstanced(3, 2, 3, 100, 7); break;
        case 3: list->DrawIndexedInstanced(3, 2, 3, -9, 7); break;
        case 4: list->ExecuteIndirect(draw_sig, 1, upload, 2304, NULL, 0); break;
        case 5: list->ExecuteIndirect(indexed_sig, 1, upload, 2320, NULL, 0); break;
        }
    }
    barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, result, 0, cases * each);
    hr = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *values = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&values)) && values) {
        for (UINT i = 0; i < cases; i++) {
            const UINT *v = values + i * each / 4;
            char name[40];
            snprintf(name, sizeof name, "ids_%s", names[i]);
            line(name, "close=%08lx wait=%lu vertex=%d..%d instance=%d..%d pixels=%u", hr, waited, (int)~v[1], (int)v[0], (int)~v[3], (int)v[2], v[4]);
        }
        readback->Unmap(0, NULL);
    } else {
        line("ids_read", "close=%08lx wait=%lu map failed", hr, waited);
    }
    list->Release();
    readback->Release();
    upload->Release();
    result->Release();
    indexed_sig->Release();
    draw_sig->Release();
    geometry->Release();
    plain->Release();
    root->Release();
}

// 几处以前自己假设、没问过真 Windows 的（spot.hlsl，v5-68）：
//   overlap_* 同一段堆里叠着放两个缓冲：大的 128K、小的 32 字节后建，用大的地址绑顶点、索引、根常量、根只读缓冲，读到的该是大的内容
//             （影之刃零关卡里九万多条顶点缓冲就是这样找错的）。same 小的和大的同一个起点；middle 小的在大的中间、绑小的后面；freed 小的建完就放掉
//   posw_*    像素着色器里 SV_Position 的 z、w
//   poison_*  位置里有 NaN、无穷时画几个像素
//   root_twice 设好根参数以后再设一遍同一个根签名
//   math_*    计算着色器里 NaN、无穷、除以 0、转半精度
static void spots(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, spot_vs_dxil, sizeof spot_vs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    D3D12_INPUT_ELEMENT_DESC layout = { "TAG", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { spot_vs_dxil, sizeof spot_vs_dxil };
    pso.PS = { spot_ps_dxil, sizeof spot_ps_dxil };
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { &layout, 1 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *draw = NULL, *math = NULL, *cast = NULL, *raster[5] = {}; // raster：1 不管深度裁剪；2、3 再加剔除背面、正面；4 管深度裁剪
    HRESULT hr_draw = root ? device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&draw)) : E_FAIL;
    for (UINT i = 1; i < 5 && root; i++) {
        pso.VS = { spot_behind_dxil, sizeof spot_behind_dxil };
        pso.RasterizerState.DepthClipEnable = i == 4;
        pso.RasterizerState.CullMode = (D3D12_CULL_MODE)(i == 1 || i == 4 ? D3D12_CULL_MODE_NONE : i == 2 ? D3D12_CULL_MODE_BACK : D3D12_CULL_MODE_FRONT);
        device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&raster[i]));
    }
    raster[0] = draw;
    D3D12_COMPUTE_PIPELINE_STATE_DESC cpso = {};
    cpso.pRootSignature = root;
    cpso.CS = { spot_math_dxil, sizeof spot_math_dxil };
    HRESULT hr_math = root ? device->CreateComputePipelineState(&cpso, IID_PPV_ARGS(&math)) : E_FAIL;
    cpso.CS = { spot_cast_dxil, sizeof spot_cast_dxil };
    if (root) device->CreateComputePipelineState(&cpso, IID_PPV_ARGS(&cast));
    line("spot_setup", "root=%08lx draw=%08lx math=%08lx", hr, hr_draw, hr_math);
    if (!draw || !math || !cast || !raster[1] || !raster[2] || !raster[3] || !raster[4]) return;

    const UINT64 block = 65536, big = 2 * block;
    ID3D12Resource *plain = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *zeros = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *result = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    BYTE *mapped = NULL;
    if (!plain || !zeros || !result || !readback || FAILED(zeros->Map(0, NULL, (void **)&mapped))) {
        line("spot_resources", "failed");
        return;
    }
    memset(mapped, 0, 256);
    zeros->Unmap(0, NULL);
    // 一个缓冲里从 at 起：+0x40 属性、+0x80 根只读缓冲、+0x100 根常量缓冲、+0x200 三个索引
    auto fill = [](BYTE *to) {
        const UINT tag = 0x11, seen = 0x33, constant = 0x22, indices[3] = { 9, 10, 11 };
        memcpy(to + 0x40, &tag, 4);
        memcpy(to + 0x80, &seen, 4);
        memcpy(to + 0x100, &constant, 4);
        memcpy(to + 0x200, indices, sizeof indices);
    };
    if (SUCCEEDED(plain->Map(0, NULL, (void **)&mapped))) {
        memset(mapped, 0, 4096);
        fill(mapped);
        plain->Unmap(0, NULL);
    }
    struct Case {
        const char *name;
        int overlap; // 0 不叠；1 同一个起点；2 小的在中间；3 小的建完放掉
        float w[3];
        UINT poison;
        bool twice;
        int raster; // 用哪条管线
    };
    static const Case cases[] = {
        { "overlap_none", 0, { 1, 1, 1 }, 0, false },   { "overlap_same", 1, { 1, 1, 1 }, 0, false },  { "overlap_middle", 2, { 1, 1, 1 }, 0, false },
        { "overlap_freed", 3, { 1, 1, 1 }, 0, false },  { "posw_flat", 0, { 4, 4, 4 }, 0, false },     { "posw_slope", 0, { 1, 2, 4 }, 0, false },
        { "poison_const", 0, { 1, 1, 1 }, 1, false },   { "poison_zero", 0, { 1, 1, 1 }, 2, false },   { "poison_w", 0, { 1, 1, 1 }, 3, false },
        { "poison_inf", 0, { 1, 1, 1 }, 4, false },     { "poison_all", 0, { 1, 1, 1 }, 5, false },    { "root_twice", 0, { 1, 1, 1 }, 0, true },
        // 有的角在摄像机背后（w 是负的）
        { "behind_none", 0, { 1, 1, 1 }, 0, false, 4 },   { "behind_one", 0, { 1, -1, 1 }, 0, false, 4 },   { "behind_other", 0, { 1, 1, -1 }, 0, false, 4 },
        { "behind_two", 0, { 1, -1, -1 }, 0, false, 4 },  { "behind_all", 0, { -1, -1, -1 }, 0, false, 4 }, { "unclipped_none", 0, { 1, 1, 1 }, 0, false, 1 },
        { "unclipped_one", 0, { 1, -1, 1 }, 0, false, 1 }, { "unclipped_two", 0, { 1, -1, -1 }, 0, false, 1 }, { "unclipped_all", 0, { -1, -1, -1 }, 0, false, 1 },
        { "back_one", 0, { 1, -1, 1 }, 0, false, 2 },     { "back_two", 0, { 1, -1, -1 }, 0, false, 2 },    { "front_one", 0, { 1, -1, 1 }, 0, false, 3 },
    };
    for (const Case &c : cases) {
        ID3D12Heap *heap = NULL;
        ID3D12Resource *large = NULL, *small = NULL;
        ID3D12Resource *from = plain;
        UINT64 at = 0;
        if (c.overlap) {
            D3D12_HEAP_DESC heap_desc = {};
            heap_desc.SizeInBytes = big;
            heap_desc.Properties.Type = D3D12_HEAP_TYPE_UPLOAD;
            heap_desc.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
            D3D12_RESOURCE_DESC desc = plain->GetDesc();
            desc.Width = big;
            HRESULT made = device->CreateHeap(&heap_desc, IID_PPV_ARGS(&heap));
            if (SUCCEEDED(made)) made = device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&large));
            desc.Width = 32;
            at = c.overlap == 2 ? block : 0;
            if (SUCCEEDED(made)) made = device->CreatePlacedResource(heap, at, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&small));
            if (FAILED(made) || FAILED(large->Map(0, NULL, (void **)&mapped))) {
                line(c.name, "place=%08lx", made);
                if (small) small->Release();
                if (large) large->Release();
                if (heap) heap->Release();
                continue;
            }
            if (c.overlap == 3) small->Release(), small = NULL;
            memset(mapped, 0, (size_t)big);
            fill(mapped + at);
            large->Unmap(0, NULL);
            from = large;
        }
        ID3D12GraphicsCommandList *list = NULL;
        if (SUCCEEDED(gpu.allocator->Reset()) && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, draw, IID_PPV_ARGS(&list)))) {
            if (small) {
                D3D12_RESOURCE_BARRIER alias = {};
                alias.Type = D3D12_RESOURCE_BARRIER_TYPE_ALIASING;
                alias.Aliasing.pResourceBefore = small;
                alias.Aliasing.pResourceAfter = large;
                list->ResourceBarrier(1, &alias);
            }
            list->CopyBufferRegion(result, 0, zeros, 0, 256);
            barrier(list, result, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f };
            D3D12_RECT scissor = { 0, 0, 4, 4 };
            list->SetPipelineState(raster[c.raster]);
            D3D12_GPU_VIRTUAL_ADDRESS address = from->GetGPUVirtualAddress() + at;
            D3D12_VERTEX_BUFFER_VIEW vertices = { address + 0x40, 4, 0 };
            D3D12_INDEX_BUFFER_VIEW indices = { address + 0x200, 12, DXGI_FORMAT_R32_UINT };
            struct {
                float w[4];
                UINT poison;
                float zero;
                UINT unused[2];
            } k = { { c.w[0], c.w[1], c.w[2], 0 }, c.poison, 0.0f, { 0, 0 } };
            list->SetGraphicsRootSignature(root);
            list->SetGraphicsRoot32BitConstants(0, 8, &k, 0);
            list->SetGraphicsRootConstantBufferView(1, address + 0x100);
            list->SetGraphicsRootShaderResourceView(2, address + 0x80);
            list->SetGraphicsRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
            if (c.twice) list->SetGraphicsRootSignature(root);
            list->RSSetViewports(1, &viewport);
            list->RSSetScissorRects(1, &scissor);
            list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list->IASetVertexBuffers(0, 1, &vertices);
            list->IASetIndexBuffer(&indices);
            list->DrawIndexedInstanced(3, 1, 0, 0, 0);
            barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(readback, 0, result, 0, 256);
            barrier(list, result, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
            HRESULT closed = list->Close();
            DWORD waited = gpu.run(list);
            const UINT *v = NULL;
            if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
                const float *zw = (const float *)(v + 8);
                UINT covered = 0; // 画到了的像素，一位一个，从左上角起
                for (UINT i = 0; i < 16; i++) covered |= (zw[i * 2 + 1] != 0) << i;
                if (c.raster)
                    line(c.name, "close=%08lx wait=%lu pixels=%u covered=%04x", closed, waited, v[4], covered);
                else if (!strncmp(c.name, "posw", 4)) // 像素 (0,0)、(3,0)、(1,2) 的 z、w，保留三位小数（末位各家可以不同）
                    line(c.name, "close=%08lx wait=%lu pixels=%u z=%.3f,%.3f,%.3f w=%.3f,%.3f,%.3f", closed, waited, v[4], zw[0], zw[6], zw[18], zw[1], zw[7], zw[19]);
                else
                    line(c.name, "close=%08lx wait=%lu vertex=%x constant=%x buffer=%x index=%u pixels=%u", closed, waited, v[0], v[1], v[2], v[3], v[4]);
                readback->Unmap(0, NULL);
            } else {
                line(c.name, "close=%08lx wait=%lu map failed", closed, waited);
            }
        } else {
            line(c.name, "list failed");
        }
        if (list) list->Release();
        if (small) small->Release();
        if (large) large->Release();
        if (heap) heap->Release();
    }

    // 计算着色器：八对数，a / b
    static const UINT pairs[8][2] = { { 0, 0 },                   { 0x3f800000, 0 },          { 0xbf800000, 0 },          { 0x7f800000, 0x7f800000 },
                                      { 0x40400000, 0x40000000 }, { 0x7fc00000, 0x3f800000 }, { 0x477ff000, 0x3f800000 }, { 0x3f801fff, 0x3f800000 } };
    ID3D12GraphicsCommandList *list = NULL;
    if (SUCCEEDED(plain->Map(0, NULL, (void **)&mapped))) memcpy(mapped, pairs, sizeof pairs), plain->Unmap(0, NULL);
    if (SUCCEEDED(gpu.allocator->Reset()) && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, math, IID_PPV_ARGS(&list)))) {
        barrier(list, result, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        list->SetComputeRootSignature(root);
        list->SetComputeRootConstantBufferView(1, plain->GetGPUVirtualAddress());
        list->SetComputeRootShaderResourceView(2, plain->GetGPUVirtualAddress());
        list->SetComputeRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, result, 0, 256);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        const UINT *v = NULL;
        static const char *const names[8] = { "zero_zero", "one_zero", "minus_zero", "inf_inf", "three_two", "nan_one", "half_65520", "half_round" };
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < 8; i++) {
                const UINT *r = v + i * 8;
                char name[32], quotient[16], half[8];
                snprintf(name, sizeof name, "math_%s", names[i]);
                // NaN 的位各家不同，只答是 NaN
                if ((r[7] & 0x7fffffff) > 0x7f800000) snprintf(quotient, sizeof quotient, "nan");
                else snprintf(quotient, sizeof quotient, "%08x", r[7]);
                if ((r[6] & 0x7fff) > 0x7c00) snprintf(half, sizeof half, "nan");
                else snprintf(half, sizeof half, "%04x", r[6]);
                line(name, "close=%08lx wait=%lu test=%02x saturate=%08x max=%08x min=%08x udiv=%08x umod=%08x half=%s quotient=%s", closed, waited, r[0], r[1], r[2],
                     r[3], r[4], r[5], half, quotient);
            }
            readback->Unmap(0, NULL);
        }
        list->Release();
    }
    // 真、假当数用：八对数，比的是 x < y（有符号）
    static const UINT compared[8][2] = { { 0, 1 }, { 1, 0 }, { 5, 9 }, { 9, 5 }, { 0x80000000, 0 }, { 0xffffffff, 0 }, { 0x7ffff, 0x80000 }, { 0x80000, 0x80000 } };
    if (SUCCEEDED(plain->Map(0, NULL, (void **)&mapped))) memcpy(mapped, compared, sizeof compared), plain->Unmap(0, NULL);
    list = NULL;
    if (SUCCEEDED(gpu.allocator->Reset()) && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, cast, IID_PPV_ARGS(&list)))) {
        barrier(list, result, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        list->SetComputeRootSignature(root);
        list->SetComputeRootConstantBufferView(1, plain->GetGPUVirtualAddress());
        list->SetComputeRootShaderResourceView(2, plain->GetGPUVirtualAddress());
        list->SetComputeRootUnorderedAccessView(3, result->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, result, 0, 256);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        const UINT *v = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < 8; i++) {
                const UINT *r = v + i * 8;
                char name[32];
                snprintf(name, sizeof name, "cast_%u", i);
                line(name, "close=%08lx wait=%lu flip=%08x mask=%08x float=%08x,%08x wide=%08x%08x odd=%u bit=%08x", closed, waited, r[0], r[1], r[2], r[3], r[5], r[4], r[6], r[7]);
            }
            readback->Unmap(0, NULL);
        }
        list->Release();
    }
    readback->Release();
    result->Release();
    zeros->Release();
    plain->Release();
    math->Release();
    cast->Release();
    for (ID3D12PipelineState *one : raster) one->Release();
    root->Release();
}

// 顶点缓冲视图落在缓冲的边上（v5-66：影之刃零关卡里九万多次设顶点缓冲，起点在一个 32 字节缓冲末尾往后 0x20～0x2c，步长 0）。
// 三角形的着色器（triangle.hlsl）：位置从第 0 槽、颜色从第 1 槽（步长 0，每个顶点读同一个颜色），盖满 4x4 的目标，读 (2,2) 那个像素。
// 每种一个命令列表：先把第 1 槽设成白色的缓冲，再设成要考的那个，看画出来的是哪个颜色（我们以前设不上就留着上一个，会答白色）。
//   base 起点 0 长 16；past_end 起点在缓冲末尾（32）长 16；tail 起点 16 长 32（视图跨出缓冲末尾，元素本身在里面）；
//   short 起点 0 长 8（视图比一个元素短）；null 第 1 槽解开（views 给 NULL）；zero 地址 0 长 16。
static void vertex_edges(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3DBlob *blob = NULL, *errors = NULL;
    D3D12_ROOT_SIGNATURE_DESC root_desc = {};
    root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || FAILED(D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors)) ||
        FAILED(device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root)))) {
        line("vbedge_setup", "failed");
        return;
    }
    blob->Release();
    D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 1, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
    pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.InputLayout = { layout, 2 };
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    if (FAILED(hr)) {
        line("vbedge_pipeline", "hr=%08lx", hr);
        root->Release();
        return;
    }
    // 位置：一个盖满整个视口的大三角形；颜色缓冲 A：两个颜色共 32 字节；白色缓冲 B
    const float positions[3][3] = { { -1.0f, -1.0f, 0.0f }, { -1.0f, 3.0f, 0.0f }, { 3.0f, -1.0f, 0.0f } };
    const float colours[2][4] = { { 0.2f, 0.4f, 0.6f, 0.8f }, { 0.6f, 0.2f, 1.0f, 0.4f } };
    const float white[4] = { 1.0f, 1.0f, 1.0f, 1.0f };
    ID3D12Resource *at = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof positions, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *a = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof colours, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *b = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, sizeof white, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *target = make_texture(device, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *rtv_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtv_heap));
    void *mapped = NULL;
    bool ok = at && a && b && target && readback && rtv_heap;
    if (ok && SUCCEEDED(at->Map(0, NULL, &mapped))) memcpy(mapped, positions, sizeof positions), at->Unmap(0, NULL);
    else ok = false;
    if (ok && SUCCEEDED(a->Map(0, NULL, &mapped))) memcpy(mapped, colours, sizeof colours), a->Unmap(0, NULL);
    else ok = false;
    if (ok && SUCCEEDED(b->Map(0, NULL, &mapped))) memcpy(mapped, white, sizeof white), b->Unmap(0, NULL);
    else ok = false;
    if (!ok) {
        line("vbedge_resources", "failed");
    } else {
        D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtv_heap->GetCPUDescriptorHandleForHeapStart();
        device->CreateRenderTargetView(target, NULL, rtv);
        D3D12_GPU_VIRTUAL_ADDRESS base = a->GetGPUVirtualAddress();
        struct Case {
            const char *name;
            D3D12_GPU_VIRTUAL_ADDRESS address;
            UINT size;
            bool unbind;
        } cases[] = {
            { "base", base, 16, false }, { "past_end", base + 32, 16, false }, { "tail", base + 16, 32, false },
            { "short", base, 8, false }, { "null", 0, 0, true }, { "zero", 0, 16, false },
        };
        for (const Case &c : cases) {
            char name[32];
            snprintf(name, sizeof name, "vbedge_%s", c.name);
            ID3D12GraphicsCommandList *list = NULL;
            if (FAILED(gpu.allocator->Reset()) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
                line(name, "list failed");
                continue;
            }
            const float black[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
            D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 4.0f, 4.0f, 0.0f, 1.0f };
            D3D12_RECT scissor = { 0, 0, 4, 4 };
            list->SetGraphicsRootSignature(root);
            list->RSSetViewports(1, &viewport);
            list->RSSetScissorRects(1, &scissor);
            list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
            list->ClearRenderTargetView(rtv, black, 0, NULL);
            list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            D3D12_VERTEX_BUFFER_VIEW views[2] = { { at->GetGPUVirtualAddress(), sizeof positions, 12 }, { b->GetGPUVirtualAddress(), sizeof white, 0 } };
            list->IASetVertexBuffers(0, 2, views);
            if (c.unbind) list->IASetVertexBuffers(1, 1, NULL);
            else {
                D3D12_VERTEX_BUFFER_VIEW view = { c.address, c.size, 0 };
                list->IASetVertexBuffers(1, 1, &view);
            }
            list->DrawInstanced(3, 1, 0, 0);
            barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = target;
            from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            to.pResource = readback;
            to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            to.PlacedFootprint.Footprint = { DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 1, 256 };
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
            barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
            HRESULT closed = list->Close();
            DWORD waited = gpu.run(list);
            const BYTE *pixels = NULL;
            if (SUCCEEDED(readback->Map(0, NULL, (void **)&pixels)) && pixels) {
                const BYTE *p = pixels + 2 * 256 + 2 * 4;
                line(name, "close=%08lx wait=%lu pixel=%02x%02x%02x%02x removed=%08lx", closed, waited, p[0], p[1], p[2], p[3],
                     device->GetDeviceRemovedReason());
                readback->Unmap(0, NULL);
            } else {
                line(name, "close=%08lx wait=%lu map failed", closed, waited);
            }
            list->Release();
        }
    }
    if (rtv_heap) rtv_heap->Release();
    if (readback) readback->Release();
    if (target) target->Release();
    if (b) b->Release();
    if (a) a->Release();
    if (at) at->Release();
    pipeline->Release();
    root->Release();
}


// 前后两次计算的先后（order.hlsl，v5-69）：每次都转很多圈才写，下一次读的正是它写的；该放的屏障都放了，答案只有一个。
//   order_uav         同一块缓冲算 24 回，每回之间一道可读写屏障
//   order_transition  两块缓冲来回倒，写完转成只读再读
//   order_split       同上，屏障分两半放，中间夹一次不相干的计算
//   order_typed       按类型缓冲写、按原始缓冲读，交替
//   order_texel       同一张纹理算 24 回
//   order_clear       慢慢写完纹理，清，再算一回：清以前的不许盖过来，清以后的不许先读
//   order_indirect    间接参数是刚算出来的；order_indirect_count 条数也是。数每一轮跑了几组
//   order_indirect_alone、order_indirect_pair  算参数的和照着算的只有参数这一样相连，照着算的不用组号；pair 是三份交错着来
//   order_free        32 次各写各的，不放屏障（文档说先后无所谓的可以不放），最后都要写到
static void order_tests(ID3D12Device *device)
{
    static const D3D12_SHADER_BYTECODE codes[] = { { order_step_dxil, sizeof order_step_dxil },   { order_copy_dxil, sizeof order_copy_dxil },
                                                   { order_typed_dxil, sizeof order_typed_dxil }, { order_texel_dxil, sizeof order_texel_dxil },
                                                   { order_args_dxil, sizeof order_args_dxil },   { order_mark_dxil, sizeof order_mark_dxil },
                                                   { order_free_dxil, sizeof order_free_dxil },
                                                   { order_tally_dxil, sizeof order_tally_dxil } };
    enum { STEP, COPY, TYPED, TEXEL, ARGS, MARK, FREE, TALLY, KINDS };
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipelines[KINDS] = {};
    ID3D12CommandSignature *signature = NULL;
    HRESULT hr = device->CreateRootSignature(0, order_step_dxil, sizeof order_step_dxil, IID_PPV_ARGS(&root)), made = S_OK;
    for (UINT i = 0; SUCCEEDED(hr) && i < KINDS; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = codes[i];
        HRESULT one = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipelines[i]));
        if (FAILED(one)) made = one;
    }
    D3D12_INDIRECT_ARGUMENT_DESC argument = {};
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH;
    D3D12_COMMAND_SIGNATURE_DESC sig = { 12, 1, &argument, 0 };
    HRESULT hr_sig = device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&signature));
    line("order_setup", "root=%08lx pipelines=%08lx signature=%08lx", hr, made, hr_sig);
    if (FAILED(hr) || FAILED(made) || FAILED(hr_sig)) return;
    static const char *const names[] = { "order_uav", "order_transition", "order_split", "order_typed", "order_texel", "order_clear", "order_indirect", "order_indirect_count", "order_free",
                                         "order_indirect_alone", "order_indirect_pair" };
    const UINT bytes = 16384;
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS, READ = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, ARGUMENT = D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT;
    static UINT start[4096];
    for (UINT i = 0; i < 4096; i++) start[i] = i < 64 ? i * 0x01030507u + 11 : 0;
    for (UINT kind = 0; kind < ARRAYSIZE(names); kind++) {
        const char *name = names[kind];
        Submit gpu;
        ClearHeaps heaps;
        ID3D12Resource *fill = NULL, *readback = NULL, *data = NULL, *other = NULL, *lone[9] = {}, *image = NULL;
        ID3D12GraphicsCommandList *list = NULL;
        D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 8, 8, 1, 1);
        shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 2) || !(fill = upload_bytes(device, start, sizeof start)) ||
            !(readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            !(data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            !(other = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            !(image = make_resource(device, shape, WRITE)) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "setup failed");
            continue;
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        view.Buffer.NumElements = bytes / 4;
        heaps.view(device, 0, data, view);
        D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {};
        flat.Format = DXGI_FORMAT_R32_UINT;
        flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, 1, image, flat);
        bool more = true; // 后两题才用的
        for (UINT i = 0; i < ARRAYSIZE(lone) && kind >= 9; i++)
            more = more && (lone[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        if (!more) {
            line(name, "setup failed");
            continue;
        }
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->CopyBufferRegion(data, 0, fill, 0, bytes);
        list->CopyBufferRegion(other, 0, fill, 1024, bytes - 1024); // 全 0
        barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
        barrier(list, other, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
        for (ID3D12Resource *one : lone)
            if (one) {
                list->CopyBufferRegion(one, 0, fill, 1024, bytes - 1024);
                barrier(list, one, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
            }
        list->SetComputeRootSignature(root);
        list->SetComputeRootDescriptorTable(4, heaps.gpu(0));
        ID3D12Resource *from = data, *to = other, *last = data;
        auto run = [&](UINT what, UINT turns, UINT at) {
            UINT k[4] = { turns, at, what * 7 + 1, 0 };
            list->SetPipelineState(pipelines[what]);
            list->SetComputeRoot32BitConstants(0, 4, k, 0);
            list->SetComputeRootUnorderedAccessView(1, data->GetGPUVirtualAddress());
            list->SetComputeRootUnorderedAccessView(2, to->GetGPUVirtualAddress());
            list->SetComputeRootShaderResourceView(3, from->GetGPUVirtualAddress());
        };
        auto wait_writes = [&](ID3D12Resource *resource) {
            D3D12_RESOURCE_BARRIER b = {};
            b.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
            b.UAV.pResource = resource;
            list->ResourceBarrier(1, &b);
        };
        const UINT LONG_TURNS = 30000, SHORT_TURNS = 3; // 慢的写、快的读挨着，没等到就一定读到旧的
        switch (kind) {
        case 0:
            for (UINT i = 0; i < 24; i++) {
                run(STEP, i % 2 ? SHORT_TURNS : LONG_TURNS, 0);
                list->Dispatch(1, 1, 1);
                wait_writes(data);
            }
            break;
        case 1:
        case 2:
            for (UINT i = 0; i < 24; i++) {
                D3D12_RESOURCE_BARRIER b = {};
                b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
                b.Transition = { from, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, WRITE, READ };
                if (kind == 2) {
                    b.Flags = D3D12_RESOURCE_BARRIER_FLAG_BEGIN_ONLY;
                    list->ResourceBarrier(1, &b);
                    run(TEXEL, SHORT_TURNS, 0);
                    list->Dispatch(1, 1, 1);
                    b.Flags = D3D12_RESOURCE_BARRIER_FLAG_END_ONLY;
                }
                list->ResourceBarrier(1, &b);
                run(COPY, i % 2 ? SHORT_TURNS : LONG_TURNS, 0);
                // 目标是 u1、来源是 t0；u0 总指着 data，这里不读不写它
                list->Dispatch(1, 1, 1);
                barrier(list, from, READ, WRITE);
                last = to;
                ID3D12Resource *swap = from;
                from = to;
                to = swap;
            }
            break;
        case 3:
            for (UINT i = 0; i < 24; i++) {
                run(i % 2 ? STEP : TYPED, i % 2 ? SHORT_TURNS : LONG_TURNS, 0);
                list->Dispatch(1, 1, 1);
                wait_writes(i % 2 ? data : NULL);
            }
            break;
        case 4:
        case 5: {
            const UINT zero[4] = { 5, 0, 0, 0 };
            list->ClearUnorderedAccessViewUint(heaps.gpu(1), heaps.cpu(1), image, zero, 0, NULL);
            wait_writes(image);
            for (UINT i = 0; i < 24; i++) {
                run(TEXEL, i % 2 ? SHORT_TURNS : LONG_TURNS, 0);
                list->Dispatch(1, 1, 1);
                wait_writes(image);
                if (kind == 5 && i % 6 == 4) {
                    const UINT again[4] = { 77 + i, 0, 0, 0 };
                    list->ClearUnorderedAccessViewUint(heaps.gpu(1), heaps.cpu(1), image, again, 0, NULL);
                    wait_writes(image);
                }
            }
            break;
        }
        case 6:
        case 7:
            for (UINT i = 0; i < 24; i++) {
                run(ARGS, LONG_TURNS, 0);
                list->Dispatch(1, 1, 1);
                wait_writes(data);
                barrier(list, other, WRITE, ARGUMENT);
                run(MARK, 0, 1024 + i * 32);
                list->ExecuteIndirect(signature, kind == 7 ? 2 : 1, other, 0, kind == 7 ? other : NULL, kind == 7 ? 24 : 0);
                wait_writes(data);
                barrier(list, other, ARGUMENT, WRITE);
            }
            break;
        case 8:
            for (UINT i = 0; i < 32; i++) {
                run(FREE, i % 3 ? SHORT_TURNS * 100 : LONG_TURNS, 1024 + i * 256);
                list->Dispatch(1, 1, 1);
            }
            break;
        case 9: // 三轮，每轮慢慢算出参数，再照着算。一轮用三块自己的缓冲：转圈的数、参数、数到几。算的和照着算的只有参数这一样相连
            // （v5-70：并排的编码器读间接参数不等前一个编码器，影之刃零的间接光全黑。两边碰了同一块别的内存，Metal 就排得出先后，考不到；
            // 照着算的着色器用了组号、simd 内的序号也会等，所以用只认线程号的 cs_tally）
            for (UINT i = 0; i < 3; i++) {
                run(ARGS, LONG_TURNS + i, 0);
                list->SetComputeRootUnorderedAccessView(1, lone[i * 3]->GetGPUVirtualAddress());
                list->SetComputeRootUnorderedAccessView(2, lone[i * 3 + 1]->GetGPUVirtualAddress());
                list->Dispatch(1, 1, 1);
                barrier(list, lone[i * 3 + 1], WRITE, ARGUMENT);
                run(TALLY, 0, 1024);
                list->SetComputeRootUnorderedAccessView(1, lone[i * 3 + 2]->GetGPUVirtualAddress());
                list->ExecuteIndirect(signature, 1, lone[i * 3 + 1], 0, NULL, 0);
            }
            break;
        default: // 三份交错着来：三份参数都算完，屏障一道一道放，放一道照一份
            for (UINT i = 0; i < 3; i++) {
                run(ARGS, LONG_TURNS + i, 0);
                list->SetComputeRootUnorderedAccessView(1, lone[i * 3]->GetGPUVirtualAddress());
                list->SetComputeRootUnorderedAccessView(2, lone[i * 3 + 1]->GetGPUVirtualAddress());
                list->Dispatch(1, 1, 1);
            }
            for (UINT i = 0; i < 3; i++) {
                barrier(list, lone[i * 3 + 1], WRITE, ARGUMENT);
                run(TALLY, 0, 1024);
                list->SetComputeRootUnorderedAccessView(1, lone[i * 3 + 2]->GetGPUVirtualAddress());
                list->ExecuteIndirect(signature, 1, lone[i * 3 + 1], 0, NULL, 0);
            }
            break;
        }
        Staged pixels;
        if (kind == 4 || kind == 5) {
            barrier(list, image, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
            stage_readback(device, list, image, 0, 1, pixels);
        }
        barrier(list, last, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, last, 0, bytes);
        for (UINT i = 0; i < 3 && kind >= 9; i++) { // 每轮 4 KB：参数那一格也读回来，好看出是参数没算对还是没等到
            barrier(list, lone[i * 3 + 2], WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
            barrier(list, lone[i * 3 + 1], ARGUMENT, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(readback, i * 4096, lone[i * 3 + 2], 1024, 2048);
            list->CopyBufferRegion(readback, i * 4096 + 2048, lone[i * 3 + 1], 0, 2048);
        }
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        UINT hash = 2166136261u, first = 0;
        const BYTE *v = NULL;
        ID3D12Resource *back = kind == 4 || kind == 5 ? pixels.buffer : readback;
        if (back && SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < (kind == 4 || kind == 5 ? 64 : bytes / 4); i++) {
                UINT one;
                memcpy(&one, kind == 4 || kind == 5 ? v + pixels.layouts[0].Offset + i / 8 * pixels.layouts[0].Footprint.RowPitch + i % 8 * 4 : v + i * 4, 4);
                if (!i) first = one;
                hash = (hash ^ one) * 16777619u;
            }
            back->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu first=%08x all=%08x removed=%08lx", closed, waited, first, hash, device->GetDeviceRemovedReason());
        list->Release();
        image->Release();
        for (ID3D12Resource *one : lone)
            if (one) one->Release();
        other->Release();
        data->Release();
        readback->Release();
        fill->Release();
    }
    signature->Release();
    for (ID3D12PipelineState *one : pipelines)
        if (one) one->Release();
    root->Release();
}

// 一次交很多条长短差很多的列表（v5-70）：后面的列表算的是前面的列表刚算出来的，中间夹着空的、只有屏障的。答案只有一个。
//   order_crowd        一次 ExecuteCommandLists 交 48 条
//   order_crowd_apart  一条一条分开交
//   order_crowd_empty  只交空的列表接着就推围栏：围栏到了，前面的活一定做完了（读回来的是新的）
static void order_crowd(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *step = NULL;
    HRESULT made = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, order_step_dxil, sizeof order_step_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    if (SUCCEEDED(made)) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = { order_step_dxil, sizeof order_step_dxil };
        made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&step));
    }
    static UINT start[64];
    for (UINT i = 0; i < 64; i++) start[i] = i * 0x01030507u + 11;
    static const char *const names[] = { "order_crowd", "order_crowd_apart", "order_crowd_empty" };
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    for (UINT kind = 0; SUCCEEDED(made) && kind < ARRAYSIZE(names); kind++) {
        enum { LISTS = 48 };
        ID3D12GraphicsCommandList *lists[LISTS] = {};
        ID3D12Resource *fill = upload_bytes(device, start, sizeof start);
        ID3D12Resource *data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, sizeof start, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
        ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, sizeof start, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        HRESULT closed = fill && data && readback ? S_OK : E_FAIL;
        for (UINT i = 0; SUCCEEDED(closed) && i < LISTS; i++) {
            closed = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&lists[i]));
            if (FAILED(closed)) break;
            ID3D12GraphicsCommandList *list = lists[i];
            if (!i) {
                list->CopyBufferRegion(data, 0, fill, 0, sizeof start);
                barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
            } else if (i == LISTS - 1) { // 单独交：缓冲交完一批就回到 COMMON，头一次用到时自己变成要的状态，不用屏障
                list->CopyBufferRegion(readback, 0, data, 0, sizeof start);
            } else if (i % 5 != 3) { // 每五条里一条全空
                D3D12_RESOURCE_BARRIER between = {};
                between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
                list->ResourceBarrier(1, &between);
                list->SetComputeRootSignature(root);
                list->SetPipelineState(step);
                list->SetComputeRootUnorderedAccessView(1, data->GetGPUVirtualAddress());
                list->SetComputeRootUnorderedAccessView(2, data->GetGPUVirtualAddress());
                list->SetComputeRootShaderResourceView(3, fill->GetGPUVirtualAddress());
                UINT times = i % 5 == 4 ? 0 : i % 7 == 1 ? 300 : i % 3 + 1; // 有的只设状态不算，有的很长
                for (UINT n = 0; n < times; n++) {
                    UINT k[4] = { n % 9 ? 2u : 40u, 0, i * 1000 + n, 0 };
                    list->SetComputeRoot32BitConstants(0, 4, k, 0);
                    list->Dispatch(1, 1, 1);
                    list->ResourceBarrier(1, &between);
                }
            }
            closed = list->Close();
        }
        ID3D12GraphicsCommandList *nothing[4] = {}; // 空的（同一条列表没做完以前不能再交，所以另建）
        for (UINT i = 0; SUCCEEDED(closed) && i < 4; i++) {
            closed = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&nothing[i]));
            if (SUCCEEDED(closed) && i) { // 头一条什么都没有，后几条只设状态、放屏障，一样没有要 GPU 做的
                D3D12_RESOURCE_BARRIER between = {};
                between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
                nothing[i]->ResourceBarrier(1, &between);
                nothing[i]->SetComputeRootSignature(root);
                nothing[i]->SetPipelineState(step);
            }
            if (SUCCEEDED(closed)) closed = nothing[i]->Close();
        }
        DWORD waited = WAIT_FAILED;
        if (SUCCEEDED(closed)) {
            ID3D12CommandList *all[LISTS];
            for (UINT i = 0; i < LISTS; i++) all[i] = lists[i];
            if (kind == 0) gpu.queue->ExecuteCommandLists(LISTS - 1, all);
            else
                for (UINT i = 0; i < LISTS - 1; i++) gpu.queue->ExecuteCommandLists(1, all + i);
            if (kind == 2) {
                gpu.queue->ExecuteCommandLists(1, all + LISTS - 1);
                ID3D12CommandList *three[] = { nothing[0], nothing[1], nothing[2] };
                gpu.queue->ExecuteCommandLists(3, three);
                waited = gpu.run(nothing[3]);
            } else waited = gpu.run(lists[LISTS - 1]);
        }
        const UINT *v = NULL;
        UINT hash = 2166136261u, first = 0;
        if (waited == WAIT_OBJECT_0 && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            first = v[0];
            for (UINT i = 0; i < 64; i++) hash = (hash ^ v[i]) * 16777619u;
            readback->Unmap(0, NULL);
        }
        line(names[kind], "close=%08lx wait=%lu first=%08x all=%08x removed=%08lx", closed, waited, first, hash, device->GetDeviceRemovedReason());
        for (ID3D12GraphicsCommandList *one : lists)
            if (one) one->Release();
        for (ID3D12GraphicsCommandList *one : nothing)
            if (one) one->Release();
        if (readback) readback->Release();
        if (data) data->Release();
        if (fill) fill->Release();
    }
    if (FAILED(made)) line("order_crowd_setup", "hr=%08lx", made);
    if (step) step->Release();
    if (root) root->Release();
}

// 一个固定的伪随机数：真 Windows 和我们走同一串
static UINT keep_next(UINT &seed)
{
    seed ^= seed << 13, seed ^= seed >> 17, seed ^= seed << 5;
    return seed;
}
// 一条列表里每次只改一两样，别的都不重设（v5-70）：没改的留着上一次的，改了的用新的。
//   keep_compute_<几>：400 次计算，随机改根常量（整段、只改一个）、三个根描述符、描述符表（类型缓冲从不凑整的地方起）、管线、根签名（同一个、
//                      样子相同的另一个）、描述符堆，中间夹着拷贝
//   keep_draw_<几>：256 格各画一格，随机改根常量、两个常量缓冲、描述符表、顶点缓冲、管线、根签名，中间夹着换渲染目标和拷贝；
//                   后两遍的管线还有剔哪一面、哪边算正面、深度怎么比的差别，有的画不出来
static void keep_compute(ID3D12Device *device, UINT round)
{
    char name[32];
    snprintf(name, sizeof name, "keep_compute_%u", round);
    static const D3D12_SHADER_BYTECODE codes[] = { { order_step_dxil, sizeof order_step_dxil }, { order_copy_dxil, sizeof order_copy_dxil },
                                                   { order_typed_dxil, sizeof order_typed_dxil }, { order_texel_dxil, sizeof order_texel_dxil } };
    enum { KINDS = 4, BUFFERS = 3, IMAGES = 2, TABLES = 6, BYTES = 4096 };
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *roots[2] = {};
    ID3D12PipelineState *pipelines[KINDS] = {};
    ID3D12Resource *buffers[BUFFERS] = {}, *images[IMAGES] = {}, *fill = NULL, *readback = NULL, *scrap = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    static UINT start[BUFFERS * BYTES / 4];
    for (UINT i = 0; i < ARRAYSIZE(start); i++) start[i] = i * 0x9e3779b1u + 5;
    bool ok = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, TABLES * 2) && (fill = upload_bytes(device, start, sizeof start)) &&
              (readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, sizeof start, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)) &&
              (scrap = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    for (UINT i = 0; ok && i < 2; i++) ok = SUCCEEDED(device->CreateRootSignature(0, order_step_dxil, sizeof order_step_dxil, IID_PPV_ARGS(&roots[i])));
    for (UINT i = 0; ok && i < KINDS; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = roots[0];
        pso.CS = codes[i];
        ok = SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipelines[i])));
    }
    for (UINT i = 0; ok && i < BUFFERS; i++)
        ok = (buffers[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)) != NULL;
    D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 8, 8, 1, 1);
    shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    for (UINT i = 0; ok && i < IMAGES; i++) ok = (images[i] = make_resource(device, shape, WRITE)) != NULL;
    ok = ok && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)));
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    for (UINT i = 0; i < TABLES; i++) { // 每张表两格：类型缓冲（从不凑整的元素起）、纹理
        static const UINT from[TABLES] = { 0, 5, 131, 64, 7, 258 };
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        view.Buffer.FirstElement = from[i];
        view.Buffer.NumElements = 640;
        heaps.view(device, i * 2, buffers[i % BUFFERS], view);
        D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {};
        flat.Format = DXGI_FORMAT_R32_UINT;
        flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, i * 2 + 1, images[i / 3], flat);
    }
    D3D12_RESOURCE_BARRIER between = {};
    between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    for (UINT i = 0; i < BUFFERS; i++) {
        list->CopyBufferRegion(buffers[i], 0, fill, i * BYTES, BYTES);
        barrier(list, buffers[i], D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    for (UINT i = 0; i < IMAGES; i++) {
        const UINT zero[4] = { 9 + i, 0, 0, 0 };
        list->ClearUnorderedAccessViewUint(heaps.gpu(i * 6 + 1), heaps.cpu(i * 6 + 1), images[i], zero, 0, NULL);
    }
    list->ResourceBarrier(1, &between);
    UINT seed = 0x1234567u * (round + 1);
    auto place = [&](UINT count) { // 哪一块缓冲、从哪起；分两句写：加号两边谁先算没有规定
        D3D12_GPU_VIRTUAL_ADDRESS at = buffers[keep_next(seed) % count]->GetGPUVirtualAddress();
        return at + keep_next(seed) % 8 * 256;
    };
    auto all = [&](UINT which) { // 换了根签名：全部重设
        UINT k[4] = { 1 + keep_next(seed) % 3, (keep_next(seed) % 40) * 4, keep_next(seed), 0 };
        list->SetComputeRootSignature(roots[which]);
        list->SetComputeRoot32BitConstants(0, 4, k, 0);
        list->SetComputeRootUnorderedAccessView(1, place(2));
        list->SetComputeRootUnorderedAccessView(2, place(2));
        list->SetComputeRootShaderResourceView(3, fill->GetGPUVirtualAddress() + keep_next(seed) % 8 * 256);
        list->SetComputeRootDescriptorTable(4, heaps.gpu(keep_next(seed) % TABLES * 2));
    };
    all(0);
    list->SetPipelineState(pipelines[0]);
    UINT current = 0;
    for (UINT n = 0; n < 400; n++) {
        for (UINT changes = keep_next(seed) % 3; changes; changes--)
            switch (keep_next(seed) % 12) {
            case 0: list->SetComputeRoot32BitConstant(0, keep_next(seed), 2); break;
            case 1: list->SetComputeRoot32BitConstant(0, (keep_next(seed) % 40) * 4, 1); break;
            case 2: {
                UINT k[2] = { 1 + keep_next(seed) % 3, (keep_next(seed) % 40) * 4 };
                list->SetComputeRoot32BitConstants(0, 2, k, 0);
                break;
            }
            case 3: list->SetComputeRootUnorderedAccessView(1, place(BUFFERS)); break;
            case 4: list->SetComputeRootUnorderedAccessView(2, place(BUFFERS)); break;
            case 5: list->SetComputeRootShaderResourceView(3, fill->GetGPUVirtualAddress() + keep_next(seed) % 8 * 256); break;
            case 6: list->SetComputeRootDescriptorTable(4, heaps.gpu(keep_next(seed) % TABLES * 2)); break;
            case 7:
            case 8: list->SetPipelineState(pipelines[keep_next(seed) % KINDS]); break;
            case 9: list->SetComputeRootSignature(roots[current]); break; // 同一个：都还在
            case 10:
                if (keep_next(seed) % 4 == 0) all(current ^= 1); // 样子一样的另一个：全都得重设
                break;
            case 11:
                if (keep_next(seed) % 2) list->CopyBufferRegion(scrap, 0, fill, 0, 256); // 计算过程断开再接上
                else list->SetDescriptorHeaps(1, &heaps.shown);
                break;
            }
        list->Dispatch(1, 1, 1);
        list->ResourceBarrier(1, &between);
    }
    for (UINT i = 0; i < BUFFERS; i++) {
        barrier(list, buffers[i], WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, i * BYTES, buffers[i], 0, BYTES);
    }
    Staged pixels[IMAGES];
    for (UINT i = 0; i < IMAGES; i++) {
        barrier(list, images[i], WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, images[i], 0, 1, pixels[i]);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    UINT hash[BUFFERS + IMAGES] = {};
    const UINT *v = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        for (UINT b = 0; b < BUFFERS; b++) {
            hash[b] = 2166136261u;
            for (UINT i = 0; i < BYTES / 4; i++) hash[b] = (hash[b] ^ v[b * BYTES / 4 + i]) * 16777619u;
        }
        readback->Unmap(0, NULL);
    }
    for (UINT b = 0; b < IMAGES; b++) {
        const BYTE *p = NULL;
        if (!pixels[b].buffer || FAILED(pixels[b].buffer->Map(0, NULL, (void **)&p)) || !p) continue;
        UINT &h = hash[BUFFERS + b] = 2166136261u;
        for (UINT i = 0; i < 64; i++) {
            UINT one;
            memcpy(&one, p + pixels[b].layouts[0].Offset + i / 8 * pixels[b].layouts[0].Footprint.RowPitch + i % 8 * 4, 4);
            h = (h ^ one) * 16777619u;
        }
        pixels[b].buffer->Unmap(0, NULL);
    }
    line(name, "close=%08lx wait=%lu buffers=%08x,%08x,%08x images=%08x,%08x removed=%08lx", closed, waited, hash[0], hash[1], hash[2], hash[3], hash[4], device->GetDeviceRemovedReason());
    list->Release();
    for (ID3D12Resource *one : images) one->Release();
    for (ID3D12Resource *one : buffers) one->Release();
    for (ID3D12PipelineState *one : pipelines) one->Release();
    for (ID3D12RootSignature *one : roots) one->Release();
    scrap->Release();
    readback->Release();
    fill->Release();
}
static void keep_draw(ID3D12Device *device, UINT round)
{
    char name[32];
    snprintf(name, sizeof name, "keep_draw_%u", round);
    enum { SETS = 8, TABLES = 5, STATES = 6 };
    static const struct { D3D12_CULL_MODE cull; BOOL counter; D3D12_COMPARISON_FUNC depth; } states[STATES] = { // 相邻的只差一样；深度清成 0.5，画在 0
        { D3D12_CULL_MODE_NONE, FALSE, D3D12_COMPARISON_FUNC_ALWAYS }, { D3D12_CULL_MODE_FRONT, FALSE, D3D12_COMPARISON_FUNC_ALWAYS },
        { D3D12_CULL_MODE_FRONT, TRUE, D3D12_COMPARISON_FUNC_ALWAYS }, { D3D12_CULL_MODE_BACK, TRUE, D3D12_COMPARISON_FUNC_ALWAYS },
        { D3D12_CULL_MODE_NONE, FALSE, D3D12_COMPARISON_FUNC_LESS },   { D3D12_CULL_MODE_NONE, FALSE, D3D12_COMPARISON_FUNC_GREATER },
    };
    const bool deep = round >= 4;
    const UINT kinds = deep ? 4 * STATES : 4;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *roots[2] = {};
    ID3D12PipelineState *pipelines[4 * STATES] = {};
    ID3D12GraphicsCommandList *list = NULL;
    static BYTE start[SETS * 256];
    for (UINT i = 0; i < sizeof start; i++) start[i] = (BYTE)(i % 4 ? 0 : i * 37 / 4 + i / 256 * 11 + 3); // 每个 32 位数都不到 256
    static UINT counts[256];
    for (UINT i = 0; i < 256; i++) counts[i] = (i * 7919 + 13) & 0xffff;
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start), *numbers = upload_bytes(device, counts, sizeof counts), *pictures[2] = {}, *targets[2] = {}, *scrap = NULL, *depth = NULL;
    ID3D12DescriptorHeap *rtvs = NULL, *dsvs = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 2;
    bool ok = fill && numbers && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, TABLES * 2 + 2) &&
              SUCCEEDED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtvs))) &&
              (scrap = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    for (UINT i = 0; ok && i < 2; i++) ok = SUCCEEDED(device->CreateRootSignature(0, keep_vs_keep_dxil, sizeof keep_vs_keep_dxil, IID_PPV_ARGS(&roots[i])));
    const D3D12_INPUT_ELEMENT_DESC element = { "A", 0, DXGI_FORMAT_R32G32B32A32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 };
    for (UINT i = 0; ok && i < kinds; i++) {
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = roots[0];
        pso.VS = i & 1 ? D3D12_SHADER_BYTECODE{ keep_vs_carry_dxil, sizeof keep_vs_carry_dxil } : D3D12_SHADER_BYTECODE{ keep_vs_keep_dxil, sizeof keep_vs_keep_dxil };
        pso.PS = i & 2 ? D3D12_SHADER_BYTECODE{ keep_ps_carry_dxil, sizeof keep_ps_carry_dxil } : D3D12_SHADER_BYTECODE{ keep_ps_keep_dxil, sizeof keep_ps_keep_dxil };
        if (i & 1) pso.InputLayout = { &element, 1 };
        for (auto &target : pso.BlendState.RenderTarget) target.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.SampleMask = UINT_MAX;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        if (deep) {
            pso.RasterizerState.CullMode = states[i / 4].cull;
            pso.RasterizerState.FrontCounterClockwise = states[i / 4].counter;
            pso.DepthStencilState.DepthEnable = TRUE;
            pso.DepthStencilState.DepthFunc = states[i / 4].depth;
            pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
        }
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.NumRenderTargets = 1;
        pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        pso.SampleDesc.Count = 1;
        ok = SUCCEEDED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipelines[i])));
    }
    D3D12_RESOURCE_DESC small = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_UINT, 4, 1, 1, 1);
    small.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    D3D12_RESOURCE_DESC big = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1);
    big.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    for (UINT i = 0; ok && i < 2; i++)
        ok = (pictures[i] = make_resource(device, small, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) && (targets[i] = make_resource(device, big, D3D12_RESOURCE_STATE_RENDER_TARGET));
    D3D12_CPU_DESCRIPTOR_HANDLE dsv = {};
    if (ok && deep) {
        D3D12_RESOURCE_DESC far_away = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_D32_FLOAT, 64, 64, 1, 1);
        far_away.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
        heap_desc.NumDescriptors = 1;
        ok = (depth = make_resource(device, far_away, D3D12_RESOURCE_STATE_DEPTH_WRITE)) && SUCCEEDED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&dsvs)));
        if (ok) device->CreateDepthStencilView(depth, NULL, dsv = dsvs->GetCPUDescriptorHandleForHeapStart());
    }
    ok = ok && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)));
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    D3D12_CPU_DESCRIPTOR_HANDLE rtv[2];
    const UINT rtv_step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    for (UINT i = 0; i < 2; i++) {
        rtv[i] = rtvs->GetCPUDescriptorHandleForHeapStart();
        rtv[i].ptr += i * rtv_step;
        device->CreateRenderTargetView(targets[i], NULL, rtv[i]);
        D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {};
        flat.Format = DXGI_FORMAT_R32G32B32A32_UINT;
        flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, TABLES * 2 + i, pictures[i], flat);
    }
    for (UINT i = 0; i < TABLES; i++) { // 每张表两格：贴图、类型缓冲（从不凑整的元素起）
        static const UINT from[TABLES] = { 0, 5, 131, 66, 7 };
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * 2 * heaps.step;
        device->CreateShaderResourceView(pictures[i % 2], NULL, at);
        at.ptr += heaps.step;
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
        view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        view.Buffer.FirstElement = from[i];
        view.Buffer.NumElements = 64;
        device->CreateShaderResourceView(numbers, &view, at);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    for (UINT i = 0; i < 2; i++) {
        const UINT value[4] = { 40 + i * 100, 0, 0, 0 };
        list->ClearUnorderedAccessViewUint(heaps.gpu(TABLES * 2 + i), heaps.cpu(TABLES * 2 + i), pictures[i], value, 0, NULL);
        barrier(list, pictures[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        const float black[4] = {};
        list->ClearRenderTargetView(rtv[i], black, 0, NULL);
    }
    if (deep) list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 0.5f, 0, 0, NULL);
    D3D12_VIEWPORT viewport = { 0, 0, 64, 64, 0, 1 };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    UINT seed = 0x7654321u * (round + 1);
    auto constants = [&](UINT parameter) { list->SetGraphicsRootConstantBufferView(parameter, fill->GetGPUVirtualAddress() + keep_next(seed) % SETS * 256); };
    auto carried = [&] {
        D3D12_VERTEX_BUFFER_VIEW view = { fill->GetGPUVirtualAddress() + keep_next(seed) % 100 * 16, 16, 16 };
        list->IASetVertexBuffers(0, 1, &view);
    };
    auto all = [&](UINT which) {
        list->SetGraphicsRootSignature(roots[which]);
        UINT k[4] = { 0, keep_next(seed) % 256, keep_next(seed) % 64, keep_next(seed) % 256 };
        list->SetGraphicsRoot32BitConstants(0, 4, k, 0);
        constants(1);
        constants(2);
        list->SetGraphicsRootDescriptorTable(3, heaps.gpu(keep_next(seed) % TABLES * 2));
    };
    all(0);
    carried();
    list->SetPipelineState(pipelines[0]);
    list->OMSetRenderTargets(1, &rtv[0], FALSE, deep ? &dsv : NULL);
    UINT current = 0;
    for (UINT cell = 0; cell < 256; cell++) {
        for (UINT changes = keep_next(seed) % 3; changes; changes--)
            switch (keep_next(seed) % 13) {
            case 0: list->SetGraphicsRoot32BitConstant(0, keep_next(seed) % 256, 1); break;
            case 1: list->SetGraphicsRoot32BitConstant(0, keep_next(seed) % 64, 2); break;
            case 2: list->SetGraphicsRoot32BitConstant(0, keep_next(seed) % 256, 3); break;
            case 3: constants(1); break;
            case 4: constants(2); break;
            case 5:
            case 6: list->SetGraphicsRootDescriptorTable(3, heaps.gpu(keep_next(seed) % TABLES * 2)); break;
            case 7: carried(); break;
            case 8:
            case 9: list->SetPipelineState(pipelines[keep_next(seed) % kinds]); break;
            case 10: list->SetGraphicsRootSignature(roots[current]); break; // 同一个：都还在
            case 11:
                if (keep_next(seed) % 4 == 0) all(current ^= 1); // 样子一样的另一个：全都得重设
                break;
            case 12:
                if (keep_next(seed) % 2) list->CopyBufferRegion(scrap, 0, fill, 0, 256); // 渲染过程断开再接上
                else list->OMSetRenderTargets(1, &rtv[keep_next(seed) % 2], FALSE, deep ? &dsv : NULL);
                break;
            }
        list->SetGraphicsRoot32BitConstant(0, cell, 0);
        list->DrawInstanced(4, 1, 0, 0);
    }
    Staged pixels[2];
    for (UINT i = 0; i < 2; i++) {
        barrier(list, targets[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, targets[i], 0, 1, pixels[i]);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    UINT hash[2] = {}, painted[2] = {};
    for (UINT b = 0; b < 2; b++) {
        const BYTE *p = NULL;
        if (!pixels[b].buffer || FAILED(pixels[b].buffer->Map(0, NULL, (void **)&p)) || !p) continue;
        hash[b] = 2166136261u;
        for (UINT i = 0; i < 4096; i++) {
            UINT one;
            memcpy(&one, p + pixels[b].layouts[0].Offset + i / 64 * pixels[b].layouts[0].Footprint.RowPitch + i % 64 * 4, 4);
            hash[b] = (hash[b] ^ one) * 16777619u;
            painted[b] += one >> 24 == 255;
        }
        pixels[b].buffer->Unmap(0, NULL);
    }
    line(name, "close=%08lx wait=%lu painted=%u,%u pixels=%08x,%08x removed=%08lx", closed, waited, painted[0], painted[1], hash[0], hash[1], device->GetDeviceRemovedReason());
    list->Release();
    for (ID3D12Resource *one : targets) one->Release();
    for (ID3D12Resource *one : pictures) one->Release();
    for (ID3D12PipelineState *one : pipelines)
        if (one) one->Release();
    for (ID3D12RootSignature *one : roots) one->Release();
    rtvs->Release();
    if (dsvs) dsvs->Release();
    if (depth) depth->Release();
    scrap->Release();
    numbers->Release();
    fill->Release();
}

// 几样东西在我们这边共用一个绑定位置（v5-70 审查出来的）：D3D12 里各是各的，谁也不该顶掉谁。
//   share_vertex_<几>  17 个缓冲、不要顶点输入的顶点着色器，和两个顶点缓冲的交替画 64 格，随机换描述符表、顶点缓冲、管线
//   share_buffer       声明了结构缓冲不读，表里放的是纹理：算两回，中间只换这张表，写的那张纹理不重设
//   share_texture      声明了纹理不读，表里放的是缓冲：算两回，中间只换这张表，常量缓冲不重设
static void share_vertex(ID3D12Device *device, UINT round)
{
    char name[32];
    snprintf(name, sizeof name, "share_vertex_%u", round);
    enum { MANY = 17, TABLES = 4 };
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipelines[2] = {};
    ID3D12GraphicsCommandList *list = NULL;
    static UINT start[1024];
    for (UINT i = 0; i < ARRAYSIZE(start); i++) start[i] = (i * 37 + i / 64 * 11 + 3) % 251;
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start), *other = upload_bytes(device, start, sizeof start), *target = NULL;
    ID3D12DescriptorHeap *rtvs = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = 1;
    D3D12_RESOURCE_DESC big = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1);
    big.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    bool ok = fill && other && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, TABLES * MANY) &&
              SUCCEEDED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&rtvs))) &&
              (target = make_resource(device, big, D3D12_RESOURCE_STATE_RENDER_TARGET)) &&
              SUCCEEDED(device->CreateRootSignature(0, share_vs_crowd_dxil, sizeof share_vs_crowd_dxil, IID_PPV_ARGS(&root)));
    const D3D12_INPUT_ELEMENT_DESC elements[] = { { "A", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 },
                                                  { "B", 0, DXGI_FORMAT_R32_UINT, 1, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 } };
    for (UINT i = 0; ok && i < 2; i++) {
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.VS = i ? D3D12_SHADER_BYTECODE{ share_vs_plain_dxil, sizeof share_vs_plain_dxil } : D3D12_SHADER_BYTECODE{ share_vs_crowd_dxil, sizeof share_vs_crowd_dxil };
        pso.PS = { share_ps_dxil, sizeof share_ps_dxil };
        if (i) pso.InputLayout = { elements, 2 };
        for (auto &one : pso.BlendState.RenderTarget) one.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.SampleMask = UINT_MAX;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.NumRenderTargets = 1;
        pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        pso.SampleDesc.Count = 1;
        ok = SUCCEEDED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipelines[i])));
    }
    ok = ok && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)));
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    for (UINT i = 0; i < TABLES * MANY; i++) { // 每张表 17 格；表和表之间前 16 格有的一样，第 17 格换缓冲或者只换起点
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * heaps.step;
        const UINT table = i / MANY, slot = i % MANY;
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_UNKNOWN;
        view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
        view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        view.Buffer.FirstElement = slot * 16 + (slot == MANY - 1 ? table * 64 : table / 2 * 16);
        view.Buffer.NumElements = 16;
        view.Buffer.StructureByteStride = 4;
        device->CreateShaderResourceView(slot == MANY - 1 && table == 3 ? other : fill, &view, at);
    }
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtvs->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    const float black[4] = {};
    list->ClearRenderTargetView(rtv, black, 0, NULL);
    D3D12_VIEWPORT viewport = { 0, 0, 64, 64, 0, 1 };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetGraphicsRootSignature(root);
    UINT seed = 0x2468aceu * (round + 1);
    auto table = [&] { list->SetGraphicsRootDescriptorTable(1, heaps.gpu(keep_next(seed) % TABLES * MANY)); };
    auto carried = [&](UINT slot) {
        D3D12_VERTEX_BUFFER_VIEW view = { (slot ? other : fill)->GetGPUVirtualAddress() + keep_next(seed) % 200 * 4, 4, 4 };
        list->IASetVertexBuffers(slot, 1, &view);
    };
    table(), carried(0), carried(1);
    for (UINT cell = 0; cell < 64; cell++) {
        const UINT dice = keep_next(seed);
        if (dice % 5 == 0) table();
        if (dice / 5 % 5 == 0) carried(dice / 25 % 2);
        if (cell == 0 || dice / 50 % 4) list->SetPipelineState(pipelines[cell == 0 ? round % 2 : dice / 200 % 2]);
        const UINT k[2] = { cell, dice / 400 % 3 }; // 第几个元素变得少：常量那一槽多半只有格子号不同
        list->SetGraphicsRoot32BitConstants(0, 2, k, 0);
        list->DrawInstanced(4, 1, 0, 0);
    }
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    Staged pixels;
    stage_readback(device, list, target, 0, 1, pixels);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    char said[8 * 64 + 1] = "";
    const BYTE *p = NULL;
    if (pixels.buffer && SUCCEEDED(pixels.buffer->Map(0, NULL, (void **)&p)) && p) {
        for (UINT cell = 0; cell < 64; cell++) { // 每一格的颜色都写出来：错了看得见是哪一格
            const BYTE *one = p + pixels.layouts[0].Offset + (cell / 16 * 4 + 1) * pixels.layouts[0].Footprint.RowPitch + (cell % 16 * 4 + 1) * 4;
            snprintf(said + (cell ? cell * 7 - 1 : 0), 8, "%s%02x%02x%02x", cell ? "," : "", one[0], one[1], one[2]);
        }
        pixels.buffer->Unmap(0, NULL);
    }
    line(name, "close=%08lx wait=%lu cells=%s removed=%08lx", closed, waited, said, device->GetDeviceRemovedReason());
    list->Release();
    target->Release();
    for (ID3D12PipelineState *one : pipelines) one->Release();
    root->Release();
    rtvs->Release();
    other->Release();
    fill->Release();
}
static void share_kinds(ID3D12Device *device, bool texture_declared)
{
    const char *name = texture_declared ? "share_texture" : "share_buffer";
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    static UINT start[256];
    for (UINT i = 0; i < ARRAYSIZE(start); i++) start[i] = i * 3 + 7;
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start), *images[3] = {}; // 前两张是表里放着、不读的，第三张是要写的
    const D3D12_SHADER_BYTECODE code = texture_declared ? D3D12_SHADER_BYTECODE{ share_cs_texture_dxil, sizeof share_cs_texture_dxil }
                                                        : D3D12_SHADER_BYTECODE{ share_cs_buffer_dxil, sizeof share_cs_buffer_dxil };
    D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 4, 4, 1, 1);
    shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    bool ok = fill && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 5) &&
              SUCCEEDED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root)));
    for (UINT i = 0; ok && i < 3; i++) ok = (images[i] = make_resource(device, shape, WRITE)) != NULL;
    if (ok) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = code;
        ok = SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline))) &&
             SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)));
    }
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    for (UINT i = 0; i < 2; i++) { // 第 0、1 格：和声明的不是一种
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * heaps.step;
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_UNKNOWN;
        view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
        view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        view.Buffer.FirstElement = 64 + i * 64;
        view.Buffer.NumElements = 64;
        view.Buffer.StructureByteStride = 4;
        device->CreateShaderResourceView(texture_declared ? fill : images[i], texture_declared ? &view : NULL, at);
    }
    for (UINT i = 0; i < 3; i++) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {};
        flat.Format = DXGI_FORMAT_R32_UINT;
        flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, 2 + i, images[i], flat);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    for (UINT i = 0; i < 3; i++) {
        const UINT value[4] = { 1000 * (i + 1), 0, 0, 0 };
        list->ClearUnorderedAccessViewUint(heaps.gpu(2 + i), heaps.cpu(2 + i), images[i], value, 0, NULL);
        if (i < 2) barrier(list, images[i], WRITE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    }
    D3D12_RESOURCE_BARRIER between = {};
    between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    list->ResourceBarrier(1, &between);
    list->SetComputeRootSignature(root);
    list->SetPipelineState(pipeline);
    list->SetComputeRootConstantBufferView(0, fill->GetGPUVirtualAddress());
    list->SetComputeRootDescriptorTable(3, heaps.gpu(4));
    for (UINT i = 0; i < 4; i++) { // 每一回只换不读的那张表和格子号
        const UINT k[2] = { i, 0 };
        list->SetComputeRootDescriptorTable(2, heaps.gpu(i % 2));
        list->SetComputeRoot32BitConstants(1, 2, k, 0);
        list->Dispatch(1, 1, 1);
        list->ResourceBarrier(1, &between);
    }
    Staged pixels[3];
    for (UINT i = 0; i < 3; i++) {
        barrier(list, images[i], i < 2 ? D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE : WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, images[i], 0, 1, pixels[i]);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    UINT got[3][4] = {};
    for (UINT i = 0; i < 3; i++) {
        const BYTE *p = NULL;
        if (!pixels[i].buffer || FAILED(pixels[i].buffer->Map(0, NULL, (void **)&p)) || !p) continue;
        memcpy(got[i], p + pixels[i].layouts[0].Offset, sizeof got[i]);
        pixels[i].buffer->Unmap(0, NULL);
    }
    line(name, "close=%08lx wait=%lu canvas=%u,%u,%u,%u others=%u,%u,%u,%u/%u,%u,%u,%u removed=%08lx", closed, waited, got[2][0], got[2][1], got[2][2], got[2][3], got[0][0], got[0][1],
         got[0][2], got[0][3], got[1][0], got[1][1], got[1][2], got[1][3], device->GetDeviceRemovedReason());
    list->Release();
    pipeline->Release();
    root->Release();
    for (ID3D12Resource *one : images) one->Release();
    fill->Release();
}

// 比较交换碰到纹理、缓冲外面（cas.hlsl，v5-70）：外面的不写，马上做完。cas_outside 有真的资源，cas_null 两个描述符都是空的（全在外面）
static void cas_outside(ID3D12Device *device, bool null)
{
    const char *name = null ? "cas_null" : "cas_outside";
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 4, 4, 1, 1);
    shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    ID3D12Resource *picture = make_resource(device, shape, WRITE), *numbers = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, WRITE),
                   *said = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, WRITE),
                   *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = { cas_dxil, sizeof cas_dxil };
    bool ok = picture && numbers && said && readback && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 4) &&
              SUCCEEDED(device->CreateRootSignature(0, cas_dxil, sizeof cas_dxil, IID_PPV_ARGS(&root)));
    pso.pRootSignature = root;
    ok = ok && SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline))) &&
         SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)));
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {}, typed = {};
    flat.Format = typed.Format = DXGI_FORMAT_R32_UINT;
    flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
    typed.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    typed.Buffer.NumElements = 8;
    heaps.view(device, 0, picture, flat); // 0、1 真的，2、3 是着色器看的那两格
    heaps.view(device, 1, numbers, typed);
    heaps.view(device, 2, null ? NULL : picture, flat);
    heaps.view(device, 3, null ? NULL : numbers, typed);
    list->SetDescriptorHeaps(1, &heaps.shown);
    const UINT zero[4] = {};
    list->ClearUnorderedAccessViewUint(heaps.gpu(0), heaps.cpu(0), picture, zero, 0, NULL);
    list->ClearUnorderedAccessViewUint(heaps.gpu(1), heaps.cpu(1), numbers, zero, 0, NULL);
    D3D12_RESOURCE_BARRIER between = {};
    between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    list->ResourceBarrier(1, &between);
    list->SetComputeRootSignature(root);
    list->SetPipelineState(pipeline);
    list->SetComputeRootDescriptorTable(0, heaps.gpu(2));
    list->SetComputeRootUnorderedAccessView(1, said->GetGPUVirtualAddress());
    list->Dispatch(1, 1, 1);
    barrier(list, picture, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, numbers, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, said, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    Staged pixels;
    stage_readback(device, list, picture, 0, 1, pixels);
    list->CopyBufferRegion(readback, 0, said, 0, 256);
    list->CopyBufferRegion(readback, 256, numbers, 0, 32);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    char text[400] = "old=", spare[400] = "";
    const UINT *v = NULL;
    if (!waited && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        for (UINT i = 0; i < 17; i++) { // 空的可读写纹理单独一行、不比：Metal 的替身是一张 1x1，写进 (0,0) 的留得住（BACKLOG B125）
            char *into = null && i % 8 < 4 && i < 16 ? spare : text;
            snprintf(into + strlen(into), sizeof spare - strlen(into), "%s%u", i == 16 ? " end=" : i % 4 ? "," : "/", v[i]);
        }
        for (UINT i = 0; i < 8; i++) snprintf(text + strlen(text), sizeof text - strlen(text), "%s%u", i ? "," : " numbers=", v[64 + i]);
        readback->Unmap(0, NULL);
    }
    const BYTE *p = NULL;
    if (!waited && pixels.buffer && SUCCEEDED(pixels.buffer->Map(0, NULL, (void **)&p)) && p) {
        for (UINT i = 0; i < 16; i++) {
            UINT one;
            memcpy(&one, p + pixels.layouts[0].Offset + i / 4 * pixels.layouts[0].Footprint.RowPitch + i % 4 * 4, 4);
            snprintf(text + strlen(text), sizeof text - strlen(text), "%s%u", i ? i % 4 ? "," : "/" : " picture=", one);
        }
        pixels.buffer->Unmap(0, NULL);
    }
    line(name, "close=%08lx wait=%lu %s removed=%08lx", closed, waited, text, device->GetDeviceRemovedReason());
    if (null) line("info_cas_null_texture", "old=%s", spare);
    list->Release();
    pipeline->Release();
    root->Release();
    readback->Release();
    said->Release();
    numbers->Release();
    picture->Release();
}
// 同一条队列前后两条列表，中间只有屏障（across.hlsl，v5-70）：一条先做很慢的拷贝再写 X，另一条紧跟着读 X，其中一边从描述符堆里直接取资源
//   across_read  前一条拷贝着写，后一条经堆读
//   across_write 前一条经堆写，后一条拷贝着读
//   across_both  两条都经堆
// 各做 6 回，每回的数不一样；三条列表一次一条地交，全交完才等
static void across_lists(ID3D12Device *device)
{
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS, TO = D3D12_RESOURCE_STATE_COPY_DEST, FROM = D3D12_RESOURCE_STATE_COPY_SOURCE;
    enum { ROUNDS = 6, HEAVY = 64 << 20 };
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = { across_dxil, sizeof across_dxil };
    bool ok = SUCCEEDED(device->CreateRootSignature(0, across_dxil, sizeof across_dxil, IID_PPV_ARGS(&root)));
    pso.pRootSignature = root;
    ok = ok && SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)));
    ID3D12Resource *slow[2] = {}, *fill = NULL;
    static UINT start[ROUNDS * 64];
    for (UINT i = 0; i < ARRAYSIZE(start); i++) start[i] = (i / 64 + 1) * 1000 + i % 64;
    for (UINT i = 0; ok && i < 2; i++) ok = (slow[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, HEAVY, D3D12_RESOURCE_FLAG_NONE, i ? FROM : TO)) != NULL;
    ok = ok && (fill = upload_bytes(device, start, sizeof start));
    for (UINT kind = 0; kind < 3; kind++) {
        static const char *const names[] = { "across_read", "across_write", "across_both" };
        Submit gpu;
        ClearHeaps heaps;
        ID3D12Resource *x[3] = {}, *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, sizeof start, D3D12_RESOURCE_FLAG_NONE, TO);
        ID3D12GraphicsCommandList *lists[ROUNDS * 2] = {};
        bool good = ok && readback && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 3);
        for (UINT i = 0; good && i < 3; i++) {
            good = (x[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, TO)) != NULL;
            D3D12_UNORDERED_ACCESS_VIEW_DESC raw = {};
            raw.Format = DXGI_FORMAT_R32_TYPELESS;
            raw.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
            raw.Buffer.NumElements = 64;
            raw.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
            if (good) heaps.view(device, i, x[i], raw);
        }
        HRESULT closed = S_OK;
        auto through_heap = [&](ID3D12GraphicsCommandList *list, UINT from, UINT to, UINT add) {
            const UINT pick[4] = { from, to, add, 0 };
            list->SetDescriptorHeaps(1, &heaps.shown);
            list->SetComputeRootSignature(root);
            list->SetPipelineState(pipeline);
            list->SetComputeRoot32BitConstants(0, 4, pick, 0);
            list->Dispatch(1, 1, 1);
        };
        for (UINT n = 0; good && n < ROUNDS * 2; n++) {
            good = SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&lists[n])));
            if (!good) break;
            ID3D12GraphicsCommandList *list = lists[n];
            const UINT round = n / 2;
            if (n % 2 == 0) { // 前一条：慢的在前，x[0] 总是拷贝着放好的；写到 x[1]
                for (UINT i = 0; i < 4; i++) list->CopyBufferRegion(slow[0], 0, slow[1], 0, HEAVY);
                list->CopyBufferRegion(x[0], 0, fill, round * 256, 256);
                if (kind == 0) list->CopyBufferRegion(x[1], 0, fill, round * 256, 256);
                else {
                    barrier(list, x[0], TO, WRITE);
                    barrier(list, x[1], TO, WRITE);
                    through_heap(list, 0, 1, 7);
                    barrier(list, x[0], WRITE, TO);
                }
                if (kind == 2) { // 写完再读还是同一种状态：用 UAV 屏障（同一种状态转到同一种状态不合法，真 Windows 会把设备移除）
                    D3D12_RESOURCE_BARRIER between = {};
                    between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
                    between.UAV.pResource = x[1];
                    list->ResourceBarrier(1, &between);
                } else barrier(list, x[1], kind == 0 ? TO : WRITE, kind == 1 ? FROM : WRITE);
            } else { // 后一条：读 x[1]
                if (kind != 1) {
                    barrier(list, x[2], TO, WRITE);
                    through_heap(list, 1, 2, 50000);
                    barrier(list, x[2], WRITE, FROM);
                }
                list->CopyBufferRegion(readback, round * 256, kind == 1 ? x[1] : x[2], 0, 256);
                barrier(list, x[1], kind == 1 ? FROM : WRITE, TO);
                if (kind != 1) barrier(list, x[2], FROM, TO);
            }
            closed = list->Close();
        }
        if (!good) {
            line(names[kind], "setup failed");
            continue;
        }
        for (UINT n = 0; n + 1 < ROUNDS * 2; n++) {
            ID3D12CommandList *one[] = { lists[n] };
            gpu.queue->ExecuteCommandLists(1, one);
        }
        DWORD waited = gpu.run(lists[ROUNDS * 2 - 1]);
        char text[200] = "";
        const UINT *v = NULL;
        if (!waited && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            for (UINT round = 0; round < ROUNDS; round++) snprintf(text + strlen(text), sizeof text - strlen(text), "%s%u,%u", round ? "/" : "", v[round * 64], v[round * 64 + 63]);
            readback->Unmap(0, NULL);
        }
        line(names[kind], "close=%08lx wait=%lu got=%s removed=%08lx", closed, waited, text, device->GetDeviceRemovedReason());
        for (ID3D12GraphicsCommandList *one : lists) one->Release();
        for (ID3D12Resource *one : x) one->Release();
        readback->Release();
    }
    for (ID3D12Resource *one : slow)
        if (one) one->Release();
    if (fill) fill->Release();
    if (pipeline) pipeline->Release();
    if (root) root->Release();
}

// 两条队列接力（v5-70）：一条直接队列、一条计算队列轮流接着算同一样东西 24 回，慢的快的交替，每回之间一次 Signal 和 Wait（文档
// 「Multi-engine synchronization」：Wait 以后交的活在 GPU 上排到推围栏的后面），程序一回都不等，全交完才等。答案只有一个。
//   order_queues        同一块缓冲，根上绑
//   order_queues_late   同上，后一条队列的活全部先交完，推它们的才交
//   order_queues_table  一条从描述符表里按类型写，一条从根上按原始缓冲写
//   order_queues_texel  同一张纹理
//   order_queues_copy   一条队列算，拷贝队列抄到另一块，直接队列照抄来的接着算
static void order_queues(ID3D12Device *device)
{
    static const D3D12_SHADER_BYTECODE codes[] = { { order_step_dxil, sizeof order_step_dxil }, { order_typed_dxil, sizeof order_typed_dxil }, { order_texel_dxil, sizeof order_texel_dxil } };
    enum { STEP, TYPED, TEXEL, KINDS };
    static const char *const names[] = { "order_queues", "order_queues_late", "order_queues_table", "order_queues_texel", "order_queues_copy" };
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipelines[KINDS] = {};
    HRESULT made = device->CreateRootSignature(0, order_step_dxil, sizeof order_step_dxil, IID_PPV_ARGS(&root));
    for (UINT i = 0; SUCCEEDED(made) && i < KINDS; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = codes[i];
        made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipelines[i]));
    }
    if (FAILED(made)) {
        line("order_queues_setup", "hr=%08lx", made);
        return;
    }
    const UINT bytes = 16384, ROUNDS = 24;
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    static UINT start[4096];
    for (UINT i = 0; i < 4096; i++) start[i] = i < 64 ? i * 0x01030507u + 11 : 0;
    for (UINT kind = 0; kind < ARRAYSIZE(names); kind++) {
        const char *name = names[kind];
        Submit engines[3]; // 直接、计算、拷贝
        ClearHeaps heaps;
        ID3D12Fence *baton = NULL;
        ID3D12Resource *fill = NULL, *readback = NULL, *two[2] = {}, *image = NULL;
        ID3D12GraphicsCommandList *first_list = NULL, *last_list = NULL;
        D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 8, 8, 1, 1);
        shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        bool ok = engines[0].open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && engines[1].open(device, D3D12_COMMAND_LIST_TYPE_COMPUTE) &&
                  engines[2].open(device, D3D12_COMMAND_LIST_TYPE_COPY) && heaps.open(device, 2) && (fill = upload_bytes(device, start, sizeof start)) &&
                  (readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)) &&
                  (image = make_resource(device, shape, WRITE)) && SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&baton)));
        // 缓冲每次 ExecuteCommandLists 完就回到 COMMON，头一次用到时自己变成要的状态（文档「Implicit state transitions」），不用屏障
        for (UINT i = 0; ok && i < 2; i++)
            ok = (two[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)) != NULL;
        ok = ok && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, engines[0].allocator, NULL, IID_PPV_ARGS(&first_list)));
        if (!ok) {
            line(name, "setup failed");
            continue;
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        view.Buffer.NumElements = bytes / 4;
        heaps.view(device, 0, two[0], view);
        D3D12_UNORDERED_ACCESS_VIEW_DESC flat = {};
        flat.Format = DXGI_FORMAT_R32_UINT;
        flat.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, 1, image, flat);
        first_list->SetDescriptorHeaps(1, &heaps.shown);
        first_list->CopyBufferRegion(two[0], 0, fill, 0, bytes);
        first_list->CopyBufferRegion(two[1], 0, fill, 1024, bytes - 1024); // 全 0
        const UINT zero[4] = { 5, 0, 0, 0 };
        first_list->ClearUnorderedAccessViewUint(heaps.gpu(1), heaps.cpu(1), image, zero, 0, NULL);
        D3D12_RESOURCE_BARRIER cleared = {};
        cleared.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        first_list->ResourceBarrier(1, &cleared);
        HRESULT closed = first_list->Close();
        DWORD waited = engines[0].run(first_list);
        // 先把每一回的命令列表都录好，再一口气交
        ID3D12GraphicsCommandList *lists[ROUNDS] = {};
        UINT on[ROUNDS] = {};
        for (UINT i = 0; i < ROUNDS && SUCCEEDED(closed); i++) {
            bool copy = kind == 4 && i % 3 == 1;
            on[i] = copy ? 2 : kind == 4 ? (i % 3 ? 0 : 1) : i % 2;
            D3D12_COMMAND_LIST_TYPE type = copy ? D3D12_COMMAND_LIST_TYPE_COPY : on[i] ? D3D12_COMMAND_LIST_TYPE_COMPUTE : D3D12_COMMAND_LIST_TYPE_DIRECT;
            closed = device->CreateCommandList(0, type, engines[on[i]].allocator, NULL, IID_PPV_ARGS(&lists[i]));
            if (FAILED(closed)) break;
            if (copy) {
                lists[i]->CopyBufferRegion(two[1], 0, two[0], 0, bytes);
            } else {
                // 拷贝那一题：计算队列算第一块，拷贝队列抄到第二块，直接队列算第二块、再抄回第一块
                ID3D12Resource *at = kind == 4 && i % 3 == 2 ? two[1] : two[0];
                UINT k[4] = { i % 2 ? 3u : 30000u, 0, i * 7 + 1, 0 };
                lists[i]->SetDescriptorHeaps(1, &heaps.shown);
                lists[i]->SetComputeRootSignature(root);
                lists[i]->SetPipelineState(pipelines[kind == 3 ? TEXEL : kind == 2 && i % 2 ? TYPED : STEP]);
                lists[i]->SetComputeRootDescriptorTable(4, heaps.gpu(0));
                lists[i]->SetComputeRoot32BitConstants(0, 4, k, 0);
                lists[i]->SetComputeRootUnorderedAccessView(1, at->GetGPUVirtualAddress());
                lists[i]->SetComputeRootUnorderedAccessView(2, at->GetGPUVirtualAddress());
                lists[i]->SetComputeRootShaderResourceView(3, fill->GetGPUVirtualAddress());
                lists[i]->Dispatch(1, 1, 1);
                if (at == two[1]) {
                    barrier(lists[i], two[1], WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    lists[i]->CopyBufferRegion(two[0], 0, two[1], 0, bytes);
                }
            }
            closed = lists[i]->Close();
        }
        auto submit = [&](UINT i) { // 第 i 回：等围栏到 i，做，推到 i + 1
            ID3D12CommandList *one[] = { lists[i] };
            ID3D12CommandQueue *queue = engines[on[i]].queue;
            queue->Wait(baton, i);
            queue->ExecuteCommandLists(1, one);
            queue->Signal(baton, i + 1);
        };
        if (SUCCEEDED(closed)) {
            if (kind == 1) {
                for (UINT i = 1; i < ROUNDS; i += 2) submit(i);
                for (UINT i = 0; i < ROUNDS; i += 2) submit(i);
            } else {
                for (UINT i = 0; i < ROUNDS; i++) submit(i);
            }
        }
        UINT64 reached = SUCCEEDED(closed) ? wait_fence(baton, ROUNDS, 10000) : 0;
        Staged pixels;
        UINT hash = 2166136261u, first = 0;
        if (reached == ROUNDS && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, engines[0].allocator, NULL, IID_PPV_ARGS(&last_list)))) {
            if (kind == 3) {
                barrier(last_list, image, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
                stage_readback(device, last_list, image, 0, 1, pixels);
            }
            last_list->CopyBufferRegion(readback, 0, two[0], 0, bytes);
            closed = last_list->Close();
            waited = engines[0].run(last_list);
            const BYTE *v = NULL;
            ID3D12Resource *back = kind == 3 ? pixels.buffer : readback;
            if (back && SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
                for (UINT i = 0; i < 64; i++) {
                    UINT one;
                    memcpy(&one, kind == 3 ? v + pixels.layouts[0].Offset + i / 8 * pixels.layouts[0].Footprint.RowPitch + i % 8 * 4 : v + i * 4, 4);
                    if (!i) first = one;
                    hash = (hash ^ one) * 16777619u;
                }
                back->Unmap(0, NULL);
            }
        }
        line(name, "close=%08lx wait=%lu reached=%llu first=%08x all=%08x removed=%08lx", closed, waited, (unsigned long long)reached, first, hash, device->GetDeviceRemovedReason());
        if (last_list) last_list->Release();
        for (ID3D12GraphicsCommandList *one : lists)
            if (one) one->Release();
        first_list->Release();
        image->Release();
        for (ID3D12Resource *one : two) one->Release();
        readback->Release();
        fill->Release();
        baton->Release();
    }
    // order_queues_relay：直接队列慢慢算、抄出来、推第一个围栏；计算队列什么活都不交，只等第一个、推第二个；拷贝队列等第二个、推第三个。
    // 程序等到第三个，抄出来的一定齐了
    {
        Submit engines[3];
        ID3D12Fence *hops[3] = {};
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12Resource *data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
        ID3D12Resource *fill = upload_bytes(device, start, sizeof start);
        ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        bool ok = data && fill && readback && engines[0].open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && engines[1].open(device, D3D12_COMMAND_LIST_TYPE_COMPUTE) &&
                  engines[2].open(device, D3D12_COMMAND_LIST_TYPE_COPY) && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, engines[0].allocator, NULL, IID_PPV_ARGS(&list)));
        for (UINT i = 0; ok && i < 3; i++) ok = SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&hops[i])));
        if (!ok) {
            line("order_queues_relay", "setup failed");
        } else {
            list->CopyBufferRegion(data, 0, fill, 0, bytes);
            barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
            list->SetComputeRootSignature(root);
            list->SetPipelineState(pipelines[STEP]);
            for (UINT i = 0; i < 12; i++) {
                UINT k[4] = { 30000, 0, i * 7 + 1, 0 };
                list->SetComputeRoot32BitConstants(0, 4, k, 0);
                list->SetComputeRootUnorderedAccessView(1, data->GetGPUVirtualAddress());
                list->SetComputeRootUnorderedAccessView(2, data->GetGPUVirtualAddress());
                list->SetComputeRootShaderResourceView(3, fill->GetGPUVirtualAddress());
                list->Dispatch(1, 1, 1);
                D3D12_RESOURCE_BARRIER between = {};
                between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
                list->ResourceBarrier(1, &between);
            }
            barrier(list, data, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(readback, 0, data, 0, bytes);
            HRESULT closed = list->Close();
            const UINT *v = NULL;
            readback->Map(0, NULL, (void **)&v);
            ID3D12CommandList *one[] = { list };
            engines[0].queue->ExecuteCommandLists(1, one);
            engines[0].queue->Signal(hops[0], 1);
            for (UINT i = 1; i < 3; i++) {
                engines[i].queue->Wait(hops[i - 1], 1);
                engines[i].queue->Signal(hops[i], 1);
            }
            UINT64 reached = wait_fence(hops[2], 1, 10000);
            UINT hash = 2166136261u, first = v ? v[0] : 0;
            for (UINT i = 0; v && i < 64; i++) hash = (hash ^ v[i]) * 16777619u;
            UINT64 before = hops[0]->GetCompletedValue(), between = hops[1]->GetCompletedValue(); // 传到第三个，前两个早到了
            line("order_queues_relay", "close=%08lx reached=%llu before=%llu,%llu first=%08x all=%08x removed=%08lx", closed, (unsigned long long)reached, (unsigned long long)before,
                 (unsigned long long)between, first, hash, device->GetDeviceRemovedReason());
            wait_fence(hops[0], 1, 10000);
            readback->Unmap(0, NULL);
        }
        for (ID3D12Fence *hop : hops)
            if (hop) hop->Release();
        if (list) list->Release();
        if (readback) readback->Release();
        if (fill) fill->Release();
        if (data) data->Release();
    }
    for (ID3D12PipelineState *one : pipelines) one->Release();
    root->Release();
}

// ---- 每种格式能怎么用（CheckFeatureSupport 的 D3D12_FEATURE_FORMAT_SUPPORT），和带类型的可读写视图（typed.hlsl），v5-70 ----
// 引擎建资源、挑格式全照这几个标志。答「不行」的，引擎就换别的格式或者干脆不做；影之刃零的水面模拟就是这样初始化失败的
static void format_flags(ID3D12Device *device)
{
    // 每个标志一行，后面是答「行」的格式的号。文档「D3D12_FORMAT_SUPPORT1」「D3D12_FORMAT_SUPPORT2」
    static const struct Flag { const char *name; bool second; UINT bit; } flags[] = {
        { "buffer", false, 0x1 }, { "vertex", false, 0x2 }, { "index", false, 0x4 }, { "so", false, 0x8 }, { "tex1d", false, 0x10 }, { "tex2d", false, 0x20 },
        { "tex3d", false, 0x40 }, { "cube", false, 0x80 }, { "load", false, 0x100 }, { "sample", false, 0x200 }, { "compare", false, 0x400 },
        { "mono", false, 0x800 }, { "mip", false, 0x1000 }, { "target", false, 0x4000 }, { "blend", false, 0x8000 }, { "depth", false, 0x10000 },
        { "resolve", false, 0x40000 }, { "display", false, 0x80000 }, { "cast", false, 0x100000 }, { "mstarget", false, 0x200000 }, { "msload", false, 0x400000 },
        { "gather", false, 0x800000 }, { "backcast", false, 0x1000000 }, { "uav", false, 0x2000000 }, { "gathercmp", false, 0x4000000 },
        { "add", true, 0x1 }, { "bits", true, 0x2 }, { "cas", true, 0x4 }, { "swap", true, 0x8 }, { "smin", true, 0x10 }, { "umin", true, 0x20 },
        { "typedload", true, 0x40 }, { "typedstore", true, 0x80 }, { "logic", true, 0x100 }, { "tiled", true, 0x200 },
    };
    static D3D12_FEATURE_DATA_FORMAT_SUPPORT answers[192];
    HRESULT worst = S_OK;
    UINT failed = 0;
    for (UINT f = 0; f < 192; f++) { // DXGI_FORMAT 里 133～188 没有定义；哪些号答失败在 format_failed 那一行
        if (f > 132 && f < 189) continue;
        answers[f].Format = (DXGI_FORMAT)f;
        HRESULT hr = device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &answers[f], sizeof answers[f]);
        if (FAILED(hr)) worst = hr, failed++, answers[f].Support1 = D3D12_FORMAT_SUPPORT1_NONE, answers[f].Support2 = D3D12_FORMAT_SUPPORT2_NONE;
    }
    line("info_format_hr", "failed=%u last=%08lx", failed, worst);
    for (const Flag &flag : flags) {
        char said[700] = "", name[40];
        for (UINT f = 0; f < 192; f++)
            if ((flag.second ? (UINT)answers[f].Support2 : (UINT)answers[f].Support1) & flag.bit) snprintf(said + strlen(said), sizeof said - strlen(said), " %u", f);
        snprintf(name, sizeof name, "info_format_%s", flag.name);
        line(name, "%s", said[0] ? said + 1 : "none");
    }
}

struct TypedKind { const unsigned char *store, *load, *both; size_t store_size, load_size, both_size; };
static void typed_formats(ID3D12Device *device)
{
    // 种类：0 浮点和归一化，1 无符号整数，2 带符号整数。reads：文档「Typed unordered access view loads」里带类型读必须一起支持的那一组
    // （三种 R32 本来就行；TypedUAVLoadAdditionalFormats 是真时，另外十五种一起行）；别的只考写
    static const struct Case { DXGI_FORMAT format; UINT kind; bool reads; } cases[] = {
        { DXGI_FORMAT_R32G32B32A32_FLOAT, 0, true }, { DXGI_FORMAT_R32G32B32A32_UINT, 1, true }, { DXGI_FORMAT_R32G32B32A32_SINT, 2, true },
        { DXGI_FORMAT_R16G16B16A16_FLOAT, 0, true }, { DXGI_FORMAT_R16G16B16A16_UINT, 1, true }, { DXGI_FORMAT_R16G16B16A16_SINT, 2, true },
        { DXGI_FORMAT_R8G8B8A8_UNORM, 0, true }, { DXGI_FORMAT_R8G8B8A8_UINT, 1, true }, { DXGI_FORMAT_R8G8B8A8_SINT, 2, true },
        { DXGI_FORMAT_R32_FLOAT, 0, true }, { DXGI_FORMAT_R32_UINT, 1, true }, { DXGI_FORMAT_R32_SINT, 2, true },
        { DXGI_FORMAT_R16_FLOAT, 0, true }, { DXGI_FORMAT_R16_UINT, 1, true }, { DXGI_FORMAT_R16_SINT, 2, true },
        { DXGI_FORMAT_R8_UNORM, 0, true }, { DXGI_FORMAT_R8_UINT, 1, true }, { DXGI_FORMAT_R8_SINT, 2, true },
        { DXGI_FORMAT_R16G16B16A16_UNORM, 0, false }, { DXGI_FORMAT_R16G16B16A16_SNORM, 0, false }, { DXGI_FORMAT_R32G32_FLOAT, 0, false },
        { DXGI_FORMAT_R32G32_UINT, 1, false }, { DXGI_FORMAT_R32G32_SINT, 2, false }, { DXGI_FORMAT_R10G10B10A2_UNORM, 0, false },
        { DXGI_FORMAT_R10G10B10A2_UINT, 1, false }, { DXGI_FORMAT_R11G11B10_FLOAT, 0, false }, { DXGI_FORMAT_R8G8B8A8_SNORM, 0, false },
        { DXGI_FORMAT_R16G16_FLOAT, 0, false }, { DXGI_FORMAT_R16G16_UNORM, 0, false }, { DXGI_FORMAT_R16G16_UINT, 1, false },
        { DXGI_FORMAT_R16G16_SNORM, 0, false }, { DXGI_FORMAT_R16G16_SINT, 2, false }, { DXGI_FORMAT_R8G8_UNORM, 0, false },
        { DXGI_FORMAT_R8G8_UINT, 1, false }, { DXGI_FORMAT_R8G8_SNORM, 0, false }, { DXGI_FORMAT_R8G8_SINT, 2, false },
        { DXGI_FORMAT_R16_UNORM, 0, false }, { DXGI_FORMAT_R16_SNORM, 0, false }, { DXGI_FORMAT_R8_SNORM, 0, false }, { DXGI_FORMAT_A8_UNORM, 0, false },
        { DXGI_FORMAT_B8G8R8A8_UNORM, 0, false },
    };
    static const TypedKind kinds[3] = {
        { typed_float_store_dxil, typed_float_load_dxil, typed_float_both_dxil, sizeof typed_float_store_dxil, sizeof typed_float_load_dxil, sizeof typed_float_both_dxil },
        { typed_uint_store_dxil, typed_uint_load_dxil, typed_uint_both_dxil, sizeof typed_uint_store_dxil, sizeof typed_uint_load_dxil, sizeof typed_uint_both_dxil },
        { typed_sint_store_dxil, typed_sint_load_dxil, typed_sint_both_dxil, sizeof typed_sint_store_dxil, sizeof typed_sint_load_dxil, sizeof typed_sint_both_dxil },
    };
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, typed_float_store_dxil, sizeof typed_float_store_dxil, IID_PPV_ARGS(&root));
    ID3D12PipelineState *pipelines[3][3] = {};
    char made[120] = "";
    for (UINT k = 0; k < 3 && root; k++) {
        const D3D12_SHADER_BYTECODE code[3] = { { kinds[k].store, kinds[k].store_size }, { kinds[k].both, kinds[k].both_size }, { kinds[k].load, kinds[k].load_size } };
        for (UINT p = 0; p < 3; p++) {
            D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
            pso.pRootSignature = root;
            pso.CS = code[p];
            snprintf(made + strlen(made), sizeof made - strlen(made), " %08lx", device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipelines[k][p])));
        }
    }
    line("typed_setup", "root=%08lx pipelines=%s", hr, made);
    for (const Case &c : cases) {
        char name[40], said[700] = "";
        snprintf(name, sizeof name, "typed_%u", (UINT)c.format);
        // 照程序的做法：先问能不能，再用
        D3D12_FEATURE_DATA_FORMAT_SUPPORT asked = { c.format, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
        device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &asked, sizeof asked);
        Submit gpu;
        ClearHeaps heaps;
        HRESULT texture_made = E_FAIL;
        ID3D12Resource *texture = NULL, *answer = NULL, *readback = NULL;
        ID3D12GraphicsCommandList *list = NULL;
        if (!pipelines[c.kind][0] || !pipelines[c.kind][1] || !pipelines[c.kind][2] || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 2) ||
            !(texture = make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.format, 4, 2, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                                      D3D12_RESOURCE_STATE_UNORDERED_ACCESS, &texture_made)) ||
            !(answer = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) ||
            !(readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "setup failed made=%08lx", texture_made);
            continue;
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_TYPELESS;
        view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        view.Buffer.NumElements = 16;
        view.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
        heaps.view(device, 0, answer, view);
        view = {};
        view.Format = c.format;
        view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, 1, texture, view);
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetComputeRootSignature(root);
        list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        for (UINT p = 0; p < (c.reads ? 3u : 1u); p++) {
            list->SetPipelineState(pipelines[c.kind][p]);
            list->Dispatch(1, 1, 1);
            list->ResourceBarrier(1, &between);
        }
        Staged down;
        barrier(list, texture, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        bool ok = stage_readback(device, list, texture, 0, 1, down);
        list->CopyBufferRegion(readback, 0, answer, 0, 64);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        if (ok && SUCCEEDED(down.buffer->Map(0, NULL, (void **)&down.mapped)) && down.mapped) {
            const UINT bytes = (UINT)down.sizes[0] / 4; // 一个像素几个字节
            for (UINT y = 0; y < (c.reads ? 2u : 1u); y++) {
                snprintf(said + strlen(said), sizeof said - strlen(said), " row%u=", y);
                for (UINT b = 0; b < bytes * 4; b++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%02x", b && b % bytes == 0 ? "," : "", down.at(0, 0, y)[b]);
            }
            down.buffer->Unmap(0, NULL);
            down.mapped = NULL;
        }
        const int *v = NULL;
        if (c.reads && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            snprintf(said + strlen(said), sizeof said - strlen(said), " read=");
            for (UINT i = 0; i < 16; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%d", i % 4 ? "," : i ? " " : "", v[i]);
            readback->Unmap(0, NULL);
        }
        line(name, "asked=%d%d%d close=%08lx wait=%lu%s removed=%08lx", !!((UINT)asked.Support1 & 0x2000000), !!((UINT)asked.Support2 & 0x80), c.reads && ((UINT)asked.Support2 & 0x40), closed,
             waited, said, device->GetDeviceRemovedReason());
        list->Release();
        texture->Release();
        answer->Release();
        readback->Release();
    }
    for (auto &kind : pipelines)
        for (ID3D12PipelineState *pipeline : kind)
            if (pipeline) pipeline->Release();
    if (root) root->Release();
}

// ---- 每种格式真的用一遍（use.hlsl，v5-70）----
// 上面 info_format_ 只核对「答了行没有」，WARP 几乎样样都行，照抄一定过；这里把答「行」的真的拿来当顶点属性、类型缓冲（读、写）、贴图（取、采样）、
// 渲染目标（写、混合）用。答不行的打「no」：真 Windows 行、我们不行的要写进 answers/format-gaps.tsv，ours.sh 照那张单子把该答什么改成「no」。
// 没列的：块压缩（texture_shapes、texture_recast 里有）、深度（planes、compare）、视频那些
struct UseCase {
    UINT format, bytes, kind; // kind：0 浮点和归一化，1 无符号整数，2 带符号整数
    UINT resource;            // 不是 0：资源建成这种无类型格式，视图才是 format（只考取、采样、当渲染目标）
    bool writable;            // 资源带 ALLOW_UNORDERED_ACCESS
    UINT mapping;             // 读的视图换分量，0 是不换
};
#define USE_REVERSED D3D12_ENCODE_SHADER_4_COMPONENT_MAPPING(3, 2, 1, 0)
static const UseCase use_cases[] = {
    { 2, 16, 0 },  { 3, 16, 1 }, { 4, 16, 2 }, { 6, 12, 0 }, { 7, 12, 1 }, { 8, 12, 2 }, { 10, 8, 0 }, { 11, 8, 0 }, { 12, 8, 1 }, { 13, 8, 0 }, { 14, 8, 2 }, { 16, 8, 0 },
    { 17, 8, 1 },  { 18, 8, 2 }, { 24, 4, 0 }, { 25, 4, 1 }, { 26, 4, 0 }, { 28, 4, 0 }, { 29, 4, 0 }, { 30, 4, 1 }, { 31, 4, 0 }, { 32, 4, 2 }, { 34, 4, 0 }, { 35, 4, 0 },
    { 36, 4, 1 },  { 37, 4, 0 }, { 38, 4, 2 }, { 41, 4, 0 }, { 42, 4, 1 }, { 43, 4, 2 }, { 49, 2, 0 }, { 50, 2, 1 }, { 51, 2, 0 }, { 52, 2, 2 }, { 54, 2, 0 }, { 56, 2, 0 },
    { 57, 2, 1 },  { 58, 2, 0 }, { 59, 2, 2 }, { 61, 1, 0 }, { 62, 1, 1 }, { 63, 1, 0 }, { 64, 1, 2 }, { 65, 1, 0 }, { 67, 4, 0 }, { 85, 2, 0 }, { 86, 2, 0 }, { 87, 4, 0 },
    { 88, 4, 0 },  { 91, 4, 0 }, { 93, 4, 0 }, { 115, 2, 0 }, { 191, 2, 0 },
    { 41, 4, 0, 39, true }, { 42, 4, 1, 39, true }, { 43, 4, 2, 39 }, { 16, 8, 0, 15, true }, { 17, 8, 1, 15, true }, { 28, 4, 0, 27, true }, { 29, 4, 0, 27 }, { 88, 4, 0, 92 },
    { 28, 4, 0, 0, false, USE_REVERSED }, { 88, 4, 0, 0, false, USE_REVERSED }, { 115, 2, 0, 0, false, USE_REVERSED },
};
static BYTE use_byte(UINT format, UINT i) // 第 i 个字节：32 位、16 位浮点放小的数，别的随便（第 1、3 个最高位是 1，带不带符号分得出；11、10 位浮点的都不是无穷）
{
    static const float wide[16] = { 0.25f, -1.5f, 3.75f, 0.625f, 7, 0.5f, -0.125f, 1, 0, 12.5f, 100, -33.25f, 0.875f, 2, -5, 0.0625f };
    static const USHORT half[16] = { 0x3400, 0xbe00, 0x4380, 0x3900, 0x4700, 0x3800, 0xb000, 0x3c00, 0, 0x4a40, 0x5640, 0xd028, 0x3b00, 0x4000, 0xc500, 0x2c00 };
    static const BYTE any[16] = { 0x10, 0xd2, 0x54, 0xb6, 0x58, 0x2a, 0x4c, 0x1e, 0x21, 0x43, 0x65, 0x17, 0x3c, 0x5e, 0xf0, 0x29 };
    if (format == 2 || format == 6 || format == 16 || format == 41) return ((const BYTE *)wide)[i % 64];
    if (format == 10 || format == 34 || format == 54) return ((const BYTE *)half)[i % 32];
    return (BYTE)(any[i % 16] + i / 16 * 7);
}
// 读回来的 16 个数，四个一组。coarse：算出来的数末几位各家可以不同，去掉这么多位；大的数再只留 8 位有效的（半精度的贴图，过滤出来也只有半精度）
static void use_numbers(char *said, size_t room, const int *v, UINT coarse)
{
    for (UINT i = 0; i < 16; i++) {
        int one = coarse ? (v[i] + (1 << (coarse - 1))) >> coarse : v[i];
        UINT more = 0;
        while (coarse && abs(one) >> more > 255) more++;
        if (more) one = ((one + (1 << (more - 1))) >> more) * (1 << more);
        snprintf(said + strlen(said), room - strlen(said), "%s%d", i % 4 ? "," : i ? " " : "", one);
    }
}
static void use_hex(char *said, size_t room, const BYTE *p, UINT bytes, UINT count, bool unused) // unused：每个像素第 4 个字节没有意义（B8G8R8X8）
{
    for (UINT b = 0; b < bytes * count; b++)
        if (unused && b % 4 == 3) snprintf(said + strlen(said), room - strlen(said), "xx");
        else snprintf(said + strlen(said), room - strlen(said), "%s%02x", b && b % bytes == 0 ? "," : "", p[b]);
}
static D3D12_GRAPHICS_PIPELINE_STATE_DESC use_drawing(ID3D12RootSignature *root, D3D12_SHADER_BYTECODE vs, D3D12_SHADER_BYTECODE ps, DXGI_FORMAT target)
{
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = vs;
    pso.PS = ps;
    pso.SampleMask = 0xffffffff;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = target;
    pso.SampleDesc.Count = 1;
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    return pso;
}
static void use_blend(D3D12_GRAPHICS_PIPELINE_STATE_DESC &pso, D3D12_BLEND from, D3D12_BLEND to)
{
    D3D12_RENDER_TARGET_BLEND_DESC &blend = pso.BlendState.RenderTarget[0];
    blend.BlendEnable = TRUE;
    blend.SrcBlend = from, blend.DestBlend = to, blend.BlendOp = D3D12_BLEND_OP_ADD;
    blend.SrcBlendAlpha = blend.DestBlendAlpha = D3D12_BLEND_ONE, blend.BlendOpAlpha = D3D12_BLEND_OP_ADD;
}
struct UseViews { // 一个渲染目标视图、深度视图的堆
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_CPU_DESCRIPTOR_HANDLE at[12] = {};
    bool open(ID3D12Device *device, D3D12_DESCRIPTOR_HEAP_TYPE type)
    {
        D3D12_DESCRIPTOR_HEAP_DESC desc = {};
        desc.Type = type;
        desc.NumDescriptors = 12;
        if (FAILED(device->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&heap)))) return false;
        for (UINT i = 0; i < 12; i++) at[i].ptr = heap->GetCPUDescriptorHandleForHeapStart().ptr + i * (SIZE_T)device->GetDescriptorHandleIncrementSize(type);
        return true;
    }
    ~UseViews()
    {
        if (heap) heap->Release();
    }
};
static void use_canvas(ID3D12GraphicsCommandList *list, const D3D12_CPU_DESCRIPTOR_HANDLE *targets, UINT count, float width)
{
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, width, 1.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, (LONG)width, 1 };
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->OMSetRenderTargets(count, targets, FALSE, NULL);
}
struct UseKept { // 一轮里建的东西，最后一起放
    std::vector<IUnknown *> kept;
    template <typename T> T *operator()(T *one)
    {
        if (one) kept.push_back(one);
        return one;
    }
    ~UseKept()
    {
        for (; !kept.empty(); kept.pop_back()) kept.back()->Release();
    }
};
static D3D12_SHADER_RESOURCE_VIEW_DESC use_srv(DXGI_FORMAT format, UINT mip, UINT mips, UINT mapping)
{
    D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
    view.Format = format;
    view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    view.Shader4ComponentMapping = mapping ? mapping : D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    view.Texture2D.MostDetailedMip = mip;
    view.Texture2D.MipLevels = mips;
    return view;
}
#define USE_CODE(name) { name, sizeof name }
static const D3D12_SHADER_BYTECODE use_codes[3][5] = {
    { USE_CODE(use_float_buffer_dxil), USE_CODE(use_float_store_dxil), USE_CODE(use_float_picture_dxil), USE_CODE(use_float_attribute_dxil), USE_CODE(use_float_paint_dxil) },
    { USE_CODE(use_uint_buffer_dxil), USE_CODE(use_uint_store_dxil), USE_CODE(use_uint_picture_dxil), USE_CODE(use_uint_attribute_dxil), USE_CODE(use_uint_paint_dxil) },
    { USE_CODE(use_sint_buffer_dxil), USE_CODE(use_sint_store_dxil), USE_CODE(use_sint_picture_dxil), USE_CODE(use_sint_attribute_dxil), USE_CODE(use_sint_paint_dxil) },
};
static const D3D12_SHADER_BYTECODE use_whole = USE_CODE(use_whole_dxil), use_seen = USE_CODE(use_seen_dxil), use_geometry = USE_CODE(use_geometry_dxil);
enum { USE_BUFFER, USE_STORE, USE_PICTURE, USE_ATTRIBUTE, USE_PAINT };

// ---- 清屏和后面那趟画（wash.hlsl，v5-72）----
// 清屏可以并进后面那趟画的「载入」里，也可以单独做；清的先后、清到哪一层哪一级、哪种格式、深度还是模板，读回来都看得见。
// 画的都是往上加（混合 ONE、ONE）：清早了、清晚了、清了不该清的，数都不对
enum { WASH_ADD, WASH_ADD_SRGB, WASH_TWO, WASH_LESS, WASH_PUT, WASH_GET, WASH_SPOIL, WASH_LAY, WASH_DEEP, WASH_PIPELINES };
struct Wash {
    ID3D12Device *device;
    Submit gpu;
    UseViews rtv, dsv;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipelines[WASH_PIPELINES] = {}, *look = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Resource *array = NULL, *other = NULL, *loose = NULL, *volume = NULL, *deep = NULL, *big = NULL, *numbers = NULL, *readback = NULL, *shade = NULL;
    HRESULT closed = S_OK;
    DWORD waited = 0;
    // 渲染目标视图：0 array 三层都看（头一级）、1 array 第 1 层、2 array 第 0 层、3 other、4 loose 按 UNORM、5 loose 按 SRGB、6 array 第 0 层的第 1 级、7 volume 第 1、2 片
    enum { ALL, LAYER1, LAYER0, OTHER, LINEAR, SRGB, MIP1, SLICES };
    bool open(ID3D12Device *d)
    {
        device = d;
        if (!gpu.open(d, D3D12_COMMAND_LIST_TYPE_DIRECT) || !rtv.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !dsv.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) || !heaps.open(d, 2)) return false;
        if (FAILED(d->CreateRootSignature(0, wash_band_dxil, sizeof wash_band_dxil, IID_PPV_ARGS(&root)))) return false;
        for (UINT i = 0; i < WASH_PIPELINES; i++) {
            const D3D12_SHADER_BYTECODE ps = i == WASH_TWO ? D3D12_SHADER_BYTECODE USE_CODE(wash_two_dxil) : i == WASH_PUT ? D3D12_SHADER_BYTECODE USE_CODE(wash_put_dxil)
                                             : i == WASH_GET ? D3D12_SHADER_BYTECODE USE_CODE(wash_get_dxil) : i == WASH_DEEP ? D3D12_SHADER_BYTECODE USE_CODE(wash_deep_dxil)
                                             : D3D12_SHADER_BYTECODE USE_CODE(wash_flat_dxil);
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, USE_CODE(wash_band_dxil), ps, i == WASH_ADD_SRGB ? DXGI_FORMAT_R8G8B8A8_UNORM_SRGB : DXGI_FORMAT_R8G8B8A8_UNORM);
            if (i < WASH_PUT) use_blend(pso, D3D12_BLEND_ONE, D3D12_BLEND_ONE);
            if (i == WASH_TWO) pso.NumRenderTargets = 2, pso.RTVFormats[1] = DXGI_FORMAT_R8G8B8A8_UNORM;
            if (i == WASH_SPOIL) pso.VS = USE_CODE(wash_spoil_dxil);
            if (i >= WASH_LAY) { // 一个写深度，一个拿只读的深度视图测、又当贴图读
                pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
                pso.DepthStencilState.DepthEnable = TRUE;
                pso.DepthStencilState.DepthWriteMask = i == WASH_LAY ? D3D12_DEPTH_WRITE_MASK_ALL : D3D12_DEPTH_WRITE_MASK_ZERO;
                pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
            }
            if (i == WASH_LESS) {
                pso.DSVFormat = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
                pso.DepthStencilState.DepthEnable = TRUE;
                pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
                pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
                pso.DepthStencilState.StencilEnable = TRUE;
                pso.DepthStencilState.StencilReadMask = pso.DepthStencilState.StencilWriteMask = 0xff;
                pso.DepthStencilState.FrontFace = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_COMPARISON_FUNC_EQUAL };
                pso.DepthStencilState.BackFace = pso.DepthStencilState.FrontFace;
            }
            if (FAILED(d->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipelines[i])))) return false;
        }
        D3D12_COMPUTE_PIPELINE_STATE_DESC compute = {};
        compute.pRootSignature = root;
        compute.CS = USE_CODE(wash_look_dxil);
        if (FAILED(d->CreateComputePipelineState(&compute, IID_PPV_ARGS(&look)))) return false;
        const D3D12_RESOURCE_STATES drawn = D3D12_RESOURCE_STATE_RENDER_TARGET;
        const D3D12_RESOURCE_FLAGS flag = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        array = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 3, 2, flag), drawn);
        other = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 1, 1, flag), drawn);
        loose = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_TYPELESS, 16, 16, 1, 1, flag), drawn);
        volume = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 4, 1, flag), drawn);
        big = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1, flag), drawn);
        deep = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 16, 16, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL),
                             D3D12_RESOURCE_STATE_DEPTH_WRITE);
        numbers = make_buffer(d, D3D12_HEAP_TYPE_DEFAULT, 16384, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        readback = make_buffer(d, D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        shade = make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_TYPELESS, 16, 16, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL),
                              D3D12_RESOURCE_STATE_DEPTH_WRITE);
        if (!array || !other || !loose || !volume || !deep || !big || !numbers || !readback || !shade) return false;
        auto view = [&](UINT at, ID3D12Resource *resource, DXGI_FORMAT format, UINT mip, UINT first, UINT count) {
            D3D12_RENDER_TARGET_VIEW_DESC desc = {};
            desc.Format = format;
            if (resource == volume) desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE3D, desc.Texture3D = { mip, first, count };
            else if (resource == array) desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY, desc.Texture2DArray = { mip, first, count, 0 };
            else desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
            d->CreateRenderTargetView(resource, &desc, rtv.at[at]);
        };
        const DXGI_FORMAT usual = DXGI_FORMAT_R8G8B8A8_UNORM;
        view(ALL, array, usual, 0, 0, 3), view(LAYER1, array, usual, 0, 1, 1), view(LAYER0, array, usual, 0, 0, 1), view(OTHER, other, usual, 0, 0, 1);
        view(LINEAR, loose, usual, 0, 0, 1), view(SRGB, loose, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, 0, 0, 1), view(MIP1, array, usual, 1, 0, 1), view(SLICES, volume, usual, 0, 0, 4);
        d->CreateDepthStencilView(deep, NULL, dsv.at[0]);
        D3D12_DEPTH_STENCIL_VIEW_DESC tested = {}; // shade：1 写得了的，2 只读的
        tested.Format = DXGI_FORMAT_D32_FLOAT;
        tested.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
        d->CreateDepthStencilView(shade, &tested, dsv.at[1]);
        tested.Flags = D3D12_DSV_FLAG_READ_ONLY_DEPTH;
        d->CreateDepthStencilView(shade, &tested, dsv.at[2]);
        const D3D12_SHADER_RESOURCE_VIEW_DESC read = use_srv(DXGI_FORMAT_R32_FLOAT, 0, 1, 0);
        D3D12_CPU_DESCRIPTOR_HANDLE second = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        second.ptr += heaps.step;
        d->CreateShaderResourceView(shade, &read, second);
        const D3D12_SHADER_RESOURCE_VIEW_DESC seen = use_srv(usual, 0, 1, 0);
        d->CreateShaderResourceView(other, &seen, heaps.shown->GetCPUDescriptorHandleForHeapStart());
        if (FAILED(d->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return false;
        // 开头都清成 0x40，后面看得出「该留着的留没留」
        for (UINT i : { ALL, OTHER, LINEAR, MIP1, SLICES }) clear(i, 0x40);
        view(SLICES, volume, usual, 0, 1, 2); // 视图在录的时候就读走了：上面清的是四片，往后是第 1、2 片
        prepare();
        return true;
    }
    void prepare()
    {
        list->SetGraphicsRootSignature(root);
        list->SetComputeRootSignature(root);
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetGraphicsRootUnorderedAccessView(1, numbers->GetGPUVirtualAddress());
        list->SetComputeRootUnorderedAccessView(1, numbers->GetGPUVirtualAddress());
        list->SetComputeRootDescriptorTable(2, heaps.gpu(0));
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        screen(16);
    }
    void screen(float size)
    {
        const D3D12_VIEWPORT viewport = { 0, 0, size, size, 0, 1 };
        const D3D12_RECT scissor = { 0, 0, (LONG)size, (LONG)size };
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
    }
    void clear(UINT view, UINT red) // 红是给的数，绿是它加 1，蓝、透明 0
    {
        const float colour[4] = { (float)red / 255, (float)(red + 1) / 255, 0, 0 };
        list->ClearRenderTargetView(rtv.at[view], colour, 0, NULL);
    }
    void target(UINT view, bool with_depth = false) { list->OMSetRenderTargets(1, &rtv.at[view], FALSE, with_depth ? &dsv.at[0] : NULL); }
    void band(UINT pipeline, UINT red, float left = -1, float right = 0, float depth = 0, UINT turns = 0)
    {
        const struct { float colour[4], left, right, depth; UINT turns; } k = { { (float)red / 255, 0, (float)red / 255, 0 }, left, right, depth, turns };
        list->SetPipelineState(pipelines[pipeline]);
        list->SetGraphicsRoot32BitConstants(0, 8, &k, 0);
        list->DrawInstanced(4, 1, 0, 0);
    }
    void run() // 交了、等完、接着录
    {
        closed = list->Close();
        waited = gpu.run(list);
        gpu.allocator->Reset();
        list->Reset(gpu.allocator, NULL);
        prepare();
    }
    void say(const char *name, ID3D12Resource *resource, UINT first, UINT count, const char *more = "") // 每个子资源（三维的每片）：左边、右边一个像素，和不等于这两个的有几个
    {
        Staged staged;
        barrier(list, resource, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        const bool ok = stage_readback(device, list, resource, first, count, staged);
        barrier(list, resource, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        run();
        char text[400] = "";
        if (ok && !waited && SUCCEEDED(staged.buffer->Map(0, NULL, (void **)&staged.mapped)) && staged.mapped) {
            for (UINT i = 0; i < count; i++)
                for (UINT z = 0; z < staged.layouts[i].Footprint.Depth; z++) {
                    const UINT wide = staged.layouts[i].Footprint.Width;
                    UINT a, b, odd = 0;
                    memcpy(&a, staged.at(i, z, 1) + 4, 4), memcpy(&b, staged.at(i, z, 1) + (wide - 2) * 4, 4);
                    for (UINT y = 0; y < staged.rows[i]; y++)
                        for (UINT x = 0; x < wide; x++) odd += memcmp(staged.at(i, z, y) + x * 4, x < wide / 2 ? &a : &b, 4) != 0;
                    snprintf(text + strlen(text), sizeof text - strlen(text), " %08x,%08x+%u", a, b, odd);
                }
            staged.buffer->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu%s%s removed=%08lx", closed, waited, text, more, device->GetDeviceRemovedReason());
    }
    ~Wash()
    {
        for (IUnknown *one : { (IUnknown *)list, (IUnknown *)look, (IUnknown *)root, (IUnknown *)array, (IUnknown *)other, (IUnknown *)loose, (IUnknown *)volume, (IUnknown *)deep,
                               (IUnknown *)big, (IUnknown *)numbers, (IUnknown *)readback, (IUnknown *)shade })
            if (one) one->Release();
        for (ID3D12PipelineState *one : pipelines)
            if (one) one->Release();
    }
};
static void wash_tests(ID3D12Device *device)
{
    Wash w;
    if (!w.open(device)) {
        line("wash_setup", "failed");
        return;
    }
    ID3D12GraphicsCommandList *list = w.list;
    // 清了接着画；裁剪、视口缩得很小，清的还是整张
    const D3D12_RECT tiny = { 0, 0, 16, 2 };
    list->RSSetScissorRects(1, &tiny);
    w.target(Wash::OTHER), w.clear(Wash::OTHER, 0x10), w.screen(16), w.band(WASH_ADD, 0x01);
    w.say("wash_then_draw", w.other, 0, 1);
    // 连清两遍：后一遍算数。画了、清、再画：先画的没了
    w.target(Wash::OTHER), w.clear(Wash::OTHER, 0x10), w.clear(Wash::OTHER, 0x20), w.band(WASH_ADD, 0x01);
    w.say("wash_twice", w.other, 0, 1);
    w.target(Wash::OTHER), w.band(WASH_ADD, 0x05), w.clear(Wash::OTHER, 0x10), w.band(WASH_ADD, 0x01, 0, 1);
    w.say("wash_between", w.other, 0, 1);
    // 清三层，再清第 1 层，画第 1 层；反过来清
    w.clear(Wash::ALL, 0x10), w.clear(Wash::LAYER1, 0x20), w.target(Wash::LAYER1), w.band(WASH_ADD, 0x01);
    w.say("wash_layer_last", w.array, 0, 6);
    w.clear(Wash::LAYER1, 0x20), w.clear(Wash::ALL, 0x10), w.target(Wash::LAYER1), w.band(WASH_ADD, 0x01);
    w.say("wash_layer_first", w.array, 0, 6);
    // 清三层，再清第 0 层，不画：同一个起点，层数不一样
    w.clear(Wash::ALL, 0x10), w.clear(Wash::LAYER0, 0x20);
    w.say("wash_layer_fewer", w.array, 0, 6);
    // 只清第 1 层，照三层的视图画（只画到第 0 层）；清三层，照三层的视图画；清第 0 层，照三层的视图画
    w.clear(Wash::LAYER1, 0x30), w.target(Wash::ALL), w.band(WASH_ADD, 0x01);
    w.say("wash_layer_apart", w.array, 0, 6);
    w.clear(Wash::ALL, 0x30), w.target(Wash::ALL), w.band(WASH_ADD, 0x01);
    w.say("wash_layers_whole", w.array, 0, 6);
    w.clear(Wash::LAYER0, 0x50), w.target(Wash::ALL), w.band(WASH_ADD, 0x01);
    w.say("wash_layer_part", w.array, 0, 6);
    // 清第 1 级，画头一级；清头一级（三层），画第 1 级
    w.clear(Wash::MIP1, 0x60), w.target(Wash::LAYER0), w.band(WASH_ADD, 0x01);
    w.say("wash_mip_other", w.array, 0, 6);
    w.clear(Wash::ALL, 0x10), w.target(Wash::MIP1), w.screen(8), w.band(WASH_ADD, 0x01), w.screen(16);
    w.say("wash_mip_small", w.array, 0, 6);
    // 三维纹理的第 1、2 片：清了画（画到第 1 片）
    w.clear(Wash::SLICES, 0x10), w.target(Wash::SLICES), w.band(WASH_ADD, 0x01);
    w.say("wash_volume", w.volume, 0, 1);
    // 同一张纹理两种格式的视图：照 UNORM 清，照 SRGB 画一条黑的上去，数不该变；反过来，清的数要先换成 SRGB 的
    w.clear(Wash::LINEAR, 0x60), w.target(Wash::SRGB), w.band(WASH_ADD_SRGB, 0);
    w.say("wash_linear_srgb", w.loose, 0, 1);
    w.clear(Wash::SRGB, 0x60), w.target(Wash::LINEAR), w.band(WASH_ADD, 0);
    w.say("wash_srgb_linear", w.loose, 0, 1);
    // 两个目标，只清后一个；一个目标清了，画到另一个，回头再画它
    {
        const D3D12_CPU_DESCRIPTOR_HANDLE both[2] = { w.rtv.at[Wash::LINEAR], w.rtv.at[Wash::OTHER] };
        w.clear(Wash::LINEAR, 0x20), w.run();
        w.clear(Wash::OTHER, 0x10), list->OMSetRenderTargets(2, both, FALSE, NULL), w.band(WASH_TWO, 0x04);
        w.say("wash_two_kept", w.loose, 0, 1);
        w.say("wash_two_cleared", w.other, 0, 1);
    }
    w.clear(Wash::OTHER, 0x10), w.target(Wash::LINEAR), w.clear(Wash::LINEAR, 0x20), w.band(WASH_ADD, 0x01), w.target(Wash::OTHER), w.band(WASH_ADD, 0x02);
    w.say("wash_apart_first", w.other, 0, 1);
    w.say("wash_apart_second", w.loose, 0, 1);
    // 清了不画：下一条列表再画
    w.clear(Wash::OTHER, 0x10), w.run(), w.target(Wash::OTHER), w.band(WASH_ADD, 0x01);
    w.say("wash_next_list", w.other, 0, 1);
    // 清了给计算着色器读，再画
    w.clear(Wash::OTHER, 0x10);
    barrier(list, w.other, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    list->SetPipelineState(w.look), list->Dispatch(16, 16, 1);
    barrier(list, w.other, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    w.target(Wash::OTHER), w.band(WASH_ADD, 0x01);
    barrier(list, w.numbers, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(w.readback, 0, w.numbers, 0, 1024);
    barrier(list, w.numbers, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    w.run();
    {
        char seen[64] = "";
        const UINT *v = NULL;
        if (SUCCEEDED(w.readback->Map(0, NULL, (void **)&v)) && v) {
            UINT same = 0;
            for (UINT i = 0; i < 256; i++) same += v[i] == v[0];
            snprintf(seen, sizeof seen, " looked=%08x,%u", v[0], same);
            w.readback->Unmap(0, NULL);
        }
        w.say("wash_looked", w.other, 0, 1, seen);
    }
    // 清了拷走，再清再画：拷走的是头一遍的
    w.clear(Wash::OTHER, 0x10);
    barrier(list, w.other, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, w.loose, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST);
    list->CopyResource(w.loose, w.other);
    barrier(list, w.loose, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET);
    barrier(list, w.other, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    w.clear(Wash::OTHER, 0x20), w.target(Wash::OTHER), w.band(WASH_ADD, 0x01);
    w.say("wash_copied", w.loose, 0, 1);
    w.say("wash_copied_again", w.other, 0, 1);
    // 深度 0.5、模板 7：左边画上（0x01）；只清深度：模板还在，整条画上（0x02）；只清模板成 3：深度还是 0.9，远的画不上（0x40）、近的画得上（0x08）；
    // 先后各清一样再画（0x10）。颜色一直加着
    const D3D12_CLEAR_FLAGS D = D3D12_CLEAR_FLAG_DEPTH, T = D3D12_CLEAR_FLAG_STENCIL;
    w.clear(Wash::OTHER, 0), w.target(Wash::OTHER, true);
    list->ClearDepthStencilView(w.dsv.at[0], D | T, 0.5f, 7, 0, NULL), list->OMSetStencilRef(7), w.band(WASH_LESS, 0x01, -1, 0, 0.25f);
    list->ClearDepthStencilView(w.dsv.at[0], D, 1, 99, 0, NULL), w.band(WASH_LESS, 0x02, -1, 1, 0.875f);
    list->ClearDepthStencilView(w.dsv.at[0], T, 0, 3, 0, NULL), list->OMSetStencilRef(3), w.band(WASH_LESS, 0x40, -1, 1, 0.9375f), w.band(WASH_LESS, 0x08, 0, 1, 0.5f);
    list->ClearDepthStencilView(w.dsv.at[0], T, 0, 5, 0, NULL), list->ClearDepthStencilView(w.dsv.at[0], D, 1, 0, 0, NULL), list->OMSetStencilRef(5), w.band(WASH_LESS, 0x10, -1, 1, 0.96875f);
    w.say("wash_depth", w.other, 0, 1);
    // 遮挡查询开着的时候清：清的不算数。清完马上采时间戳也不碍着
    {
        ID3D12QueryHeap *heap = NULL;
        D3D12_QUERY_HEAP_DESC desc = { D3D12_QUERY_HEAP_TYPE_OCCLUSION, 1, 0 };
        device->CreateQueryHeap(&desc, IID_PPV_ARGS(&heap));
        w.target(Wash::OTHER), w.band(WASH_ADD, 0);
        list->BeginQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, 0);
        w.clear(Wash::OTHER, 0x10), w.band(WASH_ADD, 0x01);
        list->EndQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, 0);
        list->ResolveQueryData(heap, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, w.readback, 0);
        w.run();
        char seen[40] = "";
        const UINT64 *v = NULL;
        if (SUCCEEDED(w.readback->Map(0, NULL, (void **)&v)) && v) snprintf(seen, sizeof seen, " counted=%llu", (unsigned long long)v[0]), w.readback->Unmap(0, NULL);
        w.say("wash_counted", w.other, 0, 1, seen);
        // 查询中间放一道屏障，前后各画一半：两边都算
        w.target(Wash::OTHER);
        list->BeginQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, 0);
        w.band(WASH_PUT, 0, -1, 0, 0, 3);
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        list->ResourceBarrier(1, &between);
        w.band(WASH_PUT, 0, 0, 1, 0, 3);
        list->EndQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, 0);
        list->ResolveQueryData(heap, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, w.readback, 0);
        w.run();
        if (SUCCEEDED(w.readback->Map(0, NULL, (void **)&v)) && v) snprintf(seen, sizeof seen, " counted=%llu", (unsigned long long)v[0]), w.readback->Unmap(0, NULL);
        w.say("wash_counted_between", w.other, 0, 1, seen);
        heap->Release();
    }
    // 清了深度，转成又能测又能读，拿只读的深度视图接着画，着色器读的就是这一张（文档「D3D12_RESOURCE_STATES」许可 DEPTH_READ 和
    // PIXEL_SHADER_RESOURCE 合着用）：读到的是刚清的，不是上一条列表清的。再来一遍，这回读的是刚画上去的
    {
        const D3D12_RESOURCE_STATES both = D3D12_RESOURCE_STATE_DEPTH_READ | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        list->ClearDepthStencilView(w.dsv.at[1], D, 0.5f, 0, 0, NULL), w.run();
        for (UINT drawn = 0; drawn < 2; drawn++) {
            if (drawn) list->OMSetRenderTargets(1, &w.rtv.at[Wash::OTHER], FALSE, &w.dsv.at[1]), w.band(WASH_LAY, 0x10, -1, 1, 0.25f);
            else list->ClearDepthStencilView(w.dsv.at[1], D, 0.75f, 0, 0, NULL);
            barrier(list, w.shade, D3D12_RESOURCE_STATE_DEPTH_WRITE, both);
            list->OMSetRenderTargets(1, &w.rtv.at[Wash::OTHER], FALSE, &w.dsv.at[2]);
            list->SetGraphicsRootDescriptorTable(2, w.heaps.gpu(1)), w.band(WASH_DEEP, 0, -1, 1);
            barrier(list, w.shade, both, D3D12_RESOURCE_STATE_DEPTH_WRITE);
            w.say(drawn ? "wash_read_drawn" : "wash_read_depth", w.other, 0, 1);
        }
    }
    // 同一段堆里叠着放的两张，轮着清（文档「CreatePlacedResource」：别名屏障以后，清过就能用）：最后清的是哪张，读出来就是哪张的
    {
        const D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 16, 16, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        D3D12_HEAP_DESC room = {};
        room.SizeInBytes = 1 << 20;
        room.Properties.Type = D3D12_HEAP_TYPE_DEFAULT;
        room.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES;
        ID3D12Heap *heap = NULL;
        ID3D12Resource *two[2] = {};
        if (SUCCEEDED(device->CreateHeap(&room, IID_PPV_ARGS(&heap))) &&
            SUCCEEDED(device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&two[0]))) &&
            SUCCEEDED(device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&two[1])))) {
            for (UINT i = 0; i < 2; i++) device->CreateRenderTargetView(two[i], NULL, w.rtv.at[8 + i]);
            for (UINT i = 0; i < 3; i++) {
                D3D12_RESOURCE_BARRIER swap = {};
                swap.Type = D3D12_RESOURCE_BARRIER_TYPE_ALIASING;
                swap.Aliasing = { i ? two[(i + 1) % 2] : NULL, two[i % 2] };
                list->ResourceBarrier(1, &swap);
                w.clear(8 + i % 2, 0x10 + i * 0x10);
            }
            w.say("wash_alias", two[0], 0, 1);
        }
        for (IUnknown *one : { (IUnknown *)two[0], (IUnknown *)two[1], (IUnknown *)heap })
            if (one) one->Release();
    }
}
// 一趟画里前一条往缓冲里写、后一条读别的像素写的，中间放了屏障（文档「ResourceBarrier」：UAV 屏障前面的写完了后面的才开始）。
// Metal 一图块一图块地做，同一个编码器里后一条画会先读到别的图块还没写的；渲染目标又设了一遍的、没再设的各一行
static void wash_between_draws(ID3D12Device *device)
{
    Wash w;
    if (!w.open(device)) return;
    ID3D12GraphicsCommandList *list = w.list;
    D3D12_CPU_DESCRIPTOR_HANDLE big = w.rtv.at[Wash::SLICES];
    device->CreateRenderTargetView(w.big, NULL, big);
    w.run(); // 换视图以前，开头清的先做完
    for (UINT again = 0; again < 2; again++) {
        const UINT turns = 2000 + again; // 两回写的数不一样，读到上一回的也看得出来
        w.screen(64);
        list->OMSetRenderTargets(1, &big, FALSE, NULL);
        w.clear(Wash::SLICES, 0);
        w.band(WASH_PUT, 0, -1, 1, 0, turns);
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        between.UAV.pResource = w.numbers;
        list->ResourceBarrier(1, &between);
        if (again) list->OMSetRenderTargets(1, &big, FALSE, NULL);
        w.band(WASH_GET, 0, -1, 1, 0, turns);
        w.say(again ? "wash_write_read_set" : "wash_write_read", w.big, 0, 1);
    }
    // 反过来：缓冲先单独填好，一趟里前一条画读、放屏障、后一条画在顶点着色器里把它写成 0：前一条读到的还是原来的
    for (UINT again = 0; again < 2; again++) {
        const UINT turns = 2010 + again;
        w.screen(64);
        list->OMSetRenderTargets(1, &big, FALSE, NULL);
        w.band(WASH_PUT, 0, -1, 1, 0, turns);
        w.run();
        w.screen(64);
        list->OMSetRenderTargets(1, &big, FALSE, NULL);
        w.clear(Wash::SLICES, 0);
        w.band(WASH_GET, 0, -1, 1, 0, turns);
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        between.UAV.pResource = w.numbers;
        list->ResourceBarrier(1, &between);
        if (again) list->OMSetRenderTargets(1, &big, FALSE, NULL);
        list->SetPipelineState(w.pipelines[WASH_SPOIL]);
        list->DrawInstanced(4096, 1, 0, 0);
        w.say(again ? "wash_read_write_set" : "wash_read_write", w.big, 0, 1);
    }
}
// 时间戳按号记账：挨着采的可以是同一个时刻，号重采、和别的号交错着来，每一号都得是它最后一次采的时刻。
// 照固定的乱序采 64 个号、交 12 条列表，每次采之前有时有活、有时没有；最后按「最后一次采的先后」排好，时刻不许倒退，隔着活的要往前走
static void stamp_tests(ID3D12Device *device)
{
    Wash w;
    ID3D12QueryHeap *heap = NULL;
    const D3D12_QUERY_HEAP_DESC desc = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 64, 0 };
    if (!w.open(device) || FAILED(device->CreateQueryHeap(&desc, IID_PPV_ARGS(&heap)))) return;
    ID3D12GraphicsCommandList *list = w.list;
    UINT last[64] = {}, worked[64] = {}, turn = 0, work = 0, seed = 7;
    auto next = [&](UINT under) { return seed = seed * 1103515245 + 12345, (seed >> 16) % under; };
    auto stamp = [&](UINT i) { list->EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, i), last[i] = ++turn, worked[i] = work; };
    auto spin = [&] {
        w.target(Wash::OTHER), w.band(WASH_ADD, 0x01), work++;
    };
    for (UINT i = 0; i < 64; i++) stamp(i); // 一口气全采：都合得到一起
    UINT backward = 0, still = 0, moved = 0, zero = 0;
    UINT64 before[64] = {};
    for (UINT round = 0; round < 12; round++) {
        for (UINT i = 0; i < 40; i++) {
            if (next(3) == 0) spin();
            stamp(next(round % 3 == 2 ? 4 : 64)); // 有的轮次老是那几个号
        }
        list->ResolveQueryData(heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 40, w.readback, 0); // 分两段解析，后一段从中间起
        list->ResolveQueryData(heap, D3D12_QUERY_TYPE_TIMESTAMP, 40, 24, w.readback, 40 * 8);
        w.run();
        const UINT64 *v = NULL;
        if (FAILED(w.readback->Map(0, NULL, (void **)&v)) || !v) break;
        for (UINT a = 0; a < 64; a++) {
            zero += !v[a];
            if (last[a] <= turn - 40) moved += v[a] != before[a] && round; // 这一轮没采的号：数不该变
            for (UINT b = 0; b < 64; b++) {
                if (last[a] >= last[b]) continue;
                backward += v[a] > v[b];
                still += v[a] == v[b] && worked[b] - worked[a] > 8;
            }
        }
        memcpy(before, v, sizeof before);
        w.readback->Unmap(0, NULL);
    }
    line("stamp_order", "zero=%u backward=%u still=%u moved=%u removed=%08lx", zero, backward, still, moved, device->GetDeviceRemovedReason());
    heap->Release();
}

// 时间戳隔着命令列表：每条列表头尾各采一次，中间夹着只采时间的列表，几张一起交。数本身不比，比的是先后、中间有活的不许一样
static void stamp_list_tests(ID3D12Device *device)
{
    const UINT LISTS = 12;
    Wash w;
    ID3D12QueryHeap *heaps[2] = {};
    const D3D12_QUERY_HEAP_DESC desc = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 64, 0 };
    ID3D12CommandAllocator *allocators[LISTS] = {};
    ID3D12GraphicsCommandList *lists[LISTS] = {}, *first = NULL;
    ID3D12Resource *back = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!w.open(device) || !back) return;
    first = w.list;
    for (ID3D12QueryHeap *&h : heaps)
        if (FAILED(device->CreateQueryHeap(&desc, IID_PPV_ARGS(&h)))) return;
    for (UINT i = 0; i < LISTS; i++)
        if (FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocators[i]))) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocators[i], NULL, IID_PPV_ARGS(&lists[i]))))
            return;
    const auto stamp = [](ID3D12GraphicsCommandList *list, ID3D12QueryHeap *heap, UINT i) { list->EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, i); };
    const auto spin = [&](ID3D12GraphicsCommandList *list) {
        w.list = list;
        w.prepare();
        w.target(Wash::OTHER);
        for (UINT i = 0; i < 4; i++) w.band(WASH_ADD, 0x01);
        w.list = first;
    };
    const auto wait = [&] {
        w.gpu.queue->Signal(w.gpu.fence, ++w.gpu.value);
        w.gpu.fence->SetEventOnCompletion(w.gpu.value, NULL);
    };
    const auto again = [&](UINT i) { allocators[i]->Reset(), lists[i]->Reset(allocators[i], NULL); };
    const UINT64 *v = NULL;
    // 一：活、只采时间、活、只采时间……一起交，最后一条解析
    UINT backward = 0, still = 0, zero = 0;
    for (UINT round = 0; round < 6; round++) {
        ID3D12CommandList *all[LISTS];
        for (UINT i = 0; i < LISTS; i++) {
            stamp(lists[i], heaps[0], i * 2);
            if (i % 2 == 0) spin(lists[i]);
            stamp(lists[i], heaps[0], i * 2 + 1);
            if (i == LISTS - 1) lists[i]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, LISTS * 2, back, 0);
            lists[i]->Close();
            all[i] = lists[i];
        }
        if (round % 2) w.gpu.queue->ExecuteCommandLists(LISTS, all); // 一次全交，或者一条一条交
        else
            for (ID3D12CommandList *one : all) w.gpu.queue->ExecuteCommandLists(1, &one);
        wait();
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < LISTS * 2; i++) zero += !v[i], backward += i && v[i] < v[i - 1];
            for (UINT i = 0; i < LISTS; i += 2) still += v[i * 2 + 1] == v[i * 2];
            back->Unmap(0, NULL);
        }
        for (UINT i = 0; i < LISTS; i++) again(i);
    }
    line("stamp_lists", "zero=%u backward=%u still=%u", zero, backward, still);
    // 二：每条都采同一号、各自解析到各自的地方，中间不等：后一条的不许盖掉前一条的
    UINT same = 0, wrong = 0;
    for (UINT round = 0; round < 10; round++) {
        for (UINT i = 0; i < LISTS; i++) {
            spin(lists[i]);
            stamp(lists[i], heaps[1], 5);
            lists[i]->ResolveQueryData(heaps[1], D3D12_QUERY_TYPE_TIMESTAMP, 5, 1, back, i * 8);
            lists[i]->Close();
            ID3D12CommandList *one = lists[i];
            w.gpu.queue->ExecuteCommandLists(1, &one);
        }
        wait();
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 1; i < LISTS; i++) same += v[i] == v[i - 1], wrong += v[i] < v[i - 1];
            back->Unmap(0, NULL);
        }
        for (UINT i = 0; i < LISTS; i++) again(i);
    }
    line("stamp_ring", "same=%u backward=%u", same, wrong);
    // 三：两条只采时间的列表，前一条做完、歇一会儿再交后一条：隔了多久就是多久
    UINT64 ticks = 0;
    w.gpu.queue->GetTimestampFrequency(&ticks);
    stamp(lists[0], heaps[0], 0), stamp(lists[0], heaps[1], 0);
    stamp(lists[1], heaps[0], 1), stamp(lists[1], heaps[1], 1); // 两个查询堆交替
    for (UINT i = 0; i < 2; i++) lists[1]->ResolveQueryData(heaps[i], D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, back, i * 16);
    for (UINT i = 0; i < 2; i++) {
        lists[i]->Close();
        ID3D12CommandList *one = lists[i];
        w.gpu.queue->ExecuteCommandLists(1, &one);
        wait();
        if (!i) Sleep(60);
    }
    if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
        const auto enough = [&](UINT64 a, UINT64 b) { return b > a && (b - a) * 1000 / (ticks ? ticks : 1) >= 40; };
        line("stamp_apart", "first=%d second=%d", enough(v[0], v[1]), enough(v[2], v[3]));
        back->Unmap(0, NULL);
    }
    const auto send = [&](std::initializer_list<UINT> which) { // 一次交几条
        ID3D12CommandList *all[LISTS];
        UINT n = 0;
        for (UINT i : which) lists[i]->Close(), all[n++] = lists[i];
        w.gpu.queue->ExecuteCommandLists(n, all);
    };
    // 前一条尾巴上采、中间一条有活但什么都不采、后一条开头又采：两次不是一个时刻。前一条全是拷贝，后一条开头就采：采得到
    UINT stuck = 0, empty = 0, turned = 0;
    for (UINT round = 0; round < 100; round++) {
        for (UINT i = 4; i < 9; i++) again(i);
        spin(lists[4]), stamp(lists[4], heaps[0], 0);
        for (UINT i = 0; i < 4; i++) spin(lists[5]);
        stamp(lists[6], heaps[0], 1);
        stamp(lists[7], heaps[0], 2);
        for (UINT i = 0; i < 3; i++) lists[7]->CopyBufferRegion(back, 1024, w.numbers, 0, 256);
        stamp(lists[8], heaps[0], 3), spin(lists[8]), stamp(lists[8], heaps[0], 4);
        lists[8]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 5, back, 0);
        send({ 4, 5, 6, 7, 8 }), wait();
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) break;
        stuck += v[1] <= v[0];
        for (UINT i = 0; i < 5; i++) empty += !v[i], turned += i && v[i] < v[i - 1];
        back->Unmap(0, NULL);
    }
    line("stamp_between", "zero=%u backward=%u still=%u", empty, turned, stuck);
    // 交一条列表以前先看一眼显卡的钟：列表里采到的不会比那还早（前一条做没做完、隔多久都一样）
    UINT too_early = 0;
    ID3D12Resource *hidden = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    const D3D12_QUERY_HEAP_DESC other = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 1024, 0 };
    ID3D12QueryHeap *large = NULL;
    device->CreateQueryHeap(&other, IID_PPV_ARGS(&large));
    for (UINT round = 0; hidden && round < 150; round++) {
        for (UINT i = 4; i < 7; i++) again(i);
        spin(lists[4]), stamp(lists[4], heaps[0], 0), stamp(lists[5], heaps[0], 1);
        lists[6]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, back, 0);
        lists[6]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, hidden, 0); // 先到默认堆再拷出来的也一样
        barrier(lists[6], hidden, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        lists[6]->CopyBufferRegion(back, 16, hidden, 0, 16);
        barrier(lists[6], hidden, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        send({ 4 });
        LARGE_INTEGER from, now, second;
        QueryPerformanceFrequency(&second), QueryPerformanceCounter(&from);
        do QueryPerformanceCounter(&now);
        while ((now.QuadPart - from.QuadPart) * 1000000 / second.QuadPart < round * 7 % 600);
        UINT64 gpu_clock = 0, cpu_clock = 0;
        w.gpu.queue->GetClockCalibration(&gpu_clock, &cpu_clock);
        if (large && round % 30 == 29) { // 中间在别的查询堆里采很多号：前面的格子收走了，那一刻也不能变
            again(7);
            for (UINT i = 0; i < other.Count; i++) lists[7]->CopyBufferRegion(back, 1024, w.numbers, 0, 4), stamp(lists[7], large, i);
            send({ 5 }), wait(), send({ 7 });
        } else {
            send({ 5 });
        }
        wait(); // 等它跑完再解析：在显卡上解析刚采的，偶尔读到格子里的旧数（手册 v5-38，还没补）
        send({ 6 }), wait();
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) break;
        too_early += (v[1] < gpu_clock) + (v[3] < gpu_clock);
        back->Unmap(0, NULL);
    }
    if (large) large->Release();
    line("stamp_not_before", "early=%u", too_early);
    // 前一条尾巴上采、后一条开头采，后一条又特别长（几十万条只改状态的命令，编它要十来毫秒）：
    // 那十来毫秒不许算成显卡在忙。门槛 4 毫秒：显卡歇着的话，交出去到醒过来开始做要一毫秒上下。
    // 别的程序的活插进这一段也会变长（七份一起跑，12 回里有过 2 回），所以过 4 回才算；算进去的话是 12 回里 7 回
    // 解析到默认堆的（同一条列表末尾解析、后一条列表解析，都不先等它跑完）也得一样：回读那份说 1 号比 0 号晚，它不能说是同一刻
    UINT too_long = 0, bare = 0;
    for (UINT round = 0; hidden && round < 12; round++) {
        again(4), again(5), again(6);
        w.list = lists[4], w.prepare(), w.target(Wash::OTHER);
        for (UINT i = 0; i <= round * 2; i++) w.band(WASH_PUT, 0, -1, 1, 0, 30000 + i);
        w.list = first;
        stamp(lists[4], heaps[0], 0);
        lists[5]->SetComputeRootSignature(w.root);
        stamp(lists[5], heaps[0], 1);
        lists[5]->CopyBufferRegion(back, 1024, w.numbers, 0, 4);
        stamp(lists[5], heaps[0], 2);
        for (UINT i = 0; i < 600000; i++) lists[5]->SetComputeRoot32BitConstant(0, i, i % 8);
        lists[5]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, hidden, 0);
        lists[6]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 3, back, 0);
        lists[6]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, hidden, 16);
        barrier(lists[6], hidden, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        lists[6]->CopyBufferRegion(back, 32, hidden, 0, 32);
        barrier(lists[6], hidden, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        send({ 4, 5 }), send({ 6 }), wait();
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) break;
        too_long += (double)(v[2] - v[1]) / (double)ticks > 0.004;
        bare += v[1] > v[0] ? (v[5] == v[4]) + (v[7] == v[6]) : 0;
        back->Unmap(0, NULL);
    }
    if (hidden) hidden->Release();
    line("stamp_encode", "long=%u bare=%u", too_long > 4, bare);
    // 四：一次建很多查询堆，每个采一次；放掉再建一批，还建得出
    UINT made = 0, dead = 0, late = 0;
    for (UINT batch = 0; batch < 2; batch++) {
        ID3D12QueryHeap *many[48] = {};
        const D3D12_QUERY_HEAP_DESC large = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 8192, 0 };
        again(0);
        for (UINT i = 0; i < 48; i++) {
            made += SUCCEEDED(device->CreateQueryHeap(&large, IID_PPV_ARGS(&many[i])));
            if (!many[i]) continue;
            spin(lists[0]);
            stamp(lists[0], many[i], 8191 - i);
            lists[0]->ResolveQueryData(many[i], D3D12_QUERY_TYPE_TIMESTAMP, 8191 - i, 1, back, i * 8);
        }
        lists[0]->Close();
        ID3D12CommandList *one = lists[0];
        w.gpu.queue->ExecuteCommandLists(1, &one);
        wait();
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < 48; i++) dead += !v[i], late += i && v[i] <= v[i - 1];
            back->Unmap(0, NULL);
        }
        for (ID3D12QueryHeap *h : many)
            if (h) h->Release();
    }
    line("stamp_heaps", "made=%u dead=%u late=%u", made, dead, late);
    // 一条接一条地交、中间不等，每条把同样 64 个号重采一遍、解析到自己的地方：格子不够转也不许拿还没读走的来用
    ID3D12Resource *wide_back = make_buffer(device, D3D12_HEAP_TYPE_READBACK, LISTS * 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    if (wide_back) {
        UINT hole = 0, back_ward = 0;
        for (UINT i = 0; i < LISTS; i++) {
            again(i), spin(lists[i]);
            for (UINT k = 0; k < 64; k++) lists[i]->CopyBufferRegion(back, 2048 + k * 4, w.numbers, 0, 4), stamp(lists[i], heaps[1], k);
            lists[i]->ResolveQueryData(heaps[1], D3D12_QUERY_TYPE_TIMESTAMP, 0, 64, wide_back, i * 512);
            lists[i]->Close();
        }
        for (UINT i = 0; i < LISTS; i++) {
            ID3D12CommandList *one = lists[i];
            w.gpu.queue->ExecuteCommandLists(1, &one);
        }
        wait();
        if (SUCCEEDED(wide_back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < LISTS * 64; i++) hole += !v[i], back_ward += i && v[i] < v[i - 1];
            wide_back->Unmap(0, NULL);
        }
        // 建一个查询堆、采 64 个、放掉，来 40 回：放掉的格子要还回来
        for (UINT round = 0; round < 40; round++) {
            ID3D12QueryHeap *brief = NULL;
            const D3D12_QUERY_HEAP_DESC small = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 64, 0 };
            if (FAILED(device->CreateQueryHeap(&small, IID_PPV_ARGS(&brief)))) break;
            again(0);
            for (UINT k = 0; k < 64; k++) lists[0]->CopyBufferRegion(back, 2048 + k * 4, w.numbers, 0, 4), stamp(lists[0], brief, k);
            lists[0]->ResolveQueryData(brief, D3D12_QUERY_TYPE_TIMESTAMP, 0, 64, wide_back, 0);
            send({ 0 }), wait();
            if (SUCCEEDED(wide_back->Map(0, NULL, (void **)&v)) && v) {
                for (UINT i = 0; i < 64; i++) hole += !v[i], back_ward += i && v[i] < v[i - 1];
                wide_back->Unmap(0, NULL);
            }
            brief->Release();
        }
        line("stamp_busy", "holes=%u backward=%u", hole, back_ward);
        wide_back->Release();
    }
    // 五：最早采八个，再采两万四千个不同的号（每个只采一次，都得留着），最后把最早那八个又解析一遍：还是原来的数；三个堆各抽 64 个，
    // 一份解析到回读缓冲、一份先到默认堆再拷出来，两份一样
    UINT64 early[8] = {};
    const UINT ROUNDS = 24, EACH = 1024;
    ID3D12Resource *far_away = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12QueryHeap *wide[3] = {};
    const D3D12_QUERY_HEAP_DESC many = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, ROUNDS * EACH / 3, 0 };
    for (ID3D12QueryHeap *&h : wide) device->CreateQueryHeap(&many, IID_PPV_ARGS(&h));
    if (far_away && wide[0] && wide[1] && wide[2]) {
        UINT back_ward = 0, changed = 0, moved_away = 0, holes = 0;
        for (UINT round = 0; round < ROUNDS + 2; round++) {
            const bool last = round == ROUNDS + 1;
            const UINT base = (round - 1) * EACH, in = base % many.Count;
            again(1);
            for (UINT i = 0; !round && i < 8; i++) spin(lists[1]), stamp(lists[1], heaps[0], 40 + i);
            for (UINT i = 0; round && !last && i < EACH; i++) {
                lists[1]->CopyBufferRegion(far_away, 1024 + i % 64 * 4, w.numbers, 0, 4);
                stamp(lists[1], wide[base / many.Count], in + i);
            }
            if (round && !last) lists[1]->ResolveQueryData(wide[base / many.Count], D3D12_QUERY_TYPE_TIMESTAMP, in + 500, 24, back, 1024);
            else lists[1]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 40, 8, back, round ? 256 : 0);
            if (last) {
                for (UINT h = 0; h < 3; h++) {
                    lists[1]->ResolveQueryData(wide[h], D3D12_QUERY_TYPE_TIMESTAMP, 4000 + h, 64, back, 1024 + h * 512);
                    lists[1]->ResolveQueryData(wide[h], D3D12_QUERY_TYPE_TIMESTAMP, 4000 + h, 64, far_away, 2048 + h * 512);
                }
                lists[1]->ResolveQueryData(heaps[0], D3D12_QUERY_TYPE_TIMESTAMP, 40, 8, far_away, 64);
                barrier(lists[1], far_away, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
                lists[1]->CopyBufferRegion(back, 512, far_away, 64, 64);
                lists[1]->CopyBufferRegion(back, 2560, far_away, 2048, 1536);
            }
            lists[1]->Close();
            ID3D12CommandList *one = lists[1];
            w.gpu.queue->ExecuteCommandLists(1, &one);
            wait();
            if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) break;
            for (UINT i = 0; !round && i < 8; i++) early[i] = v[i], holes += !v[i];
            for (UINT i = 1; round && !last && i < 24; i++) back_ward += v[128 + i] < v[127 + i], holes += !v[128 + i];
            for (UINT i = 0; last && i < 8; i++) changed += v[32 + i] != early[i], moved_away += v[64 + i] != early[i];
            for (UINT i = 0; last && i < 192; i++) holes += !v[128 + i], moved_away += v[320 + i] != v[128 + i], back_ward += i && v[128 + i] < v[127 + i];
            back->Unmap(0, NULL);
        }
        line("stamp_many", "holes=%u backward=%u changed=%u default=%u removed=%08lx", holes, back_ward, changed, moved_away, device->GetDeviceRemovedReason());
    }
    for (ID3D12QueryHeap *h : wide)
        if (h) h->Release();
    if (far_away) far_away->Release();
    for (UINT i = 0; i < LISTS; i++) lists[i]->Release(), allocators[i]->Release();
    for (ID3D12QueryHeap *h : heaps) h->Release();
    back->Release();
}

// 采时间戳、推围栏、上屏、推围栏、一条只采时间的列表、推围栏（一帧的头尾常这样）：围栏只往前走，最后停在 3
static void stamp_present(ID3D12Device *device, IDXGIFactory4 *factory)
{
    Wash w;
    WNDCLASSW window_class = {};
    window_class.lpfnWndProc = DefWindowProcW;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"keainie_probe_stamp";
    RegisterClassW(&window_class);
    HWND window = CreateWindowExW(0, window_class.lpszClassName, L"keainie probe", WS_OVERLAPPEDWINDOW, 40, 30, 200, 150, NULL, NULL, window_class.hInstance, NULL);
    ShowWindow(window, SW_SHOWNOACTIVATE);
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain1 *chain = NULL;
    ID3D12QueryHeap *heap = NULL;
    ID3D12Fence *fence = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12GraphicsCommandList *second = NULL;
    const D3D12_QUERY_HEAP_DESC two = { D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 2, 0 };
    HANDLE reached = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (window && w.open(device) && SUCCEEDED(factory->CreateSwapChainForHwnd(w.gpu.queue, window, &desc, NULL, NULL, &chain)) &&
        SUCCEEDED(device->CreateQueryHeap(&two, IID_PPV_ARGS(&heap))) && SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence))) &&
        SUCCEEDED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator))) &&
        SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, NULL, IID_PPV_ARGS(&second)))) {
        UINT short_of = 0, waits = 0;
        HRESULT shown = S_OK;
        second->Close();
        for (UINT round = 0; round < 4; round++) { // 头一回要编上屏的管线，慢，撞不上
            w.target(Wash::OTHER);
            for (UINT i = 0; i < 4; i++) w.band(WASH_PUT, 0, -1, 1, 0, 60000); // 显卡要忙上几毫秒，别长到它以为卡死了
            w.list->EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 0), w.list->Close();
            allocator->Reset(), second->Reset(allocator, NULL);
            second->EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 1), second->Close();
            ID3D12CommandList *one = w.list, *other = second;
            const UINT64 value = round * 3;
            w.gpu.queue->ExecuteCommandLists(1, &one), w.gpu.queue->Signal(fence, value + 1);
            shown = chain->Present(0, 0);
            w.gpu.queue->Signal(fence, value + 2);
            w.gpu.queue->ExecuteCommandLists(1, &other), w.gpu.queue->Signal(fence, value + 3);
            fence->SetEventOnCompletion(value + 3, reached);
            waits += WaitForSingleObject(reached, 5000) != WAIT_OBJECT_0;
            Sleep(60); // 后面还有没有人把它改小
            short_of += fence->GetCompletedValue() != value + 3;
            w.gpu.allocator->Reset(), w.list->Reset(w.gpu.allocator, NULL), w.prepare();
        }
        line("stamp_present", "present=%08lx wait=%u short=%u value=%llu", shown, waits, short_of, (unsigned long long)fence->GetCompletedValue());
    } else {
        line("stamp_present", "failed");
    }
    CloseHandle(reached);
    for (IUnknown *one : { (IUnknown *)chain, (IUnknown *)heap, (IUnknown *)fence, (IUnknown *)second, (IUnknown *)allocator })
        if (one) one->Release();
    DestroyWindow(window);
}

// 几次计算之间没隔屏障，谁先做由显卡定（line_up.hlsl，v5-72）：短的、长的交错着，每次的根常量、写的地方、表都不一样，直接的、间接的都有；
// 隔着屏障的一次要看得见前面全部、后面的要看得见它。做完每一格的数是定死的
static void line_up_tests(ID3D12Device *device)
{
    const UINT SLOTS = 40;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipelines[19] = {};
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12CommandSignature *signature = NULL;
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    ID3D12Resource *data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 1024, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, WRITE),
                   *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    UINT words[64] = {};
    for (UINT i = 0; i < 32; i++) words[i] = 5 + i * 3; // 表里读的数
    words[32] = words[33] = words[34] = 1;              // 间接算的一条参数
    ID3D12Resource *given = upload_bytes(device, words, sizeof words);
    D3D12_INDIRECT_ARGUMENT_DESC argument = {};
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH;
    D3D12_COMMAND_SIGNATURE_DESC indirect = {};
    indirect.ByteStride = 12, indirect.NumArgumentDescs = 1, indirect.pArgumentDescs = &argument;
    ID3D12Resource *passed = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, WRITE);
    bool ok = data && readback && given && passed && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 33) &&
              SUCCEEDED(device->CreateRootSignature(0, line_up_light_dxil, sizeof line_up_light_dxil, IID_PPV_ARGS(&root))) &&
              SUCCEEDED(device->CreateCommandSignature(&indirect, NULL, IID_PPV_ARGS(&signature)));
    const D3D12_SHADER_BYTECODE codes[19] = { USE_CODE(line_up_light_dxil), USE_CODE(line_up_heavy_dxil), USE_CODE(line_up_twice_dxil), USE_CODE(line_up_peek_dxil),
                                             USE_CODE(line_up_peek_next_dxil), USE_CODE(line_up_peek_same_dxil),
                                             USE_CODE(line_up_peek_gate_dxil), USE_CODE(line_up_peek_free_dxil), USE_CODE(line_up_peek_ids_dxil), USE_CODE(line_up_peek_turn_dxil),
                                             USE_CODE(line_up_peek_more_dxil), USE_CODE(line_up_peek_two_dxil), USE_CODE(line_up_peek_path_dxil), USE_CODE(line_up_peek_array_dxil),
                                             USE_CODE(line_up_peek_fine_dxil), USE_CODE(line_up_peek_once_dxil), USE_CODE(line_up_peek_loop_dxil),
                                             USE_CODE(line_up_peek_other_dxil), USE_CODE(line_up_peek_both_dxil) };
    for (UINT i = 0; ok && i < 19; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = codes[i];
        ok = SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipelines[i])));
    }
    if (!ok || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line("line_up", "setup failed");
        return;
    }
    for (UINT i = 0; i < 33; i++) {
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
        view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        view.Buffer.FirstElement = i % 32, view.Buffer.NumElements = 1;
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)i * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        device->CreateShaderResourceView(i < 32 ? given : passed, &view, at);
    }
    D3D12_RESOURCE_BARRIER between = {};
    between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    const D3D12_GPU_VIRTUAL_ADDRESS to = data->GetGPUVirtualAddress();
    UINT seed = 11;
    auto next = [&](UINT under) { return seed = seed * 1103515245 + 12345, (seed >> 16) % under; };
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetComputeRootSignature(root);
    const BYTE nothing[1024] = {};
    ID3D12Resource *zeros = upload_bytes(device, nothing, sizeof nothing);
    barrier(list, data, WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
    list->CopyBufferRegion(data, 0, zeros, 0, sizeof nothing);
    barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
    for (UINT round = 0; round < 4; round++) {
        UINT kind = 2, table = 0;
        list->SetComputeRootSignature(root); // 重复设同一个：设好的还在
        for (UINT i = 0; i < 60; i++) {
            // 每次只改几样，没改的照上一次的
            const UINT want = i < 3 ? 0 : next(5) == 0;
            if (want != kind) kind = want, list->SetPipelineState(pipelines[kind]);
            if (next(2) || !i) table = next(32), list->SetComputeRootDescriptorTable(2, heaps.gpu(table));
            const UINT slot = next(SLOTS / 2);
            if (next(3) == 0 || !i) list->SetComputeRootUnorderedAccessView(1, to + (next(2) ? SLOTS * 2 : 0)); // 前一半或者后一半
            if (next(3) || !i) list->SetComputeRoot32BitConstant(0, slot, 0);
            if (next(3)) list->SetComputeRoot32BitConstant(0, 1 + next(50) + round * 60, 1);
            if (next(2) || !i) list->SetComputeRoot32BitConstant(0, 40 + next(200), 2);
            if (next(3)) list->Dispatch(1, 1, 1);
            else list->ExecuteIndirect(signature, 1, given, 128, NULL, 0);
        }
        list->ResourceBarrier(1, &between);
        list->SetPipelineState(pipelines[2]);
        list->SetComputeRootUnorderedAccessView(1, to);
        list->SetComputeRoot32BitConstant(0, SLOTS, 3);
        list->Dispatch(1, 1, 1);
        list->ResourceBarrier(1, &between);
    }
    // 短的往第 200 格写，长的读第 200 格、写到第 201 格，中间漏放了屏障。规范没说谁先谁后（所以只当 info_ 打），可是很多程序漏了也没事，
    // 我们自己挪次序时不许把长的挪到前面去：看见的得是短的写完的
    list->SetPipelineState(pipelines[0]), list->SetComputeRootDescriptorTable(2, heaps.gpu(0));
    const struct { const char *name; UINT first, slot, count, look, also, more; } looks[16] = { // 短的写哪格；长的 slot、count；看哪格（加上另一格）；照次序做比短的写的大多少
        { "info_line_up_peek", 200, 201, 200, 201, 255, 0 }, { "info_line_up_peek_next", 211, 0, 210, 210, 200, 0 }, { "info_line_up_peek_same", 220, 220, 221, 221, 255, 0 },
        { "info_line_up_peek_gate", 230, 230, 0, 230, 255, 0 }, { "info_line_up_peek_free", 232, 232, 0, 232, 255, 0 }, { "info_line_up_peek_ids", 234, 234, 235, 235, 200, 0 },
        { "info_line_up_peek_turn", 236, 236, 0, 236, 255, 0 }, { "info_line_up_peek_more", 238, 238, 0, 238, 255, 0 }, { "info_line_up_peek_two", 240, 240, 241, 240, 241, 70 },
        { "info_line_up_peek_path", 242, 242, 0, 242, 255, 0 }, { "info_line_up_peek_array", 244, 244, 2, 244, 255, 299 }, { "info_line_up_peek_fine", 246, 246, 0, 246, 255, 92 },
        { "info_line_up_peek_once", 248, 248, 2, 248, 255, 299 }, { "info_line_up_peek_loop", 250, 250, 0, 250, 255, 0 },
        { "info_line_up_peek_other", 252, 252, 253, 252, 253, 0 }, { "info_line_up_peek_both", 202, 202, 203, 202, 203, 107 } };
    for (UINT i = 0; i < 16; i++) {
        const UINT first_one[4] = { looks[i].first, 7, 40, 0 }, second_one[2] = { looks[i].slot, 7 };
        list->SetPipelineState(pipelines[0]), list->SetComputeRoot32BitConstants(0, 4, first_one, 0), list->Dispatch(1, 1, 1);
        list->SetPipelineState(pipelines[3 + i]), list->SetComputeRoot32BitConstants(0, 2, second_one, 0);
        list->SetComputeRoot32BitConstant(0, looks[i].count, 3), list->Dispatch(1, 1, 1);
        list->ResourceBarrier(1, &between);
    }
    // 短的写进另一个缓冲，放好屏障，长的拿它当只读的读：隔着屏障，长的不许先做
    const UINT second[4] = { 0, 9, 40, 0 }, third[4] = { 204, 1, 40, 0 };
    list->SetPipelineState(pipelines[0]), list->SetComputeRootUnorderedAccessView(1, passed->GetGPUVirtualAddress());
    list->SetComputeRoot32BitConstants(0, 4, second, 0), list->Dispatch(1, 1, 1);
    barrier(list, passed, WRITE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    list->SetPipelineState(pipelines[1]), list->SetComputeRootUnorderedAccessView(1, to), list->SetComputeRootDescriptorTable(2, heaps.gpu(32));
    list->SetComputeRoot32BitConstants(0, 4, third, 0), list->Dispatch(1, 1, 1);
    barrier(list, data, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, data, 0, 1024);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    char text[600] = "";
    const UINT *v = NULL;
    if (!waited && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        for (UINT i = 0; i < SLOTS; i++) snprintf(text + strlen(text), sizeof text - strlen(text), "%s%u", i ? "," : "", v[i]);
        for (const auto &one : looks) line(one.name, "right=%u seen=%u", v[200] + one.more, v[one.look] + v[one.also]); // 第 200 格：短的写的；第 255 格一直是 0
        line("line_up_read", "%u", v[204]);
        readback->Unmap(0, NULL);
    }
    line("line_up", "close=%08lx wait=%lu %s removed=%08lx", closed, waited, text, device->GetDeviceRemovedReason());
    for (IUnknown *one : { (IUnknown *)list, (IUnknown *)signature, (IUnknown *)zeros, (IUnknown *)given, (IUnknown *)passed, (IUnknown *)readback, (IUnknown *)data, (IUnknown *)root })
        if (one) one->Release();
    for (ID3D12PipelineState *one : pipelines)
        if (one) one->Release();
}

static void format_uses(ID3D12Device *device)
{
    // 认不得的格式：真 Windows 答失败的号和答什么（不只是标志全 0）
    char unknown[1200] = "";
    for (UINT f = 0; f < 256; f++) {
        D3D12_FEATURE_DATA_FORMAT_SUPPORT asked = { (DXGI_FORMAT)f, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
        HRESULT hr = device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &asked, sizeof asked);
        if (FAILED(hr)) snprintf(unknown + strlen(unknown), sizeof unknown - strlen(unknown), hr == E_FAIL ? " %u" : " %u:%lx", f, hr);
    }
    line("format_failed", "%s", unknown[0] ? unknown + 1 : "none");

    UseKept all;
    ID3D12RootSignature *root = NULL, *smooth = NULL;
    HRESULT hr = device->CreateRootSignature(0, use_float_buffer_dxil, sizeof use_float_buffer_dxil, IID_PPV_ARGS(&root));
    {
        // 和着色器里写的一样，只把采样器换成线性的
        D3D12_DESCRIPTOR_RANGE ranges[2] = {};
        ranges[0].RangeType = D3D12_DESCRIPTOR_RANGE_TYPE_UAV;
        ranges[1].RangeType = D3D12_DESCRIPTOR_RANGE_TYPE_SRV;
        ranges[0].NumDescriptors = ranges[1].NumDescriptors = 2;
        ranges[1].OffsetInDescriptorsFromTableStart = 2;
        D3D12_ROOT_PARAMETER table = {};
        table.ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        table.DescriptorTable.NumDescriptorRanges = 2;
        table.DescriptorTable.pDescriptorRanges = ranges;
        D3D12_STATIC_SAMPLER_DESC sampler = {};
        sampler.Filter = D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT;
        sampler.AddressU = sampler.AddressV = sampler.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
        sampler.MaxAnisotropy = 1;
        sampler.MaxLOD = D3D12_FLOAT32_MAX;
        D3D12_ROOT_SIGNATURE_DESC desc = { 1, &table, 1, &sampler, D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT };
        ID3DBlob *blob = NULL, *errors = NULL;
        if (SUCCEEDED(D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors)))
            device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&smooth));
        if (blob) blob->Release();
        if (errors) errors->Release();
    }
    all(root), all(smooth);
    ID3D12PipelineState *compute[3][3] = {}, *filtered = NULL;
    HRESULT made = S_OK;
    for (UINT i = 0; root && smooth && i < 10; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = i == 9 ? smooth : root;
        pso.CS = i == 9 ? use_codes[0][USE_PICTURE] : use_codes[i / 3][i % 3];
        ID3D12PipelineState **out = i == 9 ? &filtered : &compute[i / 3][i % 3];
        HRESULT one = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(out));
        if (FAILED(one)) made = one;
        all(*out);
    }
    line("use_setup", "root=%08lx smooth=%d pipelines=%08lx", hr, smooth != NULL, made);
    if (!root || !smooth || FAILED(made)) return;

    for (const UseCase &c : use_cases) {
        const DXGI_FORMAT format = (DXGI_FORMAT)c.format, stored_as = c.resource ? (DXGI_FORMAT)c.resource : format;
        const bool plain = !c.resource && !c.mapping, unused = c.format == 88 || c.format == 93;
        D3D12_FEATURE_DATA_FORMAT_SUPPORT asked = { format, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
        device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &asked, sizeof asked);
        auto can = [&](UINT first, UINT second) { return ((UINT)asked.Support1 & first) == first && ((UINT)asked.Support2 & second) == second; };
        char name[60], end[40] = "";
        snprintf(end, sizeof end, c.resource ? "%u_in_%u" : c.mapping ? "%u_reversed" : "%u", c.format, c.resource);
        enum { VERTEX, BUFFER, STORE, LOAD, SAMPLE, TARGET, BLEND, USES };
        static const char *const uses[USES] = { "vertex", "buffer", "store", "load", "sample", "target", "blend" };
        // 标志的数照文档「D3D12_FORMAT_SUPPORT1」「D3D12_FORMAT_SUPPORT2」
        const bool able[USES] = { can(0x2, 0), can(0x1 | 0x100, 0), can(0x1 | 0x2000000, 0x80), can(0x20 | 0x100 | 0x1000, 0), can(0x20 | 0x200 | 0x1000, 0), can(0x20 | 0x4000, 0), can(0x20 | 0x8000, 0) };
        const bool wanted[USES] = { plain, plain, plain && c.format != 91 && c.format != 93, true, c.kind == 0, !c.mapping, c.kind == 0 && !c.mapping };
        char said[USES][420] = {};

        UseKept keep;
        Submit gpu;
        ClearHeaps heaps;
        UseViews rtv;
        ID3D12GraphicsCommandList *list = NULL;
        BYTE bytes[96 + 16];
        for (UINT i = 0; i < sizeof bytes; i++) bytes[i] = i < c.bytes ? 0xEE : use_byte(c.format, i - c.bytes); // 头一个元素是垫的，视图从第二个起
        ID3D12Resource *data = keep(upload_bytes(device, bytes, sizeof bytes));
        memset(bytes, 0xEE, sizeof bytes);
        ID3D12Resource *fill = keep(upload_bytes(device, bytes, sizeof bytes));
        ID3D12Resource *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 1024, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *stored = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 96, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 1024 + 96, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        if (!data || !fill || !answer || !stored || !readback || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 16) || !rtv.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line("use_resources", "%s failed", end);
            return;
        }
        // 四张表：类型缓冲读、类型缓冲写、点采样、线性采样。u0 每张表指 answer 的一段，用不着的格子放空视图
        auto srv = [&](UINT i, ID3D12Resource *resource, const D3D12_SHADER_RESOURCE_VIEW_DESC *desc) {
            D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
            at.ptr += (SIZE_T)i * heaps.step;
            device->CreateShaderResourceView(resource, desc, at);
        };
        for (UINT t = 0; t < 4; t++) {
            D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
            view.Format = DXGI_FORMAT_R32_TYPELESS;
            view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
            view.Buffer.FirstElement = t * 64;
            view.Buffer.NumElements = 64;
            view.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
            heaps.view(device, t * 4, answer, view);
            view.Format = DXGI_FORMAT_R32_UINT;
            view.Buffer.FirstElement = 0;
            view.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_NONE;
            heaps.view(device, t * 4 + 1, NULL, view);
            D3D12_SHADER_RESOURCE_VIEW_DESC none = typed_srv(DXGI_FORMAT_R32_UINT, 0, 4), blank = use_srv(DXGI_FORMAT_R32_UINT, 0, 1, 0);
            srv(t * 4 + 2, NULL, &none);
            srv(t * 4 + 3, NULL, &blank);
        }
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetGraphicsRootSignature(root);
        list->SetComputeRootSignature(root);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        Staged up, filled, vertex_back[2], paint_back[2];
        HRESULT pipelines[4] = {}; // 顶点、夹几何着色器的、画、混合
        // 顶点属性：直接画一遍，夹一个原样转发的几何着色器再画一遍
        if (wanted[VERTEX] && able[VERTEX])
            for (UINT g = 0; g < 2; g++) {
                const D3D12_INPUT_ELEMENT_DESC layout = { "A", 0, format, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 };
                D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, use_codes[c.kind][USE_ATTRIBUTE], use_seen, DXGI_FORMAT_R32G32B32A32_UINT);
                if (g) pso.GS = use_geometry;
                pso.InputLayout = { &layout, 1 };
                ID3D12PipelineState *pipeline = NULL;
                pipelines[g] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
                ID3D12Resource *target = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_UINT, 4, 1, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                                                            D3D12_RESOURCE_STATE_RENDER_TARGET));
                if (!keep(pipeline) || !target) continue;
                device->CreateRenderTargetView(target, NULL, rtv.at[g]);
                D3D12_VERTEX_BUFFER_VIEW vertices = { data->GetGPUVirtualAddress(), (UINT)sizeof bytes, c.bytes };
                const float clear[4] = { 77, 77, 77, 77 };
                list->ClearRenderTargetView(rtv.at[g], clear, 0, NULL);
                list->SetPipelineState(pipeline);
                list->IASetVertexBuffers(0, 1, &vertices);
                use_canvas(list, &rtv.at[g], 1, 4);
                list->DrawInstanced(4, 4, 0, 1); // 从第 1 个实例起：跳过垫的那个元素
                barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
                stage_readback(device, list, target, 0, 1, vertex_back[g]);
            }
        // 类型缓冲：视图从第 1 个元素起，看 4 个
        if (wanted[BUFFER] && able[BUFFER]) {
            const D3D12_SHADER_RESOURCE_VIEW_DESC view = typed_srv(format, 1, 4);
            srv(2, data, &view);
            list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
            list->SetPipelineState(compute[c.kind][USE_BUFFER]);
            list->Dispatch(1, 1, 1);
        }
        list->CopyBufferRegion(stored, 0, fill, 0, 96);
        barrier(list, stored, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        if (wanted[STORE] && able[STORE]) {
            D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
            view.Format = format;
            view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
            view.Buffer.FirstElement = 1;
            view.Buffer.NumElements = 4;
            heaps.view(device, 5, stored, view);
            list->SetComputeRootDescriptorTable(0, heaps.gpu(4));
            list->SetPipelineState(compute[c.kind][USE_STORE]);
            list->Dispatch(1, 1, 1);
        }
        // 贴图：4 个像素宽、两级 mip，第 0 级取和点采样（不换格式的不给描述，看整个资源），第 1 级（两个像素）线性采样
        if (able[LOAD] || (wanted[SAMPLE] && able[SAMPLE])) {
            ID3D12Resource *picture = keep(make_resource(
                device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, stored_as, 4, 1, 1, 2, c.writable ? D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS : D3D12_RESOURCE_FLAG_NONE),
                D3D12_RESOURCE_STATE_COPY_DEST));
            if (picture) {
                stage_upload(device, list, picture, 0, 2, up, [&](UINT mip, UINT, UINT, UINT b) { return use_byte(c.format, b + mip * c.bytes); });
                barrier(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
                const D3D12_SHADER_RESOURCE_VIEW_DESC first = use_srv(format, 0, 2, c.mapping), second = use_srv(format, 1, 1, c.mapping);
                srv(11, picture, plain ? NULL : &first);
                srv(15, picture, &second);
                list->SetComputeRootDescriptorTable(0, heaps.gpu(8));
                list->SetPipelineState(compute[c.kind][USE_PICTURE]);
                list->Dispatch(1, 1, 1);
                if (c.kind == 0) {
                    list->SetComputeRootSignature(smooth);
                    list->SetComputeRootDescriptorTable(0, heaps.gpu(12));
                    list->SetPipelineState(filtered);
                    list->Dispatch(1, 1, 1);
                }
            }
        }
        // 渲染目标：先不混合画一遍，再加上去画一遍
        if (wanted[TARGET] && able[TARGET]) {
            D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
            if (c.writable) flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            ID3D12Resource *target = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, stored_as, 4, 1, 1, 1, flags), D3D12_RESOURCE_STATE_RENDER_TARGET));
            D3D12_RENDER_TARGET_VIEW_DESC view = {};
            view.Format = format;
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
            if (target) device->CreateRenderTargetView(target, &view, rtv.at[2]);
            for (UINT b = 0; target && b < (wanted[BLEND] && able[BLEND] ? 2u : 1u); b++) {
                D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, use_whole, use_codes[c.kind][USE_PAINT], format);
                if (b) use_blend(pso, D3D12_BLEND_ONE, D3D12_BLEND_ONE);
                ID3D12PipelineState *pipeline = NULL;
                pipelines[2 + b] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
                if (!keep(pipeline)) continue;
                list->SetPipelineState(pipeline);
                use_canvas(list, &rtv.at[2], 1, 4);
                list->DrawInstanced(3, 1, 0, 0);
                barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
                stage_readback(device, list, target, 0, 1, paint_back[b]);
                barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
            }
        }
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier(list, stored, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, answer, 0, 1024);
        list->CopyBufferRegion(readback, 1024, stored, 0, 96);
        HRESULT closed = list->Close();
        DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        list->Release();
        HRESULT removed = device->GetDeviceRemovedReason();

        const BYTE *back = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&back)) && back) {
            const size_t room = sizeof said[0];
            const UINT srgb = c.format == 29 || c.format == 91 || c.format == 93 ? 5 : 0; // sRGB 换出来的数各家差一点（文档许可），只看前 7 位
            use_numbers(said[BUFFER], room, (const int *)back, srgb);
            use_hex(said[STORE], room, back + 1024, c.bytes, 6, unused);
            use_numbers(said[LOAD], room, (const int *)(back + 512), srgb);
            snprintf(said[SAMPLE], room, "point=");
            use_numbers(said[SAMPLE], room, (const int *)(back + 512 + 64), srgb);
            snprintf(said[SAMPLE] + strlen(said[SAMPLE]), room - strlen(said[SAMPLE]), " linear=");
            use_numbers(said[SAMPLE], room, (const int *)(back + 768 + 64), 5); // 混的权重各家位数不同
            readback->Unmap(0, NULL);
        }
        for (UINT g = 0; g < 2; g++) {
            const UINT use = g ? BLEND : TARGET;
            if (vertex_back[g].buffer && SUCCEEDED(vertex_back[g].buffer->Map(0, NULL, (void **)&vertex_back[g].mapped)) && vertex_back[g].mapped) {
                if (!g) use_numbers(said[VERTEX], sizeof said[VERTEX], (const int *)vertex_back[0].at(0, 0, 0), 0);
                else {
                    char other[200] = "";
                    use_numbers(other, sizeof other, (const int *)vertex_back[1].at(0, 0, 0), 0);
                    bool same = !strcmp(other, said[VERTEX]);
                    snprintf(said[VERTEX] + strlen(said[VERTEX]), sizeof said[VERTEX] - strlen(said[VERTEX]), " gs=%s", same ? "same" : other);
                }
                vertex_back[g].buffer->Unmap(0, NULL);
            } else if (FAILED(pipelines[g])) snprintf(said[VERTEX] + strlen(said[VERTEX]), sizeof said[VERTEX] - strlen(said[VERTEX]), "%spipeline=%08lx", g ? " gs=" : "", pipelines[g]);
            if (paint_back[g].buffer && SUCCEEDED(paint_back[g].buffer->Map(0, NULL, (void **)&paint_back[g].mapped)) && paint_back[g].mapped) {
                use_hex(said[use], sizeof said[use], paint_back[g].at(0, 0, 0), c.bytes, 4, unused);
                paint_back[g].buffer->Unmap(0, NULL);
            } else if (FAILED(pipelines[2 + g])) snprintf(said[use], sizeof said[use], "pipeline=%08lx", pipelines[2 + g]);
        }
        for (UINT u = 0; u < USES; u++) {
            if (!wanted[u]) continue;
            snprintf(name, sizeof name, "use_%s_%s", uses[u], end);
            char trouble[80] = "";
            if (FAILED(closed) || waited || FAILED(removed)) snprintf(trouble, sizeof trouble, " close=%08lx wait=%lu removed=%08lx", closed, waited, removed);
            if (able[u]) line(name, "%s%s", said[u], trouble);
            else line(name, "no");
        }
        if (FAILED(removed)) return;
    }
}

// 目标里没有透明度的格式（B8G8R8X8）混合时拿 DEST_ALPHA 做因子：该当 1 算，存着的那个字节不算数。清成透明度 0 再画；带透明度的两种做对照
static void format_alpha(ID3D12Device *device)
{
    static const struct { UINT format; D3D12_BLEND from, to; const char *name; } cases[] = {
        { 28, D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_INV_DEST_ALPHA, "28" }, { 87, D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_INV_DEST_ALPHA, "87" },
        { 88, D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_INV_DEST_ALPHA, "88" }, { 93, D3D12_BLEND_DEST_ALPHA, D3D12_BLEND_INV_DEST_ALPHA, "93" },
        { 28, D3D12_BLEND_SRC_ALPHA_SAT, D3D12_BLEND_ZERO, "28_sat" },    { 88, D3D12_BLEND_SRC_ALPHA_SAT, D3D12_BLEND_ZERO, "88_sat" },
        { 88, D3D12_BLEND_INV_DEST_ALPHA, D3D12_BLEND_DEST_ALPHA, "88_back" },
    };
    UseKept all;
    ID3D12RootSignature *root = NULL;
    device->CreateRootSignature(0, use_float_buffer_dxil, sizeof use_float_buffer_dxil, IID_PPV_ARGS(&root));
    if (!all(root)) return;
    for (const auto &c : cases) {
        char name[40], said[80] = "";
        snprintf(name, sizeof name, "use_alpha_%s", c.name);
        UseKept keep;
        Submit gpu;
        UseViews rtv;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12PipelineState *pipeline = NULL;
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, use_whole, use_codes[0][USE_PAINT], (DXGI_FORMAT)c.format);
        use_blend(pso, c.from, c.to);
        HRESULT made = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
        ID3D12Resource *target = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, (DXGI_FORMAT)c.format, 4, 1, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                                                    D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!keep(pipeline) || !target || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !rtv.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
            line(name, "pipeline=%08lx", made);
            continue;
        }
        device->CreateRenderTargetView(target, NULL, rtv.at[0]);
        const float clear[4] = { 0.2f, 0.4f, 0.6f, 0 };
        list->ClearRenderTargetView(rtv.at[0], clear, 0, NULL);
        list->SetGraphicsRootSignature(root);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        use_canvas(list, &rtv.at[0], 1, 4);
        list->DrawInstanced(3, 1, 0, 0);
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, list, target, 0, 1, back);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        list->Release();
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            use_hex(said, sizeof said, back.at(0, 0, 0), 4, 4, c.format == 88 || c.format == 93);
            back.buffer->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu %s", closed, waited, said);
    }
}

// 纹理上的原子：资源直接建成 R32_UINT 的，和建成无类型、视图才是 R32_UINT 的，该一样。64 位的（R32G32 当一个 uint64_t）要设备说行才问，只记不比
static void format_atomics(ID3D12Device *device)
{
    static const struct { const char *name; DXGI_FORMAT resource, view; bool wide, again; } cases[] = {
        { "use_atomic_17_again", DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_R32G32_UINT, true, true }, { "use_atomic_17_in_15_again", DXGI_FORMAT_R32G32_TYPELESS, DXGI_FORMAT_R32G32_UINT, true, true }, // 循环里反复读自己刚写的
        { "use_atomic_42", DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32_UINT, false }, { "use_atomic_42_in_39", DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT, false },
        { "info_use_atomic_17", DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_R32G32_UINT, true }, { "info_use_atomic_17_in_15", DXGI_FORMAT_R32G32_TYPELESS, DXGI_FORMAT_R32G32_UINT, true },
    };
    D3D12_FEATURE_DATA_D3D12_OPTIONS9 options = {};
    ask(device, D3D12_FEATURE_D3D12_OPTIONS9, options);
    UseKept all;
    ID3D12RootSignature *root = NULL;
    device->CreateRootSignature(0, use_count_dxil, sizeof use_count_dxil, IID_PPV_ARGS(&root));
    if (!all(root)) return;
    for (const auto &c : cases) {
        if (c.wide && !options.AtomicInt64OnTypedResourceSupported) {
            line(c.name, "no");
            continue;
        }
        UseKept keep;
        Submit gpu;
        ClearHeaps heaps;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12PipelineState *pipeline = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = c.again ? D3D12_SHADER_BYTECODE USE_CODE(use_again64_dxil) : c.wide ? D3D12_SHADER_BYTECODE USE_CODE(use_count64_dxil) : D3D12_SHADER_BYTECODE USE_CODE(use_count_dxil);
        HRESULT made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)), created = E_FAIL;
        ID3D12Resource *texture = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.resource, 4, 2, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                                                     D3D12_RESOURCE_STATE_UNORDERED_ACCESS, &created));
        if (!keep(pipeline) || !texture || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 4) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
            line(c.name, "pipeline=%08lx texture=%08lx", made, created);
            continue;
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = c.view;
        view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        heaps.view(device, 1, texture, view);
        view = {};
        view.Format = DXGI_FORMAT_R32_UINT;
        view.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        view.Buffer.NumElements = 4;
        heaps.view(device, 0, NULL, view);
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        const D3D12_SHADER_RESOURCE_VIEW_DESC none = typed_srv(DXGI_FORMAT_R32_UINT, 0, 4), blank = use_srv(DXGI_FORMAT_R32_UINT, 0, 1, 0);
        at.ptr += 2 * (SIZE_T)heaps.step;
        device->CreateShaderResourceView(NULL, &none, at);
        at.ptr += heaps.step;
        device->CreateShaderResourceView(NULL, &blank, at);
        const UINT zero[4] = {};
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->ClearUnorderedAccessViewUint(heaps.gpu(1), heaps.cpu(1), texture, zero, 0, NULL);
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        list->ResourceBarrier(1, &between);
        list->SetComputeRootSignature(root);
        list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
        list->Dispatch(1, 1, 1);
        barrier(list, texture, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, list, texture, 0, 1, back);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        list->Release();
        char said[200] = "";
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            for (UINT i = 0; i < 8; i++) {
                const UINT *v = (const UINT *)back.at(0, 0, i / 4) + i % 4 * (c.wide ? 2 : 1);
                if (c.wide) snprintf(said + strlen(said), sizeof said - strlen(said), " %x:%x", v[1], v[0]);
                else snprintf(said + strlen(said), sizeof said - strlen(said), " %u", v[0]);
            }
            back.buffer->Unmap(0, NULL);
        }
        line(c.name, "close=%08lx wait=%lu%s", closed, waited, said);
    }
}

// 深度、带模板的那几族，连同只给视图用的那几种（21、22、46、47），直接拿来建资源行不行（v5-70）：一种格式三个数，
// 什么标志都不带、带 ALLOW_DEPTH_STENCIL、带 ALLOW_RENDER_TARGET；0 是建成，别的是答的错
//   deep_create_<格式的号>
static void deep_create(ID3D12Device *device)
{
    static const UINT formats[] = { 19, 20, 21, 22, 39, 40, 41, 44, 45, 46, 47, 53, 55, 56 };
    for (UINT f : formats) {
        HRESULT hr[3];
        const D3D12_RESOURCE_FLAGS flags[3] = { D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET };
        for (int i = 0; i < 3; i++) {
            D3D12_HEAP_PROPERTIES heap = { D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 1, 1 };
            D3D12_RESOURCE_DESC desc = {};
            desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
            desc.Width = desc.Height = 16;
            desc.DepthOrArraySize = desc.MipLevels = 1;
            desc.Format = (DXGI_FORMAT)f;
            desc.SampleDesc.Count = 1;
            desc.Flags = flags[i];
            ID3D12Resource *made = NULL;
            hr[i] = device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, NULL, IID_PPV_ARGS(&made));
            if (made) made->Release();
        }
        char name[32];
        wsprintfA(name, "deep_create_%u", f);
        line(name, "plain=%08lx depth=%08lx target=%08lx", hr[0], hr[1], hr[2]);
    }
}

// 每种形状答「行」的格式都真的建一张（答了能带 mip 的带两级，答了能当渲染目标的带上那个标志），填进去再读回来；打出来的是建不成、读回来不一样的。
// 深度带模板的那两族（19～22、44～47）只看建得成：分两个平面，摆法各家不同，46、47 里没有意义的那 8 位 WARP 自己读回来就不一样
static void format_shapes(ID3D12Device *device)
{
    static const struct { const char *name; UINT flag; D3D12_RESOURCE_DIMENSION dimension; UINT height; UINT16 depth; bool levels; } shapes[] = {
        { "1d", 0x10, D3D12_RESOURCE_DIMENSION_TEXTURE1D, 1, 2, true }, { "2d", 0x20, D3D12_RESOURCE_DIMENSION_TEXTURE2D, 16, 2, true },
        { "3d", 0x40, D3D12_RESOURCE_DIMENSION_TEXTURE3D, 16, 4, true }, { "cube", 0x80, D3D12_RESOURCE_DIMENSION_TEXTURE2D, 16, 6, false },
    };
    // 11、10 位浮点（26）不放「不是数」，共用指数的（67）只放规整的写法：苹果的显卡拷纹理时这两种不逐位照搬，数一样、写法不同（真 Windows 逐位照搬）
    UINT asking = 0;
    auto pattern = [&](UINT sub, UINT z, UINT row, UINT b) {
        BYTE one = (BYTE)(sub * 71 + z * 29 + row * 13 + b * 7 + 3);
        if (asking == 26) one &= (BYTE)(b % 4 == 0 ? ~0x40 : b % 4 == 2 ? ~0x02 : b % 4 == 3 ? ~0x08 : ~0); // 三个分量的指数各清一位
        if (asking == 67 && b % 4 == 1) one |= 1;                                                          // 红的尾数最高位是 1
        return one;
    };
    for (const auto &shape : shapes) {
        char bad[700] = "", name[40];
        UINT tried = 0;
        for (UINT f = 1; f < 192; f++) {
            if ((f >= 100 && f < 115) || f == 189 || f == 190) continue; // 视频的格式分两个平面；189、190 WARP 答能当二维的，自己建不成（E_INVALIDARG）
            D3D12_FEATURE_DATA_FORMAT_SUPPORT asked = { (DXGI_FORMAT)f, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
            if (FAILED(device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &asked, sizeof asked)) || !((UINT)asked.Support1 & shape.flag)) continue;
            tried++;
            asking = f;
            const bool deep = f == 20 || f == 40 || f == 45 || f == 55, planes = (f >= 19 && f <= 22) || (f >= 44 && f <= 47), levels = shape.levels && ((UINT)asked.Support1 & 0x1000);
            const D3D12_RESOURCE_FLAGS flags = deep ? D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL : ((UINT)asked.Support1 & 0x4000) ? D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET : D3D12_RESOURCE_FLAG_NONE;
            UseKept keep;
            Submit gpu;
            HRESULT created = S_OK;
            ID3D12Resource *texture = keep(make_resource(device, texture_desc(shape.dimension, (DXGI_FORMAT)f, 16, shape.height, shape.depth, levels ? 2 : 1, flags), D3D12_RESOURCE_STATE_COPY_DEST, &created));
            ID3D12GraphicsCommandList *list = NULL;
            if (!texture) {
                snprintf(bad + strlen(bad), sizeof bad - strlen(bad), " %u:%08lx", f, created);
                continue;
            }
            if (planes || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) continue;
            const UINT count = (levels ? 2 : 1) * (shape.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 1 : shape.depth);
            Staged up, back;
            stage_upload(device, list, texture, 0, count, up, pattern);
            barrier(list, texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            stage_readback(device, list, texture, 0, count, back);
            HRESULT closed = list->Close();
            DWORD waited = gpu.run(list);
            list->Release();
            const unsigned wrong = back.buffer ? count_same(back, pattern) : ~0u;
            if (FAILED(closed) || waited || wrong) snprintf(bad + strlen(bad), sizeof bad - strlen(bad), " %u:wrong=%u", f, wrong);
        }
        snprintf(name, sizeof name, "use_shape_%s", shape.name);
        line(name, "bad=%s", bad[0] ? bad + 1 : "none");
        snprintf(name, sizeof name, "info_use_shape_%s", shape.name);
        line(name, "tried=%u", tried);
    }
}

// 输入布局里写 D3D12_APPEND_ALIGNED_ELEMENT 的那一项排在哪：顶点缓冲第 k 个字节就放 k，整数的属性读出来的最低字节就是它的位置
static void layout_append(ID3D12Device *device)
{
    static const UINT rows[][4] = { // 前面的一项或几项，最后一项是要问的（整数格式），0 是没有
        { 61, 62 }, { 61, 50 }, { 61, 57 }, { 61, 36 }, { 61, 30 }, { 61, 42 }, { 61, 12 }, { 61, 17 }, { 61, 3 },  { 49, 62 }, { 49, 57 },     { 49, 30 },     { 49, 36 },     { 49, 42 },
        { 54, 62 }, { 54, 50 }, { 54, 30 }, { 54, 42 }, { 54, 7 },  { 41, 57 }, { 41, 12 }, { 41, 17 }, { 41, 3 },  { 6, 17 },  { 61, 61, 42 }, { 61, 42, 62 }, { 61, 61, 57 }, { 61, 54, 61, 42 },
    };
    UseKept all;
    ID3D12RootSignature *root = NULL;
    device->CreateRootSignature(0, use_float_buffer_dxil, sizeof use_float_buffer_dxil, IID_PPV_ARGS(&root));
    BYTE count[256];
    for (UINT i = 0; i < 256; i++) count[i] = (BYTE)i;
    ID3D12Resource *vertices = all(upload_bytes(device, count, sizeof count));
    if (!all(root) || !vertices) return;
    char said[900] = "";
    for (const auto &row : rows) {
        D3D12_INPUT_ELEMENT_DESC layout[4] = {};
        UINT used = 0;
        for (; used < 4 && row[used]; used++) layout[used] = { "PAD", used, (DXGI_FORMAT)row[used], 0, D3D12_APPEND_ALIGNED_ELEMENT, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
        layout[used - 1].SemanticName = "A", layout[used - 1].SemanticIndex = 0;
        for (UINT i = 0; i < used; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", i ? "+" : " ", row[i]);
        UseKept keep;
        Submit gpu;
        UseViews rtv;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12PipelineState *pipeline = NULL;
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, use_codes[1][USE_ATTRIBUTE], use_seen, DXGI_FORMAT_R32G32B32A32_UINT);
        pso.InputLayout = { layout, used };
        HRESULT made = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
        ID3D12Resource *target = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_UINT, 4, 1, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                                                    D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!keep(pipeline) || !target || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !rtv.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
            snprintf(said + strlen(said), sizeof said - strlen(said), "=%08lx", made);
            continue;
        }
        device->CreateRenderTargetView(target, NULL, rtv.at[0]);
        D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), sizeof count, 0 }; // 步长 0：四个顶点读同一条
        const float clear[4] = { 77, 77, 77, 77 };
        list->ClearRenderTargetView(rtv.at[0], clear, 0, NULL);
        list->SetGraphicsRootSignature(root);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        list->IASetVertexBuffers(0, 1, &view);
        use_canvas(list, &rtv.at[0], 1, 4);
        list->DrawInstanced(4, 1, 0, 0);
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, list, target, 0, 1, back);
        list->Close();
        gpu.run(list);
        list->Release();
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            snprintf(said + strlen(said), sizeof said - strlen(said), "=%u", *(const UINT *)back.at(0, 0, 0) & 255);
            back.buffer->Unmap(0, NULL);
        }
    }
    line("layout_append", "%s", said + 1);
}

// 一维纹理和一维数组（line.hlsl）：几级 mip 都读得到、采样得到，能当渲染目标、深度，写得进去
static void line_textures(ID3D12Device *device)
{
    UseKept keep;
    Submit gpu;
    ClearHeaps heaps;
    UseViews rtv, dsv;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *compute = NULL, *draw = NULL;
    HRESULT hr = device->CreateRootSignature(0, line_cs_dxil, sizeof line_cs_dxil, IID_PPV_ARGS(&root));
    keep(root);
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = USE_CODE(line_cs_dxil);
    HRESULT hr_compute = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&compute)) : E_FAIL;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC drawing = use_drawing(root, USE_CODE(line_vs_dxil), USE_CODE(line_ps_dxil), DXGI_FORMAT_R8G8B8A8_UNORM);
    drawing.NumRenderTargets = 2;
    drawing.RTVFormats[1] = DXGI_FORMAT_R8G8B8A8_UNORM;
    HRESULT hr_draw = root ? device->CreateGraphicsPipelineState(&drawing, IID_PPV_ARGS(&draw)) : E_FAIL;
    keep(compute), keep(draw);
    const D3D12_RESOURCE_DIMENSION flat = D3D12_RESOURCE_DIMENSION_TEXTURE1D;
    const DXGI_FORMAT rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
    const D3D12_RESOURCE_FLAGS painted = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, written = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    enum { STRIP, STRIPS, WRITTEN, WRITTEN_LAYERS, PAINTED, PAINTED_LAYERS, DEEP, DEEP_LAYERS, TEXTURES };
    static const struct { UINT width; UINT16 layers, mips; DXGI_FORMAT format; D3D12_RESOURCE_FLAGS flags; } made[TEXTURES] = {
        { 8, 1, 4, rgba, D3D12_RESOURCE_FLAG_NONE }, { 8, 2, 4, rgba, D3D12_RESOURCE_FLAG_NONE }, { 4, 1, 1, rgba, written }, { 4, 2, 1, rgba, written },
        { 8, 1, 2, rgba, painted }, { 8, 2, 2, rgba, painted }, { 8, 1, 2, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL },
        { 8, 2, 2, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL },
    };
    ID3D12Resource *textures[TEXTURES] = {};
    HRESULT created = S_OK;
    for (UINT i = 0; i < TEXTURES; i++) {
        HRESULT one = S_OK;
        textures[i] = keep(make_resource(device, texture_desc(flat, made[i].format, made[i].width, 1, made[i].layers, made[i].mips, made[i].flags),
                                         i >= DEEP ? D3D12_RESOURCE_STATE_DEPTH_WRITE : D3D12_RESOURCE_STATE_COPY_DEST, &one));
        if (FAILED(one)) created = one;
    }
    ID3D12Resource *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    ID3D12Resource *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12GraphicsCommandList *list = NULL;
    line("line_setup", "root=%08lx compute=%08lx draw=%08lx textures=%08lx", hr, hr_compute, hr_draw, created);
    if (!compute || !draw || FAILED(created) || !answer || !readback || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 6) ||
        !rtv.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !dsv.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, compute, IID_PPV_ARGS(&list))))
        return;
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav = {};
    uav.Format = DXGI_FORMAT_R32_TYPELESS;
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Buffer.NumElements = 64;
    uav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    heaps.view(device, 0, answer, uav);
    uav = {};
    uav.Format = rgba;
    uav.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE1D;
    heaps.view(device, 1, textures[WRITTEN], uav);
    uav.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE1DARRAY;
    uav.Texture1DArray.ArraySize = 2;
    heaps.view(device, 2, textures[WRITTEN_LAYERS], uav);
    uav.Texture1DArray.ArraySize = 1;
    heaps.view(device, 5, textures[WRITTEN_LAYERS], uav); // 着色器写第 1 层，这个视图只清第 0 层
    D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
    at.ptr += 3 * (SIZE_T)heaps.step;
    device->CreateShaderResourceView(textures[STRIP], NULL, at);
    D3D12_SHADER_RESOURCE_VIEW_DESC srv = {};
    srv.Format = rgba;
    srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE1DARRAY;
    srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    srv.Texture1DArray.MipLevels = 4;
    srv.Texture1DArray.ArraySize = 2;
    at.ptr += heaps.step;
    device->CreateShaderResourceView(textures[STRIPS], &srv, at);
    auto pattern = [](UINT sub, UINT, UINT, UINT b) { return (BYTE)((sub * 11 + b * 5 + 3) * 4); };
    auto blank = [](UINT, UINT, UINT, UINT) { return (BYTE)0xEE; };
    Staged up[TEXTURES], back[TEXTURES];
    for (UINT i = 0; i < DEEP; i++) {
        const D3D12_RESOURCE_STATES next = i < WRITTEN ? D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE : i < PAINTED ? D3D12_RESOURCE_STATE_UNORDERED_ACCESS : D3D12_RESOURCE_STATE_RENDER_TARGET;
        if (i < WRITTEN) stage_upload(device, list, textures[i], 0, made[i].layers * made[i].mips, up[i], pattern);
        else stage_upload(device, list, textures[i], 0, made[i].layers * made[i].mips, up[i], blank);
        barrier(list, textures[i], D3D12_RESOURCE_STATE_COPY_DEST, next);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetComputeRootSignature(root);
    list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
    list->Dispatch(1, 1, 1);
    const float clear[4] = { 0.2f, 0.4f, 0.6f, 0.8f };
    list->ClearUnorderedAccessViewFloat(heaps.gpu(5), heaps.cpu(5), textures[WRITTEN_LAYERS], clear, 0, NULL);
    // 画到第 1 级（4 个像素宽）：一张一维的，一个一维数组的第 1 层；数组第 0 层的第 1 级只清一下
    D3D12_RENDER_TARGET_VIEW_DESC target = {};
    target.Format = rgba;
    target.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1D;
    target.Texture1D.MipSlice = 1;
    device->CreateRenderTargetView(textures[PAINTED], &target, rtv.at[0]);
    target.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1DARRAY;
    target.Texture1DArray.MipSlice = 1;
    target.Texture1DArray.FirstArraySlice = 1;
    target.Texture1DArray.ArraySize = 1;
    device->CreateRenderTargetView(textures[PAINTED_LAYERS], &target, rtv.at[1]);
    target.Texture1DArray.FirstArraySlice = 0;
    device->CreateRenderTargetView(textures[PAINTED_LAYERS], &target, rtv.at[2]);
    list->ClearRenderTargetView(rtv.at[2], clear, 0, NULL);
    use_canvas(list, rtv.at, 2, 4);
    list->SetGraphicsRootSignature(root);
    list->SetGraphicsRootDescriptorTable(0, heaps.gpu(0));
    list->SetPipelineState(draw);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 1, 0, 0);
    D3D12_DEPTH_STENCIL_VIEW_DESC deep = {};
    deep.Format = DXGI_FORMAT_D32_FLOAT;
    deep.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE1D;
    for (UINT mip = 0; mip < 2; mip++) {
        deep.Texture1D.MipSlice = mip;
        device->CreateDepthStencilView(textures[DEEP], &deep, dsv.at[mip]);
        list->ClearDepthStencilView(dsv.at[mip], D3D12_CLEAR_FLAG_DEPTH, mip ? 0.75f : 0.25f, 0, 0, NULL);
    }
    // 数组的：不给描述是第 0 级的全部层；再清第 0 级第 1 层、第 1 级两层
    device->CreateDepthStencilView(textures[DEEP_LAYERS], NULL, dsv.at[2]);
    list->ClearDepthStencilView(dsv.at[2], D3D12_CLEAR_FLAG_DEPTH, 0.5f, 0, 0, NULL);
    deep.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE1DARRAY;
    for (UINT mip = 0; mip < 2; mip++) {
        deep.Texture1DArray.MipSlice = mip;
        deep.Texture1DArray.FirstArraySlice = 1 - mip;
        deep.Texture1DArray.ArraySize = 1 + mip;
        device->CreateDepthStencilView(textures[DEEP_LAYERS], &deep, dsv.at[3 + mip]);
        list->ClearDepthStencilView(dsv.at[3 + mip], D3D12_CLEAR_FLAG_DEPTH, mip ? 0.75f : 0.25f, 0, 0, NULL);
    }
    for (UINT i = WRITTEN; i < TEXTURES; i++) {
        barrier(list, textures[i], i >= DEEP ? D3D12_RESOURCE_STATE_DEPTH_WRITE : i < PAINTED ? D3D12_RESOURCE_STATE_UNORDERED_ACCESS : D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, textures[i], 0, made[i].layers * made[i].mips, back[i]);
    }
    barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, answer, 0, 256);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    list->Release();
    line("line_run", "close=%08lx wait=%lu removed=%08lx", closed, waited, device->GetDeviceRemovedReason());
    const UINT *v = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        static const char *const names[12] = { "line_load_mip0",    "line_load_mip1",       "line_load_mip2",     "line_load_offset", "line_sample_between", "line_sample_mip1",
                                               "line_sample_offset", "line_sample_gradient", "line_layers_load", "line_layers_mip1", "line_layers_between", "line_layers_gradient" };
        for (UINT i = 0; i < 12; i++) line(names[i], "%08x %08x %08x %08x", v[i / 4 * 16 + i % 4], v[i / 4 * 16 + 4 + i % 4], v[i / 4 * 16 + 8 + i % 4], v[i / 4 * 16 + 12 + i % 4]);
        char said[200] = "";
        for (UINT i = 0; i < 4; i++) snprintf(said + strlen(said), sizeof said - strlen(said), " %u/%u,%ux%u/%u", v[48 + i * 4], v[49 + i * 4], v[50 + i * 4], v[51 + i * 4] >> 4, v[51 + i * 4] & 15);
        line("line_size", "%s", said + 1);
        readback->Unmap(0, NULL);
    }
    static const char *const names[TEXTURES] = { "", "", "line_written", "line_written_layers", "line_painted", "line_painted_layers", "line_depth", "line_depth_layers" };
    for (UINT i = WRITTEN; i < TEXTURES; i++) {
        char said[400] = "";
        if (!back[i].buffer || FAILED(back[i].buffer->Map(0, NULL, (void **)&back[i].mapped)) || !back[i].mapped) continue;
        for (UINT s = 0; s < (UINT)made[i].layers * made[i].mips; s++) {
            snprintf(said + strlen(said), sizeof said - strlen(said), "%s", s ? " | " : "");
            use_hex(said, sizeof said, back[i].at(s, 0, 0), 4, made[i].width >> s % made[i].mips, false);
        }
        back[i].buffer->Unmap(0, NULL);
        line(names[i], "%s", said);
    }
}

// 标了 precise 的除法（divide.hlsl，v5-70）：边角一个一个打，平常的数和 CPU 上照 IEEE 754 舍入的比，差不过一个最低位（文档允许除法差 1 ULP）
static void divide_tests(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, divide_cs_dxil, sizeof divide_cs_dxil, IID_PPV_ARGS(&root)) : E_FAIL, made = E_FAIL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { divide_cs_dxil, sizeof divide_cs_dxil };
    if (root) made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline));
    static const struct { const char *name; float a, b; } corner[] = {
        { "both_huge", 1e38f, 2e38f }, { "huge_below", 3e38f, 2.5e38f }, { "minus_huge", -2e38f, 3e38f }, { "both_tiny", 1.5e-38f, 1.2e-38f }, { "tiny_below", 1e-30f, 1.2e-38f },
        { "small_answer", 7.0f, 1e38f }, { "large_answer", 1e30f, 1e-8f }, { "too_big", 1e38f, 1e-3f }, { "too_small", 1.2e-38f, 3e38f },
        { "one_by_zero", 1, 0 }, { "minus_by_zero", -1, 0 }, { "zero_by_zero", 0, 0 }, { "zero_by_five", 0, 5 }, { "inf_by_two", INFINITY, 2 }, { "two_by_inf", 2, INFINITY },
        { "inf_by_inf", INFINITY, INFINITY }, { "nan_by_one", NAN, 1 }, { "one_by_nan", 1, NAN }, { "third", 1, 3 }, { "same", 16777213, 16777213 },
        { "by_minus", 1, -3 }, { "both_minus", -1, -3 }, { "by_minus_zero", 1, -0.0f },
    };
    const UINT count = 1344, corners = sizeof corner / sizeof corner[0], bytes = count * 12;
    static float start[count * 3];
    UINT seed = 1;
    for (UINT i = 0; i < count; i++) {
        auto any = [&seed] { // 大小从 2^-40 到 2^40、尾数随便
            seed = seed * 1664525u + 1013904223u;
            UINT bits = (seed >> 9) | ((87 + (seed >> 3) % 81) << 23) | ((seed << 23) & 0x80000000u); // 符号不取最低位：它每取一次就翻一次，一对数的符号总是一样的搭配
            float x;
            memcpy(&x, &bits, 4);
            return x;
        };
        start[i * 3] = i < corners ? corner[i].a : any();
        start[i * 3 + 1] = i < corners ? corner[i].b : any();
    }
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start);
    ID3D12Resource *data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (!pipeline || !fill || !data || !readback || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("divide_setup", "root=%08lx pipeline=%08lx", hr, made);
        return;
    }
    list->CopyBufferRegion(data, 0, fill, 0, bytes);
    barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    list->SetComputeRootSignature(root);
    list->SetComputeRootUnorderedAccessView(0, data->GetGPUVirtualAddress());
    list->Dispatch(count / 64, 1, 1);
    barrier(list, data, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, data, 0, bytes);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    line("divide_setup", "root=%08lx pipeline=%08lx close=%08lx wait=%lu removed=%08lx", hr, made, closed, waited, device->GetDeviceRemovedReason());
    const UINT *v = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        for (UINT i = 0; i < corners; i++) {
            char name[40];
            snprintf(name, sizeof name, "divide_%s", corner[i].name);
            line(name, "%08x", v[i * 3 + 2]);
        }
        UINT off = 0, exact = 0;
        for (UINT i = corners; i < count; i++) {
            volatile float right = start[i * 3] / start[i * 3 + 1];
            float copy = right;
            int want;
            memcpy(&want, &copy, 4);
            long long apart = llabs((long long)(int)v[i * 3 + 2] - want); // 只差符号的两个数正好差 2^31，32 位里算不出来
            off += apart > 1;
            exact += apart == 0;
        }
        line("divide_ordinary", "more_than_one_ulp=%u", off);
        line("info_divide_ordinary", "same_as_cpu=%u of %u", exact, count - corners);
        readback->Unmap(0, NULL);
    }
    list->Release();
    readback->Release();
    data->Release();
    fill->Release();
    pipeline->Release();
    root->Release();
}
// 整数的可读写纹理从描述符堆里取，写一遍、读一遍（pack.hlsl 的 cs_canvas，v5-71）
static void pack_canvas(ID3D12Device *device)
{
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS, TO = D3D12_RESOURCE_STATE_COPY_DEST, FROM = D3D12_RESOURCE_STATE_COPY_SOURCE;
    Submit gpu;
    ClearHeaps heaps;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_RESOURCE_DESC shape = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 8, 8, 1, 1);
    shape.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    ID3D12Resource *canvas = make_resource(device, shape, WRITE), *to = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, WRITE),
                   *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, TO);
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = { pack_canvas_dxil, sizeof pack_canvas_dxil };
    HRESULT made = E_FAIL;
    bool ok = canvas && to && readback && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 2) &&
              SUCCEEDED(device->CreateRootSignature(0, pack_canvas_dxil, sizeof pack_canvas_dxil, IID_PPV_ARGS(&root)));
    pso.pRootSignature = root;
    ok = ok && SUCCEEDED(made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline))) &&
         SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)));
    if (!ok) {
        line("pack_canvas", "setup failed pipeline=%08lx", made);
        return;
    }
    D3D12_UNORDERED_ACCESS_VIEW_DESC picture = {}, raw = {};
    picture.Format = DXGI_FORMAT_R32_UINT;
    picture.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
    raw.Format = DXGI_FORMAT_R32_TYPELESS;
    raw.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    raw.Buffer.NumElements = 64;
    raw.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    heaps.view(device, 0, canvas, picture);
    heaps.view(device, 1, to, raw);
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetComputeRootSignature(root);
    for (UINT read = 0; read < 2; read++) {
        const UINT pick[4] = { 0, 1, read, 0 };
        list->SetComputeRoot32BitConstants(0, 4, pick, 0);
        list->Dispatch(1, 1, 1);
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        between.UAV.pResource = canvas;
        list->ResourceBarrier(1, &between);
    }
    barrier(list, to, WRITE, FROM);
    list->CopyBufferRegion(readback, 0, to, 0, 256);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *v = NULL;
    UINT right = 0;
    if (!waited && SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v)
        for (UINT i = 0; i < 64; i++) right += v[i] == ((i * 77 + 5) ^ 0x5a5a);
    line("pack_canvas", "close=%08lx wait=%lu right=%u/64 removed=%08lx", closed, waited, right, device->GetDeviceRemovedReason());
    list->Release();
    pipeline->Release();
    root->Release();
    canvas->Release();
    to->Release();
    readback->Release();
}
// 缓冲一次读写几个分量、半精度换单精度（pack.hlsl，v5-71）
static void pack_tests(ID3D12Device *device, bool halves)
{
    const char *name = halves ? "pack_halves" : "pack_reads";
    const D3D12_SHADER_BYTECODE code = halves ? D3D12_SHADER_BYTECODE{ pack_halves_dxil, sizeof pack_halves_dxil } : D3D12_SHADER_BYTECODE{ pack_reads_dxil, sizeof pack_reads_dxil };
    const D3D12_RESOURCE_STATES WRITE = D3D12_RESOURCE_STATE_UNORDERED_ACCESS, TO = D3D12_RESOURCE_STATE_COPY_DEST, FROM = D3D12_RESOURCE_STATE_COPY_SOURCE;
    enum { BYTES = 2048 }; // rows 一行 32 字节、64 行；said 32 个线程各 64 字节
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    static UINT start[BYTES / 4], empty[BYTES / 4];
    for (UINT i = 0; i < ARRAYSIZE(start); i++) start[i] = i % 256 * 2654435761u ^ 0x5bd1e995u;
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start), *zero = upload_bytes(device, empty, sizeof empty), *data[2] = {},
                   *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, BYTES * 2, D3D12_RESOURCE_FLAG_NONE, TO);
    bool ok = fill && zero && readback && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) &&
              SUCCEEDED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root)));
    for (UINT i = 0; ok && i < 2; i++) ok = (data[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, TO)) != NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = code;
    pso.pRootSignature = root;
    ok = ok && SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline))) &&
         SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)));
    if (!ok) {
        line(name, "setup failed");
        return;
    }
    list->CopyBufferRegion(data[0], 0, zero, 0, BYTES);
    list->CopyBufferRegion(data[1], 0, fill, 0, BYTES);
    for (ID3D12Resource *one : data) barrier(list, one, TO, WRITE);
    list->SetComputeRootSignature(root);
    list->SetComputeRootShaderResourceView(0, fill->GetGPUVirtualAddress());
    for (UINT i = 0; i < 2; i++) list->SetComputeRootUnorderedAccessView(1 + i, data[i]->GetGPUVirtualAddress());
    list->Dispatch(halves ? 16 : 1, 1, 1);
    for (UINT i = 0; i < 2; i++) {
        barrier(list, data[i], WRITE, FROM);
        list->CopyBufferRegion(readback, i * BYTES, data[i], 0, BYTES);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    const UINT *v = NULL;
    if (waited || FAILED(readback->Map(0, NULL, (void **)&v)) || !v) line(name, "close=%08lx wait=%lu", closed, waited);
    else if (halves) line(name, "close=%08lx low=%08x high=%08x less=%u bits=%08x itself=%u minus=%08x", closed, v[0], v[1], v[2], v[3], v[4], v[5]);
    else {
        static const struct { const char *name; UINT at, count; } parts[] = { { "three", 0, 3 }, { "four", 3, 4 }, { "middle", 7, 2 }, { "ends", 9, 2 }, { "last", 11, 1 }, { "tail", 12, 3 }, { "before", 15, 1 } };
        char text[400] = "";
        for (const auto &part : parts) {
            UINT hash = 2166136261u;
            for (UINT i = 0; i < 32; i++)
                for (UINT k = 0; k < part.count; k++) hash = (hash ^ v[i * 16 + part.at + k]) * 16777619u;
            snprintf(text + strlen(text), sizeof text - strlen(text), " %s=%08x", part.name, hash);
        }
        line(name, "close=%08lx%s", closed, text);
        text[0] = 0;
        for (UINT k = 0; k < 8; k++) { // 一行里的八个数各自对不对
            UINT hash = 2166136261u;
            for (UINT i = 0; i < 64; i++) hash = (hash ^ v[BYTES / 4 + i * 8 + k]) * 16777619u;
            snprintf(text + strlen(text), sizeof text - strlen(text), "%s%08x", k ? "," : "rows=", hash);
        }
        line("pack_rows", "%s removed=%08lx", text, device->GetDeviceRemovedReason());
    }
    list->Release();
    pipeline->Release();
    root->Release();
    for (ID3D12Resource *one : data) one->Release();
    fill->Release();
    zero->Release();
    readback->Release();
}

// 严格方式编的着色器里 NaN、无穷怎么比、怎么取大取小（strict.hlsl，v5-69）。八个数两两配对：1、-1、0、-0、无穷、负无穷、NaN、0.5
static void strict_tests(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, strict_cs_dxil, sizeof strict_cs_dxil, IID_PPV_ARGS(&root)) : E_FAIL, made = E_FAIL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.CS = { strict_cs_dxil, sizeof strict_cs_dxil };
    if (root) made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline));
    const UINT bytes = 4096, given[8] = { 0x3f800000, 0xbf800000, 0, 0x80000000, 0x7f800000, 0xff800000, 0x7fc00000, 0x3f000000 };
    enum { ONE, MINUS, ZERO, MINUS_ZERO, BIG, MINUS_BIG, NOT, HALF };
    static UINT start[1024];
    memcpy(start, given, sizeof given);
    ID3D12Resource *fill = upload_bytes(device, start, sizeof start);
    ID3D12Resource *data = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList *list = NULL;
    if (!pipeline || !fill || !data || !readback || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("strict_setup", "root=%08lx pipeline=%08lx", hr, made);
        return;
    }
    list->CopyBufferRegion(data, 0, fill, 0, bytes);
    barrier(list, data, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    list->SetComputeRootSignature(root);
    list->SetComputeRootUnorderedAccessView(0, data->GetGPUVirtualAddress());
    list->Dispatch(1, 1, 1);
    barrier(list, data, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(readback, 0, data, 0, bytes);
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    line("strict_setup", "root=%08lx pipeline=%08lx close=%08lx wait=%lu removed=%08lx", hr, made, closed, waited, device->GetDeviceRemovedReason());
    const UINT *v = NULL;
    if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
        auto of = [&](UINT a, UINT b, UINT what) { return v[16 + (a * 8 + b) * 8 + what]; };
        UINT hash[6];
        for (UINT what = 0; what < 6; what++) {
            hash[what] = 2166136261u;
            for (UINT i = 0; i < 64; i++) hash[what] = (hash[what] ^ of(i / 8, i % 8, what)) * 16777619u;
        }
        line("strict_compare", "nan,1=%03x 1,nan=%03x nan,nan=%03x inf,inf=%03x 0,-0=%03x all=%08x", of(NOT, ONE, 0), of(ONE, NOT, 0), of(NOT, NOT, 0), of(BIG, BIG, 0),
             of(ZERO, MINUS_ZERO, 0), hash[0]);
        line("strict_max", "nan,1=%08x 1,nan=%08x nan,nan=%08x nan,-inf=%08x all=%08x", of(NOT, ONE, 1), of(ONE, NOT, 1), of(NOT, NOT, 1), of(NOT, MINUS_BIG, 1), hash[1]);
        line("strict_min", "nan,1=%08x 1,nan=%08x nan,nan=%08x nan,inf=%08x all=%08x", of(NOT, ONE, 2), of(ONE, NOT, 2), of(NOT, NOT, 2), of(NOT, BIG, 2), hash[2]);
        line("strict_saturate", "nan=%08x inf=%08x -inf=%08x half=%08x", of(NOT, 0, 3), of(BIG, 0, 3), of(MINUS_BIG, 0, 3), of(HALF, 0, 3));
        line("strict_made", "0/0=%02x inf-inf=%02x 0*inf=%02x all=%08x", of(ZERO, ZERO, 4), of(BIG, BIG, 4), of(ZERO, BIG, 4), hash[4]);
        line("strict_guarded", "0/0=%08x 1/0=%08x all=%08x", of(ZERO, ZERO, 5), of(ONE, ZERO, 5), hash[5]);
        readback->Unmap(0, NULL);
    }
    list->Release();
    readback->Release();
    data->Release();
    fill->Release();
    pipeline->Release();
    root->Release();
}

// 从着色器读深度模板图的一面（planes.hlsl，v5-69）：模板用 X24_TYPELESS_G8、X32_TYPELESS_G8X24 看，数在哪个分量、别的分量是几；
// 看一层、看一级；画的时候写进去的模板；深度那一面；读的时候换分量（Shader4ComponentMapping）。每行一个或两个像素的四个分量
static void planes_tests(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, planes_vs_dxil, sizeof planes_vs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    const D3D12_SHADER_BYTECODE codes[3] = { { planes_whole_dxil, sizeof planes_whole_dxil }, { planes_layers_dxil, sizeof planes_layers_dxil }, { planes_real_dxil, sizeof planes_real_dxil } };
    ID3D12PipelineState *readers[3] = {}, *drawer = NULL;
    HRESULT made[4] = { E_FAIL, E_FAIL, E_FAIL, E_FAIL };
    for (UINT i = 0; i < 3 && root; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.CS = codes[i];
        made[i] = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&readers[i]));
    }
    if (root) { // 只写模板：深度总是过、不写，模板换成参考值
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.VS = { planes_vs_dxil, sizeof planes_vs_dxil };
        pso.SampleMask = 0xffffffff;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pso.RasterizerState.DepthClipEnable = TRUE;
        pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        pso.DepthStencilState.StencilEnable = TRUE;
        pso.DepthStencilState.StencilReadMask = pso.DepthStencilState.StencilWriteMask = 0xff;
        pso.DepthStencilState.FrontFace = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_REPLACE, D3D12_COMPARISON_FUNC_ALWAYS };
        pso.DepthStencilState.BackFace = pso.DepthStencilState.FrontFace;
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.DSVFormat = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
        pso.SampleDesc.Count = 1;
        made[3] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&drawer));
    }
    line("planes_setup", "root=%08lx whole=%08lx layers=%08lx real=%08lx drawer=%08lx", hr, made[0], made[1], made[2], made[3]);
    if (!root || !readers[0] || !readers[1] || !readers[2] || !drawer) return;
    enum { WHOLE, LAYERS, REAL };
    enum { USUAL = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, R = 0, G = 1, B = 2, A = 3, ZERO = 4, ONE = 5 };
#define MAP(r, g, b, a) D3D12_ENCODE_SHADER_4_COMPONENT_MAPPING(r, g, b, a)
    static const struct Case {
        const char *name;
        DXGI_FORMAT resource, depth, view; // depth 是 UNKNOWN：颜色图，每个像素 01 02 03 04
        UINT mapping, reader, layer, mip;
        bool draw;
    } cases[] = {
        { "stencil_d24", DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_X24_TYPELESS_G8_UINT, USUAL, WHOLE, 0, 0, false },
        { "stencil_d32", DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, USUAL, WHOLE, 0, 0, false },
        { "stencil_spread", DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, MAP(G, G, ZERO, ONE), WHOLE, 0, 0, false },
        { "stencil_layer", DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, USUAL, LAYERS, 1, 0, false },
        { "stencil_mip", DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_X24_TYPELESS_G8_UINT, USUAL, WHOLE, 0, 1, false },
        { "stencil_drawn", DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, USUAL, WHOLE, 0, 0, true },
        { "depth_d24", DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_R24_UNORM_X8_TYPELESS, USUAL, REAL, 0, 0, false },
        { "depth_d32", DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS, USUAL, REAL, 0, 0, false },
        { "depth_plain", DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_FLOAT, USUAL, REAL, 0, 0, false },
        { "depth_spread", DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_FLOAT, MAP(R, R, R, R), REAL, 0, 0, false },
        { "map_swap", DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_UNKNOWN, DXGI_FORMAT_R8G8B8A8_UINT, MAP(B, G, R, A), WHOLE, 0, 0, false },
        { "map_forced", DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_UNKNOWN, DXGI_FORMAT_R8G8B8A8_UINT, MAP(ZERO, ONE, A, R), WHOLE, 0, 0, false },
        { "map_real", DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_UNKNOWN, DXGI_FORMAT_R8G8B8A8_UNORM, MAP(A, ONE, ZERO, B), REAL, 0, 0, false },
    };
#undef MAP
    static BYTE pixels[1024];
    for (UINT i = 0; i < sizeof pixels; i++) pixels[i] = (BYTE)(i % 4 == 0 ? 255 : i % 4 == 1 ? 2 : i % 4 == 2 ? 0 : 51);
    for (const Case &c : cases) {
        char name[40];
        snprintf(name, sizeof name, "planes_%s", c.name);
        const bool deep = c.depth != DXGI_FORMAT_UNKNOWN;
        D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.resource, 4, 4, c.reader == LAYERS ? 2 : 1, c.mip ? 2 : 1,
                                                deep ? D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL : D3D12_RESOURCE_FLAG_NONE);
        const D3D12_RESOURCE_STATES first = deep ? D3D12_RESOURCE_STATE_DEPTH_WRITE : D3D12_RESOURCE_STATE_COPY_DEST;
        ID3D12Resource *texture = NULL, *fill = upload_bytes(device, pixels, sizeof pixels);
        D3D12_HEAP_PROPERTIES properties = {};
        properties.Type = D3D12_HEAP_TYPE_DEFAULT;
        D3D12_CLEAR_VALUE usual = {};
        usual.Format = c.depth;
        device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, first, deep ? &usual : NULL, IID_PPV_ARGS(&texture));
        ID3D12Resource *answer = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        ID3D12DescriptorHeap *depths = NULL, *shown = NULL;
        D3D12_DESCRIPTOR_HEAP_DESC heap = { D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 2, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
        device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&depths));
        heap = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&shown));
        ID3D12GraphicsCommandList *list = NULL;
        if (!texture || !fill || !answer || !readback || !depths || !shown || FAILED(gpu.allocator->Reset()) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "failed texture=%d", texture != NULL);
            return;
        }
        D3D12_SHADER_RESOURCE_VIEW_DESC view = {};
        view.Format = c.view;
        view.Shader4ComponentMapping = c.mapping;
        // 文档「Planar format」：模板是第 1 面，看它的视图 PlaneSlice 要写 1；写 0 真 Windows（WARP）把设备摘掉（2026-12-21，run 50944916096）
        const UINT plane = c.view == DXGI_FORMAT_X24_TYPELESS_G8_UINT || c.view == DXGI_FORMAT_X32_TYPELESS_G8X24_UINT;
        if (c.reader == LAYERS) {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
            view.Texture2DArray.MipLevels = 1;
            view.Texture2DArray.FirstArraySlice = c.layer;
            view.Texture2DArray.ArraySize = 1;
            view.Texture2DArray.PlaneSlice = plane;
        } else {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
            view.Texture2D.MostDetailedMip = c.mip;
            view.Texture2D.MipLevels = 1;
            view.Texture2D.PlaneSlice = plane;
        }
        // 先在同一格里放一个分量全写死成 1 的，再换成要考的：记着视图的缓存要是不分换法，读出来就全是 1
        D3D12_SHADER_RESOURCE_VIEW_DESC other_view = view;
        other_view.Shader4ComponentMapping = D3D12_ENCODE_SHADER_4_COMPONENT_MAPPING(ONE, ONE, ONE, ONE);
        device->CreateShaderResourceView(texture, &other_view, shown->GetCPUDescriptorHandleForHeapStart());
        device->CreateShaderResourceView(texture, &view, shown->GetCPUDescriptorHandleForHeapStart());
        if (deep) {
            const UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV), other = c.layer || c.mip;
            for (UINT i = 0; i <= other; i++) { // 头一个是别的那一层、那一级，清成不一样的数：看错了就露出来
                D3D12_CPU_DESCRIPTOR_HANDLE to = depths->GetCPUDescriptorHandleForHeapStart();
                to.ptr += i * step;
                D3D12_DEPTH_STENCIL_VIEW_DESC target = {};
                target.Format = c.depth;
                if (c.reader == LAYERS) {
                    target.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
                    target.Texture2DArray.FirstArraySlice = i;
                    target.Texture2DArray.ArraySize = 1;
                } else {
                    target.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
                    target.Texture2D.MipSlice = i;
                }
                device->CreateDepthStencilView(texture, &target, to);
                const bool asked = i == other, whole24 = c.depth == DXGI_FORMAT_D24_UNORM_S8_UINT; // 24 位深度只问 1：别的数各家换算差最后一位
                const D3D12_CLEAR_FLAGS both = c.depth == DXGI_FORMAT_D32_FLOAT ? D3D12_CLEAR_FLAG_DEPTH : D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL;
                list->ClearDepthStencilView(to, both, whole24 ? 1.0f : 0.25f, asked ? 0xa5 : 0x31, 0, NULL);
                if (!c.draw) continue;
                const D3D12_VIEWPORT viewport = { 0, 0, 2, 4, 0, 1 };
                const D3D12_RECT scissor = { 0, 0, 2, 4 };
                list->SetPipelineState(drawer);
                list->SetGraphicsRootSignature(root);
                list->SetGraphicsRoot32BitConstant(0, 0x3f000000, 3);
                list->OMSetRenderTargets(0, NULL, FALSE, &to);
                list->OMSetStencilRef(0x5c);
                list->RSSetViewports(1, &viewport);
                list->RSSetScissorRects(1, &scissor);
                list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                list->DrawInstanced(3, 1, 0, 0);
            }
        } else {
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = fill;
            from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            from.PlacedFootprint.Footprint = { DXGI_FORMAT_R8G8B8A8_UINT, 4, 4, 1, 256 };
            if (c.resource == DXGI_FORMAT_R8G8B8A8_TYPELESS) from.PlacedFootprint.Footprint.Format = DXGI_FORMAT_R8G8B8A8_TYPELESS;
            to.pResource = texture;
            to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        }
        barrier(list, texture, first, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        list->SetDescriptorHeaps(1, &shown);
        list->SetComputeRootSignature(root);
        list->SetPipelineState(readers[c.reader]);
        list->SetComputeRootDescriptorTable(1 + (c.reader == LAYERS ? 1 : c.reader == REAL ? 2 : 0), shown->GetGPUDescriptorHandleForHeapStart());
        list->SetComputeRootUnorderedAccessView(4, answer->GetGPUVirtualAddress());
        for (UINT i = 0; i < 2; i++) { // 左上角、右边那一半（第 1 级只有 2x2）
            const UINT ask[3] = { i, i ? (c.mip ? 1u : 3u) : 0u, i };
            list->SetComputeRoot32BitConstants(0, 3, ask, 0);
            list->Dispatch(1, 1, 1);
        }
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, answer, 0, 256);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        const UINT *v = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            line(name, "close=%08lx wait=%lu left=%08x,%08x,%08x,%08x right=%08x,%08x,%08x,%08x", closed, waited, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]);
            readback->Unmap(0, NULL);
        }
        list->Release();
        shown->Release();
        depths->Release();
        readback->Release();
        answer->Release();
        fill->Release();
        texture->Release();
    }
    drawer->Release();
    for (ID3D12PipelineState *one : readers) one->Release();
    root->Release();
}

static void uav_clear_buffers(ID3D12Device *device)
{
    static const struct Case {
        const char *name;
        DXGI_FORMAT format;
        UINT stride; // 结构缓冲的步长；0 是类型缓冲或无类型
        bool raw, is_float;
        UINT first, count;
        UINT u[4];
        FLOAT f[4];
    } cases[] = {
        { "uavclear_buf_r32u", DXGI_FORMAT_R32_UINT, 0, false, false, 4, 8, { 0x11223344, 0x55667788, 9, 10 }, {} },
        { "uavclear_buf_struct", DXGI_FORMAT_UNKNOWN, 8, false, false, 1, 3, { 0xaabbccdd, 1, 2, 3 }, {} },
        // 无类型的原始缓冲（R32_TYPELESS 带 RAW）不问：CI 的真 Windows（WARP）清它时自己崩掉（2026-12-21，run 50858641715）
        { "uavclear_buf_rg16u", DXGI_FORMAT_R16G16_UINT, 0, false, false, 2, 6, { 0x12345, 0x6789a, 1, 1 }, {} },
        { "uavclear_buf_rgba8u", DXGI_FORMAT_R8G8B8A8_UINT, 0, false, false, 1, 2, { 0x101, 0x202, 0x3ff, 4 }, {} },
        { "uavclear_buf_r32s", DXGI_FORMAT_R32_SINT, 0, false, false, 0, 3, { 0xfffffffe, 0, 0, 0 }, {} },
        { "uavclear_buf_r32f", DXGI_FORMAT_R32_FLOAT, 0, false, true, 0, 4, {}, { 1.5f, 2.0f, 3.0f, 4.0f } },
        { "uavclear_buf_rgba8", DXGI_FORMAT_R8G8B8A8_UNORM, 0, false, true, 3, 2, {}, { 0.2f, 0.4f, 2.0f, -1.0f } },
        { "uavclear_buf_rgba16f", DXGI_FORMAT_R16G16B16A16_FLOAT, 0, false, true, 1, 2, {}, { 0.5f, -2.0f, 1000.0f, 1.0f } },
        { "uavclear_buf_r32f_bits", DXGI_FORMAT_R32_FLOAT, 0, false, false, 1, 2, { 0x3f800000, 0, 0, 0 }, {} },
        { "uavclear_buf_zero", DXGI_FORMAT_R32_UINT, 0, false, false, 3, 7, { 0, 1, 2, 3 }, {} }, // 清成 0：最常见的用法
        { "uavclear_buf_r8u", DXGI_FORMAT_R8_UINT, 0, false, false, 5, 6, { 0x1ab, 0, 0, 0 }, {} }, // 起点和长度都不是 4 的倍数
    };
    const UINT bytes = 64;
    static BYTE filled[64];
    memset(filled, 0xee, sizeof filled);
    // 一种一个命令列表：哪一种在真 Windows 上出事，别的照样有答案
    for (const Case &c : cases) {
        Submit gpu;
        ClearHeaps heaps;
        ID3D12Resource *fill = NULL, *readback = NULL, *buffer = NULL;
        ID3D12GraphicsCommandList *list = NULL;
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 1) || !(fill = upload_bytes(device, filled, sizeof filled)) ||
            !(readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            !(buffer = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(c.name, "setup failed");
            continue;
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC desc = {};
        desc.Format = c.format;
        desc.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        desc.Buffer.FirstElement = c.first;
        desc.Buffer.NumElements = c.count;
        desc.Buffer.StructureByteStride = c.stride;
        desc.Buffer.Flags = c.raw ? D3D12_BUFFER_UAV_FLAG_RAW : D3D12_BUFFER_UAV_FLAG_NONE;
        heaps.view(device, 0, buffer, desc);
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->CopyBufferRegion(buffer, 0, fill, 0, bytes);
        barrier(list, buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        if (c.is_float) list->ClearUnorderedAccessViewFloat(heaps.gpu(0), heaps.cpu(0), buffer, c.f, 0, NULL);
        else list->ClearUnorderedAccessViewUint(heaps.gpu(0), heaps.cpu(0), buffer, c.u, 0, NULL);
        barrier(list, buffer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, buffer, 0, bytes);
        HRESULT hr = list->Close();
        DWORD waited = gpu.run(list);
        UINT32 *v = NULL;
        HRESULT hr2 = readback->Map(0, NULL, (void **)&v);
        char said[200] = "";
        if (SUCCEEDED(hr2) && v) {
            for (UINT k = 0; k < bytes / 4; k++) snprintf(said + strlen(said), sizeof said - strlen(said), " %08x", v[k]);
            readback->Unmap(0, NULL);
        }
        line(c.name, "close=%08lx wait=%lu%s removed=%08lx", hr, waited, said, device->GetDeviceRemovedReason());
        list->Release();
        buffer->Release();
        readback->Release();
        fill->Release();
    }
}

// 一张纹理清一回（或者几回），读回来每个子资源、每一片：有几个像素不再是 0xEE，头一个变了的像素在哪、是什么字节
struct TextureClear {
    D3D12_UNORDERED_ACCESS_VIEW_DESC view;
    bool is_float;
    UINT u[4];
    FLOAT f[4];
    UINT rect_count;
    D3D12_RECT rects[2];
};
static void uav_clear_texture(ID3D12Device *device, const char *name, const D3D12_RESOURCE_DESC &desc, const TextureClear *clears, UINT clear_count)
{
    Submit gpu;
    ClearHeaps heaps;
    HRESULT made = E_FAIL;
    ID3D12Resource *texture = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, clear_count) ||
        !(texture = make_resource(device, desc, D3D12_RESOURCE_STATE_COPY_DEST, &made)) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line(name, "setup failed made=%08lx", made);
        return;
    }
    const UINT subresources = desc.MipLevels * (desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 1 : desc.DepthOrArraySize);
    Staged up, down;
    bool ok = stage_upload(device, list, texture, 0, subresources, up, [](UINT, UINT, UINT, UINT) { return (BYTE)0xee; });
    barrier(list, texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    list->SetDescriptorHeaps(1, &heaps.shown);
    for (UINT i = 0; i < clear_count; i++) {
        const TextureClear &c = clears[i];
        heaps.view(device, i, texture, c.view);
        if (c.is_float) list->ClearUnorderedAccessViewFloat(heaps.gpu(i), heaps.cpu(i), texture, c.f, c.rect_count, c.rect_count ? c.rects : NULL);
        else list->ClearUnorderedAccessViewUint(heaps.gpu(i), heaps.cpu(i), texture, c.u, c.rect_count, c.rect_count ? c.rects : NULL);
    }
    barrier(list, texture, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    ok = ok && stage_readback(device, list, texture, 0, subresources, down);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    char said[900] = "";
    if (ok && SUCCEEDED(down.buffer->Map(0, NULL, (void **)&down.mapped)) && down.mapped) {
        for (UINT i = 0; i < subresources; i++) {
            const UINT width = down.layouts[i].Footprint.Width, pixel = (UINT)(down.sizes[i] / width);
            for (UINT z = 0; z < down.layouts[i].Footprint.Depth; z++) {
                UINT changed = 0, fx = 0, fy = 0;
                const BYTE *first = NULL;
                for (UINT y = 0; y < down.rows[i]; y++)
                    for (UINT x = 0; x < width; x++) {
                        const BYTE *at = down.at(i, z, y) + x * pixel;
                        bool same = true;
                        for (UINT b = 0; b < pixel; b++) same = same && at[b] == 0xee;
                        if (same) continue;
                        if (!changed++) first = at, fx = x, fy = y;
                    }
                size_t used = strlen(said);
                snprintf(said + used, sizeof said - used, " %u.%u=%u", i, z, changed);
                if (first) {
                    used = strlen(said);
                    snprintf(said + used, sizeof said - used, "@%u,%u:", fx, fy);
                    for (UINT b = 0; b < pixel; b++) snprintf(said + strlen(said), sizeof said - strlen(said), "%02x", first[b]);
                }
            }
        }
        down.buffer->Unmap(0, NULL);
        down.mapped = NULL;
    }
    line(name, "close=%08lx wait=%lu%s removed=%08lx", hr, waited, said, device->GetDeviceRemovedReason());
    list->Release();
    texture->Release();
}

static void uav_clear_textures(ID3D12Device *device)
{
    const D3D12_RESOURCE_FLAGS rw = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    auto flat = [](DXGI_FORMAT format, UINT mip) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC view = {};
        view.Format = format;
        view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        view.Texture2D.MipSlice = mip;
        return view;
    };
    { // 整数纹理：清第 1 级；再在第 0 级清两块矩形
        TextureClear clears[2] = { { flat(DXGI_FORMAT_R8G8B8A8_UINT, 1), false, { 0x101, 0x202, 0x3ff, 4 }, {}, 0, {} },
                                   { flat(DXGI_FORMAT_R8G8B8A8_UINT, 0), false, { 9, 8, 7, 6 }, {}, 2, { { 1, 1, 3, 2 }, { 6, 5, 8, 8 } } } };
        uav_clear_texture(device, "uavclear_tex_rgba8u", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UINT, 8, 8, 1, 2, rw), clears, 2);
    }
    { // 浮点
        TextureClear clears[1] = { { flat(DXGI_FORMAT_R16G16B16A16_FLOAT, 0), true, {}, { 0.5f, -2.0f, 1000.0f, 1.0f }, 0, {} } };
        uav_clear_texture(device, "uavclear_tex_rgba16f", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16G16B16A16_FLOAT, 4, 4, 1, 1, rw), clears, 1);
    }
    { // 归一化：过了头的夹住
        TextureClear clears[1] = { { flat(DXGI_FORMAT_R8G8B8A8_UNORM, 0), true, {}, { 0.2f, 0.4f, 2.0f, -1.0f }, 0, {} } };
        uav_clear_texture(device, "uavclear_tex_rgba8", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 1, 1, rw), clears, 1);
    }
    { // 三个分量挤在 32 位里的浮点
        TextureClear clears[1] = { { flat(DXGI_FORMAT_R11G11B10_FLOAT, 0), true, {}, { 1.0f, 0.5f, 2.0f, 0.0f }, 0, {} } };
        uav_clear_texture(device, "uavclear_tex_r11g11b10f", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R11G11B10_FLOAT, 4, 4, 1, 1, rw), clears, 1);
    }
    { // 三维纹理：视图只看第 1、2 片
        TextureClear clears[1] = { { {}, false, { 7, 0, 0, 0 }, {}, 0, {} } };
        clears[0].view.Format = DXGI_FORMAT_R32_UINT;
        clears[0].view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE3D;
        clears[0].view.Texture3D.FirstWSlice = 1;
        clears[0].view.Texture3D.WSize = 2;
        uav_clear_texture(device, "uavclear_tex_volume", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R32_UINT, 4, 4, 4, 1, rw), clears, 1);
    }
    { // 三维纹理：整个，带一块矩形（每一片都清这一块）
        TextureClear clears[1] = { { {}, false, { 5, 0, 0, 0 }, {}, 1, { { 1, 0, 3, 2 } } } };
        clears[0].view.Format = DXGI_FORMAT_R32_UINT;
        clears[0].view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE3D;
        clears[0].view.Texture3D.WSize = (UINT)-1;
        uav_clear_texture(device, "uavclear_tex_volume_rect", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R32_UINT, 4, 4, 2, 1, rw), clears, 1);
    }
    { // 数组：视图只看第 1 层
        TextureClear clears[1] = { { {}, true, {}, { 2.5f, 0, 0, 0 }, 0, {} } };
        clears[0].view.Format = DXGI_FORMAT_R32_FLOAT;
        clears[0].view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2DARRAY;
        clears[0].view.Texture2DArray.FirstArraySlice = 1;
        clears[0].view.Texture2DArray.ArraySize = 1;
        uav_clear_texture(device, "uavclear_tex_array", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_FLOAT, 4, 4, 3, 1, rw), clears, 1);
    }
    { // 整数的清法用在浮点、归一化格式上：不换格式，照位数取低位
        TextureClear clears[1] = { { flat(DXGI_FORMAT_R32_FLOAT, 0), false, { 0x3f800000, 0, 0, 0 }, {}, 0, {} } };
        uav_clear_texture(device, "uavclear_tex_r32f_bits", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_FLOAT, 4, 4, 1, 1, rw), clears, 1);
        TextureClear more[1] = { { flat(DXGI_FORMAT_R8G8B8A8_UNORM, 0), false, { 0x80, 0x1ff, 0, 0x40 }, {}, 0, {} } };
        uav_clear_texture(device, "uavclear_tex_rgba8_bits", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 1, 1, rw), more, 1);
    }
}

// 无类型纹理：建成 R8G8B8A8_TYPELESS、B8G8R8A8_TYPELESS，渲染目标视图分别用 UNORM 和 UNORM_SRGB 清成 (0.5, 0.25, 1, 0)，读回一个像素的字节
static void typeless_views(ID3D12Device *device)
{
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) {
        line("typeless_views", "setup failed");
        return;
    }
    static const struct { DXGI_FORMAT resource, view; } cases[] = {
        { DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM },
        { DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB },
        { DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB },
        { DXGI_FORMAT_R16G16B16A16_TYPELESS, DXGI_FORMAT_R16G16B16A16_FLOAT },
    };
    const UINT n = sizeof cases / sizeof cases[0];
    ID3D12Resource *textures[n] = {};
    Staged back[n];
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    heap_desc.NumDescriptors = n;
    ID3D12DescriptorHeap *heap = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    HRESULT created[n] = {};
    if (FAILED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line("typeless_views", "heap or list failed");
        return;
    }
    UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    const float color[4] = { 0.5f, 0.25f, 1.0f, 0.0f };
    for (UINT i = 0; i < n; i++) {
        D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, cases[i].resource, 4, 4, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        textures[i] = make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET, &created[i]);
        if (!textures[i]) continue;
        D3D12_CPU_DESCRIPTOR_HANDLE rtv = heap->GetCPUDescriptorHandleForHeapStart();
        rtv.ptr += i * step;
        D3D12_RENDER_TARGET_VIEW_DESC view = {};
        view.Format = cases[i].view;
        view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
        device->CreateRenderTargetView(textures[i], &view, rtv);
        list->ClearRenderTargetView(rtv, color, 0, NULL);
        barrier(list, textures[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, textures[i], 0, 1, back[i]);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    char said[600] = "";
    for (UINT i = 0; i < n; i++) {
        size_t used = strlen(said);
        BYTE *p = NULL;
        if (!textures[i] || !back[i].buffer || FAILED(back[i].buffer->Map(0, NULL, (void **)&p)) || !p) {
            snprintf(said + used, sizeof said - used, " %u:create=%08lx", (unsigned)cases[i].view, created[i]);
            continue;
        }
        const BYTE *q = p + back[i].layouts[0].Offset + back[i].layouts[0].Footprint.RowPitch + (cases[i].resource == DXGI_FORMAT_R16G16B16A16_TYPELESS ? 8 : 4);
        if (cases[i].resource == DXGI_FORMAT_R16G16B16A16_TYPELESS)
            snprintf(said + used, sizeof said - used, " %u:%02x%02x,%02x%02x,%02x%02x,%02x%02x", (unsigned)cases[i].view, q[1], q[0], q[3], q[2], q[5], q[4], q[7], q[6]);
        else
            snprintf(said + used, sizeof said - used, " %u:%u,%u,%u,%u", (unsigned)cases[i].view, q[0], q[1], q[2], q[3]);
        back[i].buffer->Unmap(0, NULL);
    }
    line("typeless_views", "close=%08lx wait=%lu%s removed=%08lx", closed, waited, said, device->GetDeviceRemovedReason());
    for (auto *texture : textures)
        if (texture) texture->Release();
    list->Release();
    heap->Release();
}

// 深度测试在像素着色器前面还是后面（early.hlsl，v5-69）。目标 4x4（R32_UINT），深度清成 1，比较「小于」，两次画：先近后远，数像素着色器跑了几回。
//   early 带 [earlydepthstencil]、late 不带；half 是第一次画丢弃左边两列；own 带标志又自己写深度；less、greater 是保守深度。
// 打出来：两次画完以后的计数、目标每个像素最后是第几次画的（. 是没画上）
static void early_tests(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, early_vs_dxil, sizeof early_vs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    const D3D12_SHADER_BYTECODE codes[6] = { { early_ps_dxil, sizeof early_ps_dxil },
                                             { early_late_dxil, sizeof early_late_dxil },
                                             { early_own_dxil, sizeof early_own_dxil },
                                             { early_less_dxil, sizeof early_less_dxil },
                                             { early_greater_dxil, sizeof early_greater_dxil },
                                             { early_after_dxil, sizeof early_after_dxil } };
    ID3D12PipelineState *pipelines[6] = {};
    HRESULT made[6] = {};
    for (UINT i = 0; i < 6 && root; i++) {
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.VS = { early_vs_dxil, sizeof early_vs_dxil };
        pso.PS = codes[i];
        pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.SampleMask = 0xffffffff;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pso.RasterizerState.DepthClipEnable = TRUE;
        pso.DepthStencilState.DepthEnable = TRUE;
        pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.NumRenderTargets = 1;
        pso.RTVFormats[0] = DXGI_FORMAT_R32_UINT;
        pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
        pso.SampleDesc.Count = 1;
        made[i] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipelines[i]));
    }
    line("early_setup", "root=%08lx early=%08lx late=%08lx own=%08lx less=%08lx greater=%08lx", hr, made[0], made[1], made[2], made[3], made[4]);
    for (auto *pipeline : pipelines)
        if (!pipeline) return;
    struct Draw {
        int pipeline;
        float z, own;
        UINT half;
    };
    static const struct {
        const char *name;
        Draw draws[2];
    } cases[] = {
        { "hidden", { { 0, 0.25f, 0, 0 }, { 0, 0.75f, 0, 0 } } },
        { "hidden_late", { { 1, 0.25f, 0, 0 }, { 1, 0.75f, 0, 0 } } },
        { "seen", { { 0, 0.75f, 0, 0 }, { 0, 0.25f, 0, 0 } } },
        { "half", { { 0, 0.25f, 0, 1 }, { 0, 0.5f, 0, 0 } } },
        { "half_late", { { 1, 0.25f, 0, 1 }, { 0, 0.5f, 0, 0 } } },
        { "discard_first", { { 5, 0.25f, 0, 1 }, { 5, 0.5f, 0, 1 } } },
        { "own_near", { { 0, 0.5f, 0, 0 }, { 2, 0.75f, 0.25f, 0 } } },
        { "own_far", { { 2, 0.25f, 0.75f, 0 }, { 0, 0.5f, 0, 0 } } },
        { "less_nearer", { { 0, 0.5f, 0, 0 }, { 3, 0.75f, 0.25f, 0 } } },
        { "less_equal", { { 0, 0.5f, 0, 0 }, { 3, 0.375f, 0.375f, 0 } } },
        { "less_behind", { { 0, 0.5f, 0, 0 }, { 3, 0.75f, 0.625f, 0 } } },
        { "less_kept", { { 3, 0.75f, 0.25f, 0 }, { 0, 0.5f, 0, 0 } } },
        { "greater_farther", { { 0, 0.5f, 0, 0 }, { 4, 0.25f, 0.75f, 0 } } },
        { "greater_equal", { { 0, 0.5f, 0, 0 }, { 4, 0.25f, 0.25f, 0 } } },
        { "greater_kept", { { 4, 0.25f, 0.75f, 0 }, { 0, 0.5f, 0, 0 } } },
    };
    for (const auto &c : cases) {
        char name[40];
        snprintf(name, sizeof name, "early_%s", c.name);
        D3D12_RESOURCE_DESC colour_desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 4, 4, 1, 1), depth_desc = colour_desc;
        colour_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        depth_desc.Format = DXGI_FORMAT_D32_FLOAT;
        depth_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        ID3D12Resource *colour = make_resource(device, colour_desc, D3D12_RESOURCE_STATE_RENDER_TARGET), *depth = make_resource(device, depth_desc, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        ID3D12Resource *zeros = make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        ID3D12Resource *count = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
        ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        ID3D12DescriptorHeap *targets = NULL, *depths = NULL;
        D3D12_DESCRIPTOR_HEAP_DESC heap = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
        device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&targets));
        heap.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
        device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&depths));
        ID3D12GraphicsCommandList *list = NULL;
        BYTE *mapped = NULL;
        if (!colour || !depth || !zeros || !count || !readback || !targets || !depths || FAILED(zeros->Map(0, NULL, (void **)&mapped)) || FAILED(gpu.allocator->Reset()) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "failed");
            return;
        }
        memset(mapped, 0, 256);
        zeros->Unmap(0, NULL);
        D3D12_CPU_DESCRIPTOR_HANDLE rtv = targets->GetCPUDescriptorHandleForHeapStart(), dsv = depths->GetCPUDescriptorHandleForHeapStart();
        device->CreateRenderTargetView(colour, NULL, rtv);
        device->CreateDepthStencilView(depth, NULL, dsv);
        list->CopyBufferRegion(count, 0, zeros, 0, 256);
        barrier(list, count, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        const float black[4] = {};
        list->ClearRenderTargetView(rtv, black, 0, NULL);
        list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
        list->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
        D3D12_VIEWPORT viewport = { 0, 0, 4, 4, 0, 1 };
        D3D12_RECT scissor = { 0, 0, 4, 4 };
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->SetGraphicsRootSignature(root);
        list->SetGraphicsRootUnorderedAccessView(1, count->GetGPUVirtualAddress());
        for (UINT i = 0; i < 2; i++) {
            const Draw &d = c.draws[i];
            struct {
                float z, own;
                UINT half, colour;
            } constants = { d.z, d.own, d.half, i + 1 };
            list->SetPipelineState(pipelines[d.pipeline]);
            list->SetGraphicsRoot32BitConstants(0, 4, &constants, 0);
            list->DrawInstanced(3, 1, 0, 0);
        }
        barrier(list, colour, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier(list, count, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, list, colour, 0, 1, back);
        list->CopyBufferRegion(readback, 0, count, 0, 256);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        char said[32] = "";
        UINT runs = ~0u, used = 0;
        BYTE *p = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&p)) && p) memcpy(&runs, p, 4), readback->Unmap(0, NULL);
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&p)) && p) {
            for (UINT y = 0; y < 4; y++) {
                if (y) said[used++] = '/';
                for (UINT x = 0; x < 4; x++) {
                    UINT value;
                    memcpy(&value, p + back.layouts[0].Offset + y * back.layouts[0].Footprint.RowPitch + x * 4, 4);
                    said[used++] = value == 0 ? '.' : value < 3 ? (char)('0' + value) : '?';
                }
            }
            back.buffer->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu runs=%u %s removed=%08lx", closed, waited, runs, said, device->GetDeviceRemovedReason());
        list->Release();
        targets->Release();
        depths->Release();
        colour->Release();
        depth->Release();
        zeros->Release();
        count->Release();
        readback->Release();
    }
    for (auto *pipeline : pipelines) pipeline->Release();
    root->Release();
}

// 标了 precise 的运算（precise.hlsl，v5-69）。cs_* 是几个式子的答案（按位）；draw_* 是同一批小三角形先只写深度、再用另一个顶点着色器画一遍颜色
// （第二遍不写深度），数写了深度却没画上颜色的像素：两遍的位置都标了 precise，一个都不该漏
static void precise_tests(ID3D12Device *device)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    HRESULT hr = gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ? device->CreateRootSignature(0, precise_cs_dxil, sizeof precise_cs_dxil, IID_PPV_ARGS(&root)) : E_FAIL;
    ID3D12PipelineState *compute = NULL, *depth_only = NULL, *base[2] = {}, *push_depth = NULL, *push_base = NULL, *free_depth = NULL, *free_base = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC cpso = {};
    cpso.pRootSignature = root;
    cpso.CS = { precise_cs_dxil, sizeof precise_cs_dxil };
    HRESULT made[8] = { E_FAIL, E_FAIL, E_FAIL, E_FAIL, E_FAIL, E_FAIL, E_FAIL, E_FAIL };
    if (root) {
        made[0] = device->CreateComputePipelineState(&cpso, IID_PPV_ARGS(&compute));
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.VS = { precise_depth_dxil, sizeof precise_depth_dxil };
        pso.SampleMask = 0xffffffff;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pso.RasterizerState.DepthClipEnable = TRUE;
        pso.DepthStencilState.DepthEnable = TRUE;
        pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.DSVFormat = DXGI_FORMAT_D32_FLOAT;
        pso.SampleDesc.Count = 1;
        made[1] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&depth_only));
        pso.VS = { precise_base_dxil, sizeof precise_base_dxil };
        pso.PS = { precise_ps_dxil, sizeof precise_ps_dxil };
        pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.NumRenderTargets = 1;
        pso.RTVFormats[0] = DXGI_FORMAT_R32_UINT;
        pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO;
        for (UINT i = 0; i < 2; i++) {
            pso.DepthStencilState.DepthFunc = i ? D3D12_COMPARISON_FUNC_LESS_EQUAL : D3D12_COMPARISON_FUNC_EQUAL;
            made[2 + i] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&base[i]));
        }
        pso.PS = { precise_push_base_dxil, sizeof precise_push_base_dxil };
        pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_EQUAL;
        made[5] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&push_base));
        pso.VS = { precise_free_base_dxil, sizeof precise_free_base_dxil };
        made[7] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&free_base));
        pso.VS = { precise_base_dxil, sizeof precise_base_dxil };
        pso.PS = { precise_push_depth_dxil, sizeof precise_push_depth_dxil };
        pso.NumRenderTargets = 0;
        pso.RTVFormats[0] = DXGI_FORMAT_UNKNOWN;
        pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        made[4] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&push_depth));
        pso.VS = { precise_free_depth_dxil, sizeof precise_free_depth_dxil };
        made[6] = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&free_depth));
    }
    line("precise_setup", "root=%08lx cs=%08lx depth=%08lx equal=%08lx less_equal=%08lx push=%08lx,%08lx free=%08lx,%08lx", hr, made[0], made[1], made[2], made[3], made[4], made[5], made[6], made[7]);
    if (!compute || !depth_only || !base[0] || !base[1] || !push_depth || !push_base || !free_depth || !free_base) return;
    // 离原点一百多万的位置，和眼睛只差几十
    float constants[28] = { 1234567.25f, -987654.5f, 345678.75f, 1e6f, 0.0123f, 0.0456f, -0.0789f, 0.01f, 1234500.5f, -987600.25f, 345678.25f, 1.0001220703125f,
                            0.0031f, -0.0027f, 0.0009f, 1.0003662109375f, 17.3f, 5.1f, -3.3f, 0, 0.00033f, 0.0012f, -0.0007f, 0, 0, 3, 0, 0 };
    constants[24] = (float)((double)constants[11] * constants[15]); // 乘积舍入以后的数：不合并时减出来正好是 0
    const UINT size = 128;
    D3D12_RESOURCE_DESC colour_desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, size, size, 1, 1), depth_desc = colour_desc;
    colour_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    depth_desc.Format = DXGI_FORMAT_D32_FLOAT;
    depth_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    ID3D12Resource *result = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12DescriptorHeap *targets = NULL, *depths = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&targets));
    heap.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
    device->CreateDescriptorHeap(&heap, IID_PPV_ARGS(&depths));
    if (!result || !readback || !targets || !depths) {
        line("precise_resources", "failed");
        return;
    }
    ID3D12GraphicsCommandList *list = NULL;
    if (SUCCEEDED(gpu.allocator->Reset()) && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, compute, IID_PPV_ARGS(&list)))) {
        list->SetComputeRootSignature(root);
        list->SetComputeRoot32BitConstants(0, 28, constants, 0);
        list->SetComputeRootUnorderedAccessView(1, result->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(readback, 0, result, 0, 256);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        const UINT *v = NULL;
        if (SUCCEEDED(readback->Map(0, NULL, (void **)&v)) && v) {
            line("precise_far", "close=%08lx wait=%lu %08x %08x %08x", closed, waited, v[0], v[1], v[2]);
            line("precise_lost", "sum=%08x lost=%08x", v[3], v[4]);
            line("precise_mad", "product=%08x rest=%08x mad=%08x", v[5], v[6], v[7]);
            line("precise_carry", "total=%08x carry=%08x", v[8], v[9]);
            line("precise_divide", "third=%08x back=%08x", v[10], v[11]);
            readback->Unmap(0, NULL);
        }
        list->Release();
    }
    const float rows[12] = { 0.2f, 0.01f, 0.03f, -14.4f, 0.013f, 0.18f, 0.02f, 7.296f, 0.005f, 0.003f, 0.1f, 1.2f };
    memcpy(constants + 16, rows, sizeof rows);
    // 头两回是只有顶点着色器算深度；后面几回像素自己写深度，往里推得越来越多；free 的两个顶点着色器不是同一个，也都没标 precise
    const float pushes[] = { 1, 1, 0.02f, 0.3f, 2, 40, 0.02f, 0.3f, 2, 40 };
    static const char *const names[] = { "precise_draw_equal", "precise_draw_less_equal", "precise_push_small", "precise_push_some", "precise_push_more", "precise_push_far",
                                         "precise_free_small", "precise_free_some", "precise_free_more", "precise_free_far" };
    for (UINT i = 0; i < ARRAYSIZE(names); i++) {
        const char *name = names[i];
        constants[15] = pushes[i];
        ID3D12Resource *colour = make_resource(device, colour_desc, D3D12_RESOURCE_STATE_RENDER_TARGET), *depth = make_resource(device, depth_desc, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        if (!colour || !depth || FAILED(gpu.allocator->Reset()) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, i < 2 ? depth_only : i < 6 ? push_depth : free_depth, IID_PPV_ARGS(&list)))) {
            line(name, "failed");
            return;
        }
        D3D12_CPU_DESCRIPTOR_HANDLE rtv = targets->GetCPUDescriptorHandleForHeapStart(), dsv = depths->GetCPUDescriptorHandleForHeapStart();
        device->CreateRenderTargetView(colour, NULL, rtv);
        device->CreateDepthStencilView(depth, NULL, dsv);
        const float black[4] = {};
        list->ClearRenderTargetView(rtv, black, 0, NULL);
        list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
        D3D12_VIEWPORT viewport = { 0, 0, (float)size, (float)size, 0, 1 };
        D3D12_RECT scissor = { 0, 0, (LONG)size, (LONG)size };
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->SetGraphicsRootSignature(root);
        list->SetGraphicsRoot32BitConstants(0, 28, constants, 0);
        list->SetGraphicsRootUnorderedAccessView(1, readback ? result->GetGPUVirtualAddress() : 0);
        list->OMSetRenderTargets(0, NULL, FALSE, &dsv);
        list->DrawInstanced(40 * 40 * 6, 1, 0, 0);
        list->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
        list->SetPipelineState(i < 2 ? base[i] : i < 6 ? push_base : free_base);
        list->DrawInstanced(40 * 40 * 6, 1, 0, 0);
        barrier(list, colour, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier(list, depth, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged colours, depths_back;
        stage_readback(device, list, colour, 0, 1, colours);
        stage_readback(device, list, depth, 0, 1, depths_back);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        BYTE *c = NULL, *d = NULL;
        UINT covered = 0, missing = 0;
        if (colours.buffer && depths_back.buffer && SUCCEEDED(colours.buffer->Map(0, NULL, (void **)&c)) && SUCCEEDED(depths_back.buffer->Map(0, NULL, (void **)&d)) && c && d) {
            for (UINT y = 0; y < size; y++)
                for (UINT x = 0; x < size; x++) {
                    UINT value;
                    float z;
                    memcpy(&value, c + colours.layouts[0].Offset + y * colours.layouts[0].Footprint.RowPitch + x * 4, 4);
                    memcpy(&z, d + depths_back.layouts[0].Offset + y * depths_back.layouts[0].Footprint.RowPitch + x * 4, 4);
                    covered += z < 1;
                    missing += z < 1 && value != 1;
                }
            colours.buffer->Unmap(0, NULL);
            depths_back.buffer->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu enough=%d missing=%u", closed, waited, covered > 8000, missing);
        list->Release();
        colour->Release();
        depth->Release();
    }
    targets->Release();
    depths->Release();
    result->Release();
    readback->Release();
    base[0]->Release();
    base[1]->Release();
    push_depth->Release();
    push_base->Release();
    free_depth->Release();
    free_base->Release();
    depth_only->Release();
    compute->Release();
    root->Release();
}

// 两张纹理格式不一样的拷贝（文档「Block Compression」里「Format Conversion using Direct3D 10.1」那张表、「CopyTextureRegion」）：位照搬，
// 不压缩那边的一个像素当压缩那边的一个 4x4 块；同一个无类型组里的格式也能互拷。源的每一格（像素或块）填一个字母，目标先填满 0xEE，
// 拷完按格打出来：字母是源的第几格，. 是没动过，? 是别的
static void texture_recast(ID3D12Device *device)
{
    struct Case {
        const char *name;
        DXGI_FORMAT from, to;
        UINT from_width, from_height, to_width, to_height, to_mips, to_mip, x, y;
        bool boxed;
        D3D12_BOX box;
        bool whole_resource;
    } cases[] = {
        { "bc3_uint4", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC3_UNORM, 4, 4, 16, 16, 1, 0, 0, 0, false, {}, false },
        { "bc3_uint4_box", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC3_UNORM, 4, 4, 16, 16, 1, 0, 4, 4, true, { 1, 1, 0, 3, 4, 1 }, false },
        { "bc3_uint4_all", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC3_UNORM, 4, 4, 16, 16, 1, 0, 0, 0, false, {}, true },
        { "bc3_uint4_mip1", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC3_UNORM, 2, 2, 16, 16, 5, 1, 0, 0, false, {}, false },
        { "bc3_uint4_mip3", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC3_UNORM, 1, 1, 16, 16, 5, 3, 0, 0, false, {}, false },
        { "bc5_uint4_box", DXGI_FORMAT_R32G32B32A32_UINT, DXGI_FORMAT_BC5_UNORM, 4, 4, 16, 16, 1, 0, 8, 0, true, { 2, 0, 0, 4, 3, 1 }, false },
        { "bc1_uint2", DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_BC1_UNORM, 4, 4, 16, 16, 1, 0, 0, 0, false, {}, false },
        { "bc1_uint2_box", DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_BC1_UNORM_SRGB, 4, 4, 16, 16, 1, 0, 4, 8, true, { 0, 2, 0, 3, 4, 1 }, false },
        { "bc4_ushort4_box", DXGI_FORMAT_R16G16B16A16_UINT, DXGI_FORMAT_BC4_UNORM, 4, 4, 16, 16, 1, 0, 8, 8, true, { 1, 1, 0, 3, 3, 1 }, false },
        { "uint4_bc3", DXGI_FORMAT_BC3_UNORM, DXGI_FORMAT_R32G32B32A32_UINT, 16, 16, 4, 4, 1, 0, 0, 0, false, {}, false },
        { "uint4_bc3_box", DXGI_FORMAT_BC3_UNORM, DXGI_FORMAT_R32G32B32A32_UINT, 16, 16, 4, 4, 1, 0, 1, 2, true, { 4, 8, 0, 16, 16, 1 }, false },
        { "uint2_bc1_box", DXGI_FORMAT_BC1_UNORM, DXGI_FORMAT_R32G32_UINT, 16, 16, 4, 4, 1, 0, 2, 1, true, { 8, 0, 0, 16, 12, 1 }, false },
        { "bc1_srgb", DXGI_FORMAT_BC1_UNORM, DXGI_FORMAT_BC1_UNORM_SRGB, 16, 16, 16, 16, 1, 0, 4, 0, true, { 0, 4, 0, 8, 12, 1 }, false },
        { "rgba8_srgb", DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, 4, 4, 4, 4, 1, 0, 1, 1, true, { 0, 0, 0, 2, 3, 1 }, false },
        { "rgba8_uint", DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UINT, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, false },
        { "r32f_uint", DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32_FLOAT, 4, 4, 4, 4, 1, 0, 2, 0, true, { 0, 1, 0, 2, 4, 1 }, false },
        { "rgb9e5_uint", DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, false },
        // 深度图和普通图（同一个无类型组），深度图只能整张拷
        { "r32f_d32", DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_FLOAT, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, false },
        { "d32_r32f", DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_D32_FLOAT, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, false },
        { "r16_d16", DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_R16_UNORM, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, false },
        { "d16_r16_all", DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_D16_UNORM, 4, 4, 4, 4, 1, 0, 0, 0, false, {}, true },
    };
    for (auto &c : cases) {
        char name[64];
        snprintf(name, sizeof name, "recast_%s", c.name);
        Submit gpu;
        ID3D12GraphicsCommandList *list = NULL;
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "setup failed");
            continue;
        }
        HRESULT hr = S_OK, hr2 = S_OK;
        D3D12_RESOURCE_DESC from_desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.from, c.from_width, c.from_height, 1, 1);
        D3D12_RESOURCE_DESC to_desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, c.to, c.to_width, c.to_height, 1, (UINT16)c.to_mips);
        if (c.from == DXGI_FORMAT_D32_FLOAT || c.from == DXGI_FORMAT_D16_UNORM) from_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        if (c.to == DXGI_FORMAT_D32_FLOAT || c.to == DXGI_FORMAT_D16_UNORM) to_desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        ID3D12Resource *from = make_resource(device, from_desc, D3D12_RESOURCE_STATE_COPY_DEST, &hr);
        ID3D12Resource *to = make_resource(device, to_desc, D3D12_RESOURCE_STATE_COPY_DEST, &hr2);
        if (!from || !to) {
            line(name, "create=%08lx %08lx", hr, hr2);
            continue;
        }
        UINT block = c.from >= DXGI_FORMAT_BC1_TYPELESS && c.from <= DXGI_FORMAT_BC5_SNORM ? 4 : 1, across = c.from_width / block;
        D3D12_RESOURCE_DESC desc = from->GetDesc();
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT layout = {};
        UINT rows = 0;
        UINT64 row_bytes = 0, total = 0;
        device->GetCopyableFootprints(&desc, 0, 1, 0, &layout, &rows, &row_bytes, &total);
        UINT unit = (UINT)row_bytes / across;
        auto letter = [unit](UINT index, UINT b) { return (BYTE)(index * 5 + b * 11 + 1); };
        Staged up, fill, back;
        stage_upload(device, list, from, 0, 1, up, [&](UINT, UINT, UINT row, UINT b) { return letter(row * across + b / unit, b % unit); });
        stage_upload(device, list, to, 0, c.to_mips, fill, [](UINT, UINT, UINT, UINT) { return (BYTE)0xEE; });
        barrier(list, from, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        if (c.whole_resource) list->CopyResource(to, from);
        else {
            D3D12_TEXTURE_COPY_LOCATION target = {}, source = {};
            target.pResource = to;
            target.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            target.SubresourceIndex = c.to_mip;
            source.pResource = from;
            source.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            list->CopyTextureRegion(&target, c.x, c.y, 0, &source, c.boxed ? &c.box : NULL);
        }
        barrier(list, to, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, to, c.to_mip, 1, back);
        HRESULT closed = list->Close();
        DWORD waited = gpu.run(list);
        char said[128] = "";
        BYTE *p = NULL;
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&p)) && p) {
            const D3D12_PLACED_SUBRESOURCE_FOOTPRINT &at = back.layouts[0];
            UINT step = c.to >= DXGI_FORMAT_BC1_TYPELESS && c.to <= DXGI_FORMAT_BC5_SNORM ? 4 : 1;
            size_t used = 0;
            for (UINT y = 0; y < (at.Footprint.Height + step - 1) / step; y++) {
                if (y) said[used++] = '/';
                for (UINT x = 0; x < (at.Footprint.Width + step - 1) / step; x++) {
                    const BYTE *one = p + at.Offset + y * at.Footprint.RowPitch + x * unit;
                    char mark = '?';
                    for (UINT k = 0; k < 17 && mark == '?'; k++) {
                        UINT same = 0;
                        for (UINT b = 0; b < unit; b++) same += one[b] == (k == 16 ? 0xEE : letter(k, b));
                        if (same == unit) mark = k == 16 ? '.' : (char)('a' + k);
                    }
                    said[used++] = mark;
                }
            }
            back.buffer->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu %s removed=%08lx", closed, waited, said, device->GetDeviceRemovedReason());
        list->Release();
        from->Release();
        to->Release();
    }
}

// 块压缩、三维、数组、一维：填进去再读回来，数不一样的字节；块压缩再从一张拷一块到另一张，三维读一片，数组整个拷到另一张
static void texture_shapes(ID3D12Device *device)
{
    Submit gpu;
    ID3D12GraphicsCommandList *list = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line("shapes", "setup failed");
        return;
    }
    auto pattern = [](UINT sub, UINT z, UINT row, UINT b) { return (BYTE)(sub * 71 + z * 29 + row * 13 + b * 7 + 3); };
    struct Shape {
        const char *name;
        D3D12_RESOURCE_DESC desc;
        UINT subresources;
        ID3D12Resource *texture = NULL;
        HRESULT created = S_OK;
        Staged up, back;
    } shapes[] = {
        { "bc1", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC1_UNORM, 8, 8, 1, 2), 2 },
        { "bc7", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC7_UNORM, 12, 8, 1, 1), 1 },
        { "volume", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 3, 1), 1 },
        { "array", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 3, 2), 6 },
        { "line", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE1D, DXGI_FORMAT_R8G8B8A8_UNORM, 8, 1, 1, 1), 1 },
        { "rgba16f", texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16G16B16A16_FLOAT, 5, 3, 1, 1), 1 },
    };
    for (auto &shape : shapes) {
        shape.texture = make_resource(device, shape.desc, D3D12_RESOURCE_STATE_COPY_DEST, &shape.created);
        if (!shape.texture) continue;
        stage_upload(device, list, shape.texture, 0, shape.subresources, shape.up, pattern);
        barrier(list, shape.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, shape.texture, 0, shape.subresources, shape.back);
    }
    // 一张一层的 BC1 8x8：从 shapes[0] 的 mip 0 拷右下那一块 (4,4)-(8,8) 到它的 (0,0)；
    // 一张 4x4x3 的数组（两级 mip）：整个拷（CopyResource）；三维的读第 1 片（盒子 z 1～2）
    ID3D12Resource *block_target = make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_BC1_UNORM, 8, 8, 1, 1), D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12Resource *array_copy = make_resource(device, shapes[3].desc, D3D12_RESOURCE_STATE_COPY_DEST);
    Staged block_back, array_back;
    ID3D12Resource *slice_back = NULL;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT slice_layout = {};
    if (block_target && shapes[0].texture) {
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = block_target;
        to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        from.pResource = shapes[0].texture;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        D3D12_BOX box = { 4, 4, 0, 8, 8, 1 };
        list->CopyTextureRegion(&to, 0, 0, 0, &from, &box);
        barrier(list, block_target, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, block_target, 0, 1, block_back);
    }
    if (array_copy && shapes[3].texture) {
        list->CopyResource(array_copy, shapes[3].texture);
        barrier(list, array_copy, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, list, array_copy, 0, 6, array_back);
    }
    if (shapes[2].texture) {
        D3D12_RESOURCE_DESC slice = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 4, 1, 1);
        UINT64 total = 0;
        device->GetCopyableFootprints(&slice, 0, 1, 0, &slice_layout, NULL, NULL, &total);
        slice_back = make_buffer(device, D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
        to.pResource = slice_back;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = slice_layout;
        from.pResource = shapes[2].texture;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        D3D12_BOX box = { 0, 0, 1, 4, 4, 2 };
        list->CopyTextureRegion(&to, 0, 0, 0, &from, &box);
    }
    HRESULT closed = list->Close();
    DWORD waited = gpu.run(list);
    char said[700] = "";
    for (auto &shape : shapes) {
        size_t used = strlen(said);
        if (!shape.texture || !shape.back.buffer)
            snprintf(said + used, sizeof said - used, " %s:create=%08lx", shape.name, shape.created);
        else
            snprintf(said + used, sizeof said - used, " %s:wrong=%u", shape.name, count_same(shape.back, pattern));
    }
    line("shapes", "close=%08lx wait=%lu%s removed=%08lx", closed, waited, said, device->GetDeviceRemovedReason());
    // 拷过去的那一块：BC1 一块 8 字节，(4,4) 那块在源的第 1 行第 1 块
    unsigned block_wrong = ~0u, array_wrong = ~0u, slice_wrong = ~0u;
    if (block_back.buffer) {
        BYTE *p = NULL;
        if (SUCCEEDED(block_back.buffer->Map(0, NULL, (void **)&p)) && p) {
            block_wrong = 0;
            for (UINT b = 0; b < 8; b++) block_wrong += p[block_back.layouts[0].Offset + b] != pattern(0, 0, 1, 8 + b);
            block_back.buffer->Unmap(0, NULL);
        }
    }
    if (array_back.buffer) array_wrong = count_same(array_back, pattern);
    if (slice_back) {
        BYTE *p = NULL;
        if (SUCCEEDED(slice_back->Map(0, NULL, (void **)&p)) && p) {
            slice_wrong = 0;
            for (UINT r = 0; r < 4; r++)
                for (UINT b = 0; b < 16; b++) slice_wrong += p[slice_layout.Offset + r * slice_layout.Footprint.RowPitch + b] != pattern(0, 1, r, b);
            slice_back->Unmap(0, NULL);
        }
    }
    line("shapes_copy", "block=%u array=%u slice=%u", block_wrong, array_wrong, slice_wrong);
    if (slice_back) slice_back->Release();
    if (array_copy) array_copy->Release();
    if (block_target) block_target->Release();
    for (auto &shape : shapes)
        if (shape.texture) shape.texture->Release();
    list->Release();
}

// ---- 别的 D3D12 程序最先会用到的（v5-75）----
// 影之刃零一样都没用，普通的示例、别的引擎开头就用：问格式有几个平面、几倍采样，驻留，解析多重采样，命令包，条件画，渲染过程，新版的建资源
struct Plain { // 不带贴图的三角形管线，顶点在一块上传缓冲里：0..2 左下、3..5 右上，都是黄的
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12Resource *vertices = NULL;
    D3D12_VERTEX_BUFFER_VIEW view = {};
    HRESULT hr = E_FAIL;
    bool open(ID3D12Device *device, UINT samples, UINT mask = 0xffffffff, D3D12_SHADER_BYTECODE pixel = { triangle_ps_dxil, sizeof triangle_ps_dxil }, UINT quality = 0)
    {
        ID3DBlob *blob = NULL;
        D3D12_ROOT_SIGNATURE_DESC root_desc = {};
        root_desc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
        hr = D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
        if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
        if (blob) blob->Release();
        D3D12_INPUT_ELEMENT_DESC layout[] = {
            { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
            { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        };
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root;
        pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil };
        pso.PS = pixel;
        pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.SampleMask = mask;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pso.RasterizerState.DepthClipEnable = TRUE;
        pso.InputLayout = { layout, 2 };
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pso.NumRenderTargets = 1;
        pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        pso.SampleDesc = { samples, quality };
        if (SUCCEEDED(hr)) hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
        const float data[6][7] = {
            { -0.75f, -0.75f, 0, 1, 1, 0, 1 },  { -0.0625f, -0.75f, 0, 1, 1, 0, 1 }, { -0.75f, -0.0625f, 0, 1, 1, 0, 1 },
            { 0.0625f, 0.0625f, 0, 1, 1, 0, 1 }, { 0.75f, 0.0625f, 0, 1, 1, 0, 1 },   { 0.0625f, 0.75f, 0, 1, 1, 0, 1 },
        };
        vertices = upload_bytes(device, data, sizeof data);
        if (vertices) view = { vertices->GetGPUVirtualAddress(), sizeof data, sizeof data[0] };
        return SUCCEEDED(hr) && vertices;
    }
    void set(ID3D12GraphicsCommandList *list)
    {
        list->SetGraphicsRootSignature(root);
        list->SetPipelineState(pipeline);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->IASetVertexBuffers(0, 1, &view);
    }
    ~Plain()
    {
        if (vertices) vertices->Release();
        if (pipeline) pipeline->Release();
        if (root) root->Release();
    }
};

static void common_features(ID3D12Device *device)
{
    // 每种格式几个平面；认不得的号答什么
    char odd[600] = "", bad[600] = "";
    UINT ones = 0;
    for (UINT format = 0; format <= 132; format++) {
        D3D12_FEATURE_DATA_FORMAT_INFO info = { (DXGI_FORMAT)format, 77 };
        HRESULT hr = device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_INFO, &info, sizeof info);
        if (hr != S_OK) snprintf(bad + strlen(bad), sizeof bad - strlen(bad), " %u:%lx/%u", format, hr & 0xffff, info.PlaneCount);
        else if (info.PlaneCount != 1) snprintf(odd + strlen(odd), sizeof odd - strlen(odd), " %u:%u", format, info.PlaneCount);
        else ones++;
    }
    line("format_planes", "one=%u other:%s", ones, odd);
    line("format_planes_bad", "%s", bad);
    // 几倍采样：1 倍、0 倍、3 倍、认不得的格式、压缩的格式怎么答是规矩；2、4、8 倍有几档是显卡自己的
    const DXGI_FORMAT formats[] = { DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_BC1_UNORM,
                                    DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_UNKNOWN, (DXGI_FORMAT)200 };
    for (DXGI_FORMAT format : formats) {
        char rules[200] = "", levels[200] = "";
        for (UINT count : { 0u, 1u, 2u, 3u, 4u, 8u, 16u, 32u, 33u }) {
            D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS ask = {};
            ask.Format = format;
            ask.SampleCount = count;
            ask.NumQualityLevels = 77;
            HRESULT hr = device->CheckFeatureSupport(D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, &ask, sizeof ask);
            const bool mine = count == 2 || count == 4 || count == 8 || count == 16;
            snprintf((mine ? levels : rules) + strlen(mine ? levels : rules), 200 - strlen(mine ? levels : rules), " %u:%08lx/%u", count, hr, ask.NumQualityLevels);
        }
        char name[40];
        snprintf(name, sizeof name, "samples_%u", format);
        line(name, "%s", rules);
        snprintf(name, sizeof name, "info_samples_%u", format);
        line(name, "%s", levels);
    }
    // 别的几项：答不答得上来
    D3D12_FEATURE_DATA_COMMAND_QUEUE_PRIORITY priority = { D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_HIGH, 7 }, global = { D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_GLOBAL_REALTIME, 7 };
    D3D12_FEATURE_DATA_SHADER_CACHE cache = {};
    D3D12_FEATURE_DATA_SERIALIZATION serialization = {};
    D3D12_FEATURE_DATA_CROSS_NODE cross = {};
    D3D12_FEATURE_DATA_PROTECTED_RESOURCE_SESSION_SUPPORT protection = {};
    D3D12_FEATURE_DATA_D3D12_OPTIONS8 options8 = {};
    D3D12_FEATURE_DATA_D3D12_OPTIONS10 options10 = {};
    const HRESULT hr_priority = device->CheckFeatureSupport(D3D12_FEATURE_COMMAND_QUEUE_PRIORITY, &priority, sizeof priority),
                  hr_global = device->CheckFeatureSupport(D3D12_FEATURE_COMMAND_QUEUE_PRIORITY, &global, sizeof global),
                  hr_cache = device->CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE, &cache, sizeof cache),
                  hr_serialization = device->CheckFeatureSupport(D3D12_FEATURE_SERIALIZATION, &serialization, sizeof serialization),
                  hr_cross = device->CheckFeatureSupport(D3D12_FEATURE_CROSS_NODE, &cross, sizeof cross),
                  hr_protection = device->CheckFeatureSupport(D3D12_FEATURE_PROTECTED_RESOURCE_SESSION_SUPPORT, &protection, sizeof protection),
                  hr_8 = device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS8, &options8, sizeof options8), hr_10 = device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS10, &options10, sizeof options10);
    line("features_more", "priority=%08lx/%d global=%08lx cache=%08lx serialization=%08lx cross=%08lx protected=%08lx options8=%08lx options10=%08lx", hr_priority,
         priority.PriorityForTypeIsSupported, hr_global, hr_cache, hr_serialization, hr_cross, hr_protection, hr_8, hr_10);
    line("info_features_more", "global=%d cache=%x serialization=%x cross=%x/%d protected=%x unaligned=%d rates=%d/%d", global.PriorityForTypeIsSupported, cache.SupportFlags,
         serialization.HeapSerializationTier, cross.SharingTier, cross.AtomicShaderInstructions, protection.Support, options8.UnalignedBlockTexturesSupported,
         options10.VariableRateShadingSumCombinerSupported, options10.MeshShaderPerPrimitiveShadingRateSupported);
    D3D12_FEATURE_DATA_D3D12_OPTIONS1 options1 = {};
    device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, &options1, sizeof options1);
    line("options1_states", "expanded=%d", options1.ExpandedComputeResourceStates); // 文档：这一项问得成就一定是 TRUE
    // 后来加的几项，头文件里不一定有结构：几个字节才收，答了什么（各台机器不一样，只记不比）
    for (UINT which = 42; which <= 56; which++) {
        UINT taken = 0, words[16];
        for (UINT bytes = 4; bytes <= sizeof words && !taken; bytes += 4) {
            memset(words, 0, sizeof words);
            if (SUCCEEDED(device->CheckFeatureSupport((D3D12_FEATURE)which, words, bytes))) taken = bytes;
        }
        char name[40], text[200] = {};
        int at = 0;
        for (UINT i = 0; i < taken / 4; i++) at += snprintf(text + at, sizeof text - at, i ? ",%x" : "%x", words[i]);
        snprintf(name, sizeof name, "%sfeatures_newer_%u", which > 48 && which != 54 ? "info_" : "", which);
        line(name, "bytes=%u", taken);
        snprintf(name, sizeof name, "info_features_newer_%u_says", which);
        line(name, "%s", text);
    }
}

// 驻留、自定义堆、新版的建资源
static void common_memory(ID3D12Device *device)
{
    UseKept kept;
    ID3D12Resource *texture = kept(make_texture(device, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON)),
                   *buffer = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON));
    ID3D12DescriptorHeap *descriptors = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 4, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&descriptors));
    kept(descriptors);
    ID3D12Heap *heap = NULL;
    D3D12_HEAP_DESC memory = {};
    memory.SizeInBytes = 65536;
    memory.Properties.Type = D3D12_HEAP_TYPE_DEFAULT;
    memory.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    device->CreateHeap(&memory, IID_PPV_ARGS(&heap));
    kept(heap);
    ID3D12Pageable *all[] = { texture, buffer, descriptors, heap };
    const HRESULT hr_make = device->MakeResident(4, all), hr_evict = device->Evict(4, all), hr_again = device->MakeResident(4, all);
    ID3D12Device3 *device3 = NULL;
    ID3D12Fence *fence = NULL;
    HRESULT hr_enqueue = E_NOINTERFACE;
    UINT64 reached = 99;
    if (SUCCEEDED(device->QueryInterface(IID_PPV_ARGS(&device3))) && SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) {
        hr_enqueue = device3->EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, 4, all, fence, 5);
        HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
        fence->SetEventOnCompletion(5, done);
        WaitForSingleObject(done, 2000);
        CloseHandle(done);
        reached = fence->GetCompletedValue();
    }
    kept(fence), kept(device3);
    line("resident", "make=%08lx evict=%08lx again=%08lx enqueue=%08lx fence=%llu", hr_make, hr_evict, hr_again, hr_enqueue, (unsigned long long)reached);
    char said[200] = "";
    for (D3D12_HEAP_TYPE type : { D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_READBACK }) {
        D3D12_HEAP_PROPERTIES p = device->GetCustomHeapProperties(0, type);
        snprintf(said + strlen(said), sizeof said - strlen(said), " %d:%d/%d/%d/%u/%u", type, p.Type, p.CPUPageProperty, p.MemoryPoolPreference, p.CreationNodeMask, p.VisibleNodeMask);
    }
    D3D12_FEATURE_DATA_ARCHITECTURE arch = {};
    device->CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE, &arch, sizeof arch);
    line("info_heap_properties", "uma=%d coherent=%d%s", arch.UMA, arch.CacheCoherentUMA, said);
    // 照问来的自定义堆建一个能写的贴图，CPU 直接写进去再直接读出来（WriteToSubresource、ReadFromSubresource）
    D3D12_HEAP_PROPERTIES custom = device->GetCustomHeapProperties(0, D3D12_HEAP_TYPE_READBACK);
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = 8;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    ID3D12Resource *direct = NULL;
    HRESULT hr_custom = device->CreateCommittedResource(&custom, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, NULL, IID_PPV_ARGS(&direct));
    kept(direct);
    UINT32 in[64], out[64] = {};
    for (UINT i = 0; i < 64; i++) in[i] = 0x01020304 * (i + 1);
    HRESULT hr_map = E_FAIL, hr_write = E_FAIL, hr_read = E_FAIL;
    if (direct) {
        hr_map = direct->Map(0, NULL, NULL);
        hr_write = direct->WriteToSubresource(0, NULL, in, 32, 256);
        hr_read = direct->ReadFromSubresource(out, 32, 256, 0, NULL);
        direct->Unmap(0, NULL);
    }
    line("custom_texture", "make=%08lx map=%08lx write=%08lx read=%08lx same=%d", hr_custom, hr_map, hr_write, hr_read, !memcmp(in, out, sizeof in));
    // 新版的建法：和老的一样，多几个用不着的参数
    ID3D12Device4 *device4 = NULL;
    ID3D12Device8 *device8 = NULL;
    ID3D12Device10 *device10 = NULL;
    device->QueryInterface(IID_PPV_ARGS(&device4)), kept(device4);
    device->QueryInterface(IID_PPV_ARGS(&device8)), kept(device8);
    device->QueryInterface(IID_PPV_ARGS(&device10)), kept(device10);
    D3D12_HEAP_PROPERTIES normal = { D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 0, 0 };
    D3D12_RESOURCE_DESC1 desc1 = {};
    memcpy(&desc1, &desc, sizeof desc);
    HRESULT hr_list = E_NOINTERFACE, hr_committed1 = E_NOINTERFACE, hr_heap1 = E_NOINTERFACE, hr_committed2 = E_NOINTERFACE, hr_placed1 = E_NOINTERFACE, hr_committed3 = E_NOINTERFACE, hr_reset = E_FAIL, hr_first = E_FAIL;
    UINT64 size = 0, size2 = 0;
    if (device4) {
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12CommandAllocator *allocator = NULL;
        ID3D12Resource *made = NULL;
        ID3D12Heap *heap1 = NULL;
        device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator)), kept(allocator);
        hr_list = device4->CreateCommandList1(0, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_FLAG_NONE, IID_PPV_ARGS(&list)), kept(list);
        if (list) hr_first = list->Close(), hr_reset = list->Reset(allocator, NULL), list->Close(); // 建出来就是关着的
        hr_committed1 = device4->CreateCommittedResource1(&normal, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, NULL, NULL, IID_PPV_ARGS(&made)), kept(made);
        hr_heap1 = device4->CreateHeap1(&memory, NULL, IID_PPV_ARGS(&heap1)), kept(heap1);
        size = device->GetResourceAllocationInfo(0, 1, &desc).SizeInBytes;
    }
    if (device8) {
        ID3D12Resource *made = NULL, *placed = NULL;
        hr_committed2 = device8->CreateCommittedResource2(&normal, D3D12_HEAP_FLAG_NONE, &desc1, D3D12_RESOURCE_STATE_COMMON, NULL, NULL, IID_PPV_ARGS(&made)), kept(made);
        D3D12_RESOURCE_DESC1 flat = {};
        flat.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
        flat.Width = 1024, flat.Height = 1, flat.DepthOrArraySize = 1, flat.MipLevels = 1, flat.SampleDesc.Count = 1, flat.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        hr_placed1 = device8->CreatePlacedResource1(heap, 0, &flat, D3D12_RESOURCE_STATE_COMMON, NULL, IID_PPV_ARGS(&placed)), kept(placed);
        D3D12_RESOURCE_ALLOCATION_INFO1 each = {};
        size2 = device8->GetResourceAllocationInfo2(0, 1, &desc1, &each).SizeInBytes;
    }
    if (device10) {
        ID3D12Resource *made = NULL;
        hr_committed3 = device10->CreateCommittedResource3(&normal, D3D12_HEAP_FLAG_NONE, &desc1, D3D12_BARRIER_LAYOUT_COMMON, NULL, NULL, 0, NULL, IID_PPV_ARGS(&made)), kept(made);
    }
    line("newer_ways", "has4=%d has8=%d list=%08lx close=%08lx reset=%08lx committed1=%08lx heap1=%08lx committed2=%08lx placed1=%08lx same_size=%d", device4 != NULL, device8 != NULL, hr_list,
         hr_first, hr_reset, hr_committed1, hr_heap1, hr_committed2, hr_placed1, size == size2);
    line("info_newer_ways", "has10=%d committed3=%08lx", device10 != NULL, hr_committed3);
}

// 命令包（ExecuteBundle）、条件画（SetPredication）
static void common_lists(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain plain;
    UseKept kept;
    ID3D12CommandAllocator *small = NULL;
    ID3D12GraphicsCommandList *bundle = NULL, *list = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || !plain.open(device, 1) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_BUNDLE, IID_PPV_ARGS(&small))) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_BUNDLE, small, plain.pipeline, IID_PPV_ARGS(&bundle)))) {
        line("bundle_setup", "failed pipeline=%08lx bundle=%d", plain.hr, bundle != NULL);
        return;
    }
    kept(small), kept(bundle);
    // 包里自己设管线、图元、顶点，画左下；根签名、渲染目标、视口用外面的
    bundle->SetGraphicsRootSignature(plain.root);
    bundle->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    bundle->IASetVertexBuffers(0, 1, &plain.view);
    bundle->DrawInstanced(3, 1, 0, 0);
    HRESULT hr_bundle = bundle->Close();
    device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)), kept(list);
    canvas.begin(list);
    list->SetGraphicsRootSignature(plain.root);
    list->ExecuteBundle(bundle);
    canvas.end(list);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    canvas.report(device, "bundle_draw", hr_bundle ? hr_bundle : hr, waited);
    // 包画完以后外面接着画右上：顶点缓冲、管线是不是留着包里设的（文档：包里改的状态留给外面，图元类型除外）；同一个包一张列表里放两遍
    list->Reset(gpu.allocator, NULL);
    canvas.begin(list);
    list->SetGraphicsRootSignature(plain.root);
    list->ExecuteBundle(bundle);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 1, 3, 0);
    list->ExecuteBundle(bundle);
    canvas.end(list);
    hr = list->Close();
    waited = gpu.run(list);
    canvas.report(device, "bundle_after", hr, waited);

    // 条件：缓冲里 8 个字节是不是全 0，配两种做法；画、清屏、拷贝都听它的。条件在 SetPredication 那时候读
    const UINT64 values[] = { 0, 1, 0x100000000ull };
    ID3D12Resource *conditions = kept(upload_bytes(device, values, sizeof values));
    for (UINT i = 0; i < 6; i++) {
        list->Reset(gpu.allocator, NULL);
        canvas.begin(list);
        plain.set(list);
        list->SetPredication(conditions, (i % 3) * 8, i < 3 ? D3D12_PREDICATION_OP_EQUAL_ZERO : D3D12_PREDICATION_OP_NOT_EQUAL_ZERO);
        list->DrawInstanced(3, 1, 0, 0);
        list->SetPredication(NULL, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
        list->DrawInstanced(3, 1, 3, 0);
        canvas.end(list);
        hr = list->Close();
        waited = gpu.run(list);
        char name[40];
        snprintf(name, sizeof name, "predicate_%s_%u", i < 3 ? "zero" : "not", i % 3);
        canvas.report(device, name, hr, waited);
    }
    const float white[4] = { 1, 1, 0, 1 };
    for (UINT i = 0; i < 2; i++) { // 清屏听不听条件的；拷出来的那次不听（放在条件外面）
        list->Reset(gpu.allocator, NULL);
        canvas.begin(list);
        list->SetPredication(conditions, i * 8, D3D12_PREDICATION_OP_EQUAL_ZERO); // 是 0 就不做
        list->ClearRenderTargetView(canvas.rtv, white, 0, NULL);
        list->SetPredication(NULL, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
        canvas.end(list);
        hr = list->Close();
        waited = gpu.run(list);
        canvas.report(device, i ? "predicate_clear_1" : "predicate_clear_0", hr, waited);
    }
}

// 多重采样：建 4 倍的渲染目标，画一个斜边三角形，解析到 1 倍的，读回来数边上有几个像素是半透的
static void common_samples(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain plain, masked, other;
    UseKept kept;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device)) return;
    D3D12_RESOURCE_DESC desc = canvas.target->GetDesc();
    desc.SampleDesc.Count = 4;
    desc.MipLevels = 1;
    HRESULT hr_make = E_FAIL;
    ID3D12Resource *many = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr_make));
    D3D12_RESOURCE_DESC odd = desc;
    odd.SampleDesc.Count = 3;
    HRESULT hr_three = E_FAIL, hr_mips = E_FAIL, hr_plain = E_FAIL;
    kept(make_resource(device, odd, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr_three));
    odd = desc, odd.MipLevels = 2;
    kept(make_resource(device, odd, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr_mips));
    odd = desc, odd.Flags = D3D12_RESOURCE_FLAG_NONE;
    kept(make_resource(device, odd, D3D12_RESOURCE_STATE_COMMON, &hr_plain));
    const bool whole = plain.open(device, 4), half = masked.open(device, 4, 0x5) && other.open(device, 4, 0xe); // 同一对着色器、两种掩码
    line("samples_make", "four=%08lx three=%08lx mips=%08lx no_target=%08lx pipeline=%08lx masked=%08lx", hr_make, hr_three, hr_mips, hr_plain, plain.hr, masked.hr);
    if (!many || !whole || !half) return;
    UseViews views;
    ID3D12GraphicsCommandList *list = NULL;
    if (!views.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return;
    kept(list);
    D3D12_RENDER_TARGET_VIEW_DESC view = {};
    view.Format = desc.Format;
    view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    device->CreateRenderTargetView(many, &view, views.at[0]);
    ID3D12GraphicsCommandList1 *list1 = NULL;
    list->QueryInterface(IID_PPV_ARGS(&list1)), kept(list1);
    for (UINT how = 0; how < 4; how++) { // 0：整张解析；1：掩码只留 0、2 号采样点；2：ResolveSubresourceRegion 只解析左下一块；3：掩码只去掉 0 号
        if (how) list->Reset(gpu.allocator, NULL);
        const float black[4] = { 0, 0, 0, 1 };
        D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
        D3D12_RECT scissor = { 0, 0, 64, 64 }, part = { 0, 32, 32, 64 };
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(1, &views.at[0], FALSE, NULL);
        list->ClearRenderTargetView(views.at[0], black, 0, NULL);
        list->ClearRenderTargetView(canvas.rtv, black, 0, NULL);
        (how == 1 ? masked : how == 3 ? other : plain).set(list);
        list->DrawInstanced(6, 1, 0, 0);
        barrier(list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
        barrier(list, canvas.target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST);
        if (how == 2 && list1) list1->ResolveSubresourceRegion(canvas.target, 0, 0, 32, many, 0, &part, desc.Format, D3D12_RESOLVE_MODE_AVERAGE);
        else list->ResolveSubresource(canvas.target, 0, many, 0, desc.Format);
        barrier(list, many, D3D12_RESOURCE_STATE_RESOLVE_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        barrier(list, canvas.target, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET);
        canvas.end(list);
        HRESULT hr = list->Close();
        DWORD waited = gpu.run(list);
        BYTE *bytes = NULL;
        UINT shades[5] = {};
        if (SUCCEEDED(canvas.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
            for (UINT y = 0; y < 64; y++)
                for (UINT x = 0; x < 64; x++) shades[(bytes[canvas.footprint.Offset + y * canvas.footprint.Footprint.RowPitch + x * 4] + 32) / 64]++; // 0、64、128、191、255
            canvas.readback->Unmap(0, NULL);
        }
        line(how == 0 ? "samples_resolve" : how == 1 ? "samples_mask" : how == 2 ? "samples_region" : "samples_mask_other", "close=%08lx wait=%lu none=%u one=%u two=%u three=%u all=%u removed=%08lx", hr, waited, shades[0], shades[1],
             shades[2], shades[3], shades[4], device->GetDeviceRemovedReason());
    }
}

// 多重采样纹理多大、按多少对齐；着色器一个采样点一个采样点地读；像素着色器按采样点跑；命令包里设的图元类型留不留给外面
static void common_sample_reads(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain whole, each;
    UseKept kept;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device)) return;
    D3D12_RESOURCE_DESC desc = canvas.target->GetDesc();
    desc.SampleDesc.Count = 4, desc.MipLevels = 1;
    // 64x64 四倍是 64 KB 出头，1024x1024 的 16 MB；对齐给 0、64 KB、4 MB 各问一遍（多大各家不同，只比对齐和肯不肯）
    char text[400] = "";
    for (UINT big = 0; big < 2; big++)
        for (UINT64 align : { (UINT64)0, (UINT64)D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT, (UINT64)D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT }) {
            D3D12_RESOURCE_DESC one = desc;
            one.Width = one.Height = big ? 1024 : 64, one.Alignment = align;
            D3D12_RESOURCE_ALLOCATION_INFO info = device->GetResourceAllocationInfo(0, 1, &one);
            snprintf(text + strlen(text), sizeof text - strlen(text), "%s%u/%llu=%llu%s", *text ? " " : "", one.Height, (unsigned long long)align, (unsigned long long)info.Alignment,
                     info.SizeInBytes == ~0ull ? "!" : "");
        }
    line("samples_align", "%s", text);
    HRESULT hr_make = E_FAIL;
    ID3D12Resource *many = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr_make));
    const bool ready = whole.open(device, 4), split = each.open(device, 4, 0xffffffff, { samples_ps_dxil, sizeof samples_ps_dxil });
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *count = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = { samples_cs_dxil, sizeof samples_cs_dxil };
    HRESULT hr_root = device->CreateRootSignature(0, samples_cs_dxil, sizeof samples_cs_dxil, IID_PPV_ARGS(&root));
    pso.pRootSignature = root;
    HRESULT hr_count = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&count)) : E_FAIL;
    kept(root), kept(count);
    line("samples_read_make", "four=%08lx each=%08lx root=%08lx count=%08lx", hr_make, each.hr, hr_root, hr_count);
    ID3D12DescriptorHeap *shown = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    UseViews views;
    ID3D12GraphicsCommandList *list = NULL;
    static const UINT nothing[16] = {};
    ID3D12Resource *zero = kept(upload_bytes(device, nothing, sizeof nothing));
    ID3D12Resource *out = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, sizeof nothing, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12Resource *back = kept(make_buffer(device, D3D12_HEAP_TYPE_READBACK, sizeof nothing, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (!many || !ready || !split || !count || !zero || !out || !back || !views.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || FAILED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&shown))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return;
    kept(shown), kept(list);
    D3D12_RENDER_TARGET_VIEW_DESC view = {};
    view.Format = desc.Format, view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    device->CreateRenderTargetView(many, &view, views.at[0]);
    D3D12_SHADER_RESOURCE_VIEW_DESC seen = {};
    seen.Format = desc.Format, seen.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DMS, seen.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    device->CreateShaderResourceView(many, &seen, shown->GetCPUDescriptorHandleForHeapStart());
    const float black[4] = { 0, 0, 0, 1 };
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    for (UINT how = 0; how < 2; how++) { // 0：普通的画，数每个采样点盖到几个像素；1：按采样点跑的画，解析以后看平均
        if (how) list->Reset(gpu.allocator, NULL);
        list->RSSetViewports(1, &viewport);
        list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(1, &views.at[0], FALSE, NULL);
        list->ClearRenderTargetView(views.at[0], black, 0, NULL);
        (how ? each : whole).set(list);
        list->DrawInstanced(6, 1, 0, 0);
        if (!how) {
            barrier(list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
            list->CopyBufferRegion(out, 0, zero, 0, sizeof nothing);
            barrier(list, out, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            list->SetDescriptorHeaps(1, &shown);
            list->SetPipelineState(count);
            list->SetComputeRootSignature(root);
            list->SetComputeRootDescriptorTable(0, shown->GetGPUDescriptorHandleForHeapStart());
            list->SetComputeRootUnorderedAccessView(1, out->GetGPUVirtualAddress());
            list->Dispatch(8, 8, 1);
            barrier(list, out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(back, 0, out, 0, sizeof nothing);
            barrier(list, many, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        } else {
            barrier(list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
            barrier(list, canvas.target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST);
            list->ResolveSubresource(canvas.target, 0, many, 0, desc.Format);
            barrier(list, canvas.target, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET);
            canvas.end(list);
        }
        HRESULT hr = list->Close();
        DWORD waited = gpu.run(list);
        if (!how) {
            const UINT *v = NULL;
            if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
                line("samples_read", "close=%08lx wait=%lu hits=%u,%u,%u,%u where=%u,%u,%u,%u size=%ux%ux%u removed=%08lx", hr, waited, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9],
                     v[10], device->GetDeviceRemovedReason());
                back->Unmap(0, NULL);
            }
        } else {
            BYTE *bytes = NULL;
            if (SUCCEEDED(canvas.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
                auto at = [&](UINT x, UINT y) { return bytes + canvas.footprint.Offset + y * canvas.footprint.Footprint.RowPitch + x * 4; };
                const BYTE *inside = at(10, 52), *outside = at(2, 2);
                line("samples_each", "close=%08lx wait=%lu inside=%u,%u,%u,%u outside=%u,%u,%u,%u", hr, waited, inside[0], inside[1], inside[2], inside[3], outside[0], outside[1], outside[2],
                     outside[3]);
                canvas.readback->Unmap(0, NULL);
            }
        }
    }
    // 命令包里设成三角形，外面先设的是条带、包以后不重设就画：留的是包里的就画两个三角形（462 个像素），留的是外面的就画四个，盖得多
    Plain one;
    ID3D12CommandAllocator *small = NULL;
    ID3D12GraphicsCommandList *bundle = NULL;
    if (!one.open(device, 1) || FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_BUNDLE, IID_PPV_ARGS(&small))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_BUNDLE, small, one.pipeline, IID_PPV_ARGS(&bundle))))
        return;
    kept(small), kept(bundle);
    bundle->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    bundle->Close();
    list->Reset(gpu.allocator, NULL);
    canvas.begin(list);
    one.set(list);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    list->ExecuteBundle(bundle);
    list->DrawInstanced(6, 1, 0, 0); // 三角形列画两个；条带画四个，盖得多
    canvas.end(list);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    canvas.report(device, "bundle_topology", hr, waited);
}

// 清屏只清几块矩形（ClearRenderTargetView、ClearDepthStencilView 的 pRects）：出界的、空的、几层一起的、和画混着的、深度模板分开清的、多重采样的
static void common_rects(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain plain;
    UseKept kept;
    UseViews colors, depths;
    ID3D12GraphicsCommandList *list = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || !plain.open(device, 1) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
        !depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return;
    kept(list);
    const float yellow[4] = { 1, 1, 0, 1 }, black[4] = { 0, 0, 0, 1 }, half[4] = { 0.5f, 0.25f, 0, 0.5f }, five[4] = { 5, 0, 0, 0 }, seven[4] = { 7, 0, 0, 0 };
    const D3D12_RECT some[] = { { -5, -5, 10, 10 }, { 20, 20, 30, 40 }, { 60, 60, 100, 100 }, { 15, 15, 15, 30 }, { 40, 50, 30, 60 } };
    canvas.begin(list);
    list->ClearRenderTargetView(canvas.rtv, yellow, ARRAYSIZE(some), some); // 100 + 200 + 16；空的、反着的不算
    canvas.end(list);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    canvas.report(device, "rects_color", hr, waited);

    const D3D12_RECT left = { 0, 0, 20, 64 };
    list->Reset(gpu.allocator, NULL);
    canvas.begin(list);
    plain.set(list);
    list->DrawInstanced(3, 1, 0, 0);
    list->ClearRenderTargetView(canvas.rtv, black, 1, &left); // 左下那个三角形抹掉一半，后面还接着画右上
    list->DrawInstanced(3, 1, 3, 0);
    canvas.end(list);
    hr = list->Close();
    waited = gpu.run(list);
    canvas.report(device, "rects_between", hr, waited);

    // 深度、模板各清一块，互相不碰
    D3D12_RESOURCE_DESC desc = canvas.target->GetDesc();
    desc.Format = DXGI_FORMAT_R32G8X24_TYPELESS, desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    ID3D12Resource *deep = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_DEPTH_WRITE));
    D3D12_DEPTH_STENCIL_VIEW_DESC deep_view = {};
    deep_view.Format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, deep_view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
    if (deep) {
        const D3D12_RECT near_ = { 0, 0, 10, 10 }, mark = { 5, 5, 25, 15 };
        device->CreateDepthStencilView(deep, &deep_view, depths.at[0]);
        Staged back;
        list->Reset(gpu.allocator, NULL);
        list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 1.0f, 1, 0, NULL);
        list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH, 0.25f, 9, 1, &near_);
        list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_STENCIL, 0.5f, 7, 1, &mark);
        barrier(list, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
        const bool staged = stage_readback(device, list, deep, 0, 2, back);
        hr = list->Close();
        waited = gpu.run(list);
        UINT close_ = 0, far_ = 0, marked = 0, one = 0;
        if (staged && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            for (UINT y = 0; y < 64; y++)
                for (UINT x = 0; x < 64; x++) {
                    float d;
                    memcpy(&d, back.at(0, 0, y) + x * 4, 4);
                    const BYTE s = back.at(1, 0, y)[x];
                    close_ += d == 0.25f, far_ += d == 1.0f, marked += s == 7, one += s == 1;
                }
            back.buffer->Unmap(0, NULL);
        }
        line("rects_depth", "close=%08lx wait=%lu depth=%u+%u stencil=%u+%u removed=%08lx", hr, waited, close_, far_, marked, one, device->GetDeviceRemovedReason());
    }

    // 数组的第 1、2 层，第 1 级 mip；整数格式；sRGB 的整张清和只清一块写成的字节一样不一样
    desc = canvas.target->GetDesc();
    desc.DepthOrArraySize = 3, desc.MipLevels = 2;
    ID3D12Resource *layered = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
    desc.DepthOrArraySize = desc.MipLevels = 1, desc.Format = DXGI_FORMAT_R32_UINT;
    ID3D12Resource *whole = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
    ID3D12Resource *curved = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM, desc.SampleDesc.Count = 4;
    ID3D12Resource *many = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
    if (!layered || !whole || !curved || !many) return;
    D3D12_RENDER_TARGET_VIEW_DESC view = {};
    view.Format = DXGI_FORMAT_R8G8B8A8_UNORM, view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
    view.Texture2DArray.MipSlice = 1, view.Texture2DArray.FirstArraySlice = 1, view.Texture2DArray.ArraySize = 2;
    device->CreateRenderTargetView(layered, &view, colors.at[0]);
    for (UINT i = 0; i < 6; i++) { // 整张先清成黑的，一个子资源一个视图
        view.Texture2DArray.MipSlice = i % 2, view.Texture2DArray.FirstArraySlice = i / 2, view.Texture2DArray.ArraySize = 1;
        device->CreateRenderTargetView(layered, &view, colors.at[1 + i]);
    }
    device->CreateRenderTargetView(whole, NULL, colors.at[7]);
    device->CreateRenderTargetView(curved, NULL, colors.at[8]);
    device->CreateRenderTargetView(many, NULL, colors.at[9]);
    const D3D12_RECT tall = { 3, 4, 9, 40 }, box = { 8, 8, 24, 24 };
    Staged a, b, c;
    list->Reset(gpu.allocator, NULL);
    for (UINT i = 0; i < 6; i++) list->ClearRenderTargetView(colors.at[1 + i], black, 0, NULL);
    list->ClearRenderTargetView(colors.at[0], yellow, 1, &tall);
    list->ClearRenderTargetView(colors.at[7], five, 0, NULL);
    list->ClearRenderTargetView(colors.at[7], seven, 1, &box);
    list->ClearRenderTargetView(colors.at[8], half, 0, NULL);
    barrier(list, curved, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    Staged before;
    bool staged = stage_readback(device, list, curved, 0, 1, before);
    barrier(list, curved, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    list->ClearRenderTargetView(colors.at[8], black, 0, NULL);
    list->ClearRenderTargetView(colors.at[8], half, 1, &box);
    list->ClearRenderTargetView(colors.at[9], black, 0, NULL);
    list->ClearRenderTargetView(colors.at[9], yellow, 1, &box);
    barrier(list, layered, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, whole, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, curved, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    staged = stage_readback(device, list, layered, 0, 6, a) && stage_readback(device, list, whole, 0, 1, b) && stage_readback(device, list, curved, 0, 1, c) && staged;
    barrier(list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
    barrier(list, canvas.target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST);
    list->ResolveSubresource(canvas.target, 0, many, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
    barrier(list, canvas.target, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET);
    canvas.end(list);
    hr = list->Close();
    waited = gpu.run(list);
    auto open = [&](Staged &one) { return staged && SUCCEEDED(one.buffer->Map(0, NULL, (void **)&one.mapped)) && one.mapped; };
    if (open(a)) {
        UINT hit[6] = {};
        for (UINT i = 0; i < 6; i++)
            for (UINT y = 0; y < a.rows[i]; y++)
                for (UINT x = 0; x < a.layouts[i].Footprint.Width; x++) hit[i] += a.at(i, 0, y)[x * 4] == 255;
        line("rects_layers", "close=%08lx wait=%lu hit=%u,%u,%u,%u,%u,%u", hr, waited, hit[0], hit[1], hit[2], hit[3], hit[4], hit[5]);
    }
    if (open(b)) {
        UINT fives = 0, sevens = 0;
        for (UINT y = 0; y < 64; y++)
            for (UINT x = 0; x < 64; x++) fives += ((const UINT *)b.at(0, 0, y))[x] == 5, sevens += ((const UINT *)b.at(0, 0, y))[x] == 7;
        line("rects_uint", "five=%u seven=%u", fives, sevens);
    }
    if (open(before) && open(c)) {
        const BYTE *w = before.at(0, 0, 12) + 12 * 4, *r = c.at(0, 0, 12) + 12 * 4, *o = c.at(0, 0, 30) + 30 * 4;
        line("rects_srgb", "whole=%u,%u,%u,%u rect=%u,%u,%u,%u outside=%u,%u,%u,%u", w[0], w[1], w[2], w[3], r[0], r[1], r[2], r[3], o[0], o[1], o[2], o[3]);
    }
    canvas.report(device, "rects_samples", hr, waited);
}

// 深度带模板的贴图有两面：子资源号先数完所有 mip、所有层的深度，再数模板（文档「Subresources」的 plane slice）。一面怎么摆、只拷一面碰不碰另一面
static void common_planes(ID3D12Device *device)
{
    const struct { const char *name; DXGI_FORMAT format; } all[] = { { "d32s8", DXGI_FORMAT_D32_FLOAT_S8X24_UINT }, { "r32g8", DXGI_FORMAT_R32G8X24_TYPELESS }, { "d24s8", DXGI_FORMAT_D24_UNORM_S8_UINT },
                                                                     { "r24g8", DXGI_FORMAT_R24G8_TYPELESS } };
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, desc.Width = 40, desc.Height = 20, desc.DepthOrArraySize = 2, desc.MipLevels = 2, desc.SampleDesc.Count = 1;
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    for (auto &one : all) {
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT at[8] = {};
        UINT rows[8] = {};
        UINT64 sizes[8] = {}, total = 0;
        desc.Format = one.format;
        device->GetCopyableFootprints(&desc, 0, 8, 0, at, rows, sizes, &total);
        char said[500] = "", name[40];
        for (UINT i = 0; i < 8; i++)
            snprintf(said + strlen(said), sizeof said - strlen(said), "%s%llu:%ux%u/f%u/%u/%u/%llu", i ? " " : "", (unsigned long long)at[i].Offset, at[i].Footprint.Width, at[i].Footprint.Height,
                     (UINT)at[i].Footprint.Format, at[i].Footprint.RowPitch, rows[i], (unsigned long long)sizes[i]);
        snprintf(name, sizeof name, "planar_layout_%s", one.name);
        line(name, "%s total=%llu", said, (unsigned long long)total);
    }
    { // 宽一点的：分得清一行是按 512 对齐，还是按 256 对齐再翻倍
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT at[2] = {};
        UINT64 total = 0;
        D3D12_RESOURCE_DESC wide = desc;
        wide.Format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, wide.Width = 200, wide.DepthOrArraySize = wide.MipLevels = 1;
        device->GetCopyableFootprints(&wide, 0, 2, 0, at, NULL, NULL, &total);
        line("planar_layout_wide", "%u %u at=%llu total=%llu", at[0].Footprint.RowPitch, at[1].Footprint.RowPitch, (unsigned long long)at[1].Offset, (unsigned long long)total);
        wide.Width = 600;
        device->GetCopyableFootprints(&wide, 0, 2, 0, at, NULL, NULL, &total);
        line("planar_layout_wider", "%u %u at=%llu total=%llu", at[0].Footprint.RowPitch, at[1].Footprint.RowPitch, (unsigned long long)at[1].Offset, (unsigned long long)total);
    }
    { // 24 位深度的那一面拷进缓冲是什么数；从缓冲写回去再读出来
        Submit gpu;
        UseKept kept;
        UseViews depths;
        ID3D12GraphicsCommandList *list = NULL;
        D3D12_RESOURCE_DESC deep = desc;
        deep.Format = DXGI_FORMAT_R24G8_TYPELESS, deep.DepthOrArraySize = deep.MipLevels = 1;
        ID3D12Resource *a = kept(make_resource(device, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE));
        static UINT values[4] = { 0x00400000, 0x12ffffff, 0x00000001, 0 };
        ID3D12Resource *up = kept(upload_bytes(device, values, sizeof values));
        Staged back;
        if (a && up && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) &&
            SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            kept(list);
            D3D12_DEPTH_STENCIL_VIEW_DESC view = {};
            view.Format = DXGI_FORMAT_D24_UNORM_S8_UINT, view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
            device->CreateDepthStencilView(a, &view, depths.at[0]);
            const D3D12_RECT third = { 0, 0, 40, 5 };
            list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 1, 0xab, 0, NULL);
            list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH, 0.5f, 0, 1, &third);
            barrier(list, a, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
            D3D12_TEXTURE_COPY_LOCATION t = {}, f = {};
            t.pResource = a, t.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            f.pResource = up, f.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, f.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_TYPELESS, 4, 1, 1, 256 };
            list->CopyTextureRegion(&t, 0, 10, 0, &f, NULL);
            barrier(list, a, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            const bool staged = stage_readback(device, list, a, 0, 2, back);
            HRESULT hr = list->Close();
            DWORD waited = gpu.run(list);
            UINT seen[6] = {};
            BYTE stencil = 0;
            if (staged && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
                memcpy(&seen[0], back.at(0, 0, 0), 4), memcpy(&seen[1], back.at(0, 0, 19), 4), memcpy(&seen[2], back.at(0, 0, 10), 16);
                stencil = back.at(1, 0, 10)[0];
                back.buffer->Unmap(0, NULL);
            }
            line("planar_d24", "close=%08lx wait=%lu half=%08x one=%08x wrote=%08x,%08x,%08x,%08x stencil=%02x removed=%08lx", hr, waited, seen[0], seen[1], seen[2], seen[3], seen[4], seen[5], stencil,
                 device->GetDeviceRemovedReason());
        } else line("planar_d24", "setup");
    }
    { // 24 位深度的那一面和平常的 32 位贴图直接互拷（不经缓冲）
        Submit gpu;
        UseKept kept;
        UseViews depths;
        ID3D12GraphicsCommandList *list = NULL;
        D3D12_RESOURCE_DESC deep = desc, number = desc;
        deep.Format = DXGI_FORMAT_R24G8_TYPELESS, deep.DepthOrArraySize = deep.MipLevels = 1;
        number.Format = DXGI_FORMAT_R32_UINT, number.DepthOrArraySize = number.MipLevels = 1, number.Flags = D3D12_RESOURCE_FLAG_NONE;
        ID3D12Resource *a = kept(make_resource(device, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE)), *b = kept(make_resource(device, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE));
        ID3D12Resource *plain = kept(make_resource(device, number, D3D12_RESOURCE_STATE_COPY_DEST)), *marks = kept(make_resource(device, number, D3D12_RESOURCE_STATE_COPY_DEST));
        Staged up, back, back_b;
        if (a && b && plain && marks && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) &&
            SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            kept(list);
            D3D12_DEPTH_STENCIL_VIEW_DESC view = {};
            view.Format = DXGI_FORMAT_D24_UNORM_S8_UINT, view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
            device->CreateDepthStencilView(a, &view, depths.at[0]), device->CreateDepthStencilView(b, &view, depths.at[1]);
            const D3D12_RECT third = { 0, 0, 40, 5 };
            list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 1, 0xab, 0, NULL);
            list->ClearDepthStencilView(depths.at[0], D3D12_CLEAR_FLAG_DEPTH, 0.5f, 0, 1, &third);
            list->ClearDepthStencilView(depths.at[1], D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 0, 0xcd, 0, NULL);
            auto value = [](UINT, UINT, UINT y, UINT byte) { return (BYTE)((y < 5 ? 0x00400000u : y < 10 ? 0x12ffffffu : byte / 4 + 1) >> byte % 4 * 8); };
            const bool sent = stage_upload(device, list, marks, 0, 1, up, value);
            barrier(list, marks, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            barrier(list, a, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(list, b, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
            D3D12_TEXTURE_COPY_LOCATION t = {}, f = {};
            t.Type = f.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            t.pResource = plain, f.pResource = a, list->CopyTextureRegion(&t, 0, 0, 0, &f, NULL);
            t.pResource = b, f.pResource = marks, list->CopyTextureRegion(&t, 0, 0, 0, &f, NULL);
            barrier(list, plain, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(list, b, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            const bool staged = sent && stage_readback(device, list, plain, 0, 1, back) && stage_readback(device, list, b, 0, 2, back_b);
            HRESULT hr = list->Close();
            DWORD waited = gpu.run(list);
            UINT seen[5] = {};
            BYTE stencil = 0;
            if (staged && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && SUCCEEDED(back_b.buffer->Map(0, NULL, (void **)&back_b.mapped)) && back.mapped && back_b.mapped) {
                memcpy(&seen[0], back.at(0, 0, 0), 4), memcpy(&seen[1], back.at(0, 0, 19), 4);
                memcpy(&seen[2], back_b.at(0, 0, 0), 4), memcpy(&seen[3], back_b.at(0, 0, 6), 4), memcpy(&seen[4], back_b.at(0, 0, 12) + 8, 4);
                stencil = back_b.at(1, 0, 12)[0];
                back.buffer->Unmap(0, NULL), back_b.buffer->Unmap(0, NULL);
            }
            line("planar_d24_plain", "close=%08lx wait=%lu out=%08x,%08x in=%08x,%08x,%08x stencil=%02x removed=%08lx", hr, waited, seen[0], seen[1], seen[2] & 0xffffff, seen[3] & 0xffffff, seen[4] & 0xffffff, stencil,
                 device->GetDeviceRemovedReason());
        } else line("planar_d24_plain", "setup");
    }
    // 甲：整张清成深度 0.5、模板 3；乙：0.25、9。把甲的模板面拷给乙，把乙的深度面拷给甲（第 1 层第 1 级），再把一块模板从缓冲写进甲的第 0 层
    Submit gpu;
    UseKept kept;
    UseViews depths;
    ID3D12GraphicsCommandList *list = NULL;
    desc.Format = DXGI_FORMAT_R32G8X24_TYPELESS;
    ID3D12Resource *a = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_DEPTH_WRITE)), *b = kept(make_resource(device, desc, D3D12_RESOURCE_STATE_DEPTH_WRITE));
    D3D12_RESOURCE_DESC flat = desc;
    flat.Format = DXGI_FORMAT_R32_FLOAT, flat.DepthOrArraySize = flat.MipLevels = 1, flat.Flags = D3D12_RESOURCE_FLAG_NONE;
    ID3D12Resource *plain = kept(make_resource(device, flat, D3D12_RESOURCE_STATE_COPY_DEST));
    static BYTE marks[256 * 20];
    for (UINT i = 0; i < sizeof marks; i++) marks[i] = (BYTE)(100 + i % 256 % 40);
    ID3D12Resource *up = kept(upload_bytes(device, marks, sizeof marks));
    if (!a || !b || !plain || !up || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line("planar_copy", "setup a=%d b=%d plain=%d", a != NULL, b != NULL, plain != NULL);
        return;
    }
    kept(list);
    for (UINT i = 0; i < 4; i++) {
        D3D12_DEPTH_STENCIL_VIEW_DESC view = {};
        view.Format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
        view.Texture2DArray.MipSlice = i % 2, view.Texture2DArray.ArraySize = 2;
        device->CreateDepthStencilView(i < 2 ? a : b, &view, depths.at[i]);
        list->ClearDepthStencilView(depths.at[i], D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, i < 2 ? 0.5f : 0.25f, i < 2 ? 3 : 9, 0, NULL);
    }
    auto copy = [&](ID3D12Resource *to, UINT to_index, ID3D12Resource *from, UINT from_index) {
        D3D12_TEXTURE_COPY_LOCATION t = {}, f = {};
        t.pResource = to, t.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, t.SubresourceIndex = to_index;
        f.pResource = from, f.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, f.SubresourceIndex = from_index;
        list->CopyTextureRegion(&t, 0, 0, 0, &f, NULL);
    };
    barrier(list, a, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, b, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
    copy(b, 7, a, 7); // 第 1 层第 1 级的模板
    copy(plain, 0, a, 0); // 深度面拷进 R32_FLOAT
    barrier(list, a, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    barrier(list, b, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    copy(a, 3, b, 3); // 第 1 层第 1 级的深度
    D3D12_TEXTURE_COPY_LOCATION t = {}, f = {};
    t.pResource = a, t.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, t.SubresourceIndex = 4; // 第 0 层第 0 级的模板
    f.pResource = up, f.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    f.PlacedFootprint.Footprint = { DXGI_FORMAT_R8_TYPELESS, 40, 20, 1, 256 };
    const D3D12_BOX box = { 0, 0, 0, 8, 4, 1 };
    list->CopyTextureRegion(&t, 16, 8, 0, &f, &box);
    barrier(list, a, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(list, plain, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    Staged back_a, back_b, back_plain;
    const bool staged = stage_readback(device, list, a, 0, 8, back_a) && stage_readback(device, list, b, 0, 8, back_b) && stage_readback(device, list, plain, 0, 1, back_plain);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    char said[600] = "";
    for (Staged *one : { &back_a, &back_b, &back_plain }) {
        if (!staged || FAILED(one->buffer->Map(0, NULL, (void **)&one->mapped)) || !one->mapped) continue;
        snprintf(said + strlen(said), sizeof said - strlen(said), "%s", one == &back_a ? "a=" : one == &back_b ? " b=" : " plain=");
        for (UINT i = 0; i < one->count; i++) { // 深度写 100 倍；模板写左上角的和 (18, 9) 那一格的
            float d;
            memcpy(&d, one->at(i, 0, 0), 4);
            if (i < 4) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%d", i ? "," : "", (int)(d * 100));
            else snprintf(said + strlen(said), sizeof said - strlen(said), ",%u%s", one->at(i, 0, 0)[0], i == 4 ? "" : "");
            if (i == 4) snprintf(said + strlen(said), sizeof said - strlen(said), "/%u", one->at(i, 0, 9)[18]);
        }
        one->buffer->Unmap(0, NULL);
    }
    line("planar_copy", "close=%08lx wait=%lu %s removed=%08lx", hr, waited, said, device->GetDeviceRemovedReason());
}

// 着色器自己要几条道一个波（[WaveSize]）。每台机器的波不一样宽，所以只比：要的在这台机器报的范围里的建得成、真是那么宽，不在的答什么
static void common_waves(ID3D12Device *device)
{
    D3D12_FEATURE_DATA_D3D12_OPTIONS1 options = {};
    device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, &options, sizeof options);
    const struct { UINT wide; const void *code; SIZE_T size; } all[] = { { 4, wavesize_4_cs_dxil, sizeof wavesize_4_cs_dxil }, { 32, wavesize_32_cs_dxil, sizeof wavesize_32_cs_dxil },
                                                                        { 64, wavesize_64_cs_dxil, sizeof wavesize_64_cs_dxil } };
    HRESULT fit = E_PENDING, unfit = E_PENDING;
    UINT right = 0, made = 0;
    char each[100] = "";
    for (auto &one : all) {
        Submit gpu;
        UseKept kept;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *pipeline = NULL;
        ID3D12GraphicsCommandList *list = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = { one.code, one.size };
        HRESULT hr = device->CreateRootSignature(0, one.code, one.size, IID_PPV_ARGS(&root));
        pso.pRootSignature = root;
        if (SUCCEEDED(hr)) hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline));
        kept(root), kept(pipeline);
        const bool inside = one.wide >= options.WaveLaneCountMin && one.wide <= options.WaveLaneCountMax;
        (inside ? fit : unfit) = hr;
        snprintf(each + strlen(each), sizeof each - strlen(each), "%s%u=%08lx", *each ? " " : "", one.wide, hr);
        if (!inside || !pipeline || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) continue;
        kept(list);
        made++;
        ID3D12Resource *out = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 16, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *back = kept(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 16, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        if (!out || !back) continue;
        list->SetComputeRootSignature(root);
        list->SetComputeRootUnorderedAccessView(0, out->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, out, 0, 16);
        list->Close();
        gpu.run(list);
        const UINT *v = NULL;
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            right += v[0] == one.wide;
            back->Unmap(0, NULL);
        }
    }
    line("info_wave_size", "min=%u max=%u %s", options.WaveLaneCountMin, options.WaveLaneCountMax, each);
    line("wave_size", "fit=%08lx unfit=%08lx right=%d", fit, unfit, right == made && made);
}

// 渲染过程（BeginRenderPass）：开头清、接着用，结尾留下、解析到另一张
static void common_passes(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain plain;
    UseKept kept;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12GraphicsCommandList4 *list4 = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || !plain.open(device, 1) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return;
    kept(list);
    HRESULT hr4 = list->QueryInterface(IID_PPV_ARGS(&list4));
    kept(list4);
    if (!list4) {
        line("pass_setup", "list4=%08lx", hr4);
        return;
    }
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    D3D12_RENDER_PASS_RENDER_TARGET_DESC target = {};
    target.cpuDescriptor = canvas.rtv;
    target.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR;
    target.BeginningAccess.Clear.ClearValue.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    target.BeginningAccess.Clear.ClearValue.Color[2] = 1.0f; // 清成蓝的
    target.EndingAccess.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_PRESERVE;
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    plain.set(list);
    list4->BeginRenderPass(1, &target, NULL, D3D12_RENDER_PASS_FLAG_NONE);
    list->DrawInstanced(3, 1, 0, 0);
    list4->EndRenderPass();
    target.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_PRESERVE; // 第二趟接着画右上
    list4->BeginRenderPass(1, &target, NULL, D3D12_RENDER_PASS_FLAG_NONE);
    list->DrawInstanced(3, 1, 3, 0);
    list4->EndRenderPass();
    canvas.end(list);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    canvas.report(device, "pass_draw", hr, waited);
}

// ---- 多重采样真的用一遍（v5-75，many.hlsl）----
#define MANY_CODE(name) D3D12_SHADER_BYTECODE { name##_dxil, sizeof name##_dxil }
struct Many { // 8x8 的小画布上做：几条计算管线把四个采样点读进 answer，一趟一趟抄到 back 里
    ID3D12Device *device;
    Submit gpu;
    UseViews colors, depths;
    ClearHeaps heaps;
    UseKept kept;
    ID3D12GraphicsCommandList1 *list = NULL;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *reads[4] = {}, *mark = NULL; // 小数、无符号、带符号、深度模板
    ID3D12Resource *answer = NULL, *back = NULL;
    UINT table = 0, parts = 0;
    int values[32][16] = {};
    HRESULT closed = S_OK;
    DWORD waited = 0;
    bool open(ID3D12Device *d)
    {
        device = d;
        ID3D12GraphicsCommandList *plain = NULL;
        if (!gpu.open(d, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !depths.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) || !heaps.open(d, 128) ||
            FAILED(d->CreateRootSignature(0, many_cs_dxil, sizeof many_cs_dxil, IID_PPV_ARGS(&root))) || FAILED(d->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&plain))))
            return false;
        kept(root);
        plain->QueryInterface(IID_PPV_ARGS(&list)), plain->Release();
        kept(list);
        const D3D12_SHADER_BYTECODE codes[5] = { MANY_CODE(many_cs), MANY_CODE(many_cs_uint), MANY_CODE(many_cs_sint), MANY_CODE(many_deep), MANY_CODE(many_mark) };
        for (UINT i = 0; i < 5; i++) {
            D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
            pso.pRootSignature = root, pso.CS = codes[i];
            if (FAILED(d->CreateComputePipelineState(&pso, IID_PPV_ARGS(i < 4 ? &reads[i] : &mark)))) return false;
            kept(i < 4 ? reads[i] : mark);
        }
        answer = kept(make_buffer(d, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        back = kept(make_buffer(d, D3D12_HEAP_TYPE_READBACK, sizeof values, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        return list && answer && back;
    }
    void view(D3D12_CPU_DESCRIPTOR_HANDLE rtv, ID3D12Resource *texture, DXGI_FORMAT format, bool deep = false)
    {
        const bool many = texture->GetDesc().SampleDesc.Count > 1;
        if (deep) {
            D3D12_DEPTH_STENCIL_VIEW_DESC v = {};
            v.Format = format, v.ViewDimension = many ? D3D12_DSV_DIMENSION_TEXTURE2DMS : D3D12_DSV_DIMENSION_TEXTURE2D;
            device->CreateDepthStencilView(texture, &v, rtv);
        } else {
            D3D12_RENDER_TARGET_VIEW_DESC v = {};
            v.Format = format, v.ViewDimension = many ? D3D12_RTV_DIMENSION_TEXTURE2DMS : D3D12_RTV_DIMENSION_TEXTURE2D;
            device->CreateRenderTargetView(texture, &v, rtv);
        }
    }
    void canvas(const D3D12_CPU_DESCRIPTOR_HANDLE *target, const D3D12_CPU_DESCRIPTOR_HANDLE *depth, float z0 = 0, float z1 = 1)
    {
        D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 8.0f, 8.0f, z0, z1 };
        D3D12_RECT scissor = { 0, 0, 8, 8 };
        list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(target ? 1 : 0, target, FALSE, depth);
        list->SetGraphicsRootSignature(root);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    }
    // 读 (1, 1) 那个像素的四个采样点。stencil 不是 0 就当深度模板读；资源这时在 NON_PIXEL_SHADER_RESOURCE。答的是第几份
    UINT read(UINT kind, ID3D12Resource *texture, DXGI_FORMAT format, DXGI_FORMAT stencil = DXGI_FORMAT_UNKNOWN)
    {
        for (UINT i = 0; i < 2; i++) {
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.Format = i ? (stencil ? stencil : DXGI_FORMAT_R8G8_UINT) : format, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DMS, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
            at.ptr += (SIZE_T)(table * 2 + i) * heaps.step;
            device->CreateShaderResourceView(i && !stencil ? NULL : texture, &v, at);
        }
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetComputeRootSignature(root);
        list->SetPipelineState(reads[kind]);
        list->SetComputeRootDescriptorTable(0, heaps.gpu(table++ * 2));
        list->SetComputeRootUnorderedAccessView(1, answer->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, parts * 64, answer, 0, 64);
        barrier(list, answer, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        return parts++;
    }
    bool run() // 交、等、把读到的抄出来，列表接着能录
    {
        closed = list->Close();
        waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const void *from = NULL;
        if (SUCCEEDED(back->Map(0, NULL, (void **)&from)) && from) memcpy(values, from, sizeof values), back->Unmap(0, NULL);
        list->Reset(gpu.allocator, NULL);
        table = parts = 0;
        return SUCCEEDED(closed) && !waited;
    }
    void trouble(char *text, size_t room)
    {
        HRESULT removed = device->GetDeviceRemovedReason();
        if (FAILED(closed) || waited || FAILED(removed)) snprintf(text + strlen(text), room - strlen(text), " close=%08lx wait=%lu removed=%08lx", closed, waited, removed);
    }
};
static D3D12_RESOURCE_DESC many_desc(UINT format, UINT samples, D3D12_RESOURCE_FLAGS flags, UINT16 layers = 1, UINT16 mips = 1)
{
    D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, (DXGI_FORMAT)format, 8, 8, layers, mips, flags);
    desc.SampleDesc.Count = samples;
    return desc;
}
static void many_said(char *text, size_t room, const char *head, const int *v, UINT columns)
{
    snprintf(text + strlen(text), room - strlen(text), "%s%s", *text ? " " : "", head);
    for (UINT s = 0; s < 4; s++)
        for (UINT c = 0; c < columns; c++) snprintf(text + strlen(text), room - strlen(text), "%s%d", c ? "/" : s ? "," : "", v[s * 4 + c]);
}

// 每种格式：四倍的建、按采样点写、按采样点读（use_msload_）、解析成平均（use_resolve_）。答「行」的都得真的行
static void many_formats(ID3D12Device *device)
{
    for (const UseCase &c : use_cases) {
        if (c.resource || c.mapping) continue;
        D3D12_FEATURE_DATA_FORMAT_SUPPORT asked = { (DXGI_FORMAT)c.format, D3D12_FORMAT_SUPPORT1_NONE, D3D12_FORMAT_SUPPORT2_NONE };
        device->CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, &asked, sizeof asked);
        const bool load = (asked.Support1 & 0x600000) == 0x600000, mix = (asked.Support1 & 0x240000) == 0x240000; // 当多重采样的目标加按采样点读；加解析
        char name[40], said[300] = "", mixed[100] = "";
        D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS levels = { (DXGI_FORMAT)c.format, 4, D3D12_MULTISAMPLE_QUALITY_LEVELS_FLAG_NONE, 0 };
        device->CheckFeatureSupport(D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, &levels, sizeof levels);
        Many m;
        UseKept keep;
        Staged flat_back;
        static const D3D12_SHADER_BYTECODE paints[3] = { MANY_CODE(many_ps), MANY_CODE(many_ps_uint), MANY_CODE(many_ps_sint) };
        if (load && m.open(device)) {
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, MANY_CODE(many_whole), paints[c.kind], (DXGI_FORMAT)c.format);
            pso.SampleDesc.Count = 4;
            ID3D12PipelineState *paint = NULL;
            HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint)), hr_many = E_FAIL;
            ID3D12Resource *many = keep(make_resource(device, many_desc(c.format, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET, &hr_many));
            ID3D12Resource *flat = keep(make_resource(device, many_desc(c.format, 1, D3D12_RESOURCE_FLAG_NONE), D3D12_RESOURCE_STATE_RESOLVE_DEST));
            if (!keep(paint) || !many || !flat) snprintf(said, sizeof said, "pipeline=%08lx texture=%08lx flat=%d", hr, hr_many, flat != NULL);
            else {
                m.view(m.colors.at[0], many, (DXGI_FORMAT)c.format);
                m.canvas(&m.colors.at[0], NULL);
                m.list->SetPipelineState(paint);
                m.list->DrawInstanced(3, 1, 0, 0);
                barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
                m.read(c.kind, many, (DXGI_FORMAT)c.format);
                if (mix) {
                    barrier(m.list, many, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
                    m.list->ResolveSubresource(flat, 0, many, 0, (DXGI_FORMAT)c.format);
                    barrier(m.list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    stage_readback(device, m.list, flat, 0, 1, flat_back);
                }
                m.run();
                many_said(said, sizeof said, "", m.values[0], 4);
                m.trouble(said, sizeof said);
                if (mix && flat_back.buffer && SUCCEEDED(flat_back.buffer->Map(0, NULL, (void **)&flat_back.mapped)) && flat_back.mapped) {
                    use_hex(mixed, sizeof mixed, flat_back.at(0, 0, 1) + c.bytes, c.bytes, 1, c.format == 88 || c.format == 93);
                    flat_back.buffer->Unmap(0, NULL);
                }
            }
        }
        snprintf(name, sizeof name, "use_msload_%u", c.format), line(name, "%s", load ? said : "no");
        snprintf(name, sizeof name, "use_mslevels_%u", c.format);
        if (load != (levels.NumQualityLevels > 0)) line(name, "format support and quality levels disagree: %u", levels.NumQualityLevels); // 两种问法要答得一样
        snprintf(name, sizeof name, "use_resolve_%u", c.format);
        if (c.kind == 0) line(name, "%s", mix ? mixed : "no");
    }
}

// 四倍的深度（带模板的）：一个采样点一个深度、一个模板，读得对不对；只拷一面；解析成最小、最大、平均，整张的、一块的，只解析模板的；另一面不许动
static void many_depths(ID3D12Device *device)
{
    static const struct { UINT stored, dsv, depth, stencil; const char *name; } families[] = {
        { 19, 20, 21, 22, "d32s8" }, { 44, 45, 46, 47, "d24s8" }, { 39, 40, 41, 0, "d32" }, { 53, 55, 56, 0, "d16" },
    };
    static const float depth_of[4] = { 0.125f, 0.5f, 0.25f, 0.875f }; // 平均 0.4375
    static const UINT8 stencil_of[4] = { 7, 200, 3, 90 };
    for (const auto &f : families) {
        char name[60], said[500] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return line("many_deep_setup", "failed");
        ID3D12PipelineState *one_sample[4] = {};
        HRESULT hr = S_OK;
        for (UINT s = 0; s < 4 && SUCCEEDED(hr); s++) { // 没有像素着色器，靠 SampleMask 一次只画一个采样点
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, MANY_CODE(many_whole), {}, DXGI_FORMAT_UNKNOWN);
            pso.NumRenderTargets = 0, pso.SampleDesc.Count = 4, pso.SampleMask = 1u << s, pso.DSVFormat = (DXGI_FORMAT)f.dsv;
            pso.DepthStencilState.DepthEnable = TRUE, pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
            pso.DepthStencilState.StencilEnable = f.stencil != 0, pso.DepthStencilState.StencilReadMask = pso.DepthStencilState.StencilWriteMask = 0xff;
            pso.DepthStencilState.FrontFace = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_REPLACE, D3D12_COMPARISON_FUNC_ALWAYS };
            pso.DepthStencilState.BackFace = pso.DepthStencilState.FrontFace;
            hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&one_sample[s]));
            keep(one_sample[s]);
        }
        const D3D12_RESOURCE_FLAGS deep = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        ID3D12Resource *a = keep(make_resource(device, many_desc(f.stored, 4, deep), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        ID3D12Resource *b = keep(make_resource(device, many_desc(f.stored, 4, deep), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        ID3D12Resource *flat = keep(make_resource(device, many_desc(f.stored, 1, deep), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        snprintf(name, sizeof name, "many_deep_%s", f.name);
        if (FAILED(hr) || !a || !b || !flat) {
            line(name, "pipeline=%08lx a=%d b=%d flat=%d", hr, a != NULL, b != NULL, flat != NULL);
            continue;
        }
        const D3D12_CLEAR_FLAGS both = (D3D12_CLEAR_FLAGS)(D3D12_CLEAR_FLAG_DEPTH | (f.stencil ? D3D12_CLEAR_FLAG_STENCIL : 0));
        const UINT columns = f.stencil ? 2 : 1;
        const D3D12_RESOURCE_STATES seen = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, written = D3D12_RESOURCE_STATE_DEPTH_WRITE;
        m.view(m.depths.at[0], a, (DXGI_FORMAT)f.dsv, true), m.view(m.depths.at[1], b, (DXGI_FORMAT)f.dsv, true), m.view(m.depths.at[2], flat, (DXGI_FORMAT)f.dsv, true);
        m.list->ClearDepthStencilView(m.depths.at[0], both, 1, 0, 0, NULL);
        for (UINT s = 0; s < 4; s++) {
            m.canvas(NULL, &m.depths.at[0], depth_of[s], depth_of[s]);
            m.list->SetPipelineState(one_sample[s]);
            m.list->OMSetStencilRef(stencil_of[s]);
            m.list->DrawInstanced(3, 1, 0, 0);
        }
        barrier(m.list, a, written, seen);
        m.read(3, a, (DXGI_FORMAT)f.depth, (DXGI_FORMAT)f.stencil);
        for (UINT plane = 0; plane < columns; plane++) { // 只拷一面，另一面留着清成的
            m.list->ClearDepthStencilView(m.depths.at[1], both, 0.0625f, 99, 0, NULL);
            barrier(m.list, a, seen, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(m.list, b, written, D3D12_RESOURCE_STATE_COPY_DEST);
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = a, to.pResource = b, from.SubresourceIndex = to.SubresourceIndex = plane;
            m.list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
            barrier(m.list, a, D3D12_RESOURCE_STATE_COPY_SOURCE, seen), barrier(m.list, b, D3D12_RESOURCE_STATE_COPY_DEST, seen);
            m.read(3, b, (DXGI_FORMAT)f.depth, (DXGI_FORMAT)f.stencil);
            barrier(m.list, b, seen, written);
        }
        barrier(m.list, a, seen, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
        m.run();
        many_said(said, sizeof said, "", m.values[0], columns), m.trouble(said, sizeof said);
        line(name, "%s", said);
        *said = 0;
        many_said(said, sizeof said, "depth=", m.values[1], columns);
        if (f.stencil) many_said(said, sizeof said, "stencil=", m.values[2], columns);
        snprintf(name, sizeof name, "many_plane_%s", f.name), line(name, "%s", said);

        // 解析：每种做法一条列表。目标先清成 (0.0625, 99)，看 (1, 1) 和 (5, 5)
        static const D3D12_RESOLVE_MODE modes[] = { D3D12_RESOLVE_MODE_MIN, D3D12_RESOLVE_MODE_MAX, D3D12_RESOLVE_MODE_AVERAGE };
        static const char *const mode_names[] = { "min", "max", "average" };
        for (UINT how = 0; how < 4; how++) { // 0 整张深度；1 只要左上 4x4；2 同 0，格式给深度模板的那个；3 只解析模板
            if (how >= 2 && !f.stencil) continue; // 不带模板的格式写成带深度标志的那种，WARP 整个设备掉了：不问
            *said = 0;
            for (UINT i = 0; i < (how >= 2 ? 2u : 3u); i++) {
                Staged back;
                D3D12_RECT part = { 0, 0, 4, 4 };
                m.list->ClearDepthStencilView(m.depths.at[2], both, 0.0625f, 99, 0, NULL);
                barrier(m.list, flat, written, D3D12_RESOURCE_STATE_RESOLVE_DEST);
                const DXGI_FORMAT as = (DXGI_FORMAT)(how == 2 ? f.dsv : how == 3 ? f.stencil : f.depth);
                m.list->ResolveSubresourceRegion(flat, how == 3, 0, 0, a, how == 3, how == 1 ? &part : NULL, as, modes[i]);
                barrier(m.list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
                stage_readback(device, m.list, flat, 0, columns, back);
                barrier(m.list, flat, D3D12_RESOURCE_STATE_COPY_SOURCE, written);
                m.run();
                snprintf(said + strlen(said), sizeof said - strlen(said), "%s%s=", i ? " " : "", mode_names[i]);
                if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
                    for (UINT k = 1; k <= 5; k += 4) {
                        const UINT width = f.dsv == 55 ? 2 : 4;
                        UINT raw = 0;
                        memcpy(&raw, back.at(0, 0, k) + k * width, width);
                        float d;
                        memcpy(&d, &raw, 4);
                        if (f.dsv == 55) d = (float)raw / 65535.0f;
                        if (f.dsv == 45) d = (float)(raw & 0xffffff) / 16777215.0f;
                        // 只看点名的那一面：文档「Subresources」一个子资源号对一面，WARP 却两面一起解析
                        snprintf(said + strlen(said), sizeof said - strlen(said), "%s%d", k > 1 ? "," : "", how == 3 ? back.at(1, 0, k)[k] : (int)(d * 4096 + 0.5f));
                    }
                    back.buffer->Unmap(0, NULL);
                }
                m.trouble(said, sizeof said);
            }
            snprintf(name, sizeof name, "many_%s_%s", how == 0 ? "deepest" : how == 1 ? "deepest_part" : how == 2 ? "deepest_as" : "stencil_only", f.name);
            line(name, "%s", said);
        }
    }
}

// 解析的别的样子：颜色取最小最大；两边是无类型的，格式给 UNORM、sRGB；目标不能当渲染目标；目标是数组的第 2 层第 1 级、源是数组的第 1 层；深度解析成 R32_FLOAT 的普通纹理
static void many_resolves(ID3D12Device *device)
{
    static const struct { const char *name; UINT from, to, view, as, kind; D3D12_RESOLVE_MODE mode; bool layered, bare; } cases[] = {
        { "many_color_min", 28, 28, 28, 28, 0, D3D12_RESOLVE_MODE_MIN, false, false },         { "many_color_max", 28, 28, 28, 28, 0, D3D12_RESOLVE_MODE_MAX, false, false },
        { "many_color_min_uint", 42, 42, 42, 42, 1, D3D12_RESOLVE_MODE_MIN, false, false },    { "many_color_max_sint", 43, 43, 43, 43, 2, D3D12_RESOLVE_MODE_MAX, false, false },
        { "many_color_max_float", 10, 10, 10, 10, 0, D3D12_RESOLVE_MODE_MAX, false, true },    { "many_typeless", 27, 27, 28, 28, 0, D3D12_RESOLVE_MODE_AVERAGE, false, false },
        { "many_typeless_srgb", 27, 27, 29, 29, 0, D3D12_RESOLVE_MODE_AVERAGE, false, false }, { "many_typeless_bare", 27, 27, 29, 29, 0, D3D12_RESOLVE_MODE_AVERAGE, false, true },
        { "many_layered", 28, 28, 28, 28, 0, D3D12_RESOLVE_MODE_AVERAGE, true, true },         { "many_layered_target", 28, 28, 28, 28, 0, D3D12_RESOLVE_MODE_AVERAGE, true, false },
        { "many_layered_max", 28, 28, 28, 28, 0, D3D12_RESOLVE_MODE_MAX, true, true },
    };
    static const D3D12_SHADER_BYTECODE paints[3] = { MANY_CODE(many_ps), MANY_CODE(many_ps_uint), MANY_CODE(many_ps_sint) };
    for (const auto &c : cases) {
        char said[200] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return line("many_resolve_setup", "failed");
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, MANY_CODE(many_whole), paints[c.kind], (DXGI_FORMAT)c.view);
        pso.SampleDesc.Count = 4;
        ID3D12PipelineState *paint = NULL;
        HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        ID3D12Resource *many = keep(make_resource(device, many_desc(c.from, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, c.layered ? 2 : 1), D3D12_RESOURCE_STATE_RENDER_TARGET));
        D3D12_RESOURCE_DESC desc = many_desc(c.to, 1, c.bare ? D3D12_RESOURCE_FLAG_NONE : D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, c.layered ? 3 : 1, c.layered ? 2 : 1);
        if (c.layered) desc.Width = desc.Height = 16;
        ID3D12Resource *flat = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RESOLVE_DEST));
        if (!keep(paint) || !many || !flat) {
            line(c.name, "pipeline=%08lx many=%d flat=%d", hr, many != NULL, flat != NULL);
            continue;
        }
        D3D12_RENDER_TARGET_VIEW_DESC v = {};
        v.Format = (DXGI_FORMAT)c.view, v.ViewDimension = c.layered ? D3D12_RTV_DIMENSION_TEXTURE2DMSARRAY : D3D12_RTV_DIMENSION_TEXTURE2DMS;
        if (c.layered) v.Texture2DMSArray.FirstArraySlice = 0, v.Texture2DMSArray.ArraySize = 1, device->CreateRenderTargetView(many, &v, m.colors.at[1]);
        if (c.layered) v.Texture2DMSArray.FirstArraySlice = 1;
        device->CreateRenderTargetView(many, &v, m.colors.at[0]);
        const float gray[4] = { 0.5f, 0.5f, 0.5f, 0.5f };
        if (c.layered) m.list->ClearRenderTargetView(m.colors.at[1], gray, 0, NULL); // 第 0 层是灰的：拿错层看得出来
        m.canvas(&m.colors.at[0], NULL);
        m.list->SetPipelineState(paint);
        m.list->DrawInstanced(3, 1, 0, 0);
        barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
        const UINT to = c.layered ? 2 * 2 + 1 : 0, from = c.layered ? 1 : 0;
        if (c.mode == D3D12_RESOLVE_MODE_AVERAGE) m.list->ResolveSubresource(flat, to, many, from, (DXGI_FORMAT)c.as);
        else m.list->ResolveSubresourceRegion(flat, to, 0, 0, many, from, NULL, (DXGI_FORMAT)c.as, c.mode);
        barrier(m.list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, m.list, flat, to, 1, back);
        m.run();
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            const UINT bytes = c.to == 10 ? 8 : 4;
            use_hex(said, sizeof said, back.at(0, 0, 1) + bytes, bytes, 1, false);
            back.buffer->Unmap(0, NULL);
        }
        m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
    // 四倍深度解析到只给着色器读的 R32_FLOAT、R32_TYPELESS、R16_UNORM
    static const struct { const char *name; UINT from, dsv, to, as; D3D12_RESOLVE_MODE mode; } deeps[] = {
        { "many_deep_to_color_max", 39, 40, 41, 41, D3D12_RESOLVE_MODE_MAX }, { "many_deep_to_color_min", 39, 40, 39, 41, D3D12_RESOLVE_MODE_MIN },
        { "many_deep_to_color_average", 39, 40, 39, 41, D3D12_RESOLVE_MODE_AVERAGE }, { "many_deep_to_color_16", 53, 55, 56, 56, D3D12_RESOLVE_MODE_MAX },
    };
    for (const auto &c : deeps) {
        char said[200] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return;
        ID3D12Resource *many = keep(make_resource(device, many_desc(c.from, 4, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        ID3D12Resource *flat = keep(make_resource(device, many_desc(c.to, 1, D3D12_RESOURCE_FLAG_NONE), D3D12_RESOURCE_STATE_RESOLVE_DEST));
        if (!many || !flat) {
            line(c.name, "many=%d flat=%d", many != NULL, flat != NULL);
            continue;
        }
        m.view(m.depths.at[0], many, (DXGI_FORMAT)c.dsv, true);
        m.list->ClearDepthStencilView(m.depths.at[0], D3D12_CLEAR_FLAG_DEPTH, 0.25f, 0, 0, NULL); // 0.5 在 16 位里正好在两级正中
        barrier(m.list, many, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
        m.list->ResolveSubresourceRegion(flat, 0, 0, 0, many, 0, NULL, (DXGI_FORMAT)c.as, c.mode);
        barrier(m.list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        stage_readback(device, m.list, flat, 0, 1, back);
        m.run();
        if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            const UINT bytes = c.to == 56 ? 2 : 4;
            use_hex(said, sizeof said, back.at(0, 0, 1) + bytes, bytes, 1, false);
            back.buffer->Unmap(0, NULL);
        }
        m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
}

// 位置带 sample、centroid 修饰的；自己写覆盖掩码的（带、不带 SampleMask）；空的多重采样视图；mip 级数给 0 的
static void many_shaders(ID3D12Device *device)
{
    {
        D3D12_RESOURCE_DESC desc = many_desc(28, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, 1, 0);
        HRESULT hr = E_FAIL;
        ID3D12Resource *made = make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr);
        line("many_mips_zero", "hr=%08lx mips=%u", hr, made ? made->GetDesc().MipLevels : 0);
        if (made) made->Release();
    }
    static const struct { const char *name; D3D12_SHADER_BYTECODE vs, ps; UINT mask; UINT format; } cases[] = {
        { "many_place", MANY_CODE(many_tilt), MANY_CODE(many_place), 0xffffffff, 2 },
        { "many_place_plain", MANY_CODE(many_tilt), MANY_CODE(many_place_plain), 0xffffffff, 2 },
        { "many_place_middle", MANY_CODE(many_tilt), MANY_CODE(many_place_middle), 0xffffffff, 2 },
        { "many_cover", MANY_CODE(many_whole), MANY_CODE(many_cover), 0xffffffff, 28 },
        { "many_cover_masked", MANY_CODE(many_whole), MANY_CODE(many_cover), 0x5, 28 },
        { "many_mask_none", MANY_CODE(many_whole), MANY_CODE(many_ps), 0, 28 },
    };
    for (const auto &c : cases) {
        char said[300] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return line("many_shader_setup", "failed");
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, c.vs, c.ps, (DXGI_FORMAT)c.format);
        pso.SampleDesc.Count = 4, pso.SampleMask = c.mask;
        ID3D12PipelineState *paint = NULL;
        HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        ID3D12Resource *many = keep(make_resource(device, many_desc(c.format, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!keep(paint) || !many) {
            line(c.name, "pipeline=%08lx many=%d", hr, many != NULL);
            continue;
        }
        const float black[4] = {};
        m.view(m.colors.at[0], many, (DXGI_FORMAT)c.format);
        m.list->ClearRenderTargetView(m.colors.at[0], black, 0, NULL);
        m.canvas(&m.colors.at[0], NULL);
        if (c.vs.pShaderBytecode == many_whole_dxil) { // 自己写掩码的：左半边走一条路、右半边走另一条，把视口挪一挪让 (1, 1) 两边都看得到
            D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 8.0f, 8.0f, 0.0f, 1.0f };
            m.list->RSSetViewports(1, &viewport);
        }
        m.list->SetPipelineState(paint);
        m.list->DrawInstanced(3, 1, 0, 0);
        barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        m.read(0, many, (DXGI_FORMAT)c.format);
        if (c.format == 28 && c.mask) { // 右半边：解析出来看 (6, 1)
            ID3D12Resource *flat = keep(make_resource(device, many_desc(28, 1, D3D12_RESOURCE_FLAG_NONE), D3D12_RESOURCE_STATE_RESOLVE_DEST));
            Staged back;
            barrier(m.list, many, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
            if (flat) m.list->ResolveSubresource(flat, 0, many, 0, DXGI_FORMAT_R8G8B8A8_UNORM), barrier(m.list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE), stage_readback(device, m.list, flat, 0, 1, back);
            m.run();
            many_said(said, sizeof said, "", m.values[0], 4);
            if (back.buffer && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
                const BYTE *p = back.at(0, 0, 1) + 6 * 4;
                snprintf(said + strlen(said), sizeof said - strlen(said), " right=%u,%u,%u", (p[0] + 32) / 64, (p[1] + 32) / 64, (p[2] + 32) / 64); // 几个采样点画上了
                back.buffer->Unmap(0, NULL);
            }
        } else {
            m.run();
            many_said(said, sizeof said, "", m.values[0], 4);
        }
        m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
    Many m;
    char said[300] = "";
    if (!m.open(device)) return;
    m.read(0, NULL, DXGI_FORMAT_R8G8B8A8_UNORM);
    m.run();
    many_said(said, sizeof said, "", m.values[0], 4), m.trouble(said, sizeof said);
    line("many_empty", "%s", said);
}

// 管线的 SampleMask（v5-75）：和数数的、丢弃的、提前测深度的、读写覆盖掩码的、centroid、透明度换掩码碰到一起。三角形盖住 8x8 的左上半边，
// 答的是：像素着色器数了几回（u1 开头几个数）、遮挡查询数了几个采样点、(1, 1) 那个像素四个采样点的深度和颜色
static void sample_masks(ID3D12Device *device)
{
    struct Case {
        const char *name;
        D3D12_SHADER_BYTECODE ps;
        UINT mask, samples;
        bool alpha;
        UINT format;
        bool half;   // 第 0、3 个采样点先画上近的深度：这一条画只有 1、2 过得了。斜边上的像素盖住 0、2，每个像素总有一个过得了（一个都过不了的规范说不跑，WARP 照跑一回，不考）
        UINT forced; // ForcedSampleCount
    };
    static const Case cases[] = {
        { "mask_count", MANY_CODE(mask_count), 0xffffffff, 4, false, 28 },
        { "mask_count_none", MANY_CODE(mask_count), 0, 4, false, 28 },
        { "mask_count_some", MANY_CODE(mask_count), 0x2, 4, false, 28 },
        { "mask_count_one", MANY_CODE(mask_count), 0xffffffff, 1, false, 28 },
        { "mask_count_one_none", MANY_CODE(mask_count), 0, 1, false, 28 },
        { "mask_count_one_high", MANY_CODE(mask_count), 0xfffffffe, 1, false, 28 },
        { "mask_early", MANY_CODE(mask_count_early), 0xffffffff, 4, false, 28 },
        { "mask_early_none", MANY_CODE(mask_count_early), 0, 4, false, 28 },
        { "mask_early_plain", MANY_CODE(mask_plain_early), 0xffffffff, 4, false, 28 },
        { "mask_early_plain_none", MANY_CODE(mask_plain_early), 0, 4, false, 28 },
        { "mask_early_plain_some", MANY_CODE(mask_plain_early), 0x6, 4, false, 28 },
        { "mask_early_plain_one_none", MANY_CODE(mask_plain_early), 0, 1, false, 28 },
        { "mask_early_gone_plain", MANY_CODE(mask_gone_plain), 0xffffffff, 4, false, 28 },
        { "mask_early_gone_plain_one", MANY_CODE(mask_gone_plain), 0xffffffff, 1, false, 28 },
        { "mask_cover", MANY_CODE(mask_cover), 0xffffffff, 4, false, 28 },
        { "mask_cover_some", MANY_CODE(mask_cover), 0x6, 4, false, 28 },
        { "mask_cover_one", MANY_CODE(mask_cover), 0xffffffff, 1, false, 28 },
        { "mask_each", MANY_CODE(mask_each), 0xffffffff, 4, false, 28 },
        { "mask_each_some", MANY_CODE(mask_each), 0x5, 4, false, 28 },
        { "mask_each_cover", MANY_CODE(mask_each_cover), 0xffffffff, 4, false, 28 },
        { "mask_each_cover_some", MANY_CODE(mask_each_cover), 0x5, 4, false, 28 },
        { "mask_alone", MANY_CODE(mask_count), 0xffffffff, 1, false, 0 },
        { "mask_alone_none", MANY_CODE(mask_count), 0, 1, false, 0 },
        { "mask_gone", MANY_CODE(mask_gone), 0xffffffff, 4, false, 28 },
        { "mask_gone_some", MANY_CODE(mask_gone), 0x6, 4, false, 28 },
        { "mask_gone_early", MANY_CODE(mask_gone_early), 0xffffffff, 4, false, 28 },
        { "mask_got", MANY_CODE(mask_got), 0xffffffff, 4, false, 28 },
        { "mask_got_some", MANY_CODE(mask_got), 0x6, 4, false, 28 },
        { "mask_put", MANY_CODE(mask_put), 0xffffffff, 4, false, 28 },
        { "mask_put_some", MANY_CODE(mask_put), 0x2, 4, false, 28 },
        { "mask_middle", MANY_CODE(mask_middle), 0xffffffff, 4, false, 2 },
        { "mask_middle_some", MANY_CODE(mask_middle), 0x2, 4, false, 2 },
        { "mask_middle_last", MANY_CODE(mask_middle), 0x8, 4, false, 2 },
        { "mask_middle_two", MANY_CODE(mask_middle), 0xc, 4, false, 2 },
        { "mask_alpha", MANY_CODE(mask_cover_out), 0xffffffff, 4, true, 28 },
        { "mask_alpha_some", MANY_CODE(mask_cover_out), 0x3, 4, true, 28 },
        { "mask_early_out", MANY_CODE(mask_cover_out_early), 0xffffffff, 4, false, 28 },
        { "mask_early_out_some", MANY_CODE(mask_cover_out_early), 0x6, 4, false, 28 },
        { "mask_early_faint", MANY_CODE(mask_faint_early), 0xffffffff, 4, true, 28 },
        { "mask_early_faint_some", MANY_CODE(mask_faint_early), 0x6, 4, true, 28 },
        { "mask_retry", MANY_CODE(mask_retry), 0xffffffff, 4, false, 28 },
        { "mask_middle_slope", MANY_CODE(mask_middle_slope), 0x2, 4, false, 28 },
        { "mask_middle_slope_all", MANY_CODE(mask_middle_slope), 0xffffffff, 4, false, 28 },
        { "mask_wave", MANY_CODE(mask_wave), 0xffffffff, 4, false, 28 },
        { "mask_wave_some", MANY_CODE(mask_wave), 0x6, 4, false, 28 },
        { "mask_wave_one", MANY_CODE(mask_wave), 0xffffffff, 1, false, 28 },
        { "mask_half_cover", MANY_CODE(mask_cover), 0xffffffff, 4, false, 28, true },
        { "mask_half_cover_early", MANY_CODE(mask_cover_early), 0xffffffff, 4, false, 28, true },
        { "mask_half_shown", MANY_CODE(mask_shown), 0xffffffff, 4, false, 28, true },
        { "mask_half_shown_early", MANY_CODE(mask_shown_early), 0xffffffff, 4, false, 28, true },
        { "mask_half_count_early", MANY_CODE(mask_count_early), 0xffffffff, 4, false, 28, true },
        { "mask_forced", MANY_CODE(mask_cover), 0xffffffff, 1, false, 0, false, 4 },
        { "mask_forced_eight", MANY_CODE(mask_cover), 0xffffffff, 1, false, 0, false, 8 },
        { "mask_forced_shown", MANY_CODE(mask_cover), 0xffffffff, 1, false, 28, false, 4 },
        { "mask_forced_some", MANY_CODE(mask_cover), 0xe, 1, false, 28, false, 4 },
    };
    for (const Case &c : cases) {
        char said[400] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return line("mask_setup", "failed");
        const bool alone = !c.format, deepless = alone || c.forced; // 没有颜色、没有深度，只写缓冲的；强制采样数的不许有深度
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, MANY_CODE(mask_vs), c.ps, (DXGI_FORMAT)c.format);
        pso.NumRenderTargets = !alone;
        pso.SampleDesc.Count = c.samples, pso.SampleMask = c.mask, pso.BlendState.AlphaToCoverageEnable = c.alpha;
        pso.RasterizerState.ForcedSampleCount = c.forced;
        pso.DepthStencilState.DepthEnable = !deepless, pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS_EQUAL;
        pso.DSVFormat = deepless ? DXGI_FORMAT_UNKNOWN : DXGI_FORMAT_D32_FLOAT;
        ID3D12PipelineState *paint = NULL, *front = NULL;
        HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        if (c.half) {
            pso.PS = MANY_CODE(mask_plain_early), pso.SampleMask = 0x9, pso.BlendState.RenderTarget[0].RenderTargetWriteMask = 0;
            hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&front));
            keep(front);
        }
        ID3D12Resource *many = keep(make_resource(device, many_desc(alone ? 28 : c.format, c.samples, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        ID3D12Resource *deep = keep(make_resource(device, many_desc(39, c.samples, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        ID3D12Resource *count = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *seen = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12QueryHeap *queries = NULL;
        const D3D12_QUERY_HEAP_DESC heap = { D3D12_QUERY_HEAP_TYPE_OCCLUSION, 1, 0 };
        device->CreateQueryHeap(&heap, IID_PPV_ARGS(&queries));
        if (!keep(paint) || !many || !deep || !count || !seen || !keep(queries) || (c.half && !front)) {
            line(c.name, "pipeline=%08lx", hr);
            continue;
        }
        const float black[4] = {};
        m.view(m.colors.at[0], many, alone ? DXGI_FORMAT_R8G8B8A8_UNORM : (DXGI_FORMAT)c.format), m.view(m.depths.at[0], deep, DXGI_FORMAT_D32_FLOAT, true);
        m.list->ClearRenderTargetView(m.colors.at[0], black, 0, NULL);
        m.list->ClearDepthStencilView(m.depths.at[0], D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
        m.canvas(alone ? NULL : &m.colors.at[0], deepless ? NULL : &m.depths.at[0]);
        m.list->SetGraphicsRootUnorderedAccessView(2, count->GetGPUVirtualAddress());
        if (c.half) {
            const D3D12_VIEWPORT close_by = { 0, 0, 8, 8, 0, 0.5f }, whole = { 0, 0, 8, 8, 0, 1 };
            m.list->RSSetViewports(1, &close_by);
            m.list->SetPipelineState(front);
            m.list->DrawInstanced(3, 1, 0, 0);
            m.list->RSSetViewports(1, &whole);
        }
        m.list->SetPipelineState(paint);
        m.list->BeginQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        m.list->DrawInstanced(3, 1, 0, 0);
        m.list->EndQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        m.list->ResolveQueryData(queries, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, seen, 0);
        barrier(m.list, count, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        m.list->CopyBufferRegion(m.back, 16 * 64, count, 0, 256);
        if (c.samples > 1) {
            barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
            barrier(m.list, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
            m.read(0, many, (DXGI_FORMAT)c.format), m.read(3, deep, DXGI_FORMAT_R32_FLOAT);
        }
        Staged flat, flat_deep;
        if (c.samples == 1) {
            barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(m.list, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
            stage_readback(device, m.list, many, 0, 1, flat), stage_readback(device, m.list, deep, 0, 1, flat_deep);
        }
        m.run();
        const int *put = m.values[16];
        int sum = 0;
        for (UINT i = 0; i < 64; i++) sum += put[i];
        const UINT64 *number = NULL;
        if (SUCCEEDED(seen->Map(0, NULL, (void **)&number)) && number) {
            if (c.ps.pShaderBytecode == mask_put_dxil || c.ps.pShaderBytecode == mask_middle_slope_dxil) snprintf(said, sizeof said, "put=%d seen=%u", sum, (UINT)*number);
            else snprintf(said, sizeof said, "count=%d/%d/%d seen=%u", put[0], put[1], put[2], (UINT)*number);
            seen->Unmap(0, NULL);
        }
        if (c.samples > 1) {
            int deeps[16] = {};
            for (UINT s = 0; s < 4; s++) deeps[s * 4] = m.values[1][s * 4];
            many_said(said, sizeof said, "deep=", deeps, 1), many_said(said, sizeof said, "color=", m.values[0], c.format == 2 ? 2 : 1);
        } else if (flat.buffer && flat_deep.buffer && SUCCEEDED(flat.buffer->Map(0, NULL, (void **)&flat.mapped)) && SUCCEEDED(flat_deep.buffer->Map(0, NULL, (void **)&flat_deep.mapped))) {
            float z;
            memcpy(&z, flat_deep.at(0, 0, 1) + 4, 4);
            snprintf(said + strlen(said), sizeof said - strlen(said), " deep=%d color=%u", (int)(z * 4096), flat.at(0, 0, 1)[4]);
            flat.buffer->Unmap(0, NULL), flat_deep.buffer->Unmap(0, NULL);
        }
        m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
}

// 条件是显卡算出来的（默认堆里，先解析遮挡查询，或者拷进去）：画、间接画、算、拷、清、解析、清无序视图各听不听；查询的解析、写立即数不听
static void many_conditions(ID3D12Device *device)
{
    Canvas canvas;
    Plain plain;
    UseKept keep, more;
    if (!canvas.open(device) || !plain.open(device, 1)) return line("condition_setup", "failed");
    D3D12_INDIRECT_ARGUMENT_DESC argument = {};
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW;
    D3D12_COMMAND_SIGNATURE_DESC signature_desc = { sizeof(D3D12_DRAW_ARGUMENTS), 1, &argument, 0 };
    ID3D12CommandSignature *signature = NULL;
    ID3D12QueryHeap *queries = NULL;
    D3D12_QUERY_HEAP_DESC heap_desc = { D3D12_QUERY_HEAP_TYPE_OCCLUSION, 2, 0 };
    device->CreateCommandSignature(&signature_desc, NULL, IID_PPV_ARGS(&signature)), device->CreateQueryHeap(&heap_desc, IID_PPV_ARGS(&queries));
    keep(signature), keep(queries);
    const D3D12_DRAW_ARGUMENTS second = { 3, 1, 3, 0 };
    static const UINT64 numbers[4] = { 0, 1, 55, 0 };
    ID3D12Resource *given = keep(upload_bytes(device, &second, sizeof second)), *source = keep(upload_bytes(device, numbers, sizeof numbers));
    ID3D12Resource *condition = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12Resource *marks = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 128, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (!signature || !queries || !given || !source || !condition || !marks || !back) return line("condition_setup", "resources failed");
    Many m;
    if (!m.open(device)) return;
    D3D12_CPU_DESCRIPTOR_HANDLE raw = {};
    D3D12_GPU_DESCRIPTOR_HANDLE raw_gpu = {};
    {
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R32_TYPELESS, v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, v.Buffer.FirstElement = 4, v.Buffer.NumElements = 1, v.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
        m.heaps.view(device, 100, marks, v);
        raw = m.heaps.cpu(100), raw_gpu = m.heaps.gpu(100);
    }
    const float black[4] = { 0, 0, 0, 1 }, yellow[4] = { 1, 1, 0, 1 };
    for (UINT how = 0; how < 6; how++) { // 0、1：条件是拷进去的 0、1；2、3：遮挡查询，没盖到、盖到了；4、5：同 2、3，条件反着问
        if (how) m.list->Reset(m.gpu.allocator, NULL); // open 以后头一回已经能录
        ID3D12GraphicsCommandList1 *list = m.list;
        canvas.begin(list);
        plain.set(list);
        if (how < 2) list->CopyBufferRegion(condition, 0, source, how * 8, 8);
        else {
            list->BeginQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
            if (how & 1) list->DrawInstanced(3, 1, 0, 0);
            list->EndQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
            list->ResolveQueryData(queries, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, condition, 0);
        }
        list->ClearRenderTargetView(canvas.rtv, black, 0, NULL);
        list->SetDescriptorHeaps(1, &m.heaps.shown);
        list->SetComputeRootSignature(m.root);
        list->SetPipelineState(m.mark);
        const UINT zero[4] = {}, nine[4] = { 9, 9, 9, 9 };
        list->ClearUnorderedAccessViewUint(raw_gpu, raw, marks, zero, 0, NULL);
        barrier(list, marks, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
        list->CopyBufferRegion(marks, 0, source, 0, 8), list->CopyBufferRegion(marks, 8, source, 0, 8), list->CopyBufferRegion(marks, 24, source, 0, 8);
        barrier(list, marks, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        barrier(list, condition, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PREDICATION);
        list->SetPredication(condition, 0, how < 4 ? D3D12_PREDICATION_OP_EQUAL_ZERO : D3D12_PREDICATION_OP_NOT_EQUAL_ZERO);
        list->SetPipelineState(plain.pipeline);
        list->DrawInstanced(3, 1, 0, 0);                                    // 231
        list->ExecuteIndirect(signature, 1, given, 0, NULL, 0);             // 231
        const D3D12_RECT corner = { 0, 0, 5, 5 };
        list->ClearRenderTargetView(canvas.rtv, yellow, 1, &corner);        // 25
        list->SetPipelineState(m.mark);
        list->SetComputeRootUnorderedAccessView(2, marks->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);                                            // marks[0] = 77
        list->ClearUnorderedAccessViewUint(raw_gpu, raw, marks, nine, 0, NULL); // marks[4] = 9
        barrier(list, marks, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
        list->CopyBufferRegion(marks, 8, source, 16, 8);                    // marks[2] = 55
        list->SetPredication(NULL, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
        barrier(list, marks, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier(list, condition, D3D12_RESOURCE_STATE_PREDICATION, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, marks, 0, 64);
        list->CopyBufferRegion(back, 64, condition, 0, 8);
        barrier(list, marks, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        barrier(list, condition, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        canvas.end(list);
        HRESULT hr = list->Close();
        DWORD waited = SUCCEEDED(hr) ? m.gpu.run(list) : ~0u;
        char name[40], text[160] = "";
        const UINT *v = NULL;
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) snprintf(text, sizeof text, "dispatch=%u copy=%u clear=%u query=%u ", v[0], v[2], v[4], v[16]), back->Unmap(0, NULL);
        snprintf(name, sizeof name, "condition_%u", how);
        BYTE *bytes = NULL;
        UINT lit = 0;
        if (SUCCEEDED(canvas.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
            for (UINT y = 0; y < 64; y++) for (UINT x = 0; x < 64; x++) lit += bytes[canvas.footprint.Offset + y * canvas.footprint.Footprint.RowPitch + x * 4] == 255;
            canvas.readback->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu %slit=%u removed=%08lx", hr, waited, text, lit, device->GetDeviceRemovedReason());
    }
}

// 渲染过程：两张列表接力画同一趟（后一张的开头填清、填保留；前面没有挂起的「接着」不合法，WARP 整个设备掉了，不问）；填 NO_ACCESS 的目标绑不绑；结尾解析颜色、深度、模板
static void many_passes(ID3D12Device *device)
{
    Submit gpu;
    Plain plain, four;
    Canvas left, right;
    UseKept keep;
    ID3D12CommandAllocator *other = NULL;
    ID3D12GraphicsCommandList *plain_list = NULL, *plain_next = NULL;
    ID3D12GraphicsCommandList4 *list = NULL, *next = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !plain.open(device, 1) || !four.open(device, 4) || !left.open(device) || !right.open(device) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&other))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&plain_list))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, other, NULL, IID_PPV_ARGS(&plain_next))))
        return line("pass_more_setup", "failed");
    keep(other), keep(plain_list), keep(plain_next);
    plain_list->QueryInterface(IID_PPV_ARGS(&list)), plain_next->QueryInterface(IID_PPV_ARGS(&next));
    keep(list), keep(next);
    if (!list || !next) return line("pass_more_setup", "list4 missing");
    D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
    D3D12_RECT scissor = { 0, 0, 64, 64 };
    D3D12_RENDER_PASS_RENDER_TARGET_DESC target = {};
    target.cpuDescriptor = left.rtv;
    target.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR;
    target.BeginningAccess.Clear.ClearValue.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    target.BeginningAccess.Clear.ClearValue.Color[3] = 1.0f;
    target.EndingAccess.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_PRESERVE;
    next->Close();
    for (UINT how = 0; how < 2; how++) { // 0：两张都填清；1：后一张填保留
        if (how) list->Reset(gpu.allocator, NULL);
        next->Reset(other, NULL);
        auto begin = [&](ID3D12GraphicsCommandList4 *l) {
            l->RSSetViewports(1, &viewport), l->RSSetScissorRects(1, &scissor);
            plain.set(l);
        };
        begin(list), begin(next);
        target.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR;
        list->BeginRenderPass(1, &target, NULL, D3D12_RENDER_PASS_FLAG_SUSPENDING_PASS);
        list->DrawInstanced(3, 1, 0, 0);
        list->EndRenderPass();
        if (how == 1) target.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_PRESERVE;
        next->BeginRenderPass(1, &target, NULL, D3D12_RENDER_PASS_FLAG_RESUMING_PASS);
        next->DrawInstanced(3, 1, 3, 0);
        next->EndRenderPass();
        left.end(next);
        HRESULT hr = list->Close(), hr_next = next->Close();
        ID3D12CommandList *both[2] = { list, next };
        if (SUCCEEDED(hr) && SUCCEEDED(hr_next)) gpu.queue->ExecuteCommandLists(2, both);
        gpu.finish();
        left.report(device, how ? "pass_resume_keep" : "pass_resume_clear", FAILED(hr) ? hr : hr_next, 0);
    }
    { // 两个目标，头一个填 NO_ACCESS：管线的 0 号画到哪一个
        list->Reset(gpu.allocator, NULL);
        right.begin(list), left.begin(list), plain.set(list);
        D3D12_RENDER_PASS_RENDER_TARGET_DESC two[2] = { target, target };
        two[0].BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_NO_ACCESS, two[0].EndingAccess.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_NO_ACCESS;
        two[1].cpuDescriptor = right.rtv, two[1].BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_PRESERVE;
        list->BeginRenderPass(2, two, NULL, D3D12_RENDER_PASS_FLAG_NONE);
        list->DrawInstanced(3, 1, 0, 0);
        list->EndRenderPass();
        left.end(list), right.end(list);
        HRESULT hr = list->Close();
        DWORD waited = SUCCEEDED(hr) ? gpu.run(list) : ~0u;
        left.report(device, "pass_no_access_first", hr, waited), right.report(device, "pass_no_access_second", hr, waited);
    }
    { // 四倍的颜色加深度模板，结尾三样都解析：颜色平均、深度最大、模板最小
        D3D12_RESOURCE_DESC desc = left.target->GetDesc();
        desc.SampleDesc.Count = 4, desc.MipLevels = 1;
        ID3D12Resource *many = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
        desc.Format = DXGI_FORMAT_R32G8X24_TYPELESS, desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        ID3D12Resource *deep = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_DEPTH_WRITE));
        desc.SampleDesc.Count = 1;
        ID3D12Resource *flat = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_DEPTH_WRITE));
        UseViews colors, depths;
        if (!many || !deep || !flat || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV)) return line("pass_resolve", "failed");
        D3D12_RENDER_TARGET_VIEW_DESC color_view = {};
        color_view.Format = DXGI_FORMAT_R8G8B8A8_UNORM, color_view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
        device->CreateRenderTargetView(many, &color_view, colors.at[0]);
        D3D12_DEPTH_STENCIL_VIEW_DESC depth_view = {};
        depth_view.Format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, depth_view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DMS;
        device->CreateDepthStencilView(deep, &depth_view, depths.at[0]);
        depth_view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
        device->CreateDepthStencilView(flat, &depth_view, depths.at[1]);
        // 管线没有深度，深度视图照样绑着：画的那几条别的管线也这样用；深度、模板只看清成的数
        ID3D12PipelineState *with_depth = NULL;
        {
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
            D3D12_INPUT_ELEMENT_DESC layout[] = { { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
                                                  { "COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 } };
            pso.pRootSignature = four.root, pso.VS = { triangle_vs_dxil, sizeof triangle_vs_dxil }, pso.PS = { triangle_ps_dxil, sizeof triangle_ps_dxil };
            pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL, pso.SampleMask = 0xffffffff;
            pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID, pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE, pso.RasterizerState.DepthClipEnable = TRUE;
            pso.InputLayout = { layout, 2 }, pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE, pso.NumRenderTargets = 1, pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
            pso.DSVFormat = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, pso.SampleDesc.Count = 4;
            pso.DepthStencilState.DepthEnable = TRUE, pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
            pso.DepthStencilState.StencilEnable = TRUE, pso.DepthStencilState.StencilReadMask = pso.DepthStencilState.StencilWriteMask = 0xff;
            pso.DepthStencilState.FrontFace = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_REPLACE, D3D12_COMPARISON_FUNC_ALWAYS };
            pso.DepthStencilState.BackFace = pso.DepthStencilState.FrontFace;
            device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&with_depth));
        }
        if (!keep(with_depth)) return line("pass_resolve", "pipeline failed");
        D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_SUBRESOURCE_PARAMETERS whole = {}, half = {}, faces[2] = {};
        whole.SrcRect = { 0, 0, 64, 64 }, half.SrcRect = { 0, 32, 64, 64 }, half.DstY = 32;
        faces[0].SrcRect = faces[1].SrcRect = whole.SrcRect;
        faces[1].SrcSubresource = faces[1].DstSubresource = 1;
        D3D12_RENDER_PASS_RENDER_TARGET_DESC color = target;
        color.cpuDescriptor = colors.at[0], color.BeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR;
        color.EndingAccess.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE;
        color.EndingAccess.Resolve = { many, left.target, 1, &half, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOLVE_MODE_AVERAGE, FALSE };
        D3D12_RENDER_PASS_DEPTH_STENCIL_DESC depth = {};
        depth.cpuDescriptor = depths.at[0];
        depth.DepthBeginningAccess.Type = depth.StencilBeginningAccess.Type = D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR;
        depth.DepthBeginningAccess.Clear.ClearValue.Format = depth.StencilBeginningAccess.Clear.ClearValue.Format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
        depth.DepthBeginningAccess.Clear.ClearValue.DepthStencil = depth.StencilBeginningAccess.Clear.ClearValue.DepthStencil = { 0.75f, 9 };
        depth.DepthEndingAccess.Type = depth.StencilEndingAccess.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE;
        depth.DepthEndingAccess.Resolve = { deep, flat, 1, &faces[0], DXGI_FORMAT_D32_FLOAT_S8X24_UINT, D3D12_RESOLVE_MODE_MIN, FALSE }; // 两面一样：WARP 不分开做，两面都照后一种
        depth.StencilEndingAccess.Resolve = { deep, flat, 1, &faces[1], DXGI_FORMAT_D32_FLOAT_S8X24_UINT, D3D12_RESOLVE_MODE_MIN, FALSE };
        list->Reset(gpu.allocator, NULL);
        left.begin(list), four.set(list);
        list->SetPipelineState(with_depth);
        list->ClearDepthStencilView(depths.at[1], (D3D12_CLEAR_FLAGS)(D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL), 0.0625f, 99, 0, NULL);
        barrier(list, left.target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST), barrier(list, flat, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_RESOLVE_DEST);
        list->OMSetStencilRef(4); // 画到的地方深度 0、模板 4
        list->BeginRenderPass(1, &color, &depth, D3D12_RENDER_PASS_FLAG_NONE);
        list->DrawInstanced(6, 1, 0, 0);
        list->EndRenderPass();
        barrier(list, left.target, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET), barrier(list, flat, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Staged back;
        const bool staged = stage_readback(device, list, flat, 0, 2, back);
        left.end(list);
        HRESULT hr = list->Close();
        DWORD waited = SUCCEEDED(hr) ? gpu.run(list) : ~0u;
        left.report(device, "pass_resolve_color", hr, waited);
        UINT near_ = 0, far_ = 0, four_ = 0, nine = 0;
        if (staged && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) {
            for (UINT y = 0; y < 64; y++)
                for (UINT x = 0; x < 64; x++) {
                    float d;
                    memcpy(&d, back.at(0, 0, y) + x * 4, 4);
                    near_ += d == 0, far_ += d == 0.75f, four_ += back.at(1, 0, y)[x] == 4, nine += back.at(1, 0, y)[x] == 9;
                }
            back.buffer->Unmap(0, NULL);
        }
        line("pass_resolve_deep", "close=%08lx wait=%lu depth=%u+%u stencil=%u+%u removed=%08lx", hr, waited, near_, far_, four_, nine, device->GetDeviceRemovedReason());
    }
}

// 同一个包放两遍，两遍之间换了视口：第二遍真的画到了别处（bundle_after 画的是同一个地方，少画一遍看不出来）
static void many_bundles(ID3D12Device *device)
{
    Submit gpu;
    Canvas canvas;
    Plain plain;
    UseKept kept;
    ID3D12CommandAllocator *small = NULL;
    ID3D12GraphicsCommandList *bundle = NULL, *list = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || !plain.open(device, 1) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_BUNDLE, IID_PPV_ARGS(&small))) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_BUNDLE, small, plain.pipeline, IID_PPV_ARGS(&bundle))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return line("bundle_moved", "failed");
    kept(small), kept(bundle), kept(list);
    bundle->SetGraphicsRootSignature(plain.root);
    bundle->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    bundle->IASetVertexBuffers(0, 1, &plain.view);
    bundle->DrawInstanced(3, 1, 0, 0);
    bundle->Close();
    canvas.begin(list);
    list->SetGraphicsRootSignature(plain.root);
    list->ExecuteBundle(bundle);
    D3D12_VIEWPORT quarter = { 32.0f, 0.0f, 32.0f, 32.0f, 0.0f, 1.0f };
    list->RSSetViewports(1, &quarter);
    list->ExecuteBundle(bundle);
    canvas.end(list);
    HRESULT hr = list->Close();
    DWORD waited = gpu.run(list);
    canvas.report(device, "bundle_moved", hr, waited);
}

// d3d12.dll 按序号导出的几个函数：有的程序按序号导入（延迟装载），序号对不上就在装载时找不到函数。
// 打出序号 100～102 各自是不是某个有名字的导出（同一个地址）
static void ordinals(void)
{
    HMODULE d3d12 = GetModuleHandleW(L"d3d12.dll");
    static const char *const names[] = { "D3D12CreateDevice", "D3D12GetDebugInterface", "D3D12SerializeRootSignature", "D3D12GetInterface",
                                         "D3D12EnableExperimentalFeatures", "D3D12CreateRootSignatureDeserializer" };
    char said[256] = "";
    for (int ordinal = 100; ordinal <= 102; ordinal++) {
        FARPROC at = d3d12 ? GetProcAddress(d3d12, MAKEINTRESOURCEA(ordinal)) : NULL;
        const char *which = at ? "没名字" : "没有";
        for (const char *name : names)
            if (at && GetProcAddress(d3d12, name) == at) which = name;
        size_t used = strlen(said);
        snprintf(said + used, sizeof said - used, "%s%d=%s", used ? " " : "", ordinal, which);
    }
    line("ordinals", "%s", said);
}

// 上传再回读一张每个像素都不一样的图（100x30，两级 mip）：行距、偏移、哪一层，错一点像素就对不上
static void upload_and_read_back(ID3D12Device *device)
{
    ID3D12CommandQueue *queue = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Fence *fence = NULL;
    ID3D12Resource *texture = NULL, *upload = NULL, *readback = NULL;
    D3D12_COMMAND_QUEUE_DESC queue_desc = {};
    queue_desc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    if (FAILED(device->CreateCommandQueue(&queue_desc, IID_PPV_ARGS(&queue))) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, NULL, IID_PPV_ARGS(&list))) ||
        FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) {
        line("upload_setup", "failed");
        return;
    }
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = 100;
    desc.Height = 30;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 2;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT placed[2] = {};
    UINT rows[2] = {};
    UINT64 row_sizes[2] = {}, total = 0;
    device->GetCopyableFootprints(&desc, 0, 2, 512, placed, rows, row_sizes, &total);
    line("footprint_mips", "0: offset=%llu %ux%u pitch=%u rows=%u rowsize=%llu | 1: offset=%llu %ux%u pitch=%u rows=%u rowsize=%llu | total=%llu",
         placed[0].Offset, placed[0].Footprint.Width, placed[0].Footprint.Height, placed[0].Footprint.RowPitch, rows[0], row_sizes[0],
         placed[1].Offset, placed[1].Footprint.Width, placed[1].Footprint.Height, placed[1].Footprint.RowPitch, rows[1], row_sizes[1], total);
    UINT64 one_total = 0;
    device->GetCopyableFootprints(&desc, 0, 1, 0, NULL, NULL, NULL, &one_total);
    line("footprint_one", "total=%llu", one_total);

    D3D12_HEAP_PROPERTIES default_heap = {}, upload_heap = {}, readback_heap = {};
    default_heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    upload_heap.Type = D3D12_HEAP_TYPE_UPLOAD;
    readback_heap.Type = D3D12_HEAP_TYPE_READBACK;
    HRESULT hr = device->CreateCommittedResource(&default_heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&texture));
    D3D12_RESOURCE_DESC buffer = {};
    buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    buffer.Width = 512 + total;
    buffer.Height = 1;
    buffer.DepthOrArraySize = 1;
    buffer.MipLevels = 1;
    buffer.SampleDesc.Count = 1;
    buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    HRESULT hr2 = device->CreateCommittedResource(&upload_heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ, NULL, IID_PPV_ARGS(&upload));
    HRESULT hr3 = device->CreateCommittedResource(&readback_heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&readback));
    line("upload_resources", "texture=%08lx upload=%08lx readback=%08lx", hr, hr2, hr3);
    if (FAILED(hr) || FAILED(hr2) || FAILED(hr3)) return;

    BYTE *bytes = NULL;
    hr = upload->Map(0, NULL, (void **)&bytes);
    if (FAILED(hr) || !bytes) {
        line("upload_map", "hr=%08lx", hr);
        return;
    }
    for (UINT mip = 0; mip < 2; mip++)
        for (UINT y = 0; y < placed[mip].Footprint.Height; y++)
            for (UINT x = 0; x < placed[mip].Footprint.Width; x++) {
                BYTE *p = bytes + placed[mip].Offset + (UINT64)y * placed[mip].Footprint.RowPitch + x * 4;
                p[0] = (BYTE)x, p[1] = (BYTE)(y * 3), p[2] = (BYTE)(x ^ y), p[3] = (BYTE)(mip ? 200 : 255);
            }
    upload->Unmap(0, NULL);

    for (UINT mip = 0; mip < 2; mip++) {
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = upload;
        from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        from.PlacedFootprint = placed[mip];
        to.pResource = texture;
        to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.SubresourceIndex = mip;
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    D3D12_RESOURCE_BARRIER barrier = {};
    barrier.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    barrier.Transition.pResource = texture;
    barrier.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_COPY_DEST;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1, &barrier);
    for (UINT mip = 0; mip < 2; mip++) {
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = texture;
        from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        from.SubresourceIndex = mip;
        to.pResource = readback;
        to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint = placed[mip];
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
    }
    hr = list->Close();
    ID3D12CommandList *lists[] = { list };
    queue->ExecuteCommandLists(1, lists);
    queue->Signal(fence, 1);
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    fence->SetEventOnCompletion(1, done);
    DWORD waited = WaitForSingleObject(done, 10000);
    BYTE *back = NULL;
    hr2 = readback->Map(0, NULL, (void **)&back);
    if (SUCCEEDED(hr2) && back) {
        const BYTE *a = back + placed[0].Offset + 7 * placed[0].Footprint.RowPitch + 5 * 4;
        const BYTE *b = back + placed[0].Offset + 29 * placed[0].Footprint.RowPitch + 99 * 4;
        const BYTE *c = back + placed[1].Offset + 14 * placed[1].Footprint.RowPitch + 49 * 4;
        line("upload_pixels", "close=%08lx wait=%lu (5,7)=%u,%u,%u,%u (99,29)=%u,%u,%u,%u mip1(49,14)=%u,%u,%u,%u", hr, waited, a[0], a[1], a[2], a[3],
             b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3]);
        readback->Unmap(0, NULL);
    } else {
        line("upload_pixels", "map=%08lx", hr2);
    }
    CloseHandle(done);
    readback->Release();
    upload->Release();
    texture->Release();
    fence->Release();
    list->Release();
    allocator->Release();
    queue->Release();
}

// 只在本机用（--long <z>，不进和真 Windows 比的那些行）：交一个要 GPU 做很久的算（1 x 65535 x z 组，每组 64 个线程），
// 看「GPU 卡住的保险」放不放行：等了多久、围栏走到哪、设备说没说挂起；再交一个小的，看它还卡不卡
static int long_dispatch(ID3D12Device *device, UINT z)
{
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = { compute_cs_dxil, sizeof compute_cs_dxil };
    ID3D12Resource *output = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !output ||
        FAILED(device->CreateRootSignature(0, compute_cs_dxil, sizeof compute_cs_dxil, IID_PPV_ARGS(&root))) || !(pso.pRootSignature = root) ||
        FAILED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, pipeline, IID_PPV_ARGS(&list)))) {
        line("long_dispatch", "setup failed");
        return 1;
    }
    const UINT params[2] = { 3, 7 };
    for (int round = 0; round < 2; round++) {
        if (round) list->Reset(gpu.allocator, pipeline);
        list->SetComputeRootSignature(root);
        list->SetComputeRoot32BitConstants(0, 2, params, 0);
        list->SetComputeRootUnorderedAccessView(1, output->GetGPUVirtualAddress());
        list->Dispatch(1, round ? 1 : 65535, round ? 1 : z);
        HRESULT hr = list->Close();
        ULONGLONG before = GetTickCount64();
        DWORD waited = gpu.run(list);
        ULONGLONG took = GetTickCount64() - before;
        line(round ? "long_dispatch_after" : "long_dispatch", "z=%u close=%08lx wait=%lu ms=%llu fence_max=%d removed=%08lx", round ? 1 : z, hr, waited,
             (unsigned long long)took, gpu.fence->GetCompletedValue() == ~0ull, device->GetDeviceRemovedReason());
    }
    return 0;
}

static void own_turns(ID3D12Device *device);
// 每次绘制花多少 CPU：probe --draws <每帧几次> <几帧>。照常见引擎的写法，每次绘制换两个根常量缓冲、带索引画一个小方块；三帧轮着，不等显卡。
// 说的是平均每帧录命令、交上去各用多久、一帧一共多久。不进比对；mac.sh 编出来的那份能拿 sample 剖
static int draw_cost(ID3D12Device *device, UINT draws, UINT frames)
{
    enum { AHEAD = 3, SLOTS = 4096 };
    using Clock = std::chrono::steady_clock;
    Submit gpu;
    Canvas canvas;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12DescriptorHeap *heap = NULL;
    ID3D12CommandAllocator *allocators[AHEAD] = {};
    static const UINT16 corners[] = { 0, 1, 2, 2, 1, 3 };
    static BYTE numbers[SLOTS * 256];
    ID3D12Resource *indices = upload_bytes(device, corners, sizeof corners), *constants = upload_bytes(device, numbers, sizeof numbers);
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = {};
    heap_desc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    heap_desc.NumDescriptors = 2;
    heap_desc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.VS = { keep_vs_keep_dxil, sizeof keep_vs_keep_dxil };
    pso.PS = { keep_ps_keep_dxil, sizeof keep_ps_keep_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = UINT_MAX;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1;
    pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pso.SampleDesc.Count = 1;
    bool ok = indices && constants && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && canvas.open(device) && SUCCEEDED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap))) &&
              SUCCEEDED(device->CreateRootSignature(0, keep_vs_keep_dxil, sizeof keep_vs_keep_dxil, IID_PPV_ARGS(&root)));
    pso.pRootSignature = root;
    ok = ok && SUCCEEDED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline)));
    for (auto &one : allocators) ok = ok && SUCCEEDED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&one)));
    ok = ok && SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocators[0], NULL, IID_PPV_ARGS(&list))) && SUCCEEDED(list->Close());
    if (!ok) return 1;
    D3D12_SHADER_RESOURCE_VIEW_DESC nothing = {};
    nothing.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    nothing.Format = DXGI_FORMAT_R32G32B32A32_UINT;
    nothing.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    nothing.Texture2D.MipLevels = 1;
    D3D12_CPU_DESCRIPTOR_HANDLE at = heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateShaderResourceView(NULL, &nothing, at);
    at.ptr += device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    nothing.Format = DXGI_FORMAT_R32_UINT;
    nothing.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
    nothing.Buffer = {};
    nothing.Buffer.NumElements = 1;
    device->CreateShaderResourceView(NULL, &nothing, at);
    const D3D12_INDEX_BUFFER_VIEW index_view = { indices->GetGPUVirtualAddress(), sizeof corners, DXGI_FORMAT_R16_UINT };
    const D3D12_GPU_VIRTUAL_ADDRESS base = constants->GetGPUVirtualAddress();
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, NULL);
    double recording = 0, submitting = 0;
    Clock::time_point start = Clock::now();
    for (UINT frame = 0; frame < frames + 20; frame++) {
        if (frame == 20) recording = submitting = 0, start = Clock::now(); // 头 20 帧不算：在编着色器、分内存
        if (gpu.value >= AHEAD && gpu.fence->GetCompletedValue() < gpu.value - AHEAD + 1) {
            gpu.fence->SetEventOnCompletion(gpu.value - AHEAD + 1, event);
            WaitForSingleObject(event, 10000);
        }
        const Clock::time_point begun = Clock::now();
        allocators[frame % AHEAD]->Reset();
        list->Reset(allocators[frame % AHEAD], pipeline);
        canvas.begin(list);
        list->SetDescriptorHeaps(1, &heap);
        list->SetGraphicsRootSignature(root);
        list->SetGraphicsRootDescriptorTable(3, heap->GetGPUDescriptorHandleForHeapStart());
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->IASetIndexBuffer(&index_view);
        for (UINT i = 0; i < draws; i++) {
            list->SetGraphicsRootConstantBufferView(1, base + 2 * i % SLOTS * 256);
            list->SetGraphicsRootConstantBufferView(2, base + (2 * i + 1) % SLOTS * 256);
            list->DrawIndexedInstanced(6, 1, 0, 0, 0);
        }
        list->Close();
        const Clock::time_point recorded = Clock::now();
        ID3D12CommandList *lists[] = { list };
        gpu.queue->ExecuteCommandLists(1, lists);
        gpu.queue->Signal(gpu.fence, ++gpu.value);
        recording += std::chrono::duration<double, std::micro>(recorded - begun).count();
        submitting += std::chrono::duration<double, std::micro>(Clock::now() - recorded).count();
    }
    gpu.finish();
    const double whole = std::chrono::duration<double, std::micro>(Clock::now() - start).count();
    line("draw_cost", "draws=%u frames=%u record=%.0fus submit=%.0fus frame=%.0fus per_draw=%.0fns removed=%08lx", draws, frames, recording / frames, submitting / frames, whole / frames,
         1000 * (recording + submitting) / frames / (draws ? draws : 1), device->GetDeviceRemovedReason());
    return 0;
}

// 只在本机用（--store <隔几毫秒>，store.sh）：同一条管线建两回，再建几条别的，中间都隔够存一次盘的时间；末了赖着不走，等人停掉
static int store_rounds(ID3D12Device *device, DWORD gap)
{
    const struct { const void *code; SIZE_T size; } all[] = { { pack_reads_dxil, sizeof pack_reads_dxil }, { pack_reads_dxil, sizeof pack_reads_dxil }, { pack_halves_dxil, sizeof pack_halves_dxil },
        { compute_cs_dxil, sizeof compute_cs_dxil }, { pack_canvas_dxil, sizeof pack_canvas_dxil } };
    UINT made = 0;
    for (UINT i = 0; i < ARRAYSIZE(all); i++) {
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *pipeline = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = { all[i].code, all[i].size };
        if (SUCCEEDED(device->CreateRootSignature(0, all[i].code, all[i].size, IID_PPV_ARGS(&root)))) {
            pso.pRootSignature = root;
            if (SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)))) made++, pipeline->Release();
            root->Release();
        }
        if (i < 2 || i == ARRAYSIZE(all) - 1) Sleep(gap);
    }
    line("store_rounds", "made=%u", made);
    fflush(stdout);
    Sleep(60000);
    return 0;
}

// 资源数组（v5-76，arrays.hlsl）：表里一大排同一种资源，着色器按下标挑。常数下标、整组一样的变量下标、一条道一个样的都有；
// 起始寄存器不是 0 的、不限个数的（后面几格从没写过，也没去读）、格子里是空视图的也在里面
#define USUAL_CODE(name) D3D12_SHADER_BYTECODE { name##_dxil, sizeof name##_dxil }
struct Arrays {
    ID3D12Device *device;
    UseKept keep;
    ID3D12DescriptorHeap *views = NULL, *samplers = NULL;
    ID3D12Resource *pics[4] = {}, *outs[3] = {}, *given = NULL, *written[2] = {};
    Staged up[4];
    UINT step = 0;
    D3D12_CPU_DESCRIPTOR_HANDLE at(UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ views->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * step }; }
    bool open(ID3D12Device *d, ID3D12GraphicsCommandList *list)
    {
        device = d;
        step = d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        D3D12_DESCRIPTOR_HEAP_DESC desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 32, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&views)))) return false;
        keep(views);
        desc = { D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, 2, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&samplers)))) return false;
        keep(samplers);
        for (UINT i = 0; i < 2; i++) {
            D3D12_SAMPLER_DESC s = {};
            s.Filter = i ? D3D12_FILTER_MIN_MAG_MIP_LINEAR : D3D12_FILTER_MIN_MAG_MIP_POINT;
            s.AddressU = s.AddressV = s.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
            s.MaxLOD = D3D12_FLOAT32_MAX;
            d->CreateSampler(&s, D3D12_CPU_DESCRIPTOR_HANDLE{ samplers->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) });
        }
        // 0 起三个常量缓冲（256 字节一个）；1024 起四张清单 uint2（一张 8 项，隔 128 字节）；1536 起原始缓冲（隔 128 字节）；1792 起类型缓冲
        BYTE data[2048] = {};
        for (UINT i = 0; i < 3; i++) ((UINT *)(data + i * 256))[0] = 1000 * (i + 1), ((UINT *)(data + i * 256))[2] = 70 + i;
        for (UINT i = 0; i < 4; i++)
            for (UINT k = 0; k < 8; k++) ((UINT *)(data + 1024 + i * 128))[k * 2] = k ? k : i * 2, ((UINT *)(data + 1024 + i * 128))[k * 2 + 1] = k ? 500 + i * 10 + k : (i + 1) % 4;
        for (UINT i = 0; i < 64; i++) ((UINT *)(data + 1536))[i] = 9000 + i;
        for (UINT i = 0; i < 256; i++) data[1792 + i] = (BYTE)(i ^ 0x35);
        given = keep(upload_bytes(d, data, sizeof data));
        if (!given) return false;
        for (UINT i = 0; i < 3; i++) {
            D3D12_CONSTANT_BUFFER_VIEW_DESC v = { given->GetGPUVirtualAddress() + i * 256, 256 };
            d->CreateConstantBufferView(&v, at(i));
        }
        D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
        v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        for (UINT i = 0; i < 4; i++) {
            v.Buffer = { 128 + i * 16, 2 + i, 8, D3D12_BUFFER_SRV_FLAG_NONE };
            d->CreateShaderResourceView(given, &v, at(3 + i));
        }
        for (UINT i = 0; i < 2; i++) {
            v.Format = DXGI_FORMAT_R32_TYPELESS;
            v.Buffer = { 384 + i * 32, 16 - i * 4, 0, D3D12_BUFFER_SRV_FLAG_RAW };
            d->CreateShaderResourceView(given, &v, at(7 + i));
            v.Format = i ? DXGI_FORMAT_R32_UINT : DXGI_FORMAT_R8_UINT; // 两个的格式、起点都不一样，起点都不在 16 字节上
            v.Buffer = { i ? 451u : 1797u, 8, 0, D3D12_BUFFER_SRV_FLAG_NONE };
            d->CreateShaderResourceView(given, &v, at(9 + i));
        }
        for (UINT i = 0; i < 3; i++) {
            outs[i] = keep(make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 8, 2, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            if (!outs[i]) return false;
            d->CreateUnorderedAccessView(outs[i], NULL, NULL, at(11 + i));
        }
        for (UINT i = 0; i < 2; i++) {
            written[i] = keep(make_buffer(d, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            if (!written[i]) return false;
            D3D12_UNORDERED_ACCESS_VIEW_DESC u = {};
            u.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, u.Buffer.NumElements = 12, u.Buffer.StructureByteStride = 4;
            d->CreateUnorderedAccessView(written[i], NULL, &u, at(14 + i));
        }
        static const UINT sizes[4][3] = { { 4, 4, 1 }, { 8, 4, 1 }, { 4, 8, 2 }, { 2, 2, 1 } }; // 宽、高、几级
        for (UINT k = 0; k < 4; k++) {
            pics[k] = keep(make_resource(d, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, sizes[k][0], sizes[k][1], 1, (UINT16)sizes[k][2]), D3D12_RESOURCE_STATE_COPY_DEST));
            if (!pics[k] || !stage_upload(d, list, pics[k], 0, sizes[k][2], up[k], [k](UINT sub, UINT, UINT row, UINT b) { return (BYTE)(10 + k * 50 + sub * 100 + b / 4 * 4 + row * 2); })) return false;
            barrier(list, pics[k], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
            d->CreateShaderResourceView(pics[k], NULL, at(20 + k));
        }
        v.Format = DXGI_FORMAT_R8G8B8A8_UNORM, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D = { 0, 1, 0, 0.0f };
        d->CreateShaderResourceView(NULL, &v, at(24)); // 第 4 张是空的；第 5 张往后从没写过
        return true;
    }
    void bind(ID3D12GraphicsCommandList *list, bool draws, ID3D12Resource *answer)
    {
        ID3D12DescriptorHeap *both[2] = { views, samplers };
        const UINT numbers[4] = { 1, 0, 1, 0 };
        list->SetDescriptorHeaps(2, both);
        if (draws) {
            list->SetGraphicsRoot32BitConstants(0, 4, numbers, 0);
            list->SetGraphicsRootUnorderedAccessView(1, answer->GetGPUVirtualAddress());
            list->SetGraphicsRootDescriptorTable(2, views->GetGPUDescriptorHandleForHeapStart());
            list->SetGraphicsRootDescriptorTable(3, samplers->GetGPUDescriptorHandleForHeapStart());
        } else {
            list->SetComputeRoot32BitConstants(0, 4, numbers, 0);
            list->SetComputeRootUnorderedAccessView(1, answer->GetGPUVirtualAddress());
            list->SetComputeRootDescriptorTable(2, views->GetGPUDescriptorHandleForHeapStart());
            list->SetComputeRootDescriptorTable(3, samplers->GetGPUDescriptorHandleForHeapStart());
        }
    }
};
static void arrays(ID3D12Device *device)
{
    for (UINT newer = 0; newer < 2; newer++) { // 着色器模型 6.0 的 CreateHandle、6.6 的 CreateHandleFromBinding
        const char *model = newer ? "arrays_cs66" : "arrays_cs";
        char name[60];
        Submit gpu;
        Arrays a;
        UseKept keep;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *pipeline = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = newer ? USUAL_CODE(arrays_cs66) : USUAL_CODE(arrays_cs);
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return line(model, "setup failed");
        keep(list);
        HRESULT hr = device->CreateRootSignature(0, pso.CS.pShaderBytecode, pso.CS.BytecodeLength, IID_PPV_ARGS(&root));
        pso.pRootSignature = keep(root);
        HRESULT hr2 = root ? device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&pipeline)) : E_FAIL;
        keep(pipeline);
        ID3D12Resource *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 384, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        if (!pipeline || !answer || !back || !a.open(device, list)) {
            line(model, "root=%08lx pipeline=%08lx", hr, hr2);
            continue;
        }
        list->SetComputeRootSignature(root);
        list->SetPipelineState(pipeline);
        a.bind(list, false, answer);
        const UINT none[4] = {};
        for (UINT i = 0; i < 3; i++) {
            D3D12_DESCRIPTOR_HEAP_DESC plain = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
            ID3D12DescriptorHeap *one = NULL;
            if (FAILED(device->CreateDescriptorHeap(&plain, IID_PPV_ARGS(&one)))) return;
            keep(one);
            device->CreateUnorderedAccessView(a.outs[i], NULL, NULL, one->GetCPUDescriptorHandleForHeapStart());
            list->ClearUnorderedAccessViewUint(D3D12_GPU_DESCRIPTOR_HANDLE{ a.views->GetGPUDescriptorHandleForHeapStart().ptr + (11 + i) * a.step }, one->GetCPUDescriptorHandleForHeapStart(), a.outs[i], none, 0, NULL);
        }
        D3D12_RESOURCE_BARRIER all = {};
        all.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        list->ResourceBarrier(1, &all);
        list->Dispatch(1, 1, 1);
        Staged shown[3];
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, answer, 0, 384);
        for (UINT i = 0; i < 2; i++) {
            barrier(list, a.written[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(back, 384 + i * 64, a.written[i], 0, 64);
        }
        for (UINT i = 0; i < 3; i++) {
            barrier(list, a.outs[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            stage_readback(device, list, a.outs[i], 0, 1, shown[i]);
        }
        HRESULT closed = list->Close();
        DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const UINT *v = NULL;
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line(model, "map failed");
        static const char *const what[12] = { "sample", "structured", "raw", "typed", "constants", "fixed_texture", "fixed_buffers", "same_texture", "sizes", "raw_size", "add", "end" };
        for (UINT c = 0; c < 12; c++) {
            char said[200] = "";
            for (UINT i = 0; i < 8; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%x", i ? "," : "", v[i * 12 + c]);
            if (FAILED(closed) || waited) snprintf(said + strlen(said), sizeof said - strlen(said), " close=%08lx wait=%lu", closed, waited);
            snprintf(name, sizeof name, "%s_%s", model, what[c]);
            line(name, "%s", said);
        }
        char said[300] = "";
        for (UINT i = 0; i < 2; i++)
            for (UINT k = 0; k < 9; k++) // 写了的那几格；没写的内容没规定
                if (k == 8 ? i == 1 : k % 2 == i) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", *said ? "," : "", v[96 + i * 16 + k]);
        snprintf(name, sizeof name, "%s_written", model);
        line(name, "%s", said);
        back->Unmap(0, NULL);
        said[0] = 0;
        for (UINT i = 0; i < 3; i++) {
            if (!shown[i].buffer || FAILED(shown[i].buffer->Map(0, NULL, (void **)&shown[i].mapped)) || !shown[i].mapped) continue;
            for (UINT y = 0; y < 2; y++)
                for (UINT x = 0; x < 8; x++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", x ? "," : *said ? " " : "", ((const UINT *)shown[i].at(0, 0, y))[x]);
            shown[i].buffer->Unmap(0, NULL);
        }
        snprintf(name, sizeof name, "%s_pictures", model);
        line(name, "%s", said);
    }
    // 画：顶点着色器从数组里取每个实例的位置和用哪张图，像素着色器按它挑
    Submit gpu;
    Canvas canvas;
    Arrays a;
    UseKept keep;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pipeline = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || FAILED(device->CreateRootSignature(0, arrays_vs_dxil, sizeof arrays_vs_dxil, IID_PPV_ARGS(&root))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return line("arrays_draw", "setup failed");
    keep(root), keep(list);
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, USUAL_CODE(arrays_vs), USUAL_CODE(arrays_ps), DXGI_FORMAT_R8G8B8A8_UNORM);
    HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    ID3D12Resource *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 384, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    if (!keep(pipeline) || !answer || !a.open(device, list)) return line("arrays_draw", "pipeline=%08lx", hr);
    canvas.begin(list);
    list->SetGraphicsRootSignature(root);
    list->SetPipelineState(pipeline);
    a.bind(list, true, answer);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->DrawInstanced(3, 4, 0, 0);
    canvas.end(list);
    HRESULT closed = list->Close();
    DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    const BYTE *bytes = NULL;
    char said[200] = "";
    if (SUCCEEDED(canvas.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
        for (UINT i = 0; i < 4; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", i ? "," : "", bytes[canvas.footprint.Offset + 8 * canvas.footprint.Footprint.RowPitch + (i * 16 + 3) * 4]);
        canvas.readback->Unmap(0, NULL);
    }
    line("arrays_draw", "%s close=%08lx wait=%lu", said, closed, waited);
}

// 常见的几样用法（v5-76，usual.hlsl）：比较采样自己挑细节层、四个一起比、问落在哪一级、带计数器的缓冲、带进位的加、问采样点在哪、在别的采样点上算插值
struct Usual {
    ID3D12Device *device;
    UseKept keep;
    ID3D12RootSignature *root = NULL;
    ID3D12DescriptorHeap *views = NULL, *samplers = NULL;
    UINT step = 0, sampler_step = 0;
    D3D12_CPU_DESCRIPTOR_HANDLE at(UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ views->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * step }; }
    bool open(ID3D12Device *d)
    {
        device = d;
        step = d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV), sampler_step = d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
        if (FAILED(d->CreateRootSignature(0, usual_vs_dxil, sizeof usual_vs_dxil, IID_PPV_ARGS(&root)))) return false;
        keep(root);
        D3D12_DESCRIPTOR_HEAP_DESC desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 8, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&views)))) return false;
        keep(views);
        desc = { D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, 8, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&samplers)))) return false;
        keep(samplers);
        for (UINT i = 0; i < 8; i++) { // 第二组：细节层夹在 0.75 到 2.25、偏 0.75（偏得够多，挑哪一级会变）；第三组：不夹，偏 1.75；第四组：平常的，反着比
            D3D12_SAMPLER_DESC s = {};
            s.Filter = i % 2 ? D3D12_FILTER_MIN_MAG_MIP_LINEAR : D3D12_FILTER_COMPARISON_MIN_MAG_MIP_POINT;
            s.AddressU = s.AddressV = s.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
            s.ComparisonFunc = i % 2 ? D3D12_COMPARISON_FUNC_NEVER : i == 6 ? D3D12_COMPARISON_FUNC_GREATER_EQUAL : D3D12_COMPARISON_FUNC_LESS_EQUAL;
            s.MaxLOD = i / 2 == 1 ? 2.25f : D3D12_FLOAT32_MAX, s.MinLOD = i / 2 == 1 ? 0.75f : 0.0f, s.MipLODBias = i / 2 == 1 ? 0.75f : i / 2 == 2 ? 1.75f : 0.0f;
            d->CreateSampler(&s, D3D12_CPU_DESCRIPTOR_HANDLE{ samplers->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * sampler_step });
        }
        return true;
    }
    void bind(ID3D12GraphicsCommandList *list, bool draws, UINT set)
    {
        ID3D12DescriptorHeap *both[2] = { views, samplers };
        D3D12_GPU_DESCRIPTOR_HANDLE taste = { samplers->GetGPUDescriptorHandleForHeapStart().ptr + (UINT64)set * 2 * sampler_step };
        list->SetDescriptorHeaps(2, both);
        if (draws) list->SetGraphicsRootDescriptorTable(0, views->GetGPUDescriptorHandleForHeapStart()), list->SetGraphicsRootDescriptorTable(1, taste);
        else list->SetComputeRootDescriptorTable(0, views->GetGPUDescriptorHandleForHeapStart()), list->SetComputeRootDescriptorTable(1, taste);
    }
};
// 阴影贴图：16x16 五级，每一级左半边、右半边各一个深度，第 0 级正中四个纹素各不一样；另一张两层的
static void usual_shadows(ID3D12Device *device)
{
    Submit gpu;
    Usual u;
    UseViews depth, colors, washes;
    UseKept keep;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12PipelineState *compare = NULL, *gather = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !u.open(device) || !depth.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !washes.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return line("usual_shadow_setup", "failed");
    keep(list);
    const DXGI_FORMAT wide = DXGI_FORMAT_R32G32B32A32_FLOAT;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(u.root, USUAL_CODE(usual_vs), USUAL_CODE(usual_compare), wide);
    pso.NumRenderTargets = 3, pso.RTVFormats[1] = pso.RTVFormats[2] = wide;
    HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&compare));
    pso = use_drawing(u.root, USUAL_CODE(usual_vs), USUAL_CODE(usual_gather), wide);
    HRESULT hr2 = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&gather));
    keep(compare), keep(gather);
    ID3D12Resource *maps[2] = {}, *steps = NULL, *shown[3] = {};
    for (UINT i = 0; i < 3; i++) {
        if (i < 2) maps[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_TYPELESS, 16, 16, i ? 2 : 1, 5, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
        shown[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, wide, 120, 64, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!shown[i] || (i < 2 && !maps[i])) return line("usual_shadow_setup", "no textures");
        device->CreateRenderTargetView(shown[i], NULL, colors.at[i]);
    }
    steps = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16_FLOAT, 16, 16, 1, 5, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
    if (!compare || !gather || !steps) return line("usual_shadow_setup", "compare=%08lx gather=%08lx", hr, hr2);
    for (UINT mip = 0; mip < 5; mip++) {
        D3D12_RENDER_TARGET_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R16_FLOAT, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D, v.Texture2D.MipSlice = mip;
        const float which[4] = { 0.125f * (float)mip, 0, 0, 0 };
        device->CreateRenderTargetView(steps, &v, washes.at[0]);
        list->ClearRenderTargetView(washes.at[0], which, 0, NULL);
    }
    barrier(list, steps, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    // 每一级：左半边 0.1 * (级 + 1)，右半边多 0.05；第二张的第 1 层都再加 0.02
    for (UINT i = 0; i < 3; i++)
        for (UINT mip = 0; mip < 5; mip++) {
            D3D12_DEPTH_STENCIL_VIEW_DESC v = {};
            v.Format = DXGI_FORMAT_D32_FLOAT;
            if (i) v.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray = { mip, i - 1, 1 };
            else v.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D, v.Texture2D.MipSlice = mip;
            // 视图用完就能盖掉：录命令的时候就读走了
            device->CreateDepthStencilView(maps[i ? 1 : 0], &v, depth.at[0]);
            const LONG size = 16 >> mip;
            const float z = 0.1f * (float)(mip + 1) + (i == 2 ? 0.02f : 0.0f);
            D3D12_RECT right = { size / 2, 0, size, size };
            list->ClearDepthStencilView(depth.at[0], D3D12_CLEAR_FLAG_DEPTH, z, 0, 0, NULL);
            list->ClearDepthStencilView(depth.at[0], D3D12_CLEAR_FLAG_DEPTH, z + 0.05f, 0, 1, &right);
            if (!mip)
                for (LONG k = 0; k < 4; k++) { // (3, 3)、(4, 3)、(3, 4)、(4, 4)
                    D3D12_RECT one = { 3 + k % 2, 3 + k / 2, 4 + k % 2, 4 + k / 2 };
                    list->ClearDepthStencilView(depth.at[0], D3D12_CLEAR_FLAG_DEPTH, 0.61f + 0.01f * (float)(i == 2 ? (k + 2) % 4 : k), 0, 1, &one);
                }
        }
    for (UINT i = 0; i < 2; i++) {
        D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R32_FLOAT, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        if (i) v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray = { 0, 5, 0, 2, 0, 0.0f };
        else v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D = { 0, 5, 0, 0.0f };
        device->CreateShaderResourceView(maps[i], &v, u.at(i));
        barrier(list, maps[i], D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    }
    device->CreateShaderResourceView(steps, NULL, u.at(2));
    list->SetGraphicsRootSignature(u.root);
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->OMSetRenderTargets(3, colors.at, FALSE, NULL);
    // 一列一种缩放（半个纹素到八个纹素一步），一行一个比较值；左五列是平常的采样器，中间五列是夹着细节层的，右五列是偏得多的
    static const float scales[5] = { 0.25f, 0.5f, 1.0f, 2.0f, 4.0f };
    static const float against[8] = { 0.12f, 0.17f, 0.22f, 0.27f, 0.32f, 0.37f, 0.42f, 0.47f };
    list->SetPipelineState(compare);
    for (UINT x = 0; x < 15; x++)
        for (UINT y = 0; y < 8; y++) {
            D3D12_VIEWPORT viewport = { (float)x * 8, (float)y * 8, 8.0f, 8.0f, 0.0f, 1.0f };
            D3D12_RECT scissor = { (LONG)x * 8, (LONG)y * 8, (LONG)x * 8 + 8, (LONG)y * 8 + 8 };
            const float numbers[2] = { scales[x % 5], against[y] };
            list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
            u.bind(list, true, x / 5);
            list->SetGraphicsRoot32BitConstants(2, 2, numbers, 0);
            list->DrawInstanced(3, 1, 0, 0);
        }
    Staged back[3], four;
    for (UINT i = 0; i < 3; i++) barrier(list, shown[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE), stage_readback(device, list, shown[i], 0, 1, back[i]);
    barrier(list, shown[0], D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    list->OMSetRenderTargets(1, colors.at, FALSE, NULL);
    list->SetPipelineState(gather);
    for (UINT y = 0; y < 5; y++) {
        D3D12_VIEWPORT viewport = { 0.0f, (float)y * 8, 8.0f, 8.0f, 0.0f, 1.0f };
        D3D12_RECT scissor = { 0, (LONG)y * 8, 8, (LONG)y * 8 + 8 };
        const float numbers[2] = { 1.0f, 0.605f + 0.01f * (float)y };
        list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
        list->SetGraphicsRoot32BitConstants(2, 2, numbers, 0);
        list->DrawInstanced(3, 1, 0, 0);
    }
    barrier(list, shown[0], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    stage_readback(device, list, shown[0], 0, 1, four);
    HRESULT closed = list->Close();
    DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    if (FAILED(closed) || waited) return line("usual_shadow_setup", "close=%08lx wait=%lu", closed, waited);
    for (Staged *s : { &back[0], &back[1], &back[2], &four })
        if (!s->buffer || FAILED(s->buffer->Map(0, NULL, (void **)&s->mapped)) || !s->mapped) return line("usual_shadow_setup", "map failed");
    auto pixel = [](Staged &s, UINT x, UINT y) { return (const float *)s.at(0, 0, y) + x * 4; };
    static const char *const kinds[4] = { "sample", "layer", "zero", "offset" }, *const tastes[3] = { "", "clamped_", "biased_" };
    for (UINT x = 0; x < 15; x++) {
        char name[60], said[300] = "";
        for (UINT c = 0; c < 4; c++) {
            snprintf(said + strlen(said), sizeof said - strlen(said), "%s%s=", c ? " " : "", kinds[c]);
            for (UINT px : { 1u, 3u, 5u }) { // 左半边、左半边靠中间（往右挪一格就到右半边）、右半边：几个比较值过了，就知道读的是哪一级
                int passed = 0;
                for (UINT y = 0; y < 8; y++) passed += pixel(back[0], x * 8 + px, y * 8 + 1)[c] >= 0.5f;
                snprintf(said + strlen(said), sizeof said - strlen(said), "%s%d", px == 1 ? "" : "/", passed);
            }
        }
        snprintf(name, sizeof name, "usual_compare_%s%d", tastes[x / 5], (int)(scales[x % 5] * 2));
        line(name, "%s", said);
        const float *lod = pixel(back[1], x * 8 + 3, 3);
        snprintf(name, sizeof name, "usual_level_%s%d", tastes[x / 5], (int)(scales[x % 5] * 2));
        line(name, "%d/32 %d/32", (int)lround(lod[0] * 32), (int)lround(lod[1] * 32)); // 细节层显卡只算到六十四分之一（D3D11.3 规格 7.18.11），差一点不算错
        const float *mip = pixel(back[2], x * 8 + 3, 3);
        snprintf(name, sizeof name, "usual_mip_%s%d", tastes[x / 5], (int)(scales[x % 5] * 2));
        line(name, "sample=%.1f bias=%.1f level=%.1f grad=%.1f fixed=%.1f,%.1f", mip[0] * 8 + 0.01, mip[1] * 8 + 0.01, mip[2] * 8 + 0.01, mip[3] * 8 + 0.01, lod[2] * 8 + 0.01, lod[3] * 8 + 0.01);
    }
    char said[200] = "";
    for (UINT y = 0; y < 5; y++) {
        const float *p = pixel(four, 3, y * 8 + 3);
        snprintf(said + strlen(said), sizeof said - strlen(said), "%s%d%d%d%d", y ? "," : "", (int)p[0], (int)p[1], (int)p[2], (int)p[3]);
    }
    line("usual_gather_compare", "%s", said);
    for (Staged *s : { &back[0], &back[1], &back[2], &four }) s->buffer->Unmap(0, NULL);
}
static int usual_order(const void *a, const void *b) { return *(const UINT *)a < *(const UINT *)b ? -1 : *(const UINT *)a > *(const UINT *)b; }
// 带计数器的缓冲：计数器放在单独的缓冲里，一个从 5 数起、一个从 0 添、一个从 40 往回取；算两遍。再加带进位的加、四字节一比的差
static void usual_counters(ID3D12Device *device)
{
    Submit gpu;
    Usual u;
    UseKept keep;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12PipelineState *count = NULL, *carry = NULL, *lots = NULL;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !u.open(device) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return line("usual_count", "setup failed");
    keep(list);
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = u.root, pso.CS = USUAL_CODE(usual_count);
    HRESULT hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&count));
    pso.CS = USUAL_CODE(usual_carry);
    HRESULT hr2 = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&carry));
    pso.CS = USUAL_CODE(usual_count_many);
    const HRESULT hr3 = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&lots));
    keep(count), keep(carry), keep(lots);
    // 清带计数器的视图：只清视图看的那几项，计数器不动（视图另外写一份在着色器看不见的堆里，清要用）
    ID3D12DescriptorHeap *plain_heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC plain_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    if (FAILED(device->CreateDescriptorHeap(&plain_desc, IID_PPV_ARGS(&plain_heap)))) return line("usual_count", "heap failed");
    keep(plain_heap);
    // 一块缓冲：0 起 pile 64 项，256 起 more 32 项，512 起 less 64 项，1024 起 answer；计数器另一块，隔 4096 一个
    ID3D12Resource *work = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 2048, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12Resource *counters = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 12288, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    UINT start[515] = {};
    for (UINT i = 0; i < 64; i++) start[128 + i] = 3 * i + 1;
    start[512] = 5, start[513] = 0, start[514] = 40;
    ID3D12Resource *up = keep(upload_bytes(device, start, sizeof start));
    if (!count || !carry || !lots || !work || !counters || !back || !up) return line("usual_count", "count=%08lx carry=%08lx lots=%08lx", hr, hr2, hr3);
    list->CopyBufferRegion(work, 0, up, 0, 2048);
    for (UINT i = 0; i < 3; i++) {
        list->CopyBufferRegion(counters, i * 4096, up, 2048 + i * 4, 4);
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        v.Buffer = { i * 64, i == 1 ? 32u : 64u, 4, i * 4096, D3D12_BUFFER_UAV_FLAG_NONE };
        device->CreateUnorderedAccessView(work, counters, &v, u.at(3 + i));
        if (i == 1) device->CreateUnorderedAccessView(work, counters, &v, plain_heap->GetCPUDescriptorHandleForHeapStart());
    }
    D3D12_UNORDERED_ACCESS_VIEW_DESC raw = {};
    raw.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, raw.Format = DXGI_FORMAT_R32_TYPELESS;
    raw.Buffer = { 256, 64, 0, 0, D3D12_BUFFER_UAV_FLAG_RAW };
    device->CreateUnorderedAccessView(work, NULL, &raw, u.at(6));
    barrier(list, work, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    barrier(list, counters, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    list->SetComputeRootSignature(u.root);
    u.bind(list, false, 0);
    const UINT numbers[4] = { 0, 0, 3, 2 };
    list->SetComputeRoot32BitConstants(2, 4, numbers, 0);
    D3D12_RESOURCE_BARRIER all = {};
    all.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    auto keep_part = [&](ID3D12Resource *from, UINT64 at, UINT64 bytes, UINT64 to) {
        barrier(list, from, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, to, from, at, bytes);
        barrier(list, from, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    };
    list->SetPipelineState(count);
    list->Dispatch(1, 1, 1);
    list->ResourceBarrier(1, &all);
    list->Dispatch(1, 1, 1);
    keep_part(work, 0, 2048, 0);
    for (UINT i = 0; i < 3; i++) keep_part(counters, i * 4096, 4, 2048 + i * 4);
    list->SetPipelineState(carry);
    list->Dispatch(1, 1, 1);
    keep_part(work, 1024, 48, 2064);
    list->SetPipelineState(lots); // 计数器这时是 37、16、8，三组各加 16
    list->Dispatch(3, 1, 1);
    keep_part(work, 0, 1024, 2560);
    const UINT nines[4] = { 9, 9, 9, 9 };
    D3D12_GPU_DESCRIPTOR_HANDLE seen = { u.views->GetGPUDescriptorHandleForHeapStart().ptr + 4ull * u.step };
    list->ClearUnorderedAccessViewUint(seen, plain_heap->GetCPUDescriptorHandleForHeapStart(), work, nines, 0, NULL);
    keep_part(work, 0, 512, 3584);
    for (UINT i = 0; i < 3; i++) keep_part(counters, i * 4096, 4, 2112 + i * 4);
    HRESULT closed = list->Close();
    DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    UINT *v = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line("usual_count", "map failed");
    UINT right = 0;
    for (UINT i = 5; i < 37; i++) right += v[i] == 100 + i;
    qsort(v + 64, 16, 4, usual_order); // 添进去的次序不定，有哪几个是定的
    char said[200] = "";
    for (UINT i = 0; i < 16; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", i ? "," : "", v[64 + i]);
    line("usual_count", "right=%u edges=%u,%u counters=%u,%u,%u took=%u close=%08lx wait=%lu", right, v[4], v[37], v[512], v[513], v[514], v[256], closed, waited);
    line("usual_append", "%s", said);
    line("usual_carry", "%x,%x msad=%x,%x,%x,%x zero=%x,%x,%x,%x plain=%x,%x", v[516], v[517], v[518], v[519], v[520], v[521], v[522], v[523], v[524], v[525], v[526], v[527]);
    UINT added[3] = {}, nine = 0, other = 0;
    const UINT *after = v + 640, *cleared = v + 896, from[3] = { 37, 16, 8 };
    for (UINT i = 0; i < 3; i++)
        for (UINT k = 0; k < 16; k++) added[i] += after[i * 64 + from[i] + k] == 200 + from[i] + k;
    for (UINT i = 0; i < 128; i++) (i >= 64 && i < 96 ? nine : other) += cleared[i] == 9;
    line("usual_count_many", "added=%u,%u,%u counters=%u,%u,%u", added[0], added[1], added[2], v[528], v[529], v[530]);
    line("usual_count_clear", "inside=%u outside=%u", nine, other);
    back->Unmap(0, NULL);
}
// 计数器走到边上：空视图、添得比视图多、取得比有的多
static void usual_counter_edges(ID3D12Device *device)
{
    static const char *const names[3] = { "usual_count_null", "usual_append_full", "usual_consume_over" };
    for (UINT how = 0; how < 3; how++) {
        Submit gpu;
        Usual u;
        UseKept keep;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12PipelineState *count = NULL;
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !u.open(device) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return line(names[how], "setup failed");
        keep(list);
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = u.root, pso.CS = USUAL_CODE(usual_count);
        device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&count));
        // 0 起 pile 64 项，256 起 more 32 项，512 起 less 64 项，1024 起 answer
        ID3D12Resource *work = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 2048, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *counters = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 12288, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        UINT start[515] = {};
        for (UINT i = 0; i < 64; i++) start[128 + i] = 3 * i + 1;
        start[512] = 5, start[513] = 0, start[514] = how == 2 ? 8 : 40;
        ID3D12Resource *up = keep(upload_bytes(device, start, sizeof start));
        if (!keep(count) || !work || !counters || !back || !up) return line(names[how], "resources failed");
        list->CopyBufferRegion(work, 0, up, 0, 2048);
        for (UINT i = 0; i < 3; i++) {
            list->CopyBufferRegion(counters, i * 4096, up, 2048 + i * 4, 4);
            D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
            v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
            v.Buffer = { i * 64, how == 1 && i == 1 ? 4u : i == 1 ? 32u : 64u, 4, how ? i * 4096 : 0, D3D12_BUFFER_UAV_FLAG_NONE };
            device->CreateUnorderedAccessView(how ? work : NULL, how ? counters : NULL, &v, u.at(3 + i));
        }
        D3D12_UNORDERED_ACCESS_VIEW_DESC raw = {};
        raw.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, raw.Format = DXGI_FORMAT_R32_TYPELESS;
        raw.Buffer = { 256, 64, 0, 0, D3D12_BUFFER_UAV_FLAG_RAW };
        device->CreateUnorderedAccessView(work, NULL, &raw, u.at(6));
        barrier(list, work, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        barrier(list, counters, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        list->SetComputeRootSignature(u.root);
        u.bind(list, false, 0);
        list->SetPipelineState(count);
        D3D12_RESOURCE_BARRIER all = {};
        all.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        for (UINT i = 0; i < 2; i++) list->Dispatch(1, 1, 1), list->ResourceBarrier(1, &all);
        if (!how) { // 视图没给计数器的，加几回看答几
            ID3D12PipelineState *empty = NULL;
            pso.CS = USUAL_CODE(usual_empty);
            if (FAILED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&empty)))) return line("usual_count_empty", "pipeline failed");
            list->SetPipelineState(keep(empty));
            for (UINT i = 0; i < 2; i++) list->Dispatch(1, 1, 1), list->ResourceBarrier(1, &all);
        }
        barrier(list, work, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(list, counters, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, work, 0, 2048);
        for (UINT i = 0; i < 3; i++) list->CopyBufferRegion(back, 2048 + i * 4, counters, i * 4096, 4);
        HRESULT closed = list->Close();
        DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        UINT *v = NULL;
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line(names[how], "map failed");
        UINT piled = 0, inside = 0, outside = 0;
        for (UINT i = 0; i < 64; i++) piled += v[i] != 0;
        for (UINT i = 0; i < 64; i++) (i < 4 ? inside : outside) += v[64 + i] >= 1000 && v[64 + i] < 1016;
        line(names[how], "took=%u piled=%u more=%u+%u counters=%x,%x,%x close=%08lx wait=%lu removed=%08lx", v[256], piled, inside, outside, v[512], v[513], v[514], closed, waited, device->GetDeviceRemovedReason());
        if (!how) line("usual_count_empty", "%u,%u,%u,%u", v[288], v[289], v[290], v[291]);
        back->Unmap(0, NULL);
    }
}
// 七十个类型缓冲，每个的起点都不按 16 字节对齐，再问一个缓冲有多大；声明了按下标挑的采样器、没设采样器堆、这一回也不去读
static void usual_crowds(ID3D12Device *device)
{
    for (UINT how = 0; how < 2; how++) {
        const char *name = how ? "usual_unset_array" : "usual_crowd";
        Submit gpu;
        ClearHeaps heaps;
        UseKept keep;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *paint = NULL;
        ID3D12GraphicsCommandList *list = NULL;
        const D3D12_SHADER_BYTECODE code = how ? USUAL_CODE(usual_unset) : USUAL_CODE(usual_crowd);
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = code;
        static UINT start[128];
        for (UINT i = 0; i < 128; i++) start[i] = i * i + 3;
        ID3D12Resource *fill = keep(upload_bytes(device, start, sizeof start)), *work = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *picture = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_FLOAT, 4, 4, 1, 1), D3D12_RESOURCE_STATE_COMMON));
        if (!fill || !work || !back || !picture || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 71) || FAILED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root))) ||
            !(pso.pRootSignature = keep(root)) || FAILED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint))) || !keep(paint) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(name, "setup failed");
            continue;
        }
        keep(list);
        for (UINT i = 0; i < 71 && !how; i++) {
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.Format = i < 70 ? DXGI_FORMAT_R32_UINT : DXGI_FORMAT_R32_TYPELESS, v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            v.Buffer = { i < 70 ? i + 1 : 0, i < 70 ? 5u : 64u, 0, i < 70 ? D3D12_BUFFER_SRV_FLAG_NONE : D3D12_BUFFER_SRV_FLAG_RAW };
            device->CreateShaderResourceView(fill, &v, D3D12_CPU_DESCRIPTOR_HANDLE{ heaps.shown->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * heaps.step });
        }
        if (how) device->CreateShaderResourceView(picture, NULL, heaps.shown->GetCPUDescriptorHandleForHeapStart());
        list->SetComputeRootSignature(root);
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
        if (how) { // 第 1 项（采样器的表）留着不设
            const UINT zero[4] = {};
            list->SetComputeRoot32BitConstants(2, 4, zero, 0);
            list->SetComputeRootUnorderedAccessView(3, work->GetGPUVirtualAddress());
        } else list->SetComputeRootUnorderedAccessView(1, work->GetGPUVirtualAddress());
        list->SetPipelineState(paint);
        list->Dispatch(1, 1, 1);
        barrier(list, work, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, work, 0, 64);
        HRESULT closed = list->Close();
        DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        UINT *v = NULL;
        if (SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            if (how) line(name, "%x close=%08lx wait=%lu removed=%08lx", v[0], closed, waited, device->GetDeviceRemovedReason());
            else line(name, "sum=%u bytes=%u second=%u close=%08lx wait=%lu", v[0], v[1], v[2], closed, waited);
            back->Unmap(0, NULL);
        }
    }
}
// 原子操作和前后的拷贝、画之间的先后（shaders/atomics_wait.hlsl，v5-88）。数的都是错了几格，该全是 0：
//   before 是后面有原子的拷贝（该抄到没加过的），after 是慢原子后面的拷贝，drawn 是慢原子后面的画读到的，pixels 是像素着色器里做的慢原子后面的拷贝
static void atomics_wait(ID3D12Device *device)
{
    const UINT SIDE = 1024, CELLS = SIDE * SIDE, BYTES = CELLS * 4;
    UseKept keep;
    Submit gpu;
    ClearHeaps heaps;
    const auto picture = [&](D3D12_RESOURCE_FLAGS flags, D3D12_RESOURCE_STATES state) {
        D3D12_HEAP_PROPERTIES where = {};
        where.Type = D3D12_HEAP_TYPE_DEFAULT;
        D3D12_RESOURCE_DESC desc = {};
        desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, desc.Width = desc.Height = SIDE, desc.DepthOrArraySize = desc.MipLevels = 1;
        desc.Format = DXGI_FORMAT_R32_UINT, desc.SampleDesc.Count = 1, desc.Flags = flags;
        ID3D12Resource *made = NULL;
        device->CreateCommittedResource(&where, D3D12_HEAP_FLAG_NONE, &desc, state, NULL, IID_PPV_ARGS(&made));
        return keep(made);
    };
    ID3D12Resource *data = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, BYTES, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)),
                   *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 6ull * BYTES, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)),
                   *row = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)),
                   *flat = picture(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST), *target = picture(D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *add = NULL, *look = NULL, *paint = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12DescriptorHeap *targets = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC one = {};
    one.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV, one.NumDescriptors = 1;
    UINT *fill = NULL;
    if (!data || !back || !row || !flat || !target || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 3) || FAILED(data->Map(0, NULL, (void **)&fill)) || !fill ||
        FAILED(device->CreateDescriptorHeap(&one, IID_PPV_ARGS(&targets))) || !keep(targets) ||
        FAILED(device->CreateRootSignature(0, atomics_wait_cs_dxil, sizeof atomics_wait_cs_dxil, IID_PPV_ARGS(&root))) || !keep(root) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !keep(list))
        return line("atomics_wait", "setup failed");
    for (UINT i = 0; i < CELLS; i++) fill[i] = 7;
    data->Unmap(0, NULL);
    D3D12_COMPUTE_PIPELINE_STATE_DESC cs = {};
    cs.pRootSignature = root, cs.CS = USUAL_CODE(atomics_wait_cs);
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, USUAL_CODE(atomics_wait_vs), USUAL_CODE(atomics_wait_look), DXGI_FORMAT_R32_UINT);
    if (FAILED(device->CreateComputePipelineState(&cs, IID_PPV_ARGS(&add))) || !keep(add) || FAILED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&look))) || !keep(look))
        return line("atomics_wait", "pipeline failed");
    pso.PS = USUAL_CODE(atomics_wait_add);
    if (FAILED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint))) || !keep(paint)) return line("atomics_wait", "pipeline failed");
    D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
    v.Format = DXGI_FORMAT_R32_UINT, v.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
    heaps.view(device, 0, flat, v);
    v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, v.Buffer.NumElements = CELLS;
    heaps.view(device, 1, row, v);
    D3D12_CPU_DESCRIPTOR_HANDLE third = heaps.shown->GetCPUDescriptorHandleForHeapStart();
    third.ptr += (SIZE_T)2 * heaps.step;
    device->CreateShaderResourceView(flat, NULL, third);
    const D3D12_CPU_DESCRIPTOR_HANDLE rtv = targets->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    const auto across = [&](ID3D12Resource *texture, ID3D12Resource *buffer, UINT64 at, bool out) { // out 是从贴图抄到缓冲
        D3D12_TEXTURE_COPY_LOCATION a = {}, b = {};
        a.pResource = texture, a.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        b.pResource = buffer, b.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, b.PlacedFootprint.Offset = at;
        b.PlacedFootprint.Footprint = { DXGI_FORMAT_R32_UINT, SIDE, SIDE, 1, SIDE * 4 };
        list->CopyTextureRegion(out ? &b : &a, 0, 0, 0, out ? &a : &b, NULL);
    };
    const D3D12_VIEWPORT port = { 0, 0, (float)SIDE, (float)SIDE, 0, 1 };
    const D3D12_RECT whole = { 0, 0, (LONG)SIDE, (LONG)SIDE };
    list->SetDescriptorHeaps(1, &heaps.shown);
    const auto draw = [&](ID3D12PipelineState *with) {
        list->SetGraphicsRootSignature(root);
        list->SetGraphicsRoot32BitConstant(0, 300, 0);
        list->SetGraphicsRootDescriptorTable(1, heaps.gpu(0));
        list->SetPipelineState(with);
        list->RSSetViewports(1, &port), list->RSSetScissorRects(1, &whole);
        list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list->DrawInstanced(3, 1, 0, 0);
    };
    const auto work = [&] {
        list->SetComputeRootSignature(root);
        list->SetComputeRoot32BitConstant(0, 300, 0);
        list->SetComputeRootDescriptorTable(1, heaps.gpu(0));
        list->SetPipelineState(add);
        list->Dispatch(SIDE / 8, SIDE / 8, 1);
    };
    const D3D12_RESOURCE_STATES TAKE_IN = D3D12_RESOURCE_STATE_COPY_DEST, GIVE_OUT = D3D12_RESOURCE_STATE_COPY_SOURCE, WRITTEN = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    across(flat, data, 0, false);
    list->CopyBufferRegion(row, 0, data, 0, BYTES);
    barrier(list, flat, TAKE_IN, GIVE_OUT), barrier(list, row, TAKE_IN, GIVE_OUT);
    across(flat, back, 0, true);
    list->CopyBufferRegion(back, BYTES, row, 0, BYTES);
    barrier(list, flat, GIVE_OUT, WRITTEN), barrier(list, row, GIVE_OUT, WRITTEN);
    work();
    barrier(list, flat, WRITTEN, GIVE_OUT), barrier(list, row, WRITTEN, GIVE_OUT);
    across(flat, back, 2ull * BYTES, true);
    list->CopyBufferRegion(back, 3ull * BYTES, row, 0, BYTES);
    barrier(list, flat, GIVE_OUT, WRITTEN), barrier(list, row, GIVE_OUT, WRITTEN);
    work();
    barrier(list, flat, WRITTEN, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    draw(look);
    barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, GIVE_OUT);
    across(target, back, 4ull * BYTES, true);
    barrier(list, target, GIVE_OUT, D3D12_RESOURCE_STATE_RENDER_TARGET), barrier(list, flat, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, WRITTEN);
    draw(paint);
    barrier(list, flat, WRITTEN, GIVE_OUT);
    across(flat, back, 5ull * BYTES, true);
    const HRESULT closed = list->Close();
    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    const UINT *got = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&got)) || !got) return line("atomics_wait", "map failed");
    UINT wrong[6] = {};
    const UINT right[6] = { 7, 7, 12, 12, 17, 22 };
    for (UINT k = 0; k < 6; k++)
        for (UINT i = 0; i < CELLS; i++) wrong[k] += got[(SIZE_T)k * CELLS + i] != right[k];
    back->Unmap(0, NULL);
    line("atomics_wait", "%08lx %lu texture before=%u after=%u drawn=%u pixels=%u buffer before=%u after=%u", closed, waited, wrong[0], wrong[2], wrong[4], wrong[5], wrong[1], wrong[3]);
}

// 整块从常量缓冲抄进局部数组、再按下标取（shaders/copied.hlsl，v5-90）：我们不建数组、直接去常量缓冲拿。答的是取到的数本身，每条线程一段。
//   copied_plain_：原样抄的；copied_changed_：抄完改过、两处来源、倒着抄、转了向、有条件地抄之类，看着像、其实不能省的
// 第一块常量缓冲第 k 个数是 1000 + k，第二块是 5000 + k；整数那几行（30～35）放的是整数
static void copied_arrays(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE code[2]; } ways[3] = {
        { "bound", { USUAL_CODE(copied_plain), USUAL_CODE(copied_changed) } },
        { "heap", { USUAL_CODE(copied_heap_plain), USUAL_CODE(copied_heap_changed) } },
        { "old", { { copied_old_plain_dxbc, sizeof copied_old_plain_dxbc }, { copied_old_changed_dxbc, sizeof copied_old_changed_dxbc } } },
    };
    UseKept keep;
    ClearHeaps heaps;
    ID3D12Resource *data = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 2048, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    char *fill = NULL;
    if (!data || !heaps.open(device, 2) || FAILED(data->Map(0, NULL, (void **)&fill)) || !fill) return line("copied", "setup failed");
    static const UINT pick[8] = { 3, 0, 5, 1, 4, 2, 5, 0 };
    for (UINT which = 0; which < 2; which++) {
        UINT *words = (UINT *)(fill + which * 1024);
        for (UINT k = 0; k < 224; k++) {
            const float value = (float)((which ? 5000 : 1000) + k);
            if (k >= 120 && k < 144) words[k] = (which ? 5000 : 1000) + k;
            else if (k >= 216) words[k] = pick[k - 216];
            else memcpy(&words[k], &value, 4);
        }
        D3D12_CONSTANT_BUFFER_VIEW_DESC v = { data->GetGPUVirtualAddress() + which * 1024, 1024 };
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += (SIZE_T)which * heaps.step;
        device->CreateConstantBufferView(&v, at);
    }
    data->Unmap(0, NULL);
    for (const auto &way : ways)
        for (UINT which = 0; which < 2; which++) {
            const char *const kind = which ? "changed" : "plain";
            char name[60];
            snprintf(name, sizeof name, "copied_%s_%s", kind, way.name);
            UseKept kept;
            Submit gpu;
            ID3D12RootSignature *root = NULL;
            ID3D12PipelineState *step = NULL;
            ID3D12GraphicsCommandList *list = NULL;
            ID3D12Resource *answer = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 2048, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                           *back = kept(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 2048, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
            const D3D12_SHADER_BYTECODE &code = way.code[which];
            D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
            if (!answer || !back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ||
                FAILED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root))) || !kept(root) ||
                FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !kept(list) ||
                (pso.pRootSignature = root, pso.CS = code, FAILED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&step)))) || !kept(step)) {
                line(name, "setup failed");
                continue;
            }
            list->SetDescriptorHeaps(1, &heaps.shown);
            list->SetComputeRootSignature(root);
            list->SetComputeRootUnorderedAccessView(0, answer->GetGPUVirtualAddress());
            list->SetComputeRootConstantBufferView(1, data->GetGPUVirtualAddress());
            list->SetComputeRootConstantBufferView(2, data->GetGPUVirtualAddress() + 1024);
            list->SetPipelineState(step);
            list->Dispatch(1, 1, 1);
            barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(back, 0, answer, 0, 2048);
            const HRESULT closed = list->Close();
            const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
            const UINT *got = NULL;
            if (FAILED(back->Map(0, NULL, (void **)&got)) || !got) {
                line(name, "map failed");
                continue;
            }
            const UINT per = which ? 40 : 24;
            for (UINT half = 0; half < 2; half++) { // 一行放四条线程的
                char text[1400] = "";
                for (UINT i = half * 4 * per; i < (half + 1) * 4 * per; i++) {
                    float real;
                    memcpy(&real, &got[i], 4);
                    const bool whole = got[i] < 0x10000; // 整数原样打
                    snprintf(text + strlen(text), sizeof text - strlen(text), "%s%d", i % per ? i % 4 ? "," : " " : i % (4 * per) ? " | " : "", whole ? (int)got[i] : (int)real);
                }
                snprintf(name, sizeof name, "copied_%s_%s_%u", kind, way.name, half);
                line(name, "%08lx %lu %s", closed, waited, text);
            }
            back->Unmap(0, NULL);
        }
}

// 类型缓冲的界（shaders/edge.hlsl，v5-88）：我们每种格式只建一个盖着整块缓冲的 Metal 视图，从哪起、几个由着色器自己加、自己拦。
//   typed_edge_<哪种>：读第 0、3、4、5、-5、-1、2 的 28 次方减 1、2 的 31 次方个。视图从第 5 个起、看 4 个，-5 加上起点刚好绕回缓冲开头。
//     words 是 R32_UINT，colors 是 R8G8B8A8_UNORM，pairs 是 R16G16_FLOAT（两个分量，另外两个补什么）；sizes 是问出来的四个长度
//   typed_edge_put_、typed_edge_add_：照同样的下标写、做原子加，看整块缓冲改了哪几格。界外的原子答什么没有定（info_）
//   typed_far_<哪种>：缓冲大过 2 的 27 次方个元素，视图跨在那条线上、在那条线后面
// 哪种：plain 是表里绑的，heap 是从描述符堆里按下标取的，old 是老字节码
static void typed_edges(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE code[3]; } ways[3] = {
        { "plain", { USUAL_CODE(edge_look), USUAL_CODE(edge_put), USUAL_CODE(edge_add) } },
        { "heap", { USUAL_CODE(edge_heap_look), USUAL_CODE(edge_heap_put), USUAL_CODE(edge_heap_add) } },
        { "old", { { edge_old_look_dxbc, sizeof edge_old_look_dxbc }, { edge_old_put_dxbc, sizeof edge_old_put_dxbc }, { edge_old_add_dxbc, sizeof edge_old_add_dxbc } } },
    };
    const UINT64 BEYOND = 1ull << 27;
    UseKept keep;
    ID3D12Resource *data = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)),
                   *big = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, BEYOND + 65536, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    UINT *fill = NULL;
    if (!data || FAILED(data->Map(0, NULL, (void **)&fill)) || !fill) return line("typed_edge", "setup failed");
    for (UINT i = 0; i < 64; i++) fill[i] = 0x1000 + i, fill[64 + i] = 0xc8966400 | (i + 1), fill[128 + i] = 0x40003c00, fill[192 + i] = 0;
    data->Unmap(0, NULL);
    for (const auto &way : ways) {
        char name[60], text[1200] = "";
        snprintf(name, sizeof name, "typed_edge_%s", way.name);
        UseKept kept;
        Submit gpu;
        ClearHeaps heaps;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *steps[3] = {};
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12Resource *answer = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 512, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                       *work = kept(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)),
                       *back = kept(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 2048, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        bool made = answer && work && back && big && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 15) &&
                    SUCCEEDED(device->CreateRootSignature(0, way.code[0].pShaderBytecode, way.code[0].BytecodeLength, IID_PPV_ARGS(&root))) && kept(root) &&
                    SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) && kept(list);
        for (UINT i = 0; i < 3 && made; i++) {
            D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
            pso.pRootSignature = root, pso.CS = way.code[i];
            made = SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&steps[i]))) && kept(steps[i]);
        }
        if (!made) {
            line(name, "setup failed");
            continue;
        }
        // 从堆里按下标取的那种总是取第 0～4 格，所以三套视图轮流写进同一处：各开一个堆
        ClearHeaps far_heaps[2];
        made = far_heaps[0].open(device, 5) && far_heaps[1].open(device, 5);
        if (!made) {
            line(name, "setup failed");
            continue;
        }
        ClearHeaps *all[3] = { &heaps, &far_heaps[0], &far_heaps[1] };
        for (UINT i = 0; i < 3; i++) {
            D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
            v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
            v.Format = DXGI_FORMAT_R32_TYPELESS, v.Buffer.NumElements = 128, v.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
            all[i]->view(device, 0, answer, v);
            v.Format = i ? DXGI_FORMAT_R8_UINT : DXGI_FORMAT_R32_UINT, v.Buffer.NumElements = 4, v.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_NONE;
            v.Buffer.FirstElement = i == 0 ? 5 : i == 1 ? BEYOND - 2 : BEYOND + 5;
            all[i]->view(device, 1, i ? big : work, v);
            const D3D12_SHADER_RESOURCE_VIEW_DESC seen[3] = { typed_srv(DXGI_FORMAT_R32_UINT, 5, 4), typed_srv(DXGI_FORMAT_R8G8B8A8_UNORM, 64 + 5, 4), typed_srv(DXGI_FORMAT_R16G16_FLOAT, 128 + 5, 4) };
            for (UINT k = 0; k < 3; k++) {
                D3D12_CPU_DESCRIPTOR_HANDLE at = all[i]->shown->GetCPUDescriptorHandleForHeapStart();
                at.ptr += (SIZE_T)(2 + k) * all[i]->step;
                device->CreateShaderResourceView(data, &seen[k], at);
            }
        }
        D3D12_RESOURCE_BARRIER between = {};
        between.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        const auto take = [&](ID3D12Resource *from, UINT64 at, UINT64 to, UINT64 size) {
            barrier(list, from, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(back, to, from, at, size);
            barrier(list, from, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        };
        const auto step = [&](UINT which, ClearHeaps &with) {
            list->SetDescriptorHeaps(1, &with.shown);
            list->SetComputeRootSignature(root);
            list->SetComputeRootDescriptorTable(0, with.gpu(0));
            list->SetPipelineState(steps[which]);
            list->Dispatch(1, 1, 1);
            list->ResourceBarrier(1, &between);
        };
        list->CopyBufferRegion(work, 0, data, 0, 256);
        barrier(list, work, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        step(0, heaps), take(answer, 0, 0, 512);
        step(1, heaps), take(work, 0, 512, 256);
        step(2, heaps), take(answer, 0, 768, 512), take(work, 0, 1280, 256);
        // 一头一尾先写成 0：大缓冲前一种用过
        list->CopyBufferRegion(back, 1536, data, 768, 64);
        barrier(list, big, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST);
        list->CopyBufferRegion(big, BEYOND - 8, data, 768, 32);
        barrier(list, big, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        step(1, far_heaps[0]), step(1, far_heaps[1]), take(big, BEYOND - 8, 1536, 32);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const UINT *v = NULL;
        if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) {
            line(name, "map failed");
            continue;
        }
        const auto add = [&](const char *format, auto... values) { snprintf(text + strlen(text), sizeof text - strlen(text), format, values...); };
        add("%08lx %lu words=", closed, waited);
        for (UINT i = 0; i < 8; i++) add("%s%x", i ? "," : "", v[i * 12]);
        add(" colors=");
        for (UINT i = 0; i < 8; i++) add("%s%u.%u.%u.%u", i ? "," : "", v[i * 12 + 1], v[i * 12 + 2], v[i * 12 + 3], v[i * 12 + 4]);
        add(" pairs=");
        for (UINT i = 0; i < 8; i++) add("%s%u.%u.%u.%u", i ? "," : "", v[i * 12 + 5], v[i * 12 + 6], v[i * 12 + 7], v[i * 12 + 8]);
        add(" sizes=%u,%u,%u,%u", v[9], v[21], v[33], v[45]);
        line(name, "%s", text);
        for (UINT k = 0; k < 2; k++) {
            snprintf(name, sizeof name, "typed_edge_%s_%s", k ? "add" : "put", way.name);
            text[0] = 0;
            for (UINT i = 0; i < 64; i++) // 没改过的不打
                if (v[(k ? 320 : 128) + i] != 0x1000 + i) add(" %u:%x", i, v[(k ? 320 : 128) + i]);
            line(name, "changed%s", text);
        }
        snprintf(name, sizeof name, "info_typed_edge_add_%s", way.name);
        text[0] = 0;
        for (UINT i = 0; i < 8; i++) add(" %x", v[192 + i * 12]);
        line(name, "old%s", text);
        snprintf(name, sizeof name, "typed_far_%s", way.name);
        text[0] = 0;
        for (UINT i = 0; i < 32; i++) add("%s%02x", i % 8 ? "" : " ", ((const BYTE *)&v[384])[i]);
        line(name, "%08lx%s", device->GetDeviceRemovedReason(), text);
        back->Unmap(0, NULL);
    }
}

// 自己写的自己马上读：类型缓冲、二维、数组、三维的可读写纹理，循环里的、只有一条路写了的、写完做原子的、隔着组内屏障的
static void usual_own(ID3D12Device *device)
{
    const D3D12_SHADER_BYTECODE code = USUAL_CODE(usual_own);
    Submit gpu;
    ClearHeaps heaps;
    UseKept keep;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *paint = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = code;
    static const struct { D3D12_UAV_DIMENSION shape; DXGI_FORMAT format; UINT16 depth; } kinds[6] = {
        { D3D12_UAV_DIMENSION_BUFFER, DXGI_FORMAT_R32_TYPELESS, 0 }, { D3D12_UAV_DIMENSION_BUFFER, DXGI_FORMAT_R32_UINT, 0 }, { D3D12_UAV_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 1 },
        { D3D12_UAV_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_FLOAT, 1 }, { D3D12_UAV_DIMENSION_TEXTURE2DARRAY, DXGI_FORMAT_R32_FLOAT, 2 }, { D3D12_UAV_DIMENSION_TEXTURE3D, DXGI_FORMAT_R32_UINT, 2 } };
    ID3D12Resource *work[6] = {}, *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    bool made = back && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 6) && SUCCEEDED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root))) &&
                (pso.pRootSignature = keep(root)) && SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint))) && keep(paint) &&
                SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) && keep(list);
    for (UINT i = 0; i < 6 && made; i++) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = kinds[i].format, v.ViewDimension = kinds[i].shape;
        if (i < 2) v.Buffer.NumElements = i ? 16 : 128, v.Buffer.Flags = i ? D3D12_BUFFER_UAV_FLAG_NONE : D3D12_BUFFER_UAV_FLAG_RAW;
        else if (i == 4) v.Texture2DArray.ArraySize = 2;
        else if (i == 5) v.Texture3D.WSize = 2;
        work[i] = keep(i < 2 ? make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 512, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
                             : make_resource(device, texture_desc(i == 5 ? D3D12_RESOURCE_DIMENSION_TEXTURE3D : D3D12_RESOURCE_DIMENSION_TEXTURE2D, kinds[i].format, 8, 4, kinds[i].depth, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        if (!(made = work[i])) break;
        heaps.view(device, i, work[i], v);
    }
    if (!made) return line("usual_own", "setup failed");
    list->SetComputeRootSignature(root);
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
    const FLOAT none[4] = {};
    const UINT zero[4] = {};
    for (UINT i = 0; i < 6; i++) {
        if (i == 3 || i == 4) list->ClearUnorderedAccessViewFloat(heaps.gpu(i), heaps.cpu(i), work[i], none, 0, NULL);
        else list->ClearUnorderedAccessViewUint(heaps.gpu(i), heaps.cpu(i), work[i], zero, 0, NULL);
    }
    D3D12_RESOURCE_BARRIER apart = {};
    apart.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    list->ResourceBarrier(1, &apart);
    list->SetPipelineState(paint);
    list->Dispatch(1, 1, 1);
    barrier(list, work[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(back, 0, work[0], 0, 512);
    const HRESULT closed = list->Close();
    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    UINT *v = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line("usual_own", "map failed");
    static const char *const what[9] = { "picture", "typed_loop", "colors_loop", "one_path", "then_atomic", "volume", "until", "barrier", "after_barrier" };
    for (UINT k = 0; k < 9; k++) {
        char name[40], said[200] = "";
        snprintf(name, sizeof name, "usual_own_%s", what[k]);
        for (UINT i = 0; i < 8; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", i ? "," : "", v[i * 9 + k]);
        line(name, "%s", said);
    }
    if (closed || waited) line("usual_own", "close=%08lx wait=%lu", closed, waited);
    back->Unmap(0, NULL);
}

// 控制流（v5-77 审查挑出来的）：有人提前走了以后再合计、64 位的旧数盖掉以后才用、按 16 位的数分支。四条线程一个波
static void last_flow(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE code; UINT more; } cases[] = { // 最后一个是几个线程组
        { "last_join", USUAL_CODE(usual_join), 1 }, { "last_join_or", USUAL_CODE(usual_join_or), 1 }, { "last_join_loop", USUAL_CODE(usual_join_loop), 1 },
        { "last_wide", USUAL_CODE(usual_wide), 1 }, { "last_wide_waves", USUAL_CODE(usual_wide_waves), 3 }, { "last_switch_short", USUAL_CODE(usual_switch_short), 1 },
        // 按 64 位的数分支没法问：真 Windows 的软件渲染器一跑，设备就没了
    };
    static const UINT asked[48] = { 0, 1, 2, 3, 77, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0x7ff0, 5, 9, 0xfffffff0, 1, 0xfffffff5, 0x80000000, 3, 0x80000000, 0xffffffff, 1,
                                    0, 1, 1, 0, 3, 1, 0, 0, 0, 0, 3, 1, 0, 1, 0, 0 };
    UINT first[96];
    for (UINT i = 0; i < 96; i++) first[i] = 0xa0000000 + i;
    for (const auto &c : cases) {
        Submit gpu;
        UseKept keep;
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *paint = NULL;
        ID3D12Resource *from = keep(upload_bytes(device, first, sizeof first)), *questions = keep(upload_bytes(device, asked, sizeof asked));
        ID3D12Resource *out = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, sizeof first, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, sizeof first, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        HRESULT hr = device->CreateRootSignature(0, c.code.pShaderBytecode, c.code.BytecodeLength, IID_PPV_ARGS(&root));
        pso.pRootSignature = keep(root), pso.CS = c.code;
        if (SUCCEEDED(hr)) hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint));
        if (FAILED(hr) || !keep(paint) || !from || !questions || !out || !back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
            line(c.name, "pipeline=%08lx", hr);
            continue;
        }
        keep(list);
        list->CopyBufferRegion(out, 0, from, 0, sizeof first);
        barrier(list, out, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        list->SetComputeRootSignature(root);
        list->SetComputeRootUnorderedAccessView(0, out->GetGPUVirtualAddress()), list->SetComputeRootShaderResourceView(1, questions->GetGPUVirtualAddress());
        list->SetPipelineState(paint);
        list->Dispatch(c.more, 1, 1);
        barrier(list, out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, out, 0, sizeof first);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const UINT *v = NULL;
        char said[1000] = "";
        if (!waited && SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) {
            for (UINT i = 0; i < c.more * 32; i++) { // 没写过的是 -
                if (i) strcat(said, i % 8 ? "," : " | ");
                if (v[i] == first[i]) strcat(said, "-");
                else snprintf(said + strlen(said), sizeof said - strlen(said), v[i] >= 0x80000000u ? "%x" : "%u", v[i]);
            }
            back->Unmap(0, NULL);
        } else snprintf(said, sizeof said, "close=%08lx wait=%lu", closed, waited);
        line(c.name, "%s", said);
    }
}

// 没有分支的着色器里自己写、自己马上读；从描述符堆里直接取的也一样
static void straight_own(ID3D12Device *device)
{
    Submit gpu;
    ClearHeaps heaps;
    UseKept keep;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Resource *work[9] = {}, *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (!back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 9) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !keep(list))
        return line("straight", "setup failed");
    for (UINT i = 0; i < 9; i++) { // 0 原始缓冲、1 类型缓冲、2 贴图、3 四个分量的、4 几层的、5 立体的、6 只读的缓冲、7 和 8 一排两张
        UINT quiet[8];
        for (UINT k = 0; k < 8; k++) quiet[k] = 9 - k;
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = i == 0 ? DXGI_FORMAT_R32_TYPELESS : i == 3 ? DXGI_FORMAT_R32G32B32A32_FLOAT : i == 4 ? DXGI_FORMAT_R32_FLOAT : DXGI_FORMAT_R32_UINT;
        v.ViewDimension = i < 2 ? D3D12_UAV_DIMENSION_BUFFER : i == 4 ? D3D12_UAV_DIMENSION_TEXTURE2DARRAY : i == 5 ? D3D12_UAV_DIMENSION_TEXTURE3D : D3D12_UAV_DIMENSION_TEXTURE2D;
        if (i < 2) v.Buffer.NumElements = i ? 16 : 128, v.Buffer.Flags = i ? D3D12_BUFFER_UAV_FLAG_NONE : D3D12_BUFFER_UAV_FLAG_RAW;
        else if (i == 4) v.Texture2DArray.ArraySize = 2;
        else if (i == 5) v.Texture3D.WSize = 2;
        work[i] = keep(i == 6 ? upload_bytes(device, quiet, sizeof quiet)
                       : i < 2 ? make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 512, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
                               : make_resource(device, texture_desc(i == 5 ? D3D12_RESOURCE_DIMENSION_TEXTURE3D : D3D12_RESOURCE_DIMENSION_TEXTURE2D, v.Format, 8, 4, i == 4 || i == 5 ? 2 : 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                                               D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        if (!work[i]) return line("straight", "no resource %u", i);
        if (i != 6) {
            heaps.view(device, i, work[i], v);
            continue;
        }
        D3D12_SHADER_RESOURCE_VIEW_DESC read = {};
        read.Format = DXGI_FORMAT_R32_UINT, read.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, read.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, read.Buffer.NumElements = 8;
        D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
        at.ptr += i * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        device->CreateShaderResourceView(work[i], &read, at);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    const UINT zero[4] = {};
    const FLOAT none[4] = {};
    for (UINT i = 0; i < 9; i++) {
        if (i == 3 || i == 4) list->ClearUnorderedAccessViewFloat(heaps.gpu(i), heaps.cpu(i), work[i], none, 0, NULL);
        else if (i != 6) list->ClearUnorderedAccessViewUint(heaps.gpu(i), heaps.cpu(i), work[i], zero, 0, NULL);
    }
    D3D12_RESOURCE_BARRIER apart = {};
    apart.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    list->ResourceBarrier(1, &apart);
    const D3D12_SHADER_BYTECODE codes[2] = { USUAL_CODE(usual_own_straight), USUAL_CODE(usual_own_heap) };
    for (UINT i = 0; i < 2; i++) {
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *paint = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = codes[i];
        HRESULT hr = device->CreateRootSignature(0, codes[i].pShaderBytecode, codes[i].BytecodeLength, IID_PPV_ARGS(&root));
        if (SUCCEEDED(hr)) pso.pRootSignature = keep(root), hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint));
        if (FAILED(hr)) {
            line(i ? "straight_heap" : "straight", "pipeline=%08lx", hr);
            continue;
        }
        list->SetComputeRootSignature(root);
        if (!i) list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
        list->SetPipelineState(keep(paint));
        list->Dispatch(1, 1, 1);
        list->ResourceBarrier(1, &apart);
    }
    barrier(list, work[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(back, 0, work[0], 0, 512);
    const HRESULT closed = list->Close();
    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    UINT *v = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line("straight", "map failed");
    static const char *const what[9] = { "picture", "typed", "then_atomic", "volume", "pair_other", "pair", "heap_read_only", "heap_after", "heap_other" };
    for (UINT k = 0; k < 9; k++) {
        char name[40], said[200] = "";
        snprintf(name, sizeof name, "straight_%s", what[k]);
        for (UINT i = 0; i < 8; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u", i ? "," : "", v[i * 9 + k]);
        line(name, "%s", said);
    }
    if (closed || waited) line("straight", "close=%08lx wait=%lu", closed, waited);
    back->Unmap(0, NULL);
}

// 一条线程自己在一格上的先后，放大了数（usual.hlsl 的 cs_own_turns）：一万六千条线程（少了占不满显卡，错的写法也不露）、每样八回、清了再来一百多遍。答的是每一样错了几回：
// 贴图五样（原子读、写原子读、写读写、原子写、读原子）、类型缓冲同样五样、没有原子的贴图和类型缓冲（写读写，小组才露）、
// 按下标挑的一排里的（原子读、抢着换）、分支合拢以后写、一个循环读另一个循环清、一排里两张轮着写再轮着读、写的数走一边才靠读到的、描述符堆里取的（原子读、抢着换、64 位的）、
// 隔着组屏障等别人的原子（屏障写成一句、写成两句）、循环里做了四次出来才写。
// 写的数看着靠读到的、其实消得掉的七样（_cancel），六十四位的读撕没撕开（_tear）；
// _wide 是 64 位的十样：大读、大别处读、小读、读大、取大没起作用接着写、中间再读一次、高半截相等不写、一排里的、按下标挑的、取大接取小；_raw64 是缓冲上的四样；
// _far 是写明全局一致的，最后写完的那组读别的组写的（贴图、缓冲；隔设备栅栏、只等自己那组、从描述符堆里取、没有屏障只靠原子计数），和在循环里一遍遍读、等它变（_wait）
static void own_turns(ID3D12Device *device)
{
    enum { KINDS = 15, REAL = 13 }; // REAL 以后的是前面某一样的第二个视图：13 是 12 的、14 是 4 的。 0 数错的、1 类型缓冲、2 贴图、3 当 64 位看的贴图、4 和 5 没有原子的贴图和类型缓冲、6 和 7 一排两张、8 和 9 也是（没有原子）、10 和 11 一排两张当 64 位看的、12 原始缓冲
    const struct { D3D12_SHADER_BYTECODE code; UINT wide, high; bool heap; } parts[] = {
        { USUAL_CODE(usual_own_turns), 256, 1, false }, { USUAL_CODE(usual_own_turns64), 256, 1, false }, { USUAL_CODE(usual_own_turns_quiet), 2048, 1, false },
        { USUAL_CODE(usual_own_turns_rows), 2048, 1, false }, { USUAL_CODE(usual_own_turns_heap), 2048, 1, true }, { USUAL_CODE(usual_own_turns_group), 2048, 1, false },
        { USUAL_CODE(usual_own_turns_apart), 2048, 1, false }, { USUAL_CODE(usual_own_turns_last), 512, 1, false }, { USUAL_CODE(usual_own_turns_look), 256, 1, false },
        { USUAL_CODE(usual_own_turns_seen), 256, 1, false }, { USUAL_CODE(usual_far_alone), 8, 32, false }, { USUAL_CODE(usual_far_fence), 8, 32, false },
        { USUAL_CODE(usual_far_group), 8, 32, false }, { USUAL_CODE(usual_far_heap), 8, 32, true }, { USUAL_CODE(usual_own_turns_raw64), 256, 1, false }, { USUAL_CODE(usual_own_turns_add64), 256, 1, false },
        { USUAL_CODE(usual_own_turns_cancel), 256, 1, false }, { USUAL_CODE(usual_far_wait), 256, 1, false }, { USUAL_CODE(usual_far_queue), 64, 1, false }, { USUAL_CODE(usual_tear_start), 8, 1, false },
        { USUAL_CODE(usual_tear), 8, 1, false }, { USUAL_CODE(usual_tear_count), 8, 1, false },
    };
    Submit gpu;
    ClearHeaps heaps;
    UseKept keep;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Resource *work[KINDS] = {}, *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (!back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, KINDS) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !keep(list))
        return line("last_own_turns", "setup failed");
    for (UINT i = 0; i < KINDS; i++) {
        const bool raw = i == 0 || i == 12 || i == 13, buffer = raw || i == 1 || i == 5;
        const UINT bytes = i == 0 ? 256 : raw ? 131072 : 65536;
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = raw ? DXGI_FORMAT_R32_TYPELESS : i == 3 || i == 10 || i == 11 ? DXGI_FORMAT_R32G32_UINT : DXGI_FORMAT_R32_UINT;
        v.ViewDimension = buffer ? D3D12_UAV_DIMENSION_BUFFER : D3D12_UAV_DIMENSION_TEXTURE2D;
        if (buffer) v.Buffer.NumElements = bytes / 4, v.Buffer.Flags = raw ? D3D12_BUFFER_UAV_FLAG_RAW : D3D12_BUFFER_UAV_FLAG_NONE;
        if (i >= REAL) work[i] = work[i == 13 ? 12 : 4];
        else work[i] = keep(buffer ? make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
                             : make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, v.Format, 64, 256, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        if (!work[i]) return line("last_own_turns", "no resource %u", i);
        heaps.view(device, i, work[i], v);
    }
    ID3D12RootSignature *root = NULL, *open = NULL; // open：直接从描述符堆里取的
    ID3D12PipelineState *paint[ARRAYSIZE(parts)] = {};
    HRESULT made = device->CreateRootSignature(0, parts[0].code.pShaderBytecode, parts[0].code.BytecodeLength, IID_PPV_ARGS(&root));
    if (SUCCEEDED(made)) made = device->CreateRootSignature(0, parts[4].code.pShaderBytecode, parts[4].code.BytecodeLength, IID_PPV_ARGS(&open));
    keep(root), keep(open);
    for (UINT i = 0; i < ARRAYSIZE(parts) && root && open; i++) {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = parts[i].heap ? open : root;
        pso.CS = parts[i].code;
        const HRESULT hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint[i]));
        if (FAILED(hr)) made = hr;
        keep(paint[i]);
    }
    list->SetDescriptorHeaps(1, &heaps.shown);
    const UINT zero[4] = {};
    D3D12_RESOURCE_BARRIER apart = {};
    apart.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    for (UINT turn = 0; turn < 128; turn++) {
        for (UINT i = turn ? 1 : 0; i < REAL; i++) list->ClearUnorderedAccessViewUint(heaps.gpu(i), heaps.cpu(i), work[i], zero, 0, NULL);
        list->ResourceBarrier(1, &apart);
        for (UINT i = 0; i < ARRAYSIZE(parts); i++) {
            if (!paint[i] || (i >= 19 && turn % 8)) continue; // 抢着取大那一样一回要转一万六千圈，少做几回
            if (i >= 3) list->ResourceBarrier(1, &apart);
            list->SetComputeRootSignature(parts[i].heap ? open : root);
            if (!parts[i].heap) list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
            list->SetPipelineState(paint[i]), list->Dispatch(parts[i].wide, parts[i].high, 1);
        }
        list->ResourceBarrier(1, &apart);
    }
    barrier(list, work[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(back, 0, work[0], 0, 256);
    const HRESULT closed = list->Close();
    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    UINT *v = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line("last_own_turns", "map failed");
    line("last_own_turns", "made=%08lx close=%08lx wait=%lu picture=%u,%u,%u,%u,%u typed=%u,%u,%u,%u,%u quiet=%u,%u rows=%u,%u,%u,%u,%u,%u heap=%u,%u,%u group=%u,%u last=%u", made, closed, waited, v[0], v[1], v[2], v[3], v[4],
         v[5], v[6], v[7], v[8], v[9], v[14], v[15], v[16], v[17], v[18], v[19], v[23], v[31], v[20], v[21], v[30], v[24], v[32], v[25]);
    if (paint[1] && paint[8] && paint[9]) line("last_own_turns_wide", "%u,%u,%u,%u,%u,%u,%u,%u,%u,%u", v[10], v[11], v[12], v[13], v[22], v[26], v[27], v[28], v[29], v[37]);
    else line("last_own_turns_wide", "no pipeline");
    if (paint[14] && paint[15]) line("last_own_turns_raw64", "%u,%u,%u,%u", v[33], v[34], v[35], v[36]);
    else line("last_own_turns_raw64", "no pipeline");
    line("last_own_turns_far", "%u,%u %u,%u %u,%u %u,%u groups=%u,%u,%u pairs=%u", v[41], v[42], v[43], v[44], v[45], v[46], v[47], v[48], v[38], v[39], v[40], v[49]);
    line("last_own_turns_cancel", "%u,%u,%u,%u,%u,%u,%u", v[50], v[51], v[52], v[53], v[54], v[55], v[56]);
    line("last_own_turns_wait", "%u,%u queue=%u", v[57], v[58], v[60]);
    if (paint[19] && paint[20] && paint[21]) line("last_own_turns_tear", "%u", v[59]);
    else line("last_own_turns_tear", "no pipeline");
    back->Unmap(0, NULL);
}

// 64 位的取大、取小：描述符堆里直接取的（usual.hlsl 的 cs_wide_heap，设备说行才问），和缓冲上不要原值的几样（cs_wide_buffers，根描述符）。一格 16 个十六进制字
static void wide_atomics(ID3D12Device *device)
{
    static const char *const names[] = { "last_wide_heap", "last_wide_heap_flat", "last_wide_heap_layers", "last_wide_heap_typed", "last_wide_heap_even", "last_wide_heap_odd", "last_wide_heap_items" };
    D3D12_FEATURE_DATA_D3D12_OPTIONS11 options = {};
    ask(device, D3D12_FEATURE_D3D12_OPTIONS11, options);
    for (UINT way = 0; way < 4; way++) { // 缓冲上的、描述符堆里的、缓冲上两种混在一格的、两种做在不同格子上的（也从堆里取）
        const bool heap = way == 1 || way == 3;
        if (heap && !options.AtomicInt64OnDescriptorHeapResourceSupported) {
            if (way == 3) line("last_wide_fields", "no"), line("last_wide_fields_items", "no");
            else for (const char *name : names) line(name, "no");
            continue;
        }
        const char *what = way == 3 ? "last_wide_fields" : heap ? names[0] : way ? "last_wide_mixed" : "last_wide_buffers";
        Submit gpu;
        ClearHeaps heaps;
        UseKept keep;
        ID3D12GraphicsCommandList *list = NULL;
        const D3D12_SHADER_BYTECODE code = way == 3 ? USUAL_CODE(usual_wide_fields) : heap ? USUAL_CODE(usual_wide_heap) : way ? USUAL_CODE(usual_wide_mixed) : USUAL_CODE(usual_wide_buffers);
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *paint = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        HRESULT made = device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root));
        pso.pRootSignature = keep(root), pso.CS = code;
        if (SUCCEEDED(made)) made = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint));
        if (!keep(paint)) {
            line(what, "pipeline=%08lx", made);
            continue;
        }
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 7) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, paint, IID_PPV_ARGS(&list))) || !keep(list))
            return line(what, "setup failed");
        // 描述符堆：0 原始缓冲、1 二维、2 两层的、3 类型缓冲、4 和 5 各挑各的两张、6 结构缓冲。缓冲那一题：0 原始、6 结构
        ID3D12Resource *work[7] = {}, *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        Staged shown[7];
        for (UINT i = 0; i < 7; i++) {
            const bool buffer = i == 0 || i == 3 || i == 6;
            if (!heap && !buffer) continue;
            D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
            v.Format = i == 0 ? DXGI_FORMAT_R32_TYPELESS : i == 6 ? DXGI_FORMAT_UNKNOWN : DXGI_FORMAT_R32G32_UINT;
            v.ViewDimension = buffer ? D3D12_UAV_DIMENSION_BUFFER : i == 2 ? D3D12_UAV_DIMENSION_TEXTURE2DARRAY : D3D12_UAV_DIMENSION_TEXTURE2D;
            if (buffer) v.Buffer.NumElements = i ? 8 : 64, v.Buffer.Flags = i ? D3D12_BUFFER_UAV_FLAG_NONE : D3D12_BUFFER_UAV_FLAG_RAW, v.Buffer.StructureByteStride = i == 6 ? 8 : 0;
            else if (i == 2) v.Texture2DArray.ArraySize = 2;
            work[i] = keep(buffer ? make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
                                 : make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32_UINT, 4, i == 1 ? 2 : 1, i == 2 ? 2 : 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                                                 D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            if (!work[i] || !back) return line(what, "no resource %u", i);
            heaps.view(device, i, work[i], v);
        }
        list->SetDescriptorHeaps(1, &heaps.shown);
        const UINT ones[4] = { ~0u, ~0u, ~0u, ~0u };
        if (!heap) list->ClearUnorderedAccessViewUint(heaps.gpu(0), heaps.cpu(0), work[0], ones, 0, NULL), list->ClearUnorderedAccessViewUint(heaps.gpu(3), heaps.cpu(3), work[3], ones, 0, NULL);
        D3D12_RESOURCE_BARRIER apart = {};
        apart.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        list->ResourceBarrier(1, &apart);
        list->SetComputeRootSignature(root);
        if (!heap) list->SetComputeRootUnorderedAccessView(0, work[0]->GetGPUVirtualAddress()), list->SetComputeRootUnorderedAccessView(1, work[3]->GetGPUVirtualAddress()); // 全 1 起的两块
        list->Dispatch(1, 1, 1);
        for (UINT i = 0; i < 7; i++) {
            if (!work[i]) continue;
            barrier(list, work[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            if (i == 0 || i == 3 || i == 6) list->CopyBufferRegion(back, i * 128, work[i], 0, 128);
            else stage_readback(device, list, work[i], 0, i == 2 ? 2 : 1, shown[i]);
        }
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const BYTE *said = NULL;
        if (FAILED(back->Map(0, NULL, (void **)&said)) || !said) return line(what, "map failed");
        const auto spell = [](char *to, const BYTE *from, UINT count) { // 高半截在前
            for (UINT k = 0; k < count; k++) to += sprintf(to, "%s%08x%08x", k ? "," : "", ((const UINT *)from)[k * 2 + 1], ((const UINT *)from)[k * 2]);
        };
        char text[400] = "";
        if (!heap) {
            spell(text, said, way ? 1 : 7);
            line(what, "close=%08lx wait=%lu %s", closed, waited, text);
            spell(text, said + 3 * 128, 6);
            if (!way) line("last_wide_buffers_items", "%s", text);
        } else if (way == 3) {
            spell(text, said, 8);
            line(what, "%s", text);
            spell(text, said + 6 * 128, 8);
            line("last_wide_fields_items", "%s", text);
        } else
            for (UINT i = 0; i < 7; i++) {
                if (i == 0 || i == 3 || i == 6) spell(text, said + i * 128, i ? 8 : 12);
                else if (!shown[i].buffer || FAILED(shown[i].buffer->Map(0, NULL, (void **)&shown[i].mapped)) || !shown[i].mapped) snprintf(text, sizeof text, "map failed");
                else {
                    spell(text, shown[i].at(0, 0, 0), 4);
                    if (i == 1 || i == 2) strcat(text, "/"), spell(text + strlen(text), i == 1 ? shown[i].at(0, 0, 1) : shown[i].at(1, 0, 0), 4);
                    shown[i].buffer->Unmap(0, NULL);
                }
                line(names[i], "%s", text);
            }
        back->Unmap(0, NULL);
    }
}

// 一个附件都没有的一趟里连着画：换采样点数不同的管线、换更大的视口、绑的是空视图、SampleDesc 写 4 可是没有目标。
// 答的是像素着色器数了几回、盖住的点或在一起、一共几个点，和遮挡查询数了几个
static void bare_targets(ID3D12Device *device)
{
    struct Draw {
        UINT samples, forced, wide;
    };
    static const struct Case {
        const char *name;
        Draw draws[2];
        bool null_view;
    } cases[] = {
        { "bare_four", { { 4, 0, 8 }, {} }, false },
        { "bare_switch", { { 1, 4, 8 }, { 1, 0, 8 } }, false },
        { "bare_switch_back", { { 1, 0, 8 }, { 1, 4, 8 } }, false },
        { "bare_grow", { { 1, 0, 4 }, { 1, 0, 8 } }, false },
        { "bare_shrink", { { 1, 0, 8 }, { 1, 0, 4 } }, false },
        { "bare_null", { { 1, 0, 8 }, {} }, true },
    };
    for (const Case &c : cases) {
        Many m;
        UseKept keep;
        if (!m.open(device)) return line("bare_setup", "failed");
        ID3D12Resource *count = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        ID3D12Resource *seen = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12QueryHeap *queries = NULL;
        const D3D12_QUERY_HEAP_DESC heap = { D3D12_QUERY_HEAP_TYPE_OCCLUSION, 1, 0 };
        device->CreateQueryHeap(&heap, IID_PPV_ARGS(&queries));
        if (!count || !seen || !keep(queries)) return line("bare_setup", "no resources");
        if (c.null_view) {
            D3D12_RENDER_TARGET_VIEW_DESC none = {};
            none.Format = DXGI_FORMAT_R8G8B8A8_UNORM, none.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
            device->CreateRenderTargetView(NULL, &none, m.colors.at[0]);
        }
        m.canvas(c.null_view ? &m.colors.at[0] : NULL, NULL);
        m.list->SetGraphicsRootUnorderedAccessView(2, count->GetGPUVirtualAddress());
        m.list->BeginQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        HRESULT hr = S_OK;
        for (const Draw &d : c.draws) {
            if (!d.samples) continue;
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, MANY_CODE(mask_vs), MANY_CODE(mask_cover), c.null_view ? DXGI_FORMAT_R8G8B8A8_UNORM : DXGI_FORMAT_UNKNOWN);
            pso.NumRenderTargets = c.null_view, pso.SampleDesc.Count = d.samples, pso.RasterizerState.ForcedSampleCount = d.forced;
            ID3D12PipelineState *paint = NULL;
            hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
            if (FAILED(hr)) break;
            const D3D12_VIEWPORT viewport = { 0, 0, (float)d.wide, (float)d.wide, 0, 1 };
            const D3D12_RECT scissor = { 0, 0, (LONG)d.wide, (LONG)d.wide };
            m.list->RSSetViewports(1, &viewport), m.list->RSSetScissorRects(1, &scissor);
            m.list->SetPipelineState(keep(paint));
            m.list->DrawInstanced(3, 1, 0, 0);
        }
        m.list->EndQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        m.list->ResolveQueryData(queries, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, seen, 0);
        barrier(m.list, count, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        m.list->CopyBufferRegion(m.back, 16 * 64, count, 0, 256);
        m.run();
        const UINT64 *number = NULL;
        if (FAILED(hr) || FAILED(seen->Map(0, NULL, (void **)&number)) || !number) {
            line(c.name, "pipeline=%08lx", hr);
            continue;
        }
        char said[200] = "";
        snprintf(said, sizeof said, "count=%d/%d/%d seen=%u", m.values[16][0], m.values[16][1], m.values[16][2], (UINT)*number);
        seen->Unmap(0, NULL);
        m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
}
// 像素着色器出的类型和画布的格式对不上（shaders/cross.hlsl）：建不建得成、画出来是什么。最后一样是写掩码全关、这个画布其实不写的
static void cross_targets(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE code; UINT8 mask; } shaders[] = {
        { "float", { ps_cross_float_dxil, sizeof ps_cross_float_dxil }, 15 }, { "uint", { ps_cross_uint_dxil, sizeof ps_cross_uint_dxil }, 15 },
        { "int", { ps_cross_int_dxil, sizeof ps_cross_int_dxil }, 15 }, { "shut", { ps_cross_float_dxil, sizeof ps_cross_float_dxil }, 0 },
    };
    static const struct { DXGI_FORMAT format; UINT bytes; } targets[] = {
        { DXGI_FORMAT_R32_UINT, 4 }, { DXGI_FORMAT_R32G32B32A32_UINT, 16 }, { DXGI_FORMAT_R8G8B8A8_UINT, 4 }, { DXGI_FORMAT_R32G32B32A32_SINT, 16 },
        { DXGI_FORMAT_R32G32B32A32_FLOAT, 16 }, { DXGI_FORMAT_R8G8B8A8_UNORM, 4 }, { DXGI_FORMAT_R16G16B16A16_FLOAT, 8 },
    };
    const D3D12_SHADER_BYTECODE whole = { vs_cross_dxil, sizeof vs_cross_dxil };
    for (const auto &shader : shaders)
        for (const auto &target : targets) {
            char name[40];
            snprintf(name, sizeof name, "cross_%s_%u", shader.name, (UINT)target.format);
            Submit gpu;
            UseKept keep;
            UseViews colors;
            Staged back;
            ID3D12GraphicsCommandList *list = NULL;
            ID3D12RootSignature *root = NULL;
            ID3D12PipelineState *paint = NULL;
            ID3D12Resource *canvas = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, target.format, 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
            if (!canvas || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) ||
                FAILED(device->CreateRootSignature(0, whole.pShaderBytecode, whole.BytecodeLength, IID_PPV_ARGS(&root))) || !keep(root)) {
                line(name, "setup failed");
                continue;
            }
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, whole, shader.code, target.format);
            pso.BlendState.RenderTarget[0].RenderTargetWriteMask = shader.mask;
            const HRESULT made = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
            line(name, "hr=%08lx", made);
            if (FAILED(made) || !keep(paint) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !keep(list)) continue;
            device->CreateRenderTargetView(canvas, NULL, colors.at[0]);
            const float black[4] = {};
            list->ClearRenderTargetView(colors.at[0], black, 0, NULL);
            list->SetGraphicsRootSignature(root), list->SetPipelineState(paint);
            use_canvas(list, colors.at, 1, 8);
            list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list->DrawInstanced(3, 1, 0, 0);
            barrier(list, canvas, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
            const bool staged = stage_readback(device, list, canvas, 0, 1, back);
            const HRESULT closed = list->Close();
            const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
            if (!staged || waited || FAILED(back.buffer->Map(0, NULL, (void **)&back.mapped)) || !back.mapped) {
                line(name, "close=%08lx wait=%lu", closed, waited);
                continue;
            }
            char said[80] = "";
            for (UINT k = 0; k < target.bytes; k += 4) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%08x", k ? "," : "", ((const UINT *)back.at(0, 0, 0))[4 * target.bytes / 4 + k / 4]);
            // -1 的位当半精度看是 NaN：NaN 剩哪些位各家不同，不比
            const bool odd = pso.PS.pShaderBytecode == ps_cross_int_dxil && target.format == DXGI_FORMAT_R16G16B16A16_FLOAT;
            snprintf(name, sizeof name, "%s_%s_%u", odd ? "info_cross" : "cross_pixel", shader.name, (UINT)target.format);
            line(name, "%s", said);
        }
}
// 刚建好、谁也没写过的贴图里头是什么（v5-83）。文档「D3D12_HEAP_FLAGS」：没说 CREATE_NOT_ZEROED 的，建出来是清过零的。
// 每一行：每个子资源有几个字节不是 0
//   _new     单独建了就读
//   _again   一样的先建三回、写满、放掉，再建了读
//   _placed  放在新的堆里，不能当画布的才许不初始化就读；_next 是同一个堆里别人没占过的下一段
//   _part    只拷进去左上角 16 乘 16，读整个
static std::string fresh_count(Staged &back, UINT layers)
{
    std::string said;
    if (FAILED(back.buffer->Map(0, NULL, (void **)&back.mapped)) || !back.mapped) return "map failed";
    for (UINT i = 0; i < back.count; i++) {
        UINT bad = 0;
        for (UINT z = 0; z < layers; z++)
            for (UINT r = 0; r < back.rows[i]; r++)
                for (UINT64 b = 0; b < back.sizes[i]; b++) bad += back.at(i, z, r)[b] != 0;
        char text[16];
        snprintf(text, sizeof text, "%s%u", i ? "," : "", bad);
        said += text;
    }
    back.buffer->Unmap(0, NULL), back.mapped = NULL;
    return said;
}
static void fresh_textures(ID3D12Device *device)
{
    const D3D12_RESOURCE_FLAGS plain = D3D12_RESOURCE_FLAG_NONE, target = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, write = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, deep = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    const D3D12_RESOURCE_DIMENSION flat = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    static const struct { const char *name; DXGI_FORMAT format; D3D12_RESOURCE_FLAGS flags; D3D12_RESOURCE_DIMENSION dimension; UINT planes; } kinds[] = {
        { "rgba8", DXGI_FORMAT_R8G8B8A8_UNORM, plain, flat, 1 }, { "bgra8_target", DXGI_FORMAT_B8G8R8A8_UNORM, target, flat, 1 }, { "rgba8_write", DXGI_FORMAT_R8G8B8A8_UNORM, write, flat, 1 },
        { "rgba8_both", DXGI_FORMAT_R8G8B8A8_UNORM, target | write, flat, 1 }, { "rgba8_typeless", DXGI_FORMAT_R8G8B8A8_TYPELESS, plain, flat, 1 }, { "r8", DXGI_FORMAT_R8_UNORM, plain, flat, 1 },
        { "r32f", DXGI_FORMAT_R32_FLOAT, plain, flat, 1 }, { "rgba16f_target", DXGI_FORMAT_R16G16B16A16_FLOAT, target, flat, 1 }, { "rgba32f", DXGI_FORMAT_R32G32B32A32_FLOAT, plain, flat, 1 },
        { "rgb10a2_target", DXGI_FORMAT_R10G10B10A2_UNORM, target, flat, 1 }, { "r11g11b10", DXGI_FORMAT_R11G11B10_FLOAT, plain, flat, 1 }, { "rgb9e5", DXGI_FORMAT_R9G9B9E5_SHAREDEXP, plain, flat, 1 },
        { "b5g6r5", DXGI_FORMAT_B5G6R5_UNORM, plain, flat, 1 }, { "bc1", DXGI_FORMAT_BC1_UNORM, plain, flat, 1 }, { "bc7", DXGI_FORMAT_BC7_UNORM, plain, flat, 1 },
        { "d16", DXGI_FORMAT_D16_UNORM, deep, flat, 1 }, { "d32", DXGI_FORMAT_D32_FLOAT, deep, flat, 1 }, { "d32s8", DXGI_FORMAT_D32_FLOAT_S8X24_UINT, deep, flat, 2 },
        { "line", DXGI_FORMAT_R8G8B8A8_UNORM, plain, D3D12_RESOURCE_DIMENSION_TEXTURE1D, 1 }, { "solid", DXGI_FORMAT_R8G8B8A8_UNORM, plain, D3D12_RESOURCE_DIMENSION_TEXTURE3D, 1 },
        { "solid_target", DXGI_FORMAT_R32_FLOAT, target, D3D12_RESOURCE_DIMENSION_TEXTURE3D, 1 },
    };
    const auto name_of = [](const char *kind, const char *way) { return std::string("fresh_") + kind + way; };
    Submit gpu;
    if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return line("fresh", "setup failed");
    // 开一条列表，做完一件事，等到了再说
    const auto play = [&](UseKept &keep, const auto &work) {
        ID3D12GraphicsCommandList *list = NULL;
        gpu.allocator->Reset();
        if (FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !keep(list)) return false;
        return work(list) && SUCCEEDED(list->Close()) && !gpu.run(list);
    };
    const auto fill = [](UINT, UINT, UINT, UINT) { return (BYTE)0x5a; };
    for (const auto &kind : kinds) {
        const bool solid = kind.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D, line_like = kind.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D;
        const UINT16 layers = solid ? 8 : 2;
        const UINT count = (solid ? 2 : 4) * kind.planes, deepest = solid ? 8 : 1;
        const D3D12_RESOURCE_DESC desc = texture_desc(kind.dimension, kind.format, 64, line_like ? 1 : 64, layers, 2, kind.flags);
        for (int way = 0; way < 2; way++) {
            UseKept keep;
            Staged back;
            for (int round = 0; way && round < 3; round++) {
                UseKept old;
                Staged up;
                ID3D12Resource *dirty = old(make_resource(device, desc, D3D12_RESOURCE_STATE_COPY_DEST));
                if (dirty) play(old, [&](ID3D12GraphicsCommandList *list) { return stage_upload(device, list, dirty, 0, count, up, fill); });
            }
            ID3D12Resource *made = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_COPY_SOURCE));
            const bool good = made && play(keep, [&](ID3D12GraphicsCommandList *list) { return stage_readback(device, list, made, 0, count, back); });
            std::string said = good ? fresh_count(back, 1) : "setup failed";
            if (good && solid) {
                UINT bad = 0;
                if (SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped)
                    for (UINT z = 0; z < deepest; z++)
                        for (UINT r = 0; r < back.rows[0]; r++)
                            for (UINT64 b = 0; b < back.sizes[0]; b++) bad += back.at(0, z, r)[b] != 0;
                said += " 每一层 " + std::to_string(bad);
            }
            line(name_of(kind.name, way ? "_again" : "_new").c_str(), "%s", said.c_str());
        }
        if (kind.flags & (target | deep)) continue;
        { // 新的堆：头一段先写满，再读它后面没人占过的那一段；另一个堆建了就读
            const D3D12_RESOURCE_ALLOCATION_INFO need = device->GetResourceAllocationInfo(0, 1, &desc);
            D3D12_HEAP_DESC want = {};
            want.SizeInBytes = need.SizeInBytes * 2, want.Properties.Type = D3D12_HEAP_TYPE_DEFAULT, want.Alignment = need.Alignment, want.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES;
            for (int next = 0; next < 2; next++) {
                UseKept keep;
                Staged back, up;
                ID3D12Heap *heap = NULL;
                ID3D12Resource *first = NULL, *made = NULL;
                bool good = SUCCEEDED(device->CreateHeap(&want, IID_PPV_ARGS(&heap))) && keep(heap);
                if (good && next)
                    good = SUCCEEDED(device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&first))) && keep(first) &&
                           play(keep, [&](ID3D12GraphicsCommandList *list) { return stage_upload(device, list, first, 0, count, up, fill); });
                good = good && SUCCEEDED(device->CreatePlacedResource(heap, next ? need.SizeInBytes : 0, &desc, D3D12_RESOURCE_STATE_COPY_SOURCE, NULL, IID_PPV_ARGS(&made))) && keep(made) &&
                       play(keep, [&](ID3D12GraphicsCommandList *list) { return stage_readback(device, list, made, 0, count, back); });
                line(name_of(kind.name, next ? "_next" : "_placed").c_str(), "%s", good ? fresh_count(back, 1).c_str() : "setup failed");
            }
        }
        if (line_like || solid || kind.format == DXGI_FORMAT_BC1_UNORM || kind.format == DXGI_FORMAT_BC7_UNORM) continue;
        UseKept keep;
        Staged back, up;
        ID3D12Resource *made = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12Resource *small = keep(make_resource(device, texture_desc(flat, kind.format, 16, 16, 1, 1, plain), D3D12_RESOURCE_STATE_COPY_DEST));
        const bool good = made && small && play(keep, [&](ID3D12GraphicsCommandList *list) {
            if (!stage_upload(device, list, small, 0, 1, up, fill)) return false;
            barrier(list, small, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            D3D12_TEXTURE_COPY_LOCATION to = {}, from = {};
            to.pResource = made, to.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            from.pResource = small, from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
            barrier(list, made, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            return stage_readback(device, list, made, 0, count, back);
        });
        line(name_of(kind.name, "_part").c_str(), "%s", good ? fresh_count(back, 1).c_str() : "setup failed");
    }
    // 大的：清的时候一回拷不完
    for (const bool solid : { false, true }) {
        UseKept keep;
        Staged back;
        ID3D12Resource *made = keep(make_resource(device, solid ? texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R8G8B8A8_UNORM, 256, 256, 40, 1, plain) : texture_desc(flat, DXGI_FORMAT_R8G8B8A8_UNORM, 2048, 1500, 1, 1, plain),
                                                  D3D12_RESOURCE_STATE_COPY_SOURCE));
        const bool good = made && play(keep, [&](ID3D12GraphicsCommandList *list) { return stage_readback(device, list, made, 0, 1, back); });
        line(solid ? "fresh_large_solid" : "fresh_large", "%s", good ? fresh_count(back, solid ? 40 : 1).c_str() : "setup failed");
    }
    // 和缓冲叠着放在堆里，只用缓冲：缓冲里的数不许动。头一回贴图建在缓冲写过以后，第二回两个都建好了才写
    for (const bool early : { false, true }) {
        const D3D12_RESOURCE_DESC desc = texture_desc(flat, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1, plain);
        D3D12_RESOURCE_DESC bytes = {};
        bytes.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER, bytes.Width = 65536, bytes.Height = bytes.DepthOrArraySize = bytes.MipLevels = 1, bytes.SampleDesc.Count = 1, bytes.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        D3D12_HEAP_DESC want = {};
        want.SizeInBytes = 1 << 20, want.Properties.Type = D3D12_HEAP_TYPE_DEFAULT;
        UseKept keep;
        ID3D12Heap *heap = NULL;
        ID3D12Resource *buffer = NULL, *over = NULL, *up = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 65536, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)),
                       *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 65536, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        BYTE *at = NULL;
        HRESULT hr = device->CreateHeap(&want, IID_PPV_ARGS(&heap)); // 一档的堆不许缓冲和贴图放一起
        if (FAILED(hr) || !keep(heap) || !up || !readback || FAILED(up->Map(0, NULL, (void **)&at))) { line(early ? "fresh_over_early" : "fresh_over", "heap=%08lx", hr); continue; }
        memset(at, 0x5a, 65536);
        const auto cover = [&] { return SUCCEEDED(device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_COPY_SOURCE, NULL, IID_PPV_ARGS(&over))) && keep(over); };
        bool good = SUCCEEDED(device->CreatePlacedResource(heap, 0, &bytes, D3D12_RESOURCE_STATE_COPY_DEST, NULL, IID_PPV_ARGS(&buffer))) && keep(buffer) && (!early || cover());
        good = good && play(keep, [&](ID3D12GraphicsCommandList *list) { return list->CopyBufferRegion(buffer, 0, up, 0, 65536), true; }) && (early || cover());
        good = good && play(keep, [&](ID3D12GraphicsCommandList *list) {
            barrier(list, buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            return list->CopyBufferRegion(readback, 0, buffer, 0, 65536), true;
        });
        UINT same = 0;
        if (good && SUCCEEDED(readback->Map(0, NULL, (void **)&at)) && at)
            for (UINT i = 0; i < 65536; i++) same += at[i] == 0x5a;
        line(early ? "fresh_over_early" : "fresh_over", "%s%u", good ? "" : "setup failed ", same);
    }
    { // 画布只清左半边，右半边还没写过
        UseKept keep;
        UseViews colors;
        Staged back;
        ID3D12Resource *made = keep(make_resource(device, texture_desc(flat, DXGI_FORMAT_B8G8R8A8_UNORM, 64, 64, 1, 1, target), D3D12_RESOURCE_STATE_RENDER_TARGET));
        const bool good = made && colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) && play(keep, [&](ID3D12GraphicsCommandList *list) {
            const float white[4] = { 1, 1, 1, 1 };
            const D3D12_RECT left = { 0, 0, 32, 64 };
            device->CreateRenderTargetView(made, NULL, colors.at[0]);
            list->ClearRenderTargetView(colors.at[0], white, 1, &left);
            barrier(list, made, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
            return stage_readback(device, list, made, 0, 1, back);
        });
        line("fresh_half", "%s", good ? fresh_count(back, 1).c_str() : "setup failed");
    }
    { // 4 倍的画布，没写过就解析
        UseKept keep;
        Staged back;
        D3D12_RESOURCE_DESC many = texture_desc(flat, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1, target);
        ID3D12Resource *single = keep(make_resource(device, many, D3D12_RESOURCE_STATE_RESOLVE_DEST));
        many.SampleDesc.Count = 4;
        ID3D12Resource *made = keep(make_resource(device, many, D3D12_RESOURCE_STATE_RESOLVE_SOURCE));
        const bool good = made && single && play(keep, [&](ID3D12GraphicsCommandList *list) {
            list->ResolveSubresource(single, 0, made, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
            barrier(list, single, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            return stage_readback(device, list, single, 0, 1, back);
        });
        line("fresh_samples", "%s", good ? fresh_count(back, 1).c_str() : "setup failed");
    }
    { // 一口气建 16 张，着色器从描述符堆里直接取；另一条队列紧接着也读同样的，谁也不等谁
        enum { MANY = 16 };
        UseKept keep;
        Submit other;
        ClearHeaps heaps;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *count = NULL;
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.CS = { fresh_dxil, sizeof fresh_dxil };
        bool good = SUCCEEDED(device->CreateRootSignature(0, fresh_dxil, sizeof fresh_dxil, IID_PPV_ARGS(&root))) && keep(root) && heaps.open(device, MANY + 2) && other.open(device, D3D12_COMMAND_LIST_TYPE_COMPUTE);
        pso.pRootSignature = root;
        good = good && SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&count))) && keep(count);
        ID3D12Resource *sums[2] = {}, *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        const UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        for (UINT i = 0; good && i < 2; i++) {
            good = readback && keep(sums[i] = make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, write, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            D3D12_UNORDERED_ACCESS_VIEW_DESC raw = {};
            raw.Format = DXGI_FORMAT_R32_TYPELESS, raw.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, raw.Buffer.NumElements = 64, raw.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
            if (good) heaps.view(device, MANY + i, sums[i], raw);
        }
        for (UINT i = 0; good && i < MANY; i++) {
            ID3D12Resource *made = keep(make_resource(device, texture_desc(flat, i % 2 ? DXGI_FORMAT_R16G16B16A16_FLOAT : DXGI_FORMAT_B8G8R8A8_UNORM, 64, 64, 1, 1, i % 4 < 2 ? plain : target), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE));
            D3D12_CPU_DESCRIPTOR_HANDLE at = heaps.shown->GetCPUDescriptorHandleForHeapStart();
            at.ptr += i * step;
            if (made) device->CreateShaderResourceView(made, NULL, at);
            good = made != NULL;
        }
        ID3D12GraphicsCommandList *lists[2] = {};
        for (UINT i = 0; good && i < 2; i++) {
            good = SUCCEEDED(device->CreateCommandList(0, i ? D3D12_COMMAND_LIST_TYPE_COMPUTE : D3D12_COMMAND_LIST_TYPE_DIRECT, i ? other.allocator : gpu.allocator, NULL, IID_PPV_ARGS(&lists[i]))) && keep(lists[i]);
            if (!good) break;
            const UINT pick[4] = { 0, MANY, MANY + i, 0 };
            lists[i]->SetDescriptorHeaps(1, &heaps.shown), lists[i]->SetComputeRootSignature(root), lists[i]->SetPipelineState(count);
            lists[i]->SetComputeRoot32BitConstants(0, 4, pick, 0), lists[i]->Dispatch(1, 1, 1);
            barrier(lists[i], sums[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            lists[i]->CopyBufferRegion(readback, i * 256, sums[i], 0, 256);
            good = SUCCEEDED(lists[i]->Close());
        }
        if (!good) return line("fresh_shader", "setup failed");
        ID3D12CommandList *one[] = { lists[0] };
        gpu.queue->ExecuteCommandLists(1, one);
        const DWORD waited = other.run(lists[1]);
        gpu.finish();
        const UINT *v = NULL;
        if (waited || FAILED(readback->Map(0, NULL, (void **)&v)) || !v) return line("fresh_shader", "wait=%lu", waited);
        line("fresh_shader", "%u,%u %u,%u", v[0], v[1], v[64], v[65]);
        readback->Unmap(0, NULL);
    }
}
// 索引条带断开值（IBStripCutValue，shaders/strip.hlsl）：五种图元、关着和两种断开值、两种索引宽，配着看断在哪。
// 索引是 0 1 2 3 断 4 5 6 断 7 8 断 断 9 10 11：四个的、单数个的、凑不成一个的、连着断两回的都有，9 是单号，绕向从这里翻过来。
// 每一行：画布上有哪些图元，写成 图元号:头一个顶点:几格
static void strip_cuts(ID3D12Device *device)
{
    enum { PLAIN, BASE, CULL, INDIRECT, LATE, GEOMETRY, GEOMETRY_CULL, GEOMETRY_LATE };
    static const struct { const char *name; D3D12_PRIMITIVE_TOPOLOGY topology; D3D12_PRIMITIVE_TOPOLOGY_TYPE type; } shapes[] = {
        { "triangles", D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE }, { "lines", D3D_PRIMITIVE_TOPOLOGY_LINESTRIP, D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE },
        { "list", D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE }, { "line_list", D3D_PRIMITIVE_TOPOLOGY_LINELIST, D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE },
        { "points", D3D_PRIMITIVE_TOPOLOGY_POINTLIST, D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT },
    };
    static const char *const cuts[] = { "off", "ffff", "ffffffff" };
    // word：索引里断开的地方写的数；wide：索引是不是 32 位的
    static const struct { const char *name; UINT word; bool wide; } datas[] = { { "16", 0xffff, false }, { "32", 0xffffffff, true }, { "32_ffff", 0xffff, true } };
    static const char *const ways[] = { "", "_base", "_cull", "_indirect", "_late", "_gs", "_gs_cull", "_gs_late" };
    const UINT width = 64, height = 4, vertices = 65600;
    UseKept keep;
    ID3D12RootSignature *root = NULL;
    ID3D12CommandSignature *signature = NULL;
    D3D12_INDIRECT_ARGUMENT_DESC argument = {};
    argument.Type = D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED;
    const D3D12_COMMAND_SIGNATURE_DESC sig = { 20, 1, &argument, 0 };
    ID3D12Resource *numbers = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, vertices * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    ID3D12Resource *order = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 1024, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    UINT *number = NULL;
    BYTE *at = NULL;
    if (!numbers || !order || FAILED(numbers->Map(0, NULL, (void **)&number)) || FAILED(order->Map(0, NULL, (void **)&at)) ||
        FAILED(device->CreateRootSignature(0, vs_strip_dxil, sizeof vs_strip_dxil, IID_PPV_ARGS(&root))) || !keep(root) ||
        FAILED(device->CreateCommandSignature(&sig, NULL, IID_PPV_ARGS(&signature))) || !keep(signature))
        return line("cut", "setup failed");
    for (UINT i = 0; i < vertices; i++) number[i] = i;
    static const int pattern[] = { 0, 1, 2, 3, -1, 4, 5, 6, -1, 7, 8, -1, -1, 9, 10, 11 };
    const UINT count = sizeof pattern / sizeof *pattern;
    for (UINT d = 0; d < 3; d++)
        for (UINT i = 0; i < count; i++) {
            const UINT word = pattern[i] < 0 ? datas[d].word : (UINT)pattern[i];
            const UINT16 half = (UINT16)word;
            if (datas[d].wide) memcpy(at + d * 256 + i * 4, &word, 4);
            else memcpy(at + d * 256 + i * 2, &half, 2);
        }
    static const UINT arguments[5] = { count, 1, 0, 0, 0 };
    memcpy(at + 768, arguments, sizeof arguments);
    const D3D12_INPUT_ELEMENT_DESC element = { "NUMBER", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
    for (const auto &shape : shapes)
        for (UINT cut = 0; cut < 3; cut++)
            for (UINT d = 0; d < 3; d++)
                for (UINT way = PLAIN; way <= GEOMETRY_LATE; way++) {
                    const bool strip = &shape < shapes + 2, line_like = shape.type != D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
                    const bool fits = cut && (cut == 2) == datas[d].wide; // 断开值和索引一样宽：平常程序的写法，别的画法只在这里试
                    if (way && way != GEOMETRY && (!strip || !fits)) continue;
                    if ((way == CULL || way == GEOMETRY_CULL) && line_like) continue; // 线没有正反面
                    if (way >= GEOMETRY && shape.type == D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT) continue;
                    char name[64];
                    snprintf(name, sizeof name, "cut_%s_%s_%s%s", shape.name, cuts[cut], datas[d].name, ways[way]);
                    Submit gpu;
                    UseKept own;
                    UseViews colors;
                    Staged back;
                    ID3D12GraphicsCommandList *list = NULL;
                    ID3D12PipelineState *paint = NULL;
                    ID3D12Resource *canvas = own(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32_UINT, width, height, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
                    if (!canvas || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV)) {
                        line(name, "setup failed");
                        continue;
                    }
                    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, { vs_strip_dxil, sizeof vs_strip_dxil }, { ps_strip_dxil, sizeof ps_strip_dxil }, DXGI_FORMAT_R32G32_UINT);
                    pso.InputLayout = { &element, 1 };
                    pso.PrimitiveTopologyType = shape.type;
                    pso.IBStripCutValue = (D3D12_INDEX_BUFFER_STRIP_CUT_VALUE)cut;
                    if (way == CULL || way == GEOMETRY_CULL) pso.RasterizerState.CullMode = D3D12_CULL_MODE_BACK;
                    if (way >= GEOMETRY && line_like) pso.GS = { gs_strip_line_dxil, sizeof gs_strip_line_dxil };
                    else if (way >= GEOMETRY) pso.GS = { gs_strip_dxil, sizeof gs_strip_dxil };
                    const HRESULT made = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
                    if (FAILED(made) || !own(paint) || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !own(list)) {
                        line(name, "hr=%08lx", made);
                        continue;
                    }
                    device->CreateRenderTargetView(canvas, NULL, colors.at[0]);
                    const float black[4] = {};
                    const D3D12_VIEWPORT viewport = { 0, 0, (float)width, (float)height, 0, 1 };
                    const D3D12_RECT scissor = { 0, 0, (LONG)width, (LONG)height };
                    const D3D12_VERTEX_BUFFER_VIEW from = { numbers->GetGPUVirtualAddress(), vertices * 4, 4 };
                    const UINT skip = way == LATE || way == GEOMETRY_LATE ? 2 : 0; // 从第三个索引画起
                    const D3D12_INDEX_BUFFER_VIEW indices = { order->GetGPUVirtualAddress() + d * 256, count * (datas[d].wide ? 4u : 2u), datas[d].wide ? DXGI_FORMAT_R32_UINT : DXGI_FORMAT_R16_UINT };
                    list->ClearRenderTargetView(colors.at[0], black, 0, NULL);
                    list->SetGraphicsRootSignature(root), list->SetPipelineState(paint);
                    list->SetGraphicsRoot32BitConstant(0, line_like, 0);
                    list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
                    list->OMSetRenderTargets(1, colors.at, FALSE, NULL);
                    list->IASetPrimitiveTopology(shape.topology);
                    list->IASetVertexBuffers(0, 1, &from), list->IASetIndexBuffer(&indices);
                    if (way == INDIRECT) list->ExecuteIndirect(signature, 1, order, 768, NULL, 0);
                    else list->DrawIndexedInstanced(count - skip, 1, skip, way == BASE ? 1 : 0, 0);
                    barrier(list, canvas, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    const bool staged = stage_readback(device, list, canvas, 0, 1, back);
                    const HRESULT closed = list->Close();
                    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
                    if (!staged || waited || FAILED(back.buffer->Map(0, NULL, (void **)&back.mapped)) || !back.mapped) {
                        line(name, "close=%08lx wait=%lu", closed, waited);
                        continue;
                    }
                    std::map<std::pair<UINT, UINT>, UINT> seen;
                    for (UINT y = 0; y < height; y++)
                        for (UINT x = 0; x < width; x++) {
                            const UINT *cell = (const UINT *)back.at(0, 0, y) + 2 * x;
                            if (cell[0]) seen[{ cell[0] - 1, cell[1] - 1 }]++;
                        }
                    std::string said;
                    for (const auto &one : seen) {
                        char part[48];
                        snprintf(part, sizeof part, "%s%u:%u:%u", said.empty() ? "" : " ", one.first.first, one.first.second, one.second);
                        said += part;
                    }
                    line(name, "%s", said.empty() ? "nothing" : said.c_str());
                }
}
// 索引很多的：断开的地方落在各种位置，经几何着色器一个图元画一格。我们把索引分成 128 个一块列表（kdxil::cut_entries），断开的正好在块边上、
// 一段跨好几块、整块都是断开的、一个断开的都没有，都在里头。每一行：画了几格，每 256 个图元一个哈希
static void strip_cuts_many(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_PRIMITIVE_TOPOLOGY topology; bool line; } shapes[] = {
        { "triangles", D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, false }, { "lines", D3D_PRIMITIVE_TOPOLOGY_LINESTRIP, true },
        { "list", D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, false }, { "line_list", D3D_PRIMITIVE_TOPOLOGY_LINELIST, true },
    };
    static const char *const patterns[] = { "none", "edges", "often", "long", "empty" };
    const UINT many = 1500, vertices = 2048, width = 64, height = 32;
    UseKept keep;
    ID3D12RootSignature *root = NULL;
    ID3D12Resource *numbers = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, vertices * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    ID3D12Resource *order = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 5 * 8192, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    UINT *number = NULL;
    BYTE *at = NULL;
    if (!numbers || !order || FAILED(numbers->Map(0, NULL, (void **)&number)) || FAILED(order->Map(0, NULL, (void **)&at)) ||
        FAILED(device->CreateRootSignature(0, vs_strip_dxil, sizeof vs_strip_dxil, IID_PPV_ARGS(&root))) || !keep(root))
        return line("cuts", "setup failed");
    for (UINT i = 0; i < vertices; i++) number[i] = i;
    UINT seed = 12345;
    for (UINT p = 0; p < 5; p++)
        for (UINT i = 0; i < many; i++) {
            seed = seed * 1664525 + 1013904223;
            const bool cut = p == 1 ? i % 128 == 127 || i % 256 == 0 : p == 2 ? (seed >> 16) % 5 == 0 : p == 3 ? i == 5 || i == 1100 : p == 4 ? i >= 250 && i < 600 : false;
            const UINT word = cut ? 0xffffffff : i;
            const UINT16 half = (UINT16)word;
            if (p & 1) memcpy(at + p * 8192 + i * 2, &half, 2); // 两种宽都有
            else memcpy(at + p * 8192 + i * 4, &word, 4);
        }
    const D3D12_INPUT_ELEMENT_DESC element = { "NUMBER", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
    for (const auto &shape : shapes)
        for (UINT p = 0; p < 5; p++)
            for (UINT late = 0; late < 2; late++) { // late：从第 131 个索引画起，两条，后一条少几个
                const bool wide = !(p & 1);
                char name[64];
                snprintf(name, sizeof name, "cuts_%s_%s%s", shape.name, patterns[p], late ? "_late" : "");
                Submit gpu;
                UseKept own;
                UseViews colors;
                Staged back;
                ID3D12GraphicsCommandList *list = NULL;
                ID3D12PipelineState *paint = NULL;
                ID3D12Resource *canvas = own(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32_UINT, width, height, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
                D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, { vs_strip_dxil, sizeof vs_strip_dxil }, { ps_strip_dxil, sizeof ps_strip_dxil }, DXGI_FORMAT_R32G32_UINT);
                pso.InputLayout = { &element, 1 };
                pso.PrimitiveTopologyType = shape.line ? D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE : D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
                pso.IBStripCutValue = wide ? D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_0xFFFFFFFF : D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_0xFFFF;
                if (shape.line) pso.GS = { gs_strip_line_many_dxil, sizeof gs_strip_line_many_dxil };
                else pso.GS = { gs_strip_many_dxil, sizeof gs_strip_many_dxil };
                if (!canvas || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || FAILED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint))) || !own(paint) ||
                    FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) || !own(list)) {
                    line(name, "setup failed");
                    continue;
                }
                device->CreateRenderTargetView(canvas, NULL, colors.at[0]);
                const float black[4] = {};
                const D3D12_VIEWPORT viewport = { 0, 0, (float)width, (float)height, 0, 1 };
                const D3D12_RECT scissor = { 0, 0, (LONG)width, (LONG)height };
                const D3D12_VERTEX_BUFFER_VIEW from = { numbers->GetGPUVirtualAddress(), vertices * 4, 4 };
                const D3D12_INDEX_BUFFER_VIEW indices = { order->GetGPUVirtualAddress() + p * 8192, many * (wide ? 4u : 2u), wide ? DXGI_FORMAT_R32_UINT : DXGI_FORMAT_R16_UINT };
                list->ClearRenderTargetView(colors.at[0], black, 0, NULL);
                list->SetGraphicsRootSignature(root), list->SetPipelineState(paint);
                list->SetGraphicsRoot32BitConstant(0, 0, 0);
                list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
                list->OMSetRenderTargets(1, colors.at, FALSE, NULL);
                list->IASetPrimitiveTopology(shape.topology);
                list->IASetVertexBuffers(0, 1, &from), list->IASetIndexBuffer(&indices);
                if (late) list->DrawIndexedInstanced(many - 131, 1, 131, 0, 0), list->DrawIndexedInstanced(300, 1, 200, 7, 0);
                else list->DrawIndexedInstanced(many, 1, 0, 0, 0);
                barrier(list, canvas, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
                const bool staged = stage_readback(device, list, canvas, 0, 1, back);
                const HRESULT closed = list->Close();
                const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
                if (!staged || waited || FAILED(back.buffer->Map(0, NULL, (void **)&back.mapped)) || !back.mapped) {
                    line(name, "close=%08lx wait=%lu", closed, waited);
                    continue;
                }
                std::string said;
                UINT painted = 0;
                for (UINT band = 0; band < height; band += 4) {
                    UINT hash = 2166136261u;
                    for (UINT y = band; y < band + 4; y++)
                        for (UINT x = 0; x < width; x++) {
                            const UINT *cell = (const UINT *)back.at(0, 0, y) + 2 * x;
                            hash = fnv(cell, 8, hash), painted += cell[0] != 0;
                        }
                    char part[16];
                    snprintf(part, sizeof part, " %08x", hash);
                    said += part;
                }
                line(name, "%u%s", painted, said.c_str());
            }
}
// 256 条线程抢着给同一个数加一：读出来、换、没换成再读（平常的读，不是原子读）
static void usual_again(ID3D12Device *device)
{
    const D3D12_SHADER_BYTECODE code = USUAL_CODE(usual_again);
    Submit gpu;
    ClearHeaps heaps;
    UseKept keep;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *paint = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.CS = code;
    ID3D12Resource *work[3] = {}, *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    for (UINT i = 0; i < 2; i++) work[i] = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    work[2] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 4, 4, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    if (!work[0] || !work[1] || !work[2] || !back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !heaps.open(device, 3) || FAILED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root))) ||
        !(pso.pRootSignature = keep(root)) || FAILED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&paint))) || !keep(paint) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return line("usual_again", "setup failed");
    keep(list);
    for (UINT i = 0; i < 3; i++) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = i ? DXGI_FORMAT_R32_UINT : DXGI_FORMAT_R32_TYPELESS, v.ViewDimension = i < 2 ? D3D12_UAV_DIMENSION_BUFFER : D3D12_UAV_DIMENSION_TEXTURE2D;
        if (i < 2) v.Buffer.NumElements = 16, v.Buffer.Flags = i ? D3D12_BUFFER_UAV_FLAG_NONE : D3D12_BUFFER_UAV_FLAG_RAW;
        heaps.view(device, i, work[i], v);
    }
    list->SetComputeRootSignature(root);
    list->SetDescriptorHeaps(1, &heaps.shown);
    list->SetComputeRootDescriptorTable(0, heaps.gpu(0));
    const UINT none[4] = {};
    for (UINT i = 0; i < 3; i++) list->ClearUnorderedAccessViewUint(heaps.gpu(i), heaps.cpu(i), work[i], none, 0, NULL);
    D3D12_RESOURCE_BARRIER apart = {};
    apart.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    list->SetPipelineState(paint);
    for (UINT turn = 0; turn < 2; turn++) {
        const UINT given[4] = { 0, 0, turn, 0 };
        list->ResourceBarrier(1, &apart);
        list->SetComputeRoot32BitConstants(1, 4, given, 0);
        list->Dispatch(turn ? 1 : 4, 1, 1);
    }
    barrier(list, work[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(back, 0, work[0], 0, 64);
    HRESULT closed = list->Close();
    DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    UINT *v = NULL;
    if (FAILED(back->Map(0, NULL, (void **)&v)) || !v) return line("usual_again", "map failed");
    line("usual_again", "raw=%u typed=%u picture=%u lost=%x close=%08lx wait=%lu", v[0], v[4], v[5], v[1], closed, waited);
    back->Unmap(0, NULL);
}
// 画一屏小数出来，答 (x, y) 那一格
struct UsualCanvas {
    Submit gpu;
    UseKept keep;
    UseViews colors, depths;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12Resource *shown = NULL;
    Staged back;
    bool open(ID3D12Device *device, UINT width)
    {
        if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !depths.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) ||
            FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
            return false;
        keep(list);
        shown = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_FLOAT, width, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!shown) return false;
        device->CreateRenderTargetView(shown, NULL, colors.at[0]);
        const float black[4] = {};
        list->ClearRenderTargetView(colors.at[0], black, 0, NULL);
        return true;
    }
    void cell(UINT x) // 只画第 x 个 8x8
    {
        const D3D12_VIEWPORT viewport = { (float)x * 8, 0, 8, 8, 0, 1 };
        const D3D12_RECT scissor = { (LONG)x * 8, 0, (LONG)x * 8 + 8, 8 };
        list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
        list->OMSetRenderTargets(1, colors.at, FALSE, NULL);
        list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    }
    bool run(ID3D12Device *device, const char *name)
    {
        barrier(list, shown, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        const bool staged = stage_readback(device, list, shown, 0, 1, back);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        if (staged && !waited && SUCCEEDED(back.buffer->Map(0, NULL, (void **)&back.mapped)) && back.mapped) return true;
        line(name, "close=%08lx wait=%lu", closed, waited);
        return false;
    }
    const float *pixel(UINT x, UINT y) { return (const float *)back.at(0, 0, y) + x * 4; }
};
// 立方体贴图落在哪一级；半精度声明的深度图；比较值过了界的深度图；17 个缓冲又要两个顶点缓冲的顶点着色器
static void usual_edges(ID3D12Device *device)
{
    const DXGI_FORMAT wide = DXGI_FORMAT_R32G32B32A32_FLOAT;
    {
        Usual u;
        UsualCanvas c;
        UseKept keep;
        ID3D12PipelineState *paint = NULL;
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
        ID3D12Resource *box = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16_FLOAT, 16, 16, 6, 5, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!box || !u.open(device) || !c.open(device, 96) || (pso = use_drawing(u.root, USUAL_CODE(usual_vs), USUAL_CODE(usual_cube), wide), FAILED(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint))))) return line("usual_cube", "setup failed");
        keep(paint);
        for (UINT mip = 0; mip < 5; mip++) {
            D3D12_RENDER_TARGET_VIEW_DESC v = {};
            v.Format = DXGI_FORMAT_R16_FLOAT, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray = { mip, 0, 6, 0 };
            const float which[4] = { 0.125f * (float)mip, 0, 0, 0 };
            device->CreateRenderTargetView(box, &v, c.colors.at[1]);
            c.list->ClearRenderTargetView(c.colors.at[1], which, 0, NULL);
        }
        barrier(c.list, box, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R16_FLOAT, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBE, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, v.TextureCube = { 0, 5, 0 };
        device->CreateShaderResourceView(box, &v, u.at(2));
        c.list->SetGraphicsRootSignature(u.root);
        c.list->SetPipelineState(paint);
        static const float scales[4] = { 0.25f, 0.5f, 1.0f, 2.0f };
        for (UINT x = 0; x < 12; x++) {
            const float numbers[2] = { scales[x % 4], 0 };
            c.cell(x);
            u.bind(c.list, true, x / 4);
            c.list->SetGraphicsRoot32BitConstants(2, 2, numbers, 0);
            c.list->DrawInstanced(3, 1, 0, 0);
        }
        if (c.run(device, "usual_cube"))
            for (UINT x = 0; x < 12; x++) { // 立方体的导数各家算得不全一样：正对着的那一点，按四分之一级比
                static const char *const tastes[3] = { "", "clamped_", "biased_" };
                char name[60];
                const float *p = c.pixel(x * 8 + 3, 3);
                snprintf(name, sizeof name, "usual_cube_%s%d", tastes[x / 4], (int)(scales[x % 4] * 4));
                line(name, "%d/4 %d/4 sample=%d/4 level=%d/4", (int)lround(p[0] * 4), (int)lround(p[1] * 4), (int)lround(p[2] * 32), (int)lround(p[3] * 32));
            }
    }
    { // 三张深度图各一格，清成 1 用「小于等于」和 1.5 比、清成 0 用「大于等于」和 -0.5 比：先夹到 0 到 1 的答 1
        Usual u[3];
        UsualCanvas c;
        UseKept keep;
        ID3D12PipelineState *paint = NULL, *mixed = NULL;
        if (!u[0].open(device) || !u[1].open(device) || !u[2].open(device) || !c.open(device, 24)) return line("usual_compare_over", "setup failed");
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(u[0].root, USUAL_CODE(usual_vs), USUAL_CODE(usual_over), wide);
        device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        pso.PS = USUAL_CODE(usual_half);
        const HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&mixed));
        if (!keep(paint) || !keep(mixed)) return line("usual_compare_over", "pipeline=%08lx", hr);
        static const struct { DXGI_FORMAT made, deep, seen; } kinds[3] = { { DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_R24_UNORM_X8_TYPELESS },
                                                                          { DXGI_FORMAT_R16_TYPELESS, DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_R16_UNORM }, { DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_FLOAT } };
        for (UINT i = 0; i < 7; i++) { // 最后一张给半精度那条用：0.25
            const auto &k = kinds[i < 6 ? i % 3 : 2];
            ID3D12Resource *map = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, k.made, 16, 16, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
            if (!map) return line("usual_compare_over", "no texture %u", i);
            D3D12_DEPTH_STENCIL_VIEW_DESC d = {};
            d.Format = k.deep, d.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
            device->CreateDepthStencilView(map, &d, c.depths.at[0]);
            c.list->ClearDepthStencilView(c.depths.at[0], D3D12_CLEAR_FLAG_DEPTH, i < 3 ? 1.0f : i < 6 ? 0.0f : 0.25f, 0, 0, NULL);
            barrier(c.list, map, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.Format = k.seen, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, v.Texture2D.MipLevels = 1;
            device->CreateShaderResourceView(map, &v, u[i / 3].at(i % 3));
        }
        c.list->SetGraphicsRootSignature(u[0].root);
        for (UINT x = 0; x < 3; x++) {
            const float numbers[2] = { 1, x == 0 ? 1.5f : x == 1 ? -0.5f : 0.2f };
            c.cell(x);
            u[x].bind(c.list, true, x == 1 ? 3 : 0);
            c.list->SetPipelineState(x < 2 ? paint : mixed);
            c.list->SetGraphicsRoot32BitConstants(2, 2, numbers, 0);
            c.list->DrawInstanced(3, 1, 0, 0);
        }
        if (c.run(device, "usual_compare_over"))
            for (UINT x = 0; x < 3; x++) {
                const float *p = c.pixel(x * 8 + 3, 3);
                line(x == 0 ? "usual_compare_over" : x == 1 ? "usual_compare_under" : "usual_compare_half", "%.2f,%.2f,%.2f,%.2f", p[0], p[1], p[2], p[3]);
            }
    }
    {
        UsualCanvas c;
        ClearHeaps heaps;
        UseKept keep;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *paint = NULL;
        static UINT start[256];
        for (UINT i = 0; i < 256; i++) start[i] = i * 5 + 2;
        ID3D12Resource *fill = keep(upload_bytes(device, start, sizeof start));
        const D3D12_SHADER_BYTECODE code = USUAL_CODE(usual_vs_both);
        if (!fill || !c.open(device, 8) || !heaps.open(device, 17) || FAILED(device->CreateRootSignature(0, code.pShaderBytecode, code.BytecodeLength, IID_PPV_ARGS(&root)))) return line("usual_vertex_both", "setup failed");
        keep(root);
        const D3D12_INPUT_ELEMENT_DESC elements[] = { { "A", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 }, { "B", 0, DXGI_FORMAT_R32_UINT, 3, 0, D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1 } };
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, code, USUAL_CODE(usual_ps_both), wide);
        pso.InputLayout = { elements, 2 };
        const HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        if (!keep(paint)) return line("usual_vertex_both", "pipeline=%08lx", hr);
        for (UINT i = 0; i < 17; i++) {
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, v.Buffer = { i * 8, 8, 4, D3D12_BUFFER_SRV_FLAG_NONE };
            device->CreateShaderResourceView(fill, &v, D3D12_CPU_DESCRIPTOR_HANDLE{ heaps.shown->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * heaps.step });
        }
        c.cell(0);
        const D3D12_VERTEX_BUFFER_VIEW one = { fill->GetGPUVirtualAddress() + 800, 4, 4 }, two = { fill->GetGPUVirtualAddress() + 900, 4, 4 };
        c.list->IASetVertexBuffers(0, 1, &one), c.list->IASetVertexBuffers(3, 1, &two);
        c.list->SetGraphicsRootSignature(root);
        c.list->SetDescriptorHeaps(1, &heaps.shown);
        c.list->SetGraphicsRootDescriptorTable(0, heaps.gpu(0));
        c.list->SetPipelineState(paint);
        c.list->DrawInstanced(3, 1, 0, 0);
        if (c.run(device, "usual_vertex_both")) {
            const float *p = c.pixel(3, 3);
            line("usual_vertex_both", "a=%g b=%g last=%g sum=%g", p[0], p[1], p[2], p[3]);
        }
    }
}
// 按采样点跑的像素着色器：问采样点在哪、有几个；把插值挪到别的采样点、挪到格子上
static void usual_spots(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE ps; } cases[] = {
        { "usual_places", USUAL_CODE(usual_places) },
        { "usual_places_over", USUAL_CODE(usual_places_over) },
        { "usual_eval", USUAL_CODE(usual_eval) },
        { "usual_eval_middle", USUAL_CODE(usual_eval_middle) },
    };
    for (const auto &c : cases) {
        char said[300] = "";
        Many m;
        Usual u;
        UseKept keep;
        if (!m.open(device) || !u.open(device)) return line(c.name, "setup failed");
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(u.root, USUAL_CODE(usual_vs), c.ps, DXGI_FORMAT_R32G32B32A32_FLOAT);
        pso.SampleDesc.Count = 4;
        ID3D12PipelineState *paint = NULL;
        HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        ID3D12Resource *many = keep(make_resource(device, many_desc(2, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        ID3D12Resource *asked = keep(make_resource(device, many_desc(28, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!keep(paint) || !many || !asked) {
            line(c.name, "pipeline=%08lx", hr);
            continue;
        }
        const float black[4] = {};
        m.view(m.colors.at[0], many, DXGI_FORMAT_R32G32B32A32_FLOAT), m.view(m.colors.at[1], asked, DXGI_FORMAT_R8G8B8A8_UNORM);
        m.list->ClearRenderTargetView(m.colors.at[0], black, 0, NULL), m.list->ClearRenderTargetView(m.colors.at[1], black, 0, NULL);
        barrier(m.list, asked, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R8G8B8A8_UNORM, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DMS, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        device->CreateShaderResourceView(asked, &v, u.at(0));
        m.canvas(&m.colors.at[0], NULL);
        m.list->SetGraphicsRootSignature(u.root);
        u.bind(m.list, true, 0);
        m.list->SetPipelineState(paint);
        m.list->DrawInstanced(3, 1, 0, 0);
        barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        m.read(0, many, DXGI_FORMAT_R32G32B32A32_FLOAT);
        m.run();
        for (UINT s = 0; s < 4; s++) // 正好落在像素边上的：小数部分是 0 还是差一点到 1，两边都对
            for (UINT k = 0; k < 4; k++)
                if (m.values[0][s * 4 + k] >= 4090 && m.values[0][s * 4 + k] <= 4096 && c.name[6] == 'e') m.values[0][s * 4 + k] = 0;
        many_said(said, sizeof said, "", m.values[0], 4), m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
}

// 命令签名里画、算以外还带别的参数（ExecuteIndirect）：每条命令先换根常量、根地址、顶点和索引缓冲，再画、再算。
// 参数一回放在上传堆里，一回（名字带 _copied）放在显存里、同一条命令列表里才拷进去
// 好几个视口、裁剪框（RSSetViewports、RSSetScissorRects 一次能设 16 个），画的时候由着色器说这一个图元用第几个
static void many_viewports(ID3D12Device *device)
{
    UseKept keep;
    Submit gpu;
    enum { SIDE = 64, KINDS = 3 };
    D3D12_FEATURE_DATA_D3D12_OPTIONS options = {};
    device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, &options, sizeof options);
    line("info_views_feature", "any_shader=%d", options.VPAndRTArrayIndexFromAnyShaderFeedingRasterizerSupportedWithoutGSEmulation);
    ID3D12RootSignature *root = NULL;
    HRESULT hr = device->CreateRootSignature(0, vs_views_dxil, sizeof vs_views_dxil, IID_PPV_ARGS(&root));
    if (FAILED(hr) || !keep(root) || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return line("views", "setup failed %08lx", hr);
    ID3D12PipelineState *pipelines[KINDS] = {}; // 几何着色器说的、三个顶点说得不一样的、顶点着色器说的
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.PS = { ps_views_dxil, sizeof ps_views_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = UINT_MAX;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID, pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1, pso.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_UINT, pso.SampleDesc.Count = 1;
    char made[64] = "";
    for (int i = 0; i < KINDS; i++) {
        pso.VS = { i == 2 ? vs_views_plain_dxil : vs_views_dxil, i == 2 ? sizeof vs_views_plain_dxil : sizeof vs_views_dxil };
        pso.GS = {};
        if (i < 2) pso.GS = { i ? gs_views_mixed_dxil : gs_views_dxil, i ? sizeof gs_views_mixed_dxil : sizeof gs_views_dxil };
        hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipelines[i]));
        if (pipelines[i]) keep(pipelines[i]);
        snprintf(made + strlen(made), sizeof made - strlen(made), "%s%08lx", i ? " " : "", (unsigned long)hr);
    }
    pso.VS = { vs_views_none_dxil, sizeof vs_views_none_dxil }, pso.GS = {}, pso.PS = { ps_views_none_dxil, sizeof ps_views_none_dxil };
    ID3D12PipelineState *none = NULL; // 不说视口号的
    hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&none));
    line("views_pipelines", "%s %08lx", made, (unsigned long)hr);
    if (!keep(none)) return;
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = SIDE, desc.DepthOrArraySize = desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32G32B32A32_UINT, desc.SampleDesc.Count = 1, desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    ID3D12Resource *target = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET)),
                   *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, SIDE * SIDE * 16, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12DescriptorHeap *heap = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    ID3D12GraphicsCommandList *list = NULL;
    if (!target || !readback || FAILED(device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&heap))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
        return line("views", "resources failed");
    keep(heap), keep(list), list->Close();
    const D3D12_CPU_DESCRIPTOR_HANDLE rtv = heap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);

    // 画布分成 4 乘 4 格，第 i 个视口是第 i 格，深度范围各不相同；第 i 个裁剪框比那一格四边各小 2
    D3D12_VIEWPORT views[16];
    D3D12_RECT rects[16];
    UINT each[16];
    for (int i = 0; i < 16; i++) {
        const int x = i % 4 * 16, y = i / 4 * 16;
        views[i] = { (float)x, (float)y, 16, 16, i / 32.0f, (i + 1) / 32.0f };
        rects[i] = { x + 2, y + 2, x + 14, y + 14 };
        each[i] = i;
    }
    const auto play = [&](const char *name, int kind, const UINT *which, UINT instances, const std::function<void()> &set) {
        if (!pipelines[kind]) return line(name, "no pipeline");
        gpu.allocator->Reset(), list->Reset(gpu.allocator, pipelines[kind]);
        const auto state = [&] {
            list->SetPipelineState(pipelines[kind]), list->SetGraphicsRootSignature(root);
            list->SetGraphicsRoot32BitConstants(0, 16, which, 0);
            list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        };
        const float black[4] = {};
        list->ClearRenderTargetView(rtv, black, 0, NULL);
        list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
        state(), set(), state();
        list->DrawInstanced(3, instances, 0, 0);
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
        from.pResource = target, from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        to.pResource = readback, to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        to.PlacedFootprint.Footprint = { DXGI_FORMAT_R32G32B32A32_UINT, SIDE, SIDE, 1, SIDE * 16 };
        list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : 1;
        const UINT *pixels = NULL;
        std::string text;
        if (!waited && SUCCEEDED(readback->Map(0, NULL, (void **)&pixels))) {
            struct Seen { UINT view, z, count, left, top, right, bottom; };
            std::map<UINT, Seen> seen; // 哪个实例画的，在哪一块
            for (UINT y = 0; y < SIDE; y++)
                for (UINT x = 0; x < SIDE; x++) {
                    const UINT *p = pixels + (y * SIDE + x) * 4;
                    if (!p[3]) continue;
                    Seen &one = seen.emplace(p[0] - 1, Seen { p[1], p[2], 0, x, y, x, y }).first->second;
                    one.count++, one.left = std::min(one.left, x), one.top = std::min(one.top, y), one.right = std::max(one.right, x), one.bottom = std::max(one.bottom, y);
                }
            for (const auto &one : seen) {
                char part[96];
                const Seen &s = one.second;
                snprintf(part, sizeof part, " %u:%x,%u-%u,%u-%u,%ux%x", one.first, s.view, s.left, s.right, s.top, s.bottom, s.count, s.z);
                text += part;
            }
            readback->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu%s removed=%08lx", (unsigned long)closed, (unsigned long)waited, text.empty() ? " nothing" : text.c_str(), (unsigned long)device->GetDeviceRemovedReason());
    };
    const auto sets = [&](UINT count, UINT scissors) { return [&, count, scissors] { list->RSSetViewports(count, views), list->RSSetScissorRects(scissors, rects); }; };
    static const char *kinds[] = { "gs", "mixed", "vs" };
    for (int kind = 0; kind < KINDS; kind++) {
        const auto ask = [&](const char *what, const std::function<void()> &set) {
            char name[64];
            snprintf(name, sizeof name, "views_%s_%s", kinds[kind], what);
            play(name, kind, each, 16, set);
        };
        ask("all", sets(16, 16));
        ask("four", sets(4, 4));
        ask("one", sets(1, 1));
        if (kind == 1) continue;
        ask("scissors_fewer", sets(16, 4));
        ask("scissors_more", sets(4, 16));
        ask("shrunk", [&] { sets(16, 16)(), sets(4, 4)(); });
        ask("views_shrunk", [&] { sets(16, 16)(), list->RSSetViewports(4, views); });
        ask("scissors_shrunk", [&] { sets(16, 16)(), list->RSSetScissorRects(4, rects); });
        ask("views_zero", [&] { sets(16, 16)(), list->RSSetViewports(0, NULL); });
        ask("scissors_zero", [&] { sets(16, 16)(), list->RSSetScissorRects(0, NULL); });
        ask("views_unset", [&] { list->RSSetScissorRects(16, rects); });
        ask("scissors_unset", [&] { list->RSSetViewports(16, views); });
        ask("cleared", [&] { sets(16, 16)(), list->ClearState(pipelines[kind]), list->OMSetRenderTargets(1, &rtv, FALSE, NULL); });
        // 同一趟里先画了别的：不说视口号的管线；只设着四个视口的时候
        const auto draw = [&](UINT instances) { list->DrawInstanced(3, instances, 0, 0); };
        ask("switch", [&] { sets(16, 16)(), list->SetPipelineState(none), draw(1); });
        ask("switch_back", [&] { sets(16, 16)(), draw(16), list->SetPipelineState(none), draw(1), list->RSSetViewports(4, views); });
        ask("grow", [&] { sets(4, 16)(), draw(4), list->RSSetViewports(16, views); });
        // 裁剪框个个是整张画布，视口只设了几个、一个没设
        const auto wide = [&] { D3D12_RECT whole[16]; std::fill(whole, whole + 16, D3D12_RECT { 0, 0, SIDE, SIDE }); list->RSSetScissorRects(16, whole); };
        ask("wide", [&] { list->RSSetViewports(16, views), wide(); });
        ask("wide_shrunk", [&] { list->RSSetViewports(16, views), wide(), list->RSSetViewports(4, views); });
        ask("wide_unset", [&] { wide(); });
        ask("grow_scissors", [&] { sets(16, 4)(), draw(4), list->RSSetScissorRects(16, rects); });
        static const UINT far_ones[] = { 5, 15, 16, 17, 31, 32, 0x10000, 0x7fffffff, 0x80000000u, 0xffffffffu };
        for (UINT one : far_ones) {
            UINT which[16] = { one };
            char name[64];
            // 顶点着色器自己说、又过了界的：软件渲染器画成 96 个像素、深度也不是哪一个视口的。功能规格「Viewport」写明过了界的当 0，照规格，这几行只记不比
            snprintf(name, sizeof name, "%sviews_%s_index_%x", kind == 2 && one > 15 ? "info_" : "", kinds[kind], one);
            play(name, kind, which, 1, sets(16, 16));
        }
    }

    // 顶点着色器自己说画到第几层：三层的画布，低 16 位是层号，高 16 位是视口号
    ID3D12PipelineState *layered = NULL;
    pso.VS = { vs_layers_dxil, sizeof vs_layers_dxil }, pso.GS = {}, pso.PS = { ps_layers_dxil, sizeof ps_layers_dxil };
    hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&layered));
    enum { LAYERS = 3 };
    desc.DepthOrArraySize = LAYERS;
    ID3D12Resource *deep = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET)),
                   *all = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, SIDE * SIDE * 16 * LAYERS, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (!keep(layered) || !deep || !all) return line("views_layers", "setup failed %08lx", hr);
    const auto spread = [&](const char *name, UINT first, UINT layers, const std::vector<UINT> &said) { // 视图从第 first 层起看 layers 层
        D3D12_RENDER_TARGET_VIEW_DESC part = {};
        part.Format = DXGI_FORMAT_R32G32B32A32_UINT, part.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
        gpu.allocator->Reset(), list->Reset(gpu.allocator, layered);
        const float black[4] = {};
        part.Texture2DArray.ArraySize = LAYERS;
        device->CreateRenderTargetView(deep, &part, rtv);
        list->ClearRenderTargetView(rtv, black, 0, NULL);
        part.Texture2DArray.FirstArraySlice = first, part.Texture2DArray.ArraySize = layers;
        device->CreateRenderTargetView(deep, &part, rtv);
        list->OMSetRenderTargets(1, &rtv, FALSE, NULL);
        list->SetGraphicsRootSignature(root), list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        UINT which[16] = {};
        std::copy(said.begin(), said.end(), which);
        list->SetGraphicsRoot32BitConstants(0, 16, which, 0);
        sets(16, 16)();
        list->DrawInstanced(3, (UINT)said.size(), 0, 0);
        barrier(list, deep, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        for (UINT i = 0; i < LAYERS; i++) {
            D3D12_TEXTURE_COPY_LOCATION from = {}, to = {};
            from.pResource = deep, from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, from.SubresourceIndex = i;
            to.pResource = all, to.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            to.PlacedFootprint.Offset = i * SIDE * SIDE * 16, to.PlacedFootprint.Footprint = { DXGI_FORMAT_R32G32B32A32_UINT, SIDE, SIDE, 1, SIDE * 16 };
            list->CopyTextureRegion(&to, 0, 0, 0, &from, NULL);
        }
        barrier(list, deep, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : 1;
        const UINT *pixels = NULL;
        std::string text;
        if (!waited && SUCCEEDED(all->Map(0, NULL, (void **)&pixels))) {
            std::map<std::array<UINT, 5>, UINT> seen; // 画到第几层、哪个实例、读到的层号、读到的视口号、深度：几个像素
            for (UINT i = 0; i < LAYERS * SIDE * SIDE; i++)
                if (pixels[i * 4 + 3]) seen[{ i / (SIDE * SIDE), pixels[i * 4] - 1, pixels[i * 4 + 1], pixels[i * 4 + 3] - 1, pixels[i * 4 + 2] }]++;
            for (const auto &one : seen) {
                char part_text[96];
                snprintf(part_text, sizeof part_text, " %u:%u,%x,%x,%ux%x", one.first[0], one.first[1], one.first[2], one.first[3], one.second, one.first[4]);
                text += part_text;
            }
            all->Unmap(0, NULL);
        }
        line(name, "close=%08lx wait=%lu%s removed=%08lx", (unsigned long)closed, (unsigned long)waited, text.empty() ? " nothing" : text.c_str(), (unsigned long)device->GetDeviceRemovedReason());
    };
    spread("views_layers_each", 0, LAYERS, { 0, 1, 2 });
    spread("views_layers_both", 0, LAYERS, { 0x50000, 0x30001, 0xf0002, 0x90001 });
    spread("views_layers_part", 1, 2, { 0, 1 });
    spread("views_layers_single", 2, 1, { 0 });
    spread("views_layers_over", 0, LAYERS, { 3 });
    spread("views_layers_far", 0, LAYERS, { 0x8000ffff });
    spread("views_layers_part_over", 1, 2, { 2 });
}

// ---- 曲面细分：外壳、域着色器 ----
// 一张画 64 块，每块画在自己那一格里（shaders/tess.hlsl），一格一个哈希：点在哪、怎么连、领头的是谁都在里头。
// 细分器本身照真 Windows 倒出来的数全量核对过（v5-87），这里考的是整条路：两种字节码、各种画法、两个阶段的资源、建管线时的规矩
static void tessellation(ID3D12Device *device)
{
    UseKept keep;
    Submit gpu;
    enum { ACROSS = 8, CELL = 72, SIDE = ACROSS * CELL, LAYERS = 3, SETS = 4 };
    ID3D12RootSignature *root = NULL, *bump_root = NULL;
    HRESULT hr = device->CreateRootSignature(0, vs_none_dxil, sizeof vs_none_dxil, IID_PPV_ARGS(&root));
    const HRESULT hr_bump = device->CreateRootSignature(0, hs_bump_dxil, sizeof hs_bump_dxil, IID_PPV_ARGS(&bump_root));
    line("tess_roots", "%08lx %08lx", (unsigned long)hr, (unsigned long)hr_bump);
    if (!keep(root) || !keep(bump_root) || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return;

    // 细分数：整的和几条边不一样的、带小数的、出格的（0、负数、NaN、无穷、太大、小得不正规的）、随便挑的
    static const float nan = NAN, inf = INFINITY;
    static const float chosen[][6] = {
        { 1, 1, 1, 1, 1, 1 }, { 2, 2, 2, 2, 2, 2 }, { 3, 3, 3, 3, 3, 3 }, { 4, 4, 4, 4, 4, 4 }, { 5, 5, 5, 5, 5, 5 }, { 7, 7, 7, 7, 7, 7 }, { 8, 8, 8, 8, 8, 8 }, { 64, 64, 64, 64, 64, 64 },
        { 63, 63, 63, 63, 63, 63 }, { 1, 2, 3, 4, 5, 6 }, { 4, 3, 2, 1, 1, 1 }, { 1, 1, 1, 1, 5, 1 }, { 1, 1, 1, 1, 1, 5 }, { 1, 1, 1, 1, 64, 1 }, { 1, 1, 1, 1, 1, 64 }, { 64, 1, 64, 1, 3, 3 },
        { 1.5f, 1.5f, 1.5f, 1.5f, 1.5f, 1.5f }, { 2.5f, 2.5f, 2.5f, 2.5f, 2.5f, 2.5f }, { 1.0001f, 1.0001f, 1.0001f, 1.0001f, 1.0001f, 1.0001f }, { 2.0001f, 2.0001f, 2.0001f, 2.0001f, 2.0001f, 2.0001f },
        { 3.999f, 3.999f, 3.999f, 3.999f, 3.999f, 3.999f }, { 4.0001f, 4.0001f, 4.0001f, 4.0001f, 4.0001f, 4.0001f }, { 1.5f, 2.5f, 3.5f, 4.5f, 5.5f, 6.5f }, { 9.3f, 1, 17.7f, 2, 30.2f, 11.1f },
        { 61.5f, 62.5f, 63.5f, 60.1f, 63.9f, 62.2f }, { 1, 1, 1, 1.25f, 1, 1 }, { 1, 1, 1, 1, 1.25f, 1 }, { 1, 1, 1, 1, 1, 1.25f }, { 6.25f, 6.75f, 7.25f, 7.75f, 8.25f, 8.75f }, { 33, 32, 31, 30, 29, 28 },
        { 16.5f, 16, 15.5f, 15, 14.5f, 14 }, { 2, 2.000001f, 3, 3.000001f, 4, 4.000001f },
        { 0, 3, 3, 3, 3, 3 }, { 3, 0, 3, 3, 3, 3 }, { 3, 3, 3, 0, 3, 3 }, { -1, 3, 3, 3, 3, 3 }, { nan, 3, 3, 3, 3, 3 }, { 3, 3, nan, 3, 3, 3 }, { 3, 3, 3, 3, nan, 3 }, { 3, 3, 3, 3, 3, nan },
        { inf, 3, 3, 3, 3, 3 }, { -inf, 3, 3, 3, 3, 3 }, { 3, 3, 3, 3, inf, 2 }, { 65, 100, 1000, 1e10f, 3, 3 }, { 3, 3, 3, 3, 65, 1e10f }, { 1e-40f, 3, 3, 3, 3, 3 }, { 1e-20f, 1e-20f, 1e-20f, 1e-20f, 1, 1 }, { 0.5f, 0.1f, 0.9f, 0.3f, 0.5f, 0.1f },
        { 3, 3, 3, 3, 0, 0 }, { 3, 3, 3, 3, -5, 2 }, { 3, 3, 3, 3, -inf, 1e-40f },
    };
    const UINT count = sizeof chosen / sizeof *chosen;
    ID3D12Resource *factors = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 64 * 32, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    float *to = NULL;
    if (!factors || FAILED(factors->Map(0, NULL, (void **)&to))) return line("tess", "no buffer");
    UINT seed = 12345;
    for (UINT i = 0; i < 64; i++)
        for (UINT k = 0; k < 8; k++) {
            seed = seed * 1664525 + 1013904223;
            to[i * 8 + k] = k >= 6 ? 0 : i < count ? chosen[i][k] : (float)(1 + (seed >> 16) % 160 / (i & 1 ? 8.0 : 1.0));
        }
    factors->Unmap(0, NULL);

    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    desc.Width = desc.Height = SIDE, desc.DepthOrArraySize = LAYERS, desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32G32B32A32_UINT, desc.SampleDesc.Count = 1, desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    ID3D12Resource *target = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET)),
                   *readback = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, (UINT64)SIDE * SIDE * 16 * LAYERS, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)),
                   *counted = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    ID3D12DescriptorHeap *targets = NULL, *views = NULL;
    D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 2, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&targets));
    heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 4, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&views));
    ID3D12QueryHeap *queries = NULL;
    const D3D12_QUERY_HEAP_DESC query_desc = { D3D12_QUERY_HEAP_TYPE_OCCLUSION, 1, 0 };
    device->CreateQueryHeap(&query_desc, IID_PPV_ARGS(&queries));
    ID3D12GraphicsCommandList *list = NULL;
    device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list));
    if (!keep(targets) || !keep(views) || !keep(queries) || !keep(list) || !target || !readback || !counted) return line("tess", "resources failed");
    list->Close();
    D3D12_RENDER_TARGET_VIEW_DESC flat = {}, layered = {};
    flat.Format = layered.Format = desc.Format, flat.ViewDimension = layered.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
    flat.Texture2DArray.ArraySize = 1, layered.Texture2DArray.ArraySize = LAYERS;
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = targets->GetCPUDescriptorHandleForHeapStart(), rtv_all = rtv;
    rtv_all.ptr += device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    device->CreateRenderTargetView(target, &flat, rtv), device->CreateRenderTargetView(target, &layered, rtv_all);

    static const D3D12_INPUT_ELEMENT_DESC elements[] = { { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
                                                         { "TINT", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 } };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    const auto fresh = [&] {
        pso = {};
        pso.pRootSignature = root;
        pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pso.SampleMask = UINT_MAX;
        pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID, pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE, pso.RasterizerState.DepthClipEnable = TRUE;
        pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH;
        pso.NumRenderTargets = 1, pso.RTVFormats[0] = desc.Format, pso.SampleDesc.Count = 1;
    };
    const auto build = [&](HRESULT *result = NULL) {
        ID3D12PipelineState *made = NULL;
        const HRESULT built = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&made));
        if (result) *result = built;
        return keep(made);
    };
#define CODE(name) D3D12_SHADER_BYTECODE { name, sizeof name }
    // 画一回：set 里换状态、画；答每一格的哈希，一行 16 格
    const auto play = [&](const char *name, ID3D12PipelineState *pipeline, ID3D12RootSignature *with, UINT points, bool all, const std::function<void()> &draw, const std::function<void(const UINT *)> &look = nullptr) {
        if (!pipeline) return line(name, "no pipeline");
        const UINT layers = all ? (UINT)LAYERS : 1;
        gpu.allocator->Reset(), list->Reset(gpu.allocator, pipeline);
        const float black[4] = {};
        const D3D12_VIEWPORT view = { 0, 0, SIDE, SIDE, 0, 1 };
        const D3D12_RECT rect = { 0, 0, SIDE, SIDE };
        list->ClearRenderTargetView(rtv_all, black, 0, NULL);
        list->OMSetRenderTargets(1, all ? &rtv_all : &rtv, FALSE, NULL);
        list->RSSetViewports(1, &view), list->RSSetScissorRects(1, &rect);
        list->SetGraphicsRootSignature(with);
        const struct { UINT across; float side, full; UINT shift, more[4]; } told = { ACROSS, CELL, SIDE, 0, {} };
        list->SetGraphicsRoot32BitConstants(0, 8, &told, 0);
        if (with == root) list->SetGraphicsRootShaderResourceView(1, factors->GetGPUVirtualAddress()), list->SetGraphicsRootUnorderedAccessView(2, 0);
        list->IASetPrimitiveTopology((D3D_PRIMITIVE_TOPOLOGY)(D3D_PRIMITIVE_TOPOLOGY_1_CONTROL_POINT_PATCHLIST + points - 1));
        draw();
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        for (UINT l = 0; l < layers; l++) {
            D3D12_TEXTURE_COPY_LOCATION from = {}, into = {};
            from.pResource = target, from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, from.SubresourceIndex = l;
            into.pResource = readback, into.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            into.PlacedFootprint.Offset = (UINT64)l * SIDE * SIDE * 16;
            into.PlacedFootprint.Footprint = { desc.Format, SIDE, SIDE, 1, SIDE * 16 };
            list->CopyTextureRegion(&into, 0, 0, 0, &from, NULL);
        }
        barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : 1;
        const UINT *pixels = NULL;
        if (waited || FAILED(readback->Map(0, NULL, (void **)&pixels)))
            return line(name, "close=%08lx wait=%lu removed=%08lx", (unsigned long)closed, (unsigned long)waited, (unsigned long)device->GetDeviceRemovedReason());
        if (look) return look(pixels), readback->Unmap(0, NULL);
        for (UINT l = 0; l < layers; l++)
            for (UINT part = 0; part < 4; part++) {
                std::string text;
                UINT painted = 0;
                for (UINT cell = part * 16; cell < part * 16 + 16; cell++) {
                    UINT hash = 2166136261u, here = 0;
                    for (UINT y = 0; y < CELL; y++) {
                        const UINT *row = pixels + ((UINT64)l * SIDE * SIDE + (cell / ACROSS * CELL + y) * SIDE + cell % ACROSS * CELL) * 4;
                        hash = fnv(row, CELL * 16, hash);
                        for (UINT x = 0; x < CELL; x++) here += row[x * 4 + 3] != 0;
                    }
                    char one[16];
                    snprintf(one, sizeof one, here ? " %08x" : " -", hash);
                    text += one, painted += here;
                }
                if (!painted && part) continue;
                char full[96];
                snprintf(full, sizeof full, all ? "%s_%u_layer%u" : "%s_%u", name, part, l);
                line(full, "%u%s", painted, text.c_str());
            }
        readback->Unmap(0, NULL);
    };

    // 细分器：各种域、分法、铺法
    struct Kind { const char *name; D3D12_SHADER_BYTECODE vs, hs, ds, ps; };
    static const Kind kinds[] = {
        { "tess_quad_odd", CODE(vs_none_dxil), CODE(hs_quad_3_dxil), CODE(ds_quad_dxil), CODE(ps_none_dxil) },
        { "tess_tri_odd", CODE(vs_none_dxil), CODE(hs_tri_3_dxil), CODE(ds_tri_dxil), CODE(ps_none_dxil) },
        { "tess_quad_max", CODE(vs_none_dxil), CODE(hs_quad_max_dxil), CODE(ds_quad_dxil), CODE(ps_none_dxil) },
        { "tess_tri_max", CODE(vs_none_dxil), CODE(hs_tri_max_dxil), CODE(ds_tri_dxil), CODE(ps_none_dxil) },
#define OLD(name, hull, domain) { "tess_old_" name, CODE(old_vs_none_dxbc), CODE(old_hs_##hull##_dxbc), CODE(old_ds_##domain##_dxbc), CODE(old_ps_none_dxbc) }
        OLD("quad_whole", quad_1, quad), OLD("quad_pow2", quad_2, quad), OLD("quad_odd", quad_3, quad), OLD("quad_even", quad_4, quad), OLD("quad_ccw", quad_ccw, quad),
        OLD("quad_points", quad_points, quad_points), OLD("quad_max", quad_max, quad),
        OLD("tri_whole", tri_1, tri), OLD("tri_pow2", tri_2, tri), OLD("tri_odd", tri_3, tri), OLD("tri_even", tri_4, tri), OLD("tri_ccw", tri_ccw, tri),
        OLD("tri_points", tri_points, tri_points), OLD("tri_max", tri_max, tri),
        // 等值线：真 Windows 的软件渲染器几乎一条都不画（D3D11 也一样，直接画的线倒是好的），只记不比
        { "info_tess_old_lines_whole", CODE(old_vs_none_dxbc), CODE(old_hs_lines_1_dxbc), CODE(old_ds_lines_dxbc), CODE(old_ps_none_dxbc) },
        { "info_tess_old_lines_odd", CODE(old_vs_none_dxbc), CODE(old_hs_lines_3_dxbc), CODE(old_ds_lines_dxbc), CODE(old_ps_none_dxbc) },
#undef OLD
    };
    const auto all_blocks = [&] { list->DrawInstanced(64, 1, 0, 0); };
    for (const Kind &kind : kinds) {
        fresh();
        pso.VS = kind.vs, pso.HS = kind.hs, pso.DS = kind.ds, pso.PS = kind.ps;
        play(kind.name, build(&hr), root, 1, false, all_blocks);
    }
    // 控制点原样递过去的：外壳着色器里只有给整块面算数的那个函数
    const Kind passing[] = {
        { "tess_pass", CODE(vs_none_dxil), CODE(hs_pass_dxil), CODE(ds_pass_dxil), CODE(ps_none_dxil) },
        { "tess_old_pass", CODE(old_vs_none_dxbc), CODE(old_hs_pass_dxbc), CODE(old_ds_pass_dxbc), CODE(old_ps_none_dxbc) },
    };
    for (const Kind &kind : passing) {
        fresh();
        pso.VS = kind.vs, pso.HS = kind.hs, pso.DS = kind.ds, pso.PS = kind.ps;
        play(kind.name, build(&hr), root, 3, false, [&] { list->DrawInstanced(192, 1, 0, 0); });
    }
    // 显卡刚算出来的细分数：画的要等前面的计算写完，后面的计算要等画的读完
    ID3D12Resource *own = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 64 * 32, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
    D3D12_COMPUTE_PIPELINE_STATE_DESC writer = {};
    writer.pRootSignature = root, writer.CS = CODE(cs_factors_dxil);
    ID3D12PipelineState *writes = NULL;
    device->CreateComputePipelineState(&writer, IID_PPV_ARGS(&writes));
    if (!keep(writes) || !own) return line("tess_own", "resources failed");
    fresh();
    pso.VS = kinds[0].vs, pso.HS = kinds[0].hs, pso.DS = kinds[0].ds, pso.PS = kinds[0].ps;
    ID3D12PipelineState *reads = build(&hr);
    play("tess_own", reads, root, 1, false, [&] {
        const auto write = [&](UINT turns, UINT flat) {
            const UINT told[] = { turns, flat };
            list->SetPipelineState(writes), list->SetComputeRootSignature(root);
            list->SetComputeRoot32BitConstants(0, 2, told, 4);
            list->SetComputeRootShaderResourceView(1, factors->GetGPUVirtualAddress()), list->SetComputeRootUnorderedAccessView(2, own->GetGPUVirtualAddress());
            list->Dispatch(2, 1, 1);
        };
        write(60000, 0);
        barrier(list, own, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        list->SetPipelineState(reads), list->SetGraphicsRootShaderResourceView(1, own->GetGPUVirtualAddress());
        list->DrawInstanced(64, 1, 0, 0);
        barrier(list, own, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        write(0, 1);
    });
    // 正反面：顺时针铺的、逆时针铺的各剔一面
    for (int i = 0; i < 4; i++) {
        fresh();
        pso.VS = CODE(old_vs_none_dxbc), pso.DS = CODE(old_ds_quad_dxbc), pso.PS = CODE(old_ps_none_dxbc);
        if (i & 1) pso.HS = CODE(old_hs_quad_ccw_dxbc);
        else pso.HS = CODE(old_hs_quad_1_dxbc);
        pso.RasterizerState.CullMode = i & 2 ? D3D12_CULL_MODE_FRONT : D3D12_CULL_MODE_BACK;
        static const char *names[] = { "tess_cull_back_cw", "tess_cull_back_ccw", "tess_cull_front_cw", "tess_cull_front_ccw" };
        play(names[i], build(), root, 1, false, [&] { list->DrawInstanced(4, 1, 0, 0); });
    }
    // 写全的：三个控制点进、四个出
    enum { POINTS = 96 };
    ID3D12Resource *vertices = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, POINTS * 28 + 1024 + 1400, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    BYTE *bytes = NULL;
    if (!vertices || FAILED(vertices->Map(0, NULL, (void **)&bytes))) return line("tess_rich", "no buffer");
    for (UINT i = 0; i < POINTS; i++) {
        const float one[7] = { i * 0.5f, i * 3.0f - 7, 100.0f - i, i * 0.25f, (i % 7) * 0.5f, i * -1.5f, (float)i };
        memcpy(bytes + i * 28, one, sizeof one);
    }
    WORD *indices = (WORD *)(bytes + POINTS * 28); // 60 个索引；第二份里夹着断开值
    for (UINT i = 0; i < 60; i++) indices[i] = (WORD)((i * 7 + 3) % 60), indices[64 + i] = i == 4 || i == 5 || i == 11 || i == 21 || i == 40 ? 0xffff : (WORD)(i % 30);
    // 700 个索引，每 14 个里只凑得成一块面：断开的多，要列成表找的那条路
    for (UINT i = 0; i < 700; i++) indices[512 + i] = 0x3233 >> (i % 14) & 1 ? 0xffff : (WORD)((i * 5 + 1) % POINTS);
    UINT *arguments = (UINT *)(bytes + POINTS * 28 + 256);
    static const UINT draws[] = { 9, 2, 3, 1, 6, 1, 12, 0, 0, 3, 0, 0, /* 带索引 */ 9, 2, 3, 5, 1, 12, 1, 6, 0, 0 };
    memcpy(arguments, draws, sizeof draws);
    vertices->Unmap(0, NULL);
    const D3D12_VERTEX_BUFFER_VIEW stream = { vertices->GetGPUVirtualAddress(), POINTS * 28, 28 };
    const D3D12_INDEX_BUFFER_VIEW plain = { vertices->GetGPUVirtualAddress() + POINTS * 28, 120, DXGI_FORMAT_R16_UINT }, cut = { plain.BufferLocation + 128, 120, DXGI_FORMAT_R16_UINT },
                                  sparse = { plain.BufferLocation + 1024, 1400, DXGI_FORMAT_R16_UINT };
    ID3D12CommandSignature *signatures[2] = {};
    for (int i = 0; i < 2; i++) {
        D3D12_INDIRECT_ARGUMENT_DESC argument = {};
        argument.Type = i ? D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED : D3D12_INDIRECT_ARGUMENT_TYPE_DRAW;
        const D3D12_COMMAND_SIGNATURE_DESC signature = { i ? 20u : 16u, 1, &argument, 0 };
        device->CreateCommandSignature(&signature, NULL, IID_PPV_ARGS(&signatures[i]));
        keep(signatures[i]);
    }
    for (int old = 0; old < 2; old++) {
        fresh();
        pso.InputLayout = { elements, 2 };
        if (old) pso.VS = CODE(old_vs_rich_dxbc), pso.HS = CODE(old_hs_rich_dxbc), pso.DS = CODE(old_ds_rich_dxbc), pso.PS = CODE(old_ps_rich_dxbc);
        else pso.VS = CODE(vs_rich_dxil), pso.HS = CODE(hs_rich_dxil), pso.DS = CODE(ds_rich_dxil), pso.PS = CODE(ps_rich_dxil);
        HRESULT results[3];
        ID3D12PipelineState *rich = build(&results[0]);
        pso.IBStripCutValue = D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_0xFFFF;
        ID3D12PipelineState *cutting = build(&results[1]);
        pso.IBStripCutValue = D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED;
        if (old) pso.DS = CODE(old_ds_rich_far_dxbc), pso.PS = CODE(old_ps_rich_far_dxbc);
        else pso.DS = CODE(ds_rich_far_dxil), pso.PS = CODE(ps_rich_far_dxil);
        ID3D12PipelineState *far_one = build(&results[2]);
        const std::string before = old ? "tess_old_rich" : "tess_rich";
        line((before + "_made").c_str(), "%08lx %08lx %08lx", (unsigned long)results[0], (unsigned long)results[1], (unsigned long)results[2]);
        const auto ask = [&](const char *what, ID3D12PipelineState *pipeline, bool all, const std::function<void()> &draw) {
            play((before + what).c_str(), pipeline, root, 3, all, [&] { list->IASetVertexBuffers(0, 1, &stream), draw(); });
        };
        const auto shift = [&](UINT by) { list->SetGraphicsRoot32BitConstant(0, by, 3); };
        ask("", rich, false, [&] { list->DrawInstanced(48, 1, 0, 0); });
        ask("_shift", rich, false, [&] { shift(1), list->DrawInstanced(24, 1, 6, 0), shift(2), list->DrawInstanced(24, 1, 6, 4); });
        ask("_instances", rich, false, [&] { list->DrawInstanced(18, 3, 2, 1); });
        ask("_partial", rich, false, [&] { list->DrawInstanced(14, 1, 0, 0); });
        ask("_too_few", rich, false, [&] { list->DrawInstanced(2, 1, 0, 0); });
        ask("_indexed", rich, false, [&] { list->IASetIndexBuffer(&plain), list->DrawIndexedInstanced(48, 1, 6, 5, 0); });
        ask("_indexed_instances", rich, false, [&] { list->IASetIndexBuffer(&plain), list->DrawIndexedInstanced(12, 4, 0, -2, 2); });
        ask("_before", rich, false, [&] { list->IASetIndexBuffer(&plain), list->DrawIndexedInstanced(9, 1, 0, -60, 0); }); // 顶点号是负的，最后一个正好是 -1
        ask("_past_end", rich, false, [&] { list->IASetIndexBuffer(&plain), list->DrawIndexedInstanced(12, 1, 54, 80, 0); });
        ask("_cut", cutting, false, [&] { list->IASetIndexBuffer(&cut), list->DrawIndexedInstanced(60, 1, 0, 0, 0); });
        ask("_cut_instances", cutting, false, [&] { list->IASetIndexBuffer(&cut), list->DrawIndexedInstanced(24, 2, 2, 1, 0); });
        ask("_cut_many", cutting, false, [&] { list->IASetIndexBuffer(&sparse), list->DrawIndexedInstanced(700, 1, 0, 0, 0); });
        ask("_indirect", rich, false, [&] { list->ExecuteIndirect(signatures[0], 3, vertices, POINTS * 28 + 256, NULL, 0); });
        ask("_indirect_indexed", rich, false, [&] { list->IASetIndexBuffer(&plain), list->ExecuteIndirect(signatures[1], 2, vertices, POINTS * 28 + 256 + 48, NULL, 0); });
        ask("_far", far_one, true, [&] { list->DrawInstanced(48, 1, 0, 0); });
        // 域着色器拿到的每个数原样出来：四个控制点各 13 个，整块面的 24 个；一行是头四块面。最后三个只记不比（tess.hlsl 的 seen）
        if (old) pso.DS = CODE(old_ds_rich_raw_dxbc), pso.PS = CODE(old_ps_rich_raw_dxbc);
        else pso.DS = CODE(ds_rich_raw_dxil), pso.PS = CODE(ps_rich_raw_dxil);
        ID3D12PipelineState *raw = build(&hr);
        for (UINT first = 0; first < 76; first += 16) {
            const auto show = [&] {
                list->IASetVertexBuffers(0, 1, &stream);
                for (UINT k = 0; k < 16; k++) list->SetGraphicsRoot32BitConstant(0, first + k, 4), list->SetGraphicsRoot32BitConstant(0, k * 4, 5), list->DrawInstanced(12, 1, 0, 0);
            };
            play(old ? "tess_old_rich_raw" : "tess_rich_raw", raw, root, 3, false, show, [&](const UINT *pixels) {
                for (UINT k = 0; k < 16 && first + k < 76; k++) {
                    UINT got[4];
                    for (UINT i = 0; i < 4; i++) {
                        const UINT cell = k * 4 + i;
                        got[i] = pixels[((cell / ACROSS * CELL + CELL / 2) * SIDE + cell % ACROSS * CELL + CELL / 2) * 4 + 2];
                    }
                    char full[64];
                    snprintf(full, sizeof full, "%s%s_%02u", first + k >= 73 ? "info_" : "", old ? "tess_old_rich_raw" : "tess_rich_raw", first + k);
                    line(full, "%08x %08x %08x %08x", got[0], got[1], got[2], got[3]);
                }
            });
        }
    }

    // 两个阶段各有各的贴图、缓冲：寄存器号一样，可见范围不一样
    ID3D12Resource *maps[2] = {}, *lines[2] = {};
    D3D12_CPU_DESCRIPTOR_HANDLE view = views->GetCPUDescriptorHandleForHeapStart();
    const UINT step = device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    gpu.allocator->Reset(), list->Reset(gpu.allocator, NULL);
    for (int i = 0; i < 2; i++) {
        D3D12_RESOURCE_DESC map = desc;
        map.Width = i ? 16 : 8, map.Height = i ? 8 : 4, map.DepthOrArraySize = 1, map.MipLevels = i ? 1 : 3, map.Format = DXGI_FORMAT_R32_FLOAT, map.Flags = D3D12_RESOURCE_FLAG_NONE;
        maps[i] = keep(make_resource(device, map, D3D12_RESOURCE_STATE_COPY_DEST));
        lines[i] = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, 256 * 32, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
        BYTE *into = NULL;
        if (!maps[i] || !lines[i] || FAILED(lines[i]->Map(0, NULL, (void **)&into))) return line("tess_bump", "resources failed");
        const UINT rows = i ? 7 : 5;
        for (UINT k = 0; k < rows * 4; k++) ((float *)into)[k] = (float)(int)(k * 3 % 11) - 4 + i * 100;
        for (UINT y = 0; y < 8; y++)
            for (UINT x = 0; x < 16; x++) ((float *)(into + 1024 + y * 256))[x] = (float)((x * 5 + y * 3 + i) % 16) / 16;
        lines[i]->Unmap(0, NULL);
        D3D12_TEXTURE_COPY_LOCATION from = {}, into_map = {};
        from.pResource = lines[i], from.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        from.PlacedFootprint.Offset = 1024, from.PlacedFootprint.Footprint = { map.Format, (UINT)map.Width, map.Height, 1, 256 };
        into_map.pResource = maps[i], into_map.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        list->CopyTextureRegion(&into_map, 0, 0, 0, &from, NULL);
        barrier(list, maps[i], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE);
        device->CreateShaderResourceView(maps[i], NULL, view), view.ptr += step;
        D3D12_SHADER_RESOURCE_VIEW_DESC rows_view = {};
        rows_view.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, rows_view.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        rows_view.Buffer.NumElements = rows, rows_view.Buffer.StructureByteStride = 16;
        device->CreateShaderResourceView(lines[i], &rows_view, view), view.ptr += step;
    }
    list->Close();
    gpu.run(list);
    for (int old = 0; old < 2; old++) {
        fresh();
        pso.pRootSignature = bump_root;
        if (old) pso.VS = CODE(old_vs_none_dxbc), pso.HS = CODE(old_hs_bump_dxbc), pso.DS = CODE(old_ds_bump_dxbc), pso.PS = CODE(old_ps_none_dxbc);
        else pso.VS = CODE(vs_none_dxil), pso.HS = CODE(hs_bump_dxil), pso.DS = CODE(ds_bump_dxil), pso.PS = CODE(ps_none_dxil);
        play(old ? "tess_old_bump" : "tess_bump", build(&hr), bump_root, 1, false, [&] {
            list->SetDescriptorHeaps(1, &views);
            D3D12_GPU_DESCRIPTOR_HANDLE table = views->GetGPUDescriptorHandleForHeapStart();
            list->SetGraphicsRootDescriptorTable(1, table), table.ptr += 2 * step;
            list->SetGraphicsRootDescriptorTable(2, table);
            list->DrawInstanced(40, 1, 3, 0);
        });
    }

    // 建管线的规矩：缺一个、拓扑种类不对、域对不上、控制点数对不上
    const auto rule = [&](const char *name, D3D12_SHADER_BYTECODE hs, D3D12_SHADER_BYTECODE ds, D3D12_PRIMITIVE_TOPOLOGY_TYPE type) {
        fresh();
        pso.VS = CODE(vs_none_dxil), pso.HS = hs, pso.DS = ds, pso.PS = CODE(ps_none_dxil), pso.PrimitiveTopologyType = type;
        HRESULT result;
        ID3D12PipelineState *made = build(&result);
        line(name, "%08lx %s", (unsigned long)result, made ? "made" : "none");
    };
    const D3D12_PRIMITIVE_TOPOLOGY_TYPE patch = D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH, triangle = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    rule("tess_rule_right", CODE(hs_quad_3_dxil), CODE(ds_quad_dxil), patch);
    rule("tess_rule_no_domain", CODE(hs_quad_3_dxil), {}, patch);
    rule("tess_rule_no_hull", {}, CODE(ds_quad_dxil), patch);
    rule("tess_rule_neither", {}, {}, patch);
    rule("tess_rule_triangle", CODE(hs_quad_3_dxil), CODE(ds_quad_dxil), triangle);
    rule("tess_rule_undefined", CODE(hs_quad_3_dxil), CODE(ds_quad_dxil), D3D12_PRIMITIVE_TOPOLOGY_TYPE_UNDEFINED);
    rule("tess_rule_other_domain", CODE(hs_tri_3_dxil), CODE(ds_quad_dxil), patch);
    rule("tess_rule_swapped", CODE(ds_quad_dxil), CODE(hs_quad_3_dxil), patch);
    rule("tess_rule_points", CODE(hs_quad_two_dxil), CODE(ds_quad_dxil), patch);
    rule("tess_rule_signatures", CODE(hs_rich_dxil), CODE(ds_quad_dxil), patch);
    // 输入布局：根签名没写允许的，着色器读不读它
    for (int reads = 0; reads < 2; reads++) {
        fresh();
        pso.pRootSignature = bump_root, pso.InputLayout = { elements, 2 }, pso.PrimitiveTopologyType = triangle;
        if (reads) pso.VS = CODE(vs_rich_dxil);
        else pso.VS = CODE(vs_none_dxil);
        HRESULT result;
        ID3D12PipelineState *made = build(&result);
        line(reads ? "tess_rule_input_flag" : "tess_rule_input_unused", "%08lx %s", (unsigned long)result, made ? "made" : "none");
    }

    // 没有像素着色器的：带不带深度、带不带颜色目标，遮挡查询数到几个、颜色动没动。光栅化以前到哪一步都一样
    ID3D12RootSignature *views_root = NULL;
    device->CreateRootSignature(0, vs_views_dxil, sizeof vs_views_dxil, IID_PPV_ARGS(&views_root));
    D3D12_RESOURCE_DESC deep = desc;
    deep.DepthOrArraySize = 1, deep.Format = DXGI_FORMAT_D32_FLOAT, deep.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    ID3D12Resource *depth = keep(make_resource(device, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE));
    ID3D12DescriptorHeap *depths = NULL;
    heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&depths));
    if (!keep(views_root) || !keep(depths) || !depth) return line("dark", "resources failed");
    const D3D12_CPU_DESCRIPTOR_HANDLE dsv = depths->GetCPUDescriptorHandleForHeapStart();
    device->CreateDepthStencilView(depth, NULL, dsv);
    for (int way = 0; way < 17; way++) { // 0 到 2：顶点、几何、曲面细分；加 3：有深度；加 6：没有颜色目标；12、13：深度、模板测试开着，可是没有深度格式；14 起从状态流建：没说深度、开着、关着，都没有深度格式
        const int stream = way >= 14 ? way - 13 : 0, wish = stream ? stream == 2 : way >= 12 ? way - 11 : 0, stage = way >= 12 ? 0 : way % 3, deeper = way < 12 && (way / 3 & 1), bare = way >= 6;
        fresh();
        if (stage < 2) pso.pRootSignature = views_root, pso.PrimitiveTopologyType = triangle;
        if (stage == 0) pso.VS = CODE(vs_views_none_dxil);
        if (stage == 1) pso.VS = CODE(vs_views_dxil), pso.GS = CODE(gs_views_dxil);
        if (stage == 2) pso.VS = CODE(vs_none_dxil), pso.HS = CODE(hs_quad_3_dxil), pso.DS = CODE(ds_quad_dxil);
        if (bare) pso.NumRenderTargets = 0, pso.RTVFormats[0] = DXGI_FORMAT_UNKNOWN;
        if (deeper) pso.DSVFormat = deep.Format, pso.DepthStencilState.DepthEnable = TRUE, pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        if (wish == 1) pso.DepthStencilState.DepthEnable = TRUE, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        if (wish == 2) {
            const D3D12_DEPTH_STENCILOP_DESC every = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_COMPARISON_FUNC_ALWAYS };
            pso.DepthStencilState.StencilEnable = TRUE, pso.DepthStencilState.FrontFace = pso.DepthStencilState.BackFace = every;
        }
        HRESULT result;
        ID3D12PipelineState *dark = NULL;
        ID3D12Device2 *second = NULL;
        if (!stream) dark = build(&result);
        else if (SUCCEEDED(result = device->QueryInterface(IID_PPV_ARGS(&second)))) {
            Stream parts;
            parts.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, pso.pRootSignature), parts.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, pso.VS);
            parts.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, pso.PrimitiveTopologyType), parts.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, pso.RasterizerState);
            if (stream > 1) parts.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL, pso.DepthStencilState);
            result = make_from_stream(second, parts, parts.used, &dark);
            keep(dark), second->Release();
        }
        char name[64];
        static const char *stages[] = { "vs", "gs", "tess" };
        snprintf(name, sizeof name, "dark_%s%s%s", stages[stage], deeper ? "_depth" : "", stream ? stream == 1 ? "_stream" : wish ? "_stream_wish" : "_stream_off" : wish == 1 ? "_wish_depth" : wish ? "_wish_stencil" : bare ? "_bare" : "");
        if (!dark) {
            line(name, "%08lx", (unsigned long)result);
            continue;
        }
        gpu.allocator->Reset(), list->Reset(gpu.allocator, dark);
        const float gray[4] = { 7, 7, 7, 7 };
        const D3D12_VIEWPORT whole = { 0, 0, SIDE, SIDE, 0, 1 };
        const D3D12_RECT rect = { 0, 0, SIDE, SIDE };
        list->ClearRenderTargetView(rtv, gray, 0, NULL), list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
        list->OMSetRenderTargets(bare ? 0 : 1, bare ? NULL : &rtv, FALSE, deeper ? &dsv : NULL);
        list->RSSetViewports(1, &whole), list->RSSetScissorRects(1, &rect);
        list->SetGraphicsRootSignature(stage < 2 ? views_root : root);
        const UINT zero[16] = {};
        const struct { UINT across; float side, full; UINT shift, more[4]; } told = { ACROSS, CELL, SIDE, 0, {} };
        if (stage < 2) list->SetGraphicsRoot32BitConstants(0, 16, zero, 0);
        else list->SetGraphicsRoot32BitConstants(0, 8, &told, 0), list->SetGraphicsRootShaderResourceView(1, factors->GetGPUVirtualAddress()), list->SetGraphicsRootUnorderedAccessView(2, 0);
        list->IASetPrimitiveTopology(stage < 2 ? D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST : D3D_PRIMITIVE_TOPOLOGY_1_CONTROL_POINT_PATCHLIST);
        list->BeginQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        list->DrawInstanced(stage < 2 ? 3 : 8, 1, 0, 0);
        list->EndQuery(queries, D3D12_QUERY_TYPE_OCCLUSION, 0);
        list->ResolveQueryData(queries, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, counted, 0);
        barrier(list, target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        D3D12_TEXTURE_COPY_LOCATION from = {}, into = {};
        from.pResource = target, from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        into.pResource = readback, into.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        into.PlacedFootprint.Footprint = { desc.Format, SIDE, SIDE, 1, SIDE * 16 };
        list->CopyTextureRegion(&into, 0, 0, 0, &from, NULL);
        barrier(list, target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : 1;
        const UINT *pixels = NULL;
        const UINT64 *seen = NULL;
        UINT changed = 0;
        if (waited || FAILED(readback->Map(0, NULL, (void **)&pixels)) || FAILED(counted->Map(0, NULL, (void **)&seen))) {
            line(name, "close=%08lx wait=%lu", (unsigned long)closed, (unsigned long)waited);
            continue;
        }
        for (UINT i = 0; i < SIDE * SIDE * 4; i++) changed += pixels[i] != 7;
        line(name, "%llu changed=%u", (unsigned long long)*seen, changed);
        readback->Unmap(0, NULL), counted->Unmap(0, NULL);
    }
#undef CODE
}

// 曲面细分要多久：probe --patches <几块面> <细分数> [cut]。一条画，每块面的细分数一样，头 64 块看得见，别的都在画面外（量的是几何，不是涂色）；cut：带索引、开了断开值（一个断开的都没有）
static int patch_cost(ID3D12Device *device, UINT patches, float factor, bool cut)
{
    UseKept keep;
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    device->CreateRootSignature(0, vs_none_dxil, sizeof vs_none_dxil, IID_PPV_ARGS(&root));
    ID3D12Resource *factors = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, (UINT64)patches * 32, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    float *to = NULL;
    if (!keep(root) || !factors || FAILED(factors->Map(0, NULL, (void **)&to)) || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT)) return 1;
    for (UINT i = 0; i < patches * 8; i++) to[i] = factor;
    factors->Unmap(0, NULL);
    ID3D12Resource *indices = keep(make_buffer(device, D3D12_HEAP_TYPE_UPLOAD, (UINT64)patches * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ));
    UINT *order = NULL;
    if (!indices || FAILED(indices->Map(0, NULL, (void **)&order))) return 1;
    for (UINT i = 0; i < patches; i++) order[i] = i;
    indices->Unmap(0, NULL);
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, desc.Width = desc.Height = 576, desc.DepthOrArraySize = desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_R32G32B32A32_UINT, desc.SampleDesc.Count = 1, desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    ID3D12Resource *target = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET));
    ID3D12DescriptorHeap *targets = NULL;
    const D3D12_DESCRIPTOR_HEAP_DESC heap_desc = { D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0 };
    device->CreateDescriptorHeap(&heap_desc, IID_PPV_ARGS(&targets));
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { vs_none_dxil, sizeof vs_none_dxil }, pso.HS = { hs_quad_3_dxil, sizeof hs_quad_3_dxil }, pso.DS = { ds_quad_dxil, sizeof ds_quad_dxil }, pso.PS = { ps_none_dxil, sizeof ps_none_dxil };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL, pso.SampleMask = UINT_MAX;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID, pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE, pso.RasterizerState.DepthClipEnable = TRUE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH, pso.NumRenderTargets = 1, pso.RTVFormats[0] = desc.Format, pso.SampleDesc.Count = 1;
    if (cut) pso.IBStripCutValue = D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_0xFFFFFFFF;
    ID3D12PipelineState *pipeline = NULL;
    device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&pipeline));
    ID3D12GraphicsCommandList *list = NULL;
    device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list));
    if (!keep(pipeline) || !keep(list) || !keep(targets) || !target) return 1;
    list->Close();
    const D3D12_CPU_DESCRIPTOR_HANDLE rtv = targets->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target, NULL, rtv);
    LARGE_INTEGER rate, from, till;
    QueryPerformanceFrequency(&rate);
    double best = 1e9;
    for (int round = 0; round < 20; round++) {
        gpu.allocator->Reset(), list->Reset(gpu.allocator, pipeline);
        const D3D12_VIEWPORT view = { 0, 0, 576, 576, 0, 1 };
        const D3D12_RECT rect = { 0, 0, 576, 576 };
        const struct { UINT across; float side, full; UINT shift, more[4]; } told = { 8, 72, 576, 0, {} };
        list->OMSetRenderTargets(1, &rtv, FALSE, NULL), list->RSSetViewports(1, &view), list->RSSetScissorRects(1, &rect);
        list->SetGraphicsRootSignature(root), list->SetGraphicsRoot32BitConstants(0, 8, &told, 0), list->SetGraphicsRootShaderResourceView(1, factors->GetGPUVirtualAddress());
        list->SetGraphicsRootUnorderedAccessView(2, 0), list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_1_CONTROL_POINT_PATCHLIST);
        const D3D12_INDEX_BUFFER_VIEW plain = { indices->GetGPUVirtualAddress(), patches * 4, DXGI_FORMAT_R32_UINT };
        list->IASetIndexBuffer(&plain);
        if (cut) list->DrawIndexedInstanced(patches, 1, 0, 0, 0);
        else list->DrawInstanced(patches, 1, 0, 0);
        list->Close();
        QueryPerformanceCounter(&from);
        if (gpu.run(list)) return 1;
        QueryPerformanceCounter(&till);
        best = std::min(best, (till.QuadPart - from.QuadPart) * 1000.0 / rate.QuadPart);
    }
    printf("%u 块面，细分数 %g%s：最快一回 %.3f 毫秒\n", patches, factor, cut ? "，带断开值" : "", best);
    return 0;
}

static void indirect_args(ID3D12Device *device)
{
    using Arg = D3D12_INDIRECT_ARGUMENT_DESC;
    using Words = std::vector<UINT32>;
    UseKept keep;
    Submit gpu;
    Canvas canvas;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *compute = NULL, *plain = NULL, *through = NULL;
    HRESULT hr = device->CreateRootSignature(0, cs_args_dxil, sizeof cs_args_dxil, IID_PPV_ARGS(&root));
    if (FAILED(hr) || !keep(root) || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device)) return line("args", "setup failed %08lx", hr);
    D3D12_COMPUTE_PIPELINE_STATE_DESC cs = {};
    cs.pRootSignature = root, cs.CS = { cs_args_dxil, sizeof cs_args_dxil };
    const HRESULT hr_cs = device->CreateComputePipelineState(&cs, IID_PPV_ARGS(&compute));
    const D3D12_INPUT_ELEMENT_DESC layout[] = {
        { "PLACE", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "KEY", 0, DXGI_FORMAT_R32_UINT, 0, 8, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root;
    pso.VS = { vs_args_dxil, sizeof vs_args_dxil }, pso.PS = { ps_args_dxil, sizeof ps_args_dxil };
    pso.InputLayout = { layout, 2 };
    pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pso.SampleMask = UINT_MAX;
    pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID, pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pso.NumRenderTargets = 1, pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM, pso.SampleDesc.Count = 1;
    const HRESULT hr_plain = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&plain));
    pso.GS = { gs_args_dxil, sizeof gs_args_dxil };
    const HRESULT hr_through = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&through));
    if (FAILED(hr_cs) || FAILED(hr_plain) || FAILED(hr_through)) return line("args", "pipelines %08lx %08lx %08lx", hr_cs, hr_plain, hr_through);
    keep(compute), keep(plain), keep(through);

    // 三份方块（各 6 个顶点，号是 50、100、150）；三份索引：头一份的 6 个、下一份的 6 个（32 位的）、只有 3 个（后面的越界）
    struct Corner { float x, y; UINT32 key; } corners[18];
    for (UINT i = 0; i < 18; i++) corners[i] = { (float)(0x32 >> i % 6 & 1), (float)(0x2c >> i % 6 & 1), 50 * (i / 6 + 1) };
    UINT32 indices[32] = {}, numbers[1024] = {};
    UINT16 *shorts = (UINT16 *)indices;
    for (UINT i = 0; i < 6; i++) shorts[i] = (UINT16)i, indices[4 + i] = 6 + i, shorts[32 + i] = (UINT16)(i < 3 ? i : 9);
    for (UINT i = 0; i < 4; i++) numbers[i * 64] = 30 + i * 20, numbers[512 + i * 4] = 40 + i * 20; // 根地址指着的：常量缓冲 256 字节一份，只读的从 2048 起、16 字节一份
    ID3D12Resource *vertices = keep(upload_bytes(device, corners, sizeof corners)), *order = keep(upload_bytes(device, indices, sizeof indices)), *views = keep(upload_bytes(device, numbers, sizeof numbers));
    if (!vertices || !order || !views) return line("args", "buffers failed");
    const D3D12_GPU_VIRTUAL_ADDRESS view_at = views->GetGPUVirtualAddress(), given_at = view_at + 2048;
    const auto vertex_view = [&](UINT i) { return D3D12_VERTEX_BUFFER_VIEW { vertices->GetGPUVirtualAddress() + i * 72, 72, 12 }; };
    const auto index_view = [&](UINT i) {
        const D3D12_GPU_VIRTUAL_ADDRESS at = order->GetGPUVirtualAddress();
        return i == 0 ? D3D12_INDEX_BUFFER_VIEW { at, 12, DXGI_FORMAT_R16_UINT } : i == 1 ? D3D12_INDEX_BUFFER_VIEW { at + 16, 24, DXGI_FORMAT_R32_UINT } : D3D12_INDEX_BUFFER_VIEW { at + 64, 6, DXGI_FORMAT_R16_UINT };
    };

    const auto constant = [](UINT parameter, UINT offset, UINT count) {
        Arg a = {};
        a.Type = D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT, a.Constant.RootParameterIndex = parameter, a.Constant.DestOffsetIn32BitValues = offset, a.Constant.Num32BitValuesToSet = count;
        return a;
    };
    const auto view = [](D3D12_INDIRECT_ARGUMENT_TYPE type, UINT parameter) {
        Arg a = {};
        a.Type = type, a.ConstantBufferView.RootParameterIndex = parameter; // 三种根地址的摆法一样
        return a;
    };
    const auto vertex = [](UINT slot) {
        Arg a = {};
        a.Type = D3D12_INDIRECT_ARGUMENT_TYPE_VERTEX_BUFFER_VIEW, a.VertexBuffer.Slot = slot;
        return a;
    };
    const auto just = [](D3D12_INDIRECT_ARGUMENT_TYPE type) {
        Arg a = {};
        a.Type = type;
        return a;
    };
    const Arg cbv = view(D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT_BUFFER_VIEW, 1), srv = view(D3D12_INDIRECT_ARGUMENT_TYPE_SHADER_RESOURCE_VIEW, 2), uav = view(D3D12_INDIRECT_ARGUMENT_TYPE_UNORDERED_ACCESS_VIEW, 4),
              draw = just(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW), indexed = just(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED), dispatch = just(D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH), index = just(D3D12_INDIRECT_ARGUMENT_TYPE_INDEX_BUFFER_VIEW);

    // 命令签名：真 Windows 认什么
    {
        std::string text;
        const auto ask = [&](const char *name, const std::vector<Arg> &args, UINT stride, bool with_root) {
            D3D12_COMMAND_SIGNATURE_DESC desc = { stride, (UINT)args.size(), args.data(), 0 };
            ID3D12CommandSignature *made = NULL;
            char part[64];
            snprintf(part, sizeof part, "%s%s=%08lx", text.empty() ? "" : " ", name, (unsigned long)device->CreateCommandSignature(&desc, with_root ? root : NULL, IID_PPV_ARGS(&made)));
            if (made) made->Release();
            text += part;
        };
        ask("constant", { constant(0, 0, 4), draw }, 32, true);
        ask("far", { constant(9, 0, 1), draw }, 32, true);
        ask("not_constant", { constant(1, 0, 1), draw }, 32, true);
        ask("too_many", { constant(0, 3, 2), draw }, 32, true);
        ask("none", { constant(0, 0, 0), draw }, 32, true);
        ask("twice", { constant(0, 0, 1), constant(0, 0, 1), draw }, 32, true);
        ask("apart", { constant(0, 0, 1), constant(0, 2, 1), draw }, 32, true);
        ask("exact", { constant(0, 0, 4), draw }, 32, true);
        ask("tight", { constant(0, 0, 4), draw }, 28, true);
        line("args_signature", "%s", text.c_str());
        text.clear();
        ask("views", { cbv, srv, uav, draw }, 40, true);
        ask("wrong_kind", { view(D3D12_INDIRECT_ARGUMENT_TYPE_SHADER_RESOURCE_VIEW, 1), draw }, 32, true);
        ask("on_constant", { view(D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT_BUFFER_VIEW, 0), draw }, 32, true);
        ask("view_twice", { cbv, cbv, draw }, 32, true);
        ask("no_root", { cbv, draw }, 32, false);
        ask("needless_root", { draw }, 32, true);
        ask("vertex", { vertex(0), index, indexed }, 52, false);
        ask("vertex_twice", { vertex(0), vertex(0), draw }, 52, false);
        ask("index_twice", { index, index, indexed }, 52, false);
        ask("far_slot", { vertex(32), draw }, 32, false);
        ask("vertex_dispatch", { vertex(0), dispatch }, 32, false);
        ask("index_plain", { index, draw }, 32, false);
        ask("late", { draw, constant(0, 0, 1) }, 32, true);
        ask("nothing", { constant(0, 0, 1) }, 32, true);
        line("args_signature_views", "%s", text.c_str());
        text.clear();
        ask("offsets_down", { constant(0, 2, 1), constant(0, 0, 1), draw }, 32, true);
        ask("overlap", { constant(0, 0, 2), constant(0, 1, 2), draw }, 32, true);
        ask("parameters_down", { cbv, constant(0, 0, 1), draw }, 32, true);
        ask("views_down", { srv, cbv, draw }, 32, true);
        ask("slots_down", { vertex(1), vertex(0), draw }, 48, false);
        ask("slots_up", { vertex(0), vertex(3), draw }, 48, false);
        ask("index_first", { index, vertex(0), indexed }, 52, false);
        ask("root_first", { constant(0, 0, 1), vertex(0), draw }, 36, true);
        ask("root_between", { vertex(0), constant(0, 0, 1), index, indexed }, 56, true);
        ask("index_dispatch", { index, dispatch }, 32, false);
        ask("all", { vertex(0), index, constant(0, 0, 4), cbv, srv, uav, indexed }, 92, true);
        ask("wide", { draw }, 4096, false);
        line("args_signature_order", "%s", text.c_str());
    }

    const auto address = [](Words &to, D3D12_GPU_VIRTUAL_ADDRESS at) { to.push_back((UINT32)at), to.push_back((UINT32)(at >> 32)); };
    const auto add = [](Words &to, std::initializer_list<UINT32> more) { to.insert(to.end(), more); };
    // 跑一种签名：work 是 0 算、1 画、2 带几何着色器的画。limit 小于 0 是没有个数缓冲。做完以后不重设签名碰过的，再画（算）一回，看它们变成了什么
    const auto play = [&](const char *name, int work, const std::vector<Arg> &args, UINT stride, const Words &commands, UINT max_count, int limit, int copied) {
        UseKept mine;
        std::string title = std::string(name) + (copied ? "_copied" : "");
        D3D12_COMMAND_SIGNATURE_DESC desc = { stride, (UINT)args.size(), args.data(), 0 };
        ID3D12CommandSignature *signature = NULL;
        bool with_root = false, vertices_changed = false;
        for (const Arg &a : args) {
            with_root = with_root || (a.Type >= D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT && a.Type <= D3D12_INDIRECT_ARGUMENT_TYPE_UNORDERED_ACCESS_VIEW);
            vertices_changed = vertices_changed || a.Type == D3D12_INDIRECT_ARGUMENT_TYPE_VERTEX_BUFFER_VIEW;
        }
        HRESULT hr = device->CreateCommandSignature(&desc, with_root ? root : NULL, IID_PPV_ARGS(&signature));
        if (FAILED(hr)) return line(title.c_str(), "signature=%08lx", hr);
        mine(signature);
        const UINT32 counts[2] = { 77, (UINT32)limit };
        ID3D12Resource *source = mine(upload_bytes(device, commands.data(), commands.size() * 4)), *count = mine(upload_bytes(device, counts, sizeof counts)), *from = source;
        ID3D12Resource *said = mine(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                       *sums = mine(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                       *readback = mine(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 8192, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        ID3D12GraphicsCommandList *list = NULL;
        gpu.allocator->Reset();
        if (!source || !count || !said || !sums || !readback || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) return line(title.c_str(), "setup failed");
        mine(list);
        if (copied) {
            from = mine(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, commands.size() * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
            if (!from) return line(title.c_str(), "setup failed");
            list->CopyBufferRegion(from, 0, source, 0, commands.size() * 4);
            barrier(list, from, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT);
        }
        const UINT32 start[4] = { work ? 40u : 9u, 9, 9, 9 };
        const D3D12_VERTEX_BUFFER_VIEW corners_now = { vertices->GetGPUVirtualAddress(), sizeof corners, 12 };
        const D3D12_INDEX_BUFFER_VIEW order_now = index_view(0);
        const auto set_views = [&] {
            if (work) {
                list->SetGraphicsRootConstantBufferView(1, view_at), list->SetGraphicsRootShaderResourceView(2, given_at);
                list->SetGraphicsRootUnorderedAccessView(3, said->GetGPUVirtualAddress()), list->SetGraphicsRootUnorderedAccessView(4, sums->GetGPUVirtualAddress());
            } else {
                list->SetComputeRootConstantBufferView(1, view_at), list->SetComputeRootShaderResourceView(2, given_at);
                list->SetComputeRootUnorderedAccessView(3, said->GetGPUVirtualAddress()), list->SetComputeRootUnorderedAccessView(4, sums->GetGPUVirtualAddress());
            }
        };
        if (work) {
            canvas.begin(list);
            list->SetGraphicsRootSignature(root), list->SetPipelineState(work == 2 ? through : plain);
            list->SetGraphicsRoot32BitConstants(0, 4, start, 0);
            list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list->IASetVertexBuffers(0, 1, &corners_now), list->IASetIndexBuffer(&order_now);
        } else {
            list->SetComputeRootSignature(root), list->SetPipelineState(compute);
            list->SetComputeRoot32BitConstants(0, 4, start, 0);
        }
        set_views();
        list->ExecuteIndirect(signature, max_count, from, 0, limit < 0 ? NULL : count, limit < 0 ? 0 : 4);
        set_views();
        if (work && vertices_changed) list->SetGraphicsRoot32BitConstant(0, 60, 0); // 看顶点缓冲还在不在，画在第 60 格
        if (work) list->DrawInstanced(6, 1, 0, 0);
        else {
            D3D12_RESOURCE_BARRIER wait = {};
            wait.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
            list->ResourceBarrier(1, &wait);
            list->Dispatch(1, 7, 1);
        }
        if (work) canvas.end(list);
        else {
            barrier(list, said, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE), barrier(list, sums, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list->CopyBufferRegion(readback, 0, said, 0, 4096), list->CopyBufferRegion(readback, 4096, sums, 0, 4096);
        }
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : 1;
        std::string text;
        char part[160];
        if (SUCCEEDED(closed) && !waited && work) {
            BYTE *bytes = NULL;
            if (FAILED(canvas.readback->Map(0, NULL, (void **)&bytes))) return line(title.c_str(), "map failed");
            for (UINT cell = 0; cell < 64; cell++) {
                const auto pixel = [&](UINT in) { return bytes + (cell / 8 * 8 + in) * canvas.footprint.Footprint.RowPitch + (cell % 8 * 8 + in) * 4; };
                const BYTE *a = pixel(2), *b = pixel(5); // 两个三角形各看一个像素
                if (!(a[0] | a[1] | a[2] | b[0] | b[1] | b[2])) continue;
                snprintf(part, sizeof part, " %u:%u,%u,%u,%u%s", cell, a[0], a[1], a[2], a[3], memcmp(a, b, 4) ? " half" : "");
                text += part;
            }
            canvas.readback->Unmap(0, NULL);
        } else if (SUCCEEDED(closed) && !waited) {
            UINT32 *words = NULL;
            if (FAILED(readback->Map(0, NULL, (void **)&words))) return line(title.c_str(), "map failed");
            std::vector<std::string> all;
            for (UINT i = 0; i < words[0] && i < 60; i++) {
                const UINT32 *w = words + 8 + i * 8;
                snprintf(part, sizeof part, " (%u,%u,%u,%u %u %u %u,%u)", w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]);
                all.push_back(part);
            }
            std::sort(all.begin(), all.end()); // 几次算之间没有隔屏障，谁先记不一定
            for (const std::string &one : all) text += one;
            snprintf(part, sizeof part, " sums=%u,%u,%u", words[1024], words[1024 + 64], words[1024 + 128]);
            text += part;
            readback->Unmap(0, NULL);
        }
        line(title.c_str(), "close=%08lx wait=%lu%s removed=%08lx", closed, waited, text.c_str(), device->GetDeviceRemovedReason());
    };
    const auto both = [&](const char *name, int work, const std::vector<Arg> &args, UINT stride, const Words &commands, UINT max_count, int limit) {
        for (int copied = 0; copied < 2; copied++) play(name, work, args, stride, commands, max_count, limit, copied);
    };

    Words w;
    for (UINT i = 0; i < 3; i++) add(w, { 1 + i, 20 + i, 1 + i, 1, 1, 0xdead }); // 第 1、2 个根常量，再算 1 + i 组；末尾空 4 字节
    both("args_constant_dispatch", 0, { constant(0, 1, 2), dispatch }, 24, w, 3, -1);
    both("args_constant_dispatch_count", 0, { constant(0, 1, 2), dispatch }, 24, w, 3, 2);
    both("args_constant_dispatch_zero", 0, { constant(0, 1, 2), dispatch }, 24, w, 3, 0);
    w.clear();
    for (UINT i = 0; i < 3; i++) address(w, view_at + 256 * (i + 1)), address(w, given_at + 16 * (i + 1)), add(w, { 1, 1 + i, 1 });
    both("args_views_dispatch", 0, { cbv, srv, dispatch }, 28, w, 3, -1);
    w.clear();
    for (UINT i = 0; i < 3; i++) add(w, { i * 3, i }), add(w, { 1, 1, 1 });
    both("args_apart_dispatch", 0, { constant(0, 0, 1), constant(0, 3, 1), dispatch }, 20, w, 3, -1);
    w.clear();
    for (UINT i = 0; i < 3; i++) add(w, { 1 + i * 2, 100 + i, 6, i == 2 ? 2u : 1u, 6 * i, 0 }); // 第三条画两个实例；顶点从第几份起
    both("args_constant_draw", 1, { constant(0, 0, 2), draw }, 24, w, 3, -1);
    both("args_constant_draw_count", 1, { constant(0, 0, 2), draw }, 24, w, 3, 1);
    both("args_constant_gs", 2, { constant(0, 0, 2), draw }, 24, w, 3, -1);
    w.clear();
    for (UINT i = 0; i < 3; i++) add(w, { 10 + i }), address(w, view_at + 256 * (i + 1)), address(w, given_at + 16 * (i + 1)), add(w, { 6, 1, 0, 6 * i, 0 });
    both("args_views_indexed", 1, { constant(0, 0, 1), cbv, srv, indexed }, 40, w, 3, -1);
    both("args_views_indexed_gs", 2, { constant(0, 0, 1), cbv, srv, indexed }, 40, w, 3, 2);
    w.clear();
    for (UINT i = 0; i < 3; i++) {
        const D3D12_VERTEX_BUFFER_VIEW v = vertex_view(i == 1 ? 1 : 0);
        const D3D12_INDEX_BUFFER_VIEW n = index_view(i);
        address(w, v.BufferLocation), add(w, { i == 1 ? 144u : v.SizeInBytes, v.StrideInBytes }), address(w, n.BufferLocation), add(w, { n.SizeInBytes, (UINT32)n.Format }), add(w, { 20 + i, 6, 1, 0, 0, 0 });
    }
    both("args_buffers_indexed", 1, { vertex(0), index, constant(0, 0, 1), indexed }, 56, w, 3, -1);
    both("args_buffers_indexed_gs", 2, { vertex(0), index, constant(0, 0, 1), indexed }, 56, w, 3, -1);
    w.clear();
    for (UINT i = 0; i < 2; i++) add(w, { 6, 1, 6 * i, 0 });
    both("args_plain_gs", 2, { draw }, 16, w, 2, -1);
}

#include "old.h"

// ---- 引擎一开门常碰的几样：根签名读回来、管线库、管线自带的缓存、一次等几个围栏 ----
static std::string root_text(const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *all)
{
    if (!all) return "nothing";
    std::string said;
    char part[256];
    const auto put = [&](const char *format, auto... values) { snprintf(part, sizeof part, format, values...), said += part; };
    const auto samplers = [&](UINT count, const D3D12_STATIC_SAMPLER_DESC *at, UINT flags) {
        for (UINT i = 0; i < count; i++)
            put(" s(%x %d%d%d %g %u %d %d %g %g %u:%u %d)", at[i].Filter, at[i].AddressU, at[i].AddressV, at[i].AddressW, at[i].MipLODBias, at[i].MaxAnisotropy, at[i].ComparisonFunc, at[i].BorderColor, at[i].MinLOD, at[i].MaxLOD,
                at[i].ShaderRegister, at[i].RegisterSpace, at[i].ShaderVisibility);
        put(" flags=%x", flags);
    };
    put("v%d", all->Version);
    if (all->Version == D3D_ROOT_SIGNATURE_VERSION_1) {
        const D3D12_ROOT_SIGNATURE_DESC &d = all->Desc_1_0;
        for (UINT i = 0; i < d.NumParameters; i++) {
            const D3D12_ROOT_PARAMETER &p = d.pParameters[i];
            put(" p%d@%d", p.ParameterType, p.ShaderVisibility);
            if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE)
                for (UINT k = 0; k < p.DescriptorTable.NumDescriptorRanges; k++) {
                    const D3D12_DESCRIPTOR_RANGE &r = p.DescriptorTable.pDescriptorRanges[k];
                    put("[%d %u %u:%u +%d]", r.RangeType, r.NumDescriptors, r.BaseShaderRegister, r.RegisterSpace, (int)r.OffsetInDescriptorsFromTableStart);
                }
            else if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS) put("[%u:%u x%u]", p.Constants.ShaderRegister, p.Constants.RegisterSpace, p.Constants.Num32BitValues);
            else put("[%u:%u]", p.Descriptor.ShaderRegister, p.Descriptor.RegisterSpace);
        }
        samplers(d.NumStaticSamplers, d.pStaticSamplers, d.Flags);
    } else {
        const D3D12_ROOT_SIGNATURE_DESC1 &d = all->Desc_1_1;
        for (UINT i = 0; i < d.NumParameters; i++) {
            const D3D12_ROOT_PARAMETER1 &p = d.pParameters[i];
            put(" p%d@%d", p.ParameterType, p.ShaderVisibility);
            if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE)
                for (UINT k = 0; k < p.DescriptorTable.NumDescriptorRanges; k++) {
                    const D3D12_DESCRIPTOR_RANGE1 &r = p.DescriptorTable.pDescriptorRanges[k];
                    put("[%d %u %u:%u +%d f%x]", r.RangeType, r.NumDescriptors, r.BaseShaderRegister, r.RegisterSpace, (int)r.OffsetInDescriptorsFromTableStart, r.Flags);
                }
            else if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS) put("[%u:%u x%u]", p.Constants.ShaderRegister, p.Constants.RegisterSpace, p.Constants.Num32BitValues);
            else put("[%u:%u f%x]", p.Descriptor.ShaderRegister, p.Descriptor.RegisterSpace, p.Descriptor.Flags);
        }
        samplers(d.NumStaticSamplers, d.pStaticSamplers, d.Flags);
    }
    return said;
}
static void root_back(void)
{
    // 每种参数、每种范围都有；范围和根描述符的 1.1 标志各种各样，采样器的数都不是默认的
    D3D12_DESCRIPTOR_RANGE1 ranges[5] = {
        { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 4, 1, 2, D3D12_DESCRIPTOR_RANGE_FLAG_DATA_STATIC, 3 },
        { D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 2, 5, 0, D3D12_DESCRIPTOR_RANGE_FLAG_NONE, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND },
        { D3D12_DESCRIPTOR_RANGE_TYPE_UAV, UINT_MAX, 7, 1, D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND },
        { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 3, 0, 0, D3D12_DESCRIPTOR_RANGE_FLAG_NONE, 0 },
        { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 1, 9, 4, D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE, 5 },
    };
    D3D12_ROOT_PARAMETER1 params[6] = {};
    params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, params[0].DescriptorTable = { 3, ranges }, params[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
    params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, params[1].Constants = { 1, 3, 7 }, params[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
    params[2].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV, params[2].Descriptor = { 2, 0, D3D12_ROOT_DESCRIPTOR_FLAG_DATA_STATIC }, params[2].ShaderVisibility = D3D12_SHADER_VISIBILITY_VERTEX;
    params[3].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, params[3].DescriptorTable = { 2, ranges + 3 }, params[3].ShaderVisibility = D3D12_SHADER_VISIBILITY_GEOMETRY;
    params[4].ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV, params[4].Descriptor = { 30, 6, D3D12_ROOT_DESCRIPTOR_FLAG_NONE }, params[4].ShaderVisibility = D3D12_SHADER_VISIBILITY_HULL;
    params[5].ParameterType = D3D12_ROOT_PARAMETER_TYPE_UAV, params[5].Descriptor = { 40, 0, D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE }, params[5].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
    D3D12_STATIC_SAMPLER_DESC samplers[2] = {
        { D3D12_FILTER_ANISOTROPIC, D3D12_TEXTURE_ADDRESS_MODE_WRAP, D3D12_TEXTURE_ADDRESS_MODE_CLAMP, D3D12_TEXTURE_ADDRESS_MODE_BORDER, -1.5f, 7, D3D12_COMPARISON_FUNC_NEVER, D3D12_STATIC_BORDER_COLOR_OPAQUE_WHITE, 0.5f, 9, 20, 0, D3D12_SHADER_VISIBILITY_PIXEL },
        { D3D12_FILTER_COMPARISON_MIN_MAG_MIP_LINEAR, D3D12_TEXTURE_ADDRESS_MODE_MIRROR, D3D12_TEXTURE_ADDRESS_MODE_WRAP, D3D12_TEXTURE_ADDRESS_MODE_WRAP, 0, 1, D3D12_COMPARISON_FUNC_LESS, D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK, 0, D3D12_FLOAT32_MAX, 21, 8, D3D12_SHADER_VISIBILITY_ALL },
    };
    D3D12_VERSIONED_ROOT_SIGNATURE_DESC versioned = {};
    versioned.Version = D3D_ROOT_SIGNATURE_VERSION_1_1;
    versioned.Desc_1_1 = { 6, params, 2, samplers, D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT | D3D12_ROOT_SIGNATURE_FLAG_DENY_DOMAIN_SHADER_ROOT_ACCESS };
    // 1.0 的
    D3D12_DESCRIPTOR_RANGE ranges0[2] = { { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 4, 1, 2, 3 }, { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 2, 0, 0, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND } };
    D3D12_ROOT_PARAMETER params0[4] = {};
    params0[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, params0[0].DescriptorTable = { 1, ranges0 };
    params0[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, params0[1].DescriptorTable = { 1, ranges0 + 1 }, params0[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_DOMAIN;
    params0[2].ParameterType = D3D12_ROOT_PARAMETER_TYPE_UAV, params0[2].Descriptor = { 3, 1 };
    params0[3].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV, params0[3].Descriptor = { 0, 0 };
    const D3D12_ROOT_SIGNATURE_DESC old = { 4, params0, 1, samplers + 1, D3D12_ROOT_SIGNATURE_FLAG_NONE };
    ID3DBlob *blobs[3] = {}, *errors = NULL;
    D3D12SerializeRootSignature(&old, D3D_ROOT_SIGNATURE_VERSION_1, &blobs[0], &errors);
    if (errors) errors->Release(), errors = NULL;
    D3D12SerializeVersionedRootSignature(&versioned, &blobs[1], &errors);
    if (errors) errors->Release(), errors = NULL;
    const D3D12_ROOT_SIGNATURE_DESC none = {};
    D3D12SerializeRootSignature(&none, D3D_ROOT_SIGNATURE_VERSION_1, &blobs[2], &errors);
    if (errors) errors->Release(), errors = NULL;
    static const char *const names[] = { "v10", "v11", "empty", "shader" };
    for (int i = 0; i < 4; i++) {
        const void *data = i == 3 ? (const void *)vs_strip_dxil : blobs[i] ? blobs[i]->GetBufferPointer() : NULL; // 着色器里带着根签名的也行
        const SIZE_T size = i == 3 ? sizeof vs_strip_dxil : blobs[i] ? blobs[i]->GetBufferSize() : 0;
        ID3D12RootSignatureDeserializer *plain = NULL;
        ID3D12VersionedRootSignatureDeserializer *more = NULL;
        HRESULT hr = D3D12CreateRootSignatureDeserializer(data, size, IID_PPV_ARGS(&plain));
        std::string said = "nothing";
        if (plain) {
            D3D12_VERSIONED_ROOT_SIGNATURE_DESC wrap = {};
            wrap.Version = D3D_ROOT_SIGNATURE_VERSION_1;
            const D3D12_ROOT_SIGNATURE_DESC *got = plain->GetRootSignatureDesc();
            if (got) wrap.Desc_1_0 = *got, said = root_text(&wrap);
            said += got == plain->GetRootSignatureDesc() ? " same" : " differs";
            plain->Release();
        }
        line((std::string("root_back_") + names[i]).c_str(), "%08lx %s", hr, said.c_str());
        hr = D3D12CreateVersionedRootSignatureDeserializer(data, size, IID_PPV_ARGS(&more));
        line((std::string("root_back_versioned_") + names[i]).c_str(), "%08lx %s", hr, more ? root_text(more->GetUnconvertedRootSignatureDesc()).c_str() : "nothing");
        if (!more) continue;
        for (int v = 1; v <= 2; v++) {
            const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *got = NULL, *again = NULL;
            hr = more->GetRootSignatureDescAtVersion((D3D_ROOT_SIGNATURE_VERSION)v, &got);
            more->GetRootSignatureDescAtVersion((D3D_ROOT_SIGNATURE_VERSION)v, &again);
            line((std::string("root_back_as_1") + (v == 1 ? "0_" : "1_") + names[i]).c_str(), "%08lx %s %s%s", hr, root_text(got).c_str(), got == again ? "same" : "differs", got == more->GetUnconvertedRootSignatureDesc() ? " itself" : "");
        }
        const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *got = (const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *)1;
        hr = more->GetRootSignatureDescAtVersion((D3D_ROOT_SIGNATURE_VERSION)9, &got);
        line((std::string("root_back_as_9_") + names[i]).c_str(), "%08lx %d", hr, got == NULL ? 0 : got == (const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *)1 ? 1 : 2);
        more->Release();
    }
    if (blobs[1]) { // 坏的：少几个字节、校验和不对、不是根签名、接口问错了、要的地方是空的
        const BYTE *data = (const BYTE *)blobs[1]->GetBufferPointer();
        const SIZE_T size = blobs[1]->GetBufferSize();
        std::vector<BYTE> bad(data, data + size);
        bad[size - 1] ^= 1;
        IUnknown *out[8] = {};
        HRESULT hr[8];
        hr[0] = D3D12CreateRootSignatureDeserializer(data, size - 4, IID_ID3D12RootSignatureDeserializer, (void **)&out[0]);
        hr[1] = D3D12CreateRootSignatureDeserializer(bad.data(), size, IID_ID3D12RootSignatureDeserializer, (void **)&out[1]);
        hr[2] = D3D12CreateRootSignatureDeserializer(ps_strip_dxil + 4, sizeof ps_strip_dxil - 4, IID_ID3D12RootSignatureDeserializer, (void **)&out[2]);
        hr[3] = D3D12CreateRootSignatureDeserializer(data, size, IID_ID3D12VersionedRootSignatureDeserializer, (void **)&out[3]);
        hr[4] = D3D12CreateVersionedRootSignatureDeserializer(data, size, IID_ID3D12RootSignatureDeserializer, (void **)&out[4]);
        hr[5] = D3D12CreateRootSignatureDeserializer(data, size, __uuidof(IUnknown), (void **)&out[5]);
        hr[6] = D3D12CreateVersionedRootSignatureDeserializer(bad.data(), size, IID_ID3D12VersionedRootSignatureDeserializer, (void **)&out[6]);
        hr[7] = D3D12CreateRootSignatureDeserializer(data, size, IID_ID3D12RootSignatureDeserializer, NULL);
        line("root_back_bad", "%08lx/%d %08lx/%d %08lx/%d %08lx/%d %08lx/%d %08lx/%d %08lx/%d %08lx", hr[0], !!out[0], hr[1], !!out[1], hr[2], !!out[2], hr[3], !!out[3], hr[4], !!out[4], hr[5], !!out[5], hr[6], !!out[6], hr[7]);
        for (IUnknown *each : out)
            if (each) each->Release();
    }
    for (ID3DBlob *blob : blobs)
        if (blob) blob->Release();
}

static void pipeline_library(ID3D12Device *device)
{
    UseKept keep;
    ID3D12Device1 *device1 = NULL;
    if (FAILED(device->QueryInterface(IID_PPV_ARGS(&device1))) || !keep(device1)) return line("library", "no device1");
    ID3D12RootSignature *root = NULL;
    if (FAILED(device->CreateRootSignature(0, vs_strip_dxil, sizeof vs_strip_dxil, IID_PPV_ARGS(&root))) || !keep(root)) return line("library", "setup failed");
    const D3D12_INPUT_ELEMENT_DESC element = { "NUMBER", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(root, { vs_strip_dxil, sizeof vs_strip_dxil }, { ps_strip_dxil, sizeof ps_strip_dxil }, DXGI_FORMAT_R32G32_UINT);
    pso.InputLayout = { &element, 1 };
    pso.GS = { gs_strip_dxil, sizeof gs_strip_dxil };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC other = pso;
    other.RasterizerState.CullMode = D3D12_CULL_MODE_BACK;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC wrong = pso; // 本来就建不成的
    wrong.PS = {};
    wrong.VS = {};
    // 管线自带的缓存
    ID3D12PipelineState *first = NULL, *second = NULL;
    HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&first));
    keep(first);
    ID3DBlob *cached = NULL, *cached_again = NULL;
    HRESULT hr_blob = first ? first->GetCachedBlob(&cached) : E_FAIL, hr_blob_again = first ? first->GetCachedBlob(&cached_again) : E_FAIL;
    keep(cached), keep(cached_again);
    const bool alike = cached && cached_again && cached->GetBufferSize() == cached_again->GetBufferSize() && !memcmp(cached->GetBufferPointer(), cached_again->GetBufferPointer(), cached->GetBufferSize());
    line("cached_blob", "%08lx %08lx some=%d again=%08lx alike=%d other=%d", hr, hr_blob, cached && cached->GetBufferSize() > 0, hr_blob_again, alike, cached != cached_again);
    line("info_cached_blob", "%u bytes", cached ? (UINT)cached->GetBufferSize() : 0);
    if (cached) {
        const auto with = [&](D3D12_GRAPHICS_PIPELINE_STATE_DESC desc, const void *data, SIZE_T size) {
            desc.CachedPSO = { data, size };
            ID3D12PipelineState *made = NULL;
            const HRESULT result = device->CreateGraphicsPipelineState(&desc, IID_PPV_ARGS(&made));
            if (made) made->Release();
            return result;
        };
        const BYTE *data = (const BYTE *)cached->GetBufferPointer();
        const SIZE_T size = cached->GetBufferSize();
        std::vector<BYTE> bad(data, data + size), junk(64, 0x5a);
        bad[size - 1] ^= 1;
        const HRESULT same = with(pso, data, size), changed = with(other, data, size), cut = with(pso, data, size / 2), flipped = with(pso, bad.data(), size), rubbish = with(pso, junk.data(), junk.size()),
                      empty = with(pso, data, 0), nowhere = with(pso, NULL, 16);
        line("cached_blob_use", "same=%08lx changed=%08lx cut=%08lx junk=%08lx empty=%08lx null=%08lx", same, changed, cut, rubbish, empty, nowhere);
        line("info_cached_blob_flipped", "%08lx", flipped);
    }
    // 管线库
    ID3D12PipelineLibrary *library = NULL, *none = (ID3D12PipelineLibrary *)1;
    std::vector<BYTE> junk(256, 0x5a);
    hr = device1->CreatePipelineLibrary(NULL, 0, IID_PPV_ARGS(&library));
    keep(library);
    const HRESULT hr_ask = device1->CreatePipelineLibrary(NULL, 0, IID_ID3D12PipelineLibrary, NULL), hr_junk = device1->CreatePipelineLibrary(junk.data(), junk.size(), IID_PPV_ARGS(&none)),
                  hr_null = device1->CreatePipelineLibrary(NULL, 16, IID_ID3D12PipelineLibrary, NULL);
    line("library_make", "%08lx ask=%08lx junk=%08lx/%d null=%08lx", hr, hr_ask, hr_junk, none ? none == (ID3D12PipelineLibrary *)1 ? 1 : 2 : 0, hr_null);
    if (!library) return;
    void *faces[5] = {};
    HRESULT asked[5];
    static const IID *const wanted[] = { &IID_ID3D12PipelineLibrary1, &IID_ID3D12DeviceChild, &IID_ID3D12Object, &IID_ID3D12Pageable, &__uuidof(IUnknown) };
    for (int i = 0; i < 5; i++) {
        asked[i] = library->QueryInterface(*wanted[i], &faces[i]);
        if (faces[i]) ((IUnknown *)faces[i])->Release();
    }
    ID3D12Device *from = NULL;
    const HRESULT hr_from = library->GetDevice(IID_PPV_ARGS(&from));
    line("library_faces", "library1=%08lx child=%08lx object=%08lx pageable=%08lx unknown=%08lx device=%08lx/%d name=%08lx", asked[0], asked[1], asked[2], asked[3], asked[4], hr_from, from == device, library->SetName(L"library"));
    if (from) from->Release();
    const SIZE_T bare = library->GetSerializedSize();
    device->CreateGraphicsPipelineState(&other, IID_PPV_ARGS(&second));
    keep(second);
    const HRESULT hr_store = library->StorePipeline(L"first", first), hr_twice = library->StorePipeline(L"first", first), hr_taken = library->StorePipeline(L"first", second), hr_alias = library->StorePipeline(L"alias", first),
                  hr_second = library->StorePipeline(L"second", second), hr_case = library->StorePipeline(L"FIRST", second);
    line("library_store", "%08lx twice=%08lx taken=%08lx alias=%08lx second=%08lx case=%08lx", hr_store, hr_twice, hr_taken, hr_alias, hr_second, hr_case);
    const auto load = [&](ID3D12PipelineLibrary *where, const wchar_t *name, const D3D12_GRAPHICS_PIPELINE_STATE_DESC &desc, ID3D12PipelineState **out) {
        *out = (ID3D12PipelineState *)1;
        const HRESULT result = where->LoadGraphicsPipeline(name, &desc, IID_PPV_ARGS(out));
        if (*out == (ID3D12PipelineState *)1) *out = NULL;
        else keep(*out);
        return result;
    };
    const auto loads = [&](const char *what, ID3D12PipelineLibrary *where) {
        ID3D12PipelineState *got[6] = {};
        const HRESULT same = load(where, L"first", pso, &got[0]), again = load(where, L"first", pso, &got[1]), alias = load(where, L"alias", pso, &got[2]), changed = load(where, L"first", other, &got[3]), missing = load(where, L"nobody", pso, &got[4]),
                      upper = load(where, L"FIRST", other, &got[5]);
        D3D12_COMPUTE_PIPELINE_STATE_DESC compute = {};
        compute.pRootSignature = root;
        ID3D12PipelineState *none_such = NULL;
        const HRESULT kind = where->LoadComputePipeline(L"first", &compute, IID_PPV_ARGS(&none_such));
        keep(none_such);
        line(what, "same=%08lx/%d again=%08lx/%d alias=%08lx/%d changed=%08lx/%d missing=%08lx/%d upper=%08lx/%d compute=%08lx is_first=%d is_same=%d", same, !!got[0], again, !!got[1], alias, !!got[2], changed, !!got[3], missing, !!got[4], upper, !!got[5], kind,
             got[0] == first, got[0] == got[1]);
        return got[0];
    };
    ID3D12PipelineState *loaded = loads("library_load", library);
    // 描述里只改一样，还认不认得是同一条；拿不到的时候碰不碰程序给的地方；没有名字的；库自己留不留着
    ID3D12PipelineLibrary *own = NULL;
    if (SUCCEEDED(device1->CreatePipelineLibrary(NULL, 0, IID_PPV_ARGS(&own))) && keep(own)) {
        D3D12_GRAPHICS_PIPELINE_STATE_DESC base = pso;
        base.GS = {};
        base.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        ID3D12PipelineState *third = NULL;
        hr = device->CreateGraphicsPipelineState(&base, IID_PPV_ARGS(&third));
        const HRESULT hr_put = third ? own->StorePipeline(L"base", third) : E_FAIL, hr_nameless = third ? own->StorePipeline(NULL, third) : E_FAIL;
        line("library_own", "%08lx %08lx nameless=%08lx", hr, hr_put, hr_nameless);
        const D3D12_INPUT_ELEMENT_DESC lower = { "number", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 };
        ID3D12RootSignature *twin = NULL;
        device->CreateRootSignature(0, vs_strip_dxil, sizeof vs_strip_dxil, IID_PPV_ARGS(&twin));
        keep(twin);
        static const char *const names[] = { "nothing", "multisample", "aa_line", "conservative", "logic_op", "node", "blend_unused", "stencil_unused", "depth_unused", "sample_mask", "write_mask", "depth_bias", "semantic_case", "root_twin", "strip_cut", "depth_clip", "topology", "independent" };
        for (UINT i = 0; i < sizeof names / sizeof *names; i++) {
            D3D12_GRAPHICS_PIPELINE_STATE_DESC one = base;
            switch (i) {
            case 1: one.RasterizerState.MultisampleEnable = !one.RasterizerState.MultisampleEnable; break;
            case 2: one.RasterizerState.AntialiasedLineEnable = !one.RasterizerState.AntialiasedLineEnable; break;
            case 3: one.RasterizerState.ConservativeRaster = D3D12_CONSERVATIVE_RASTERIZATION_MODE_ON; break;
            case 4: one.BlendState.RenderTarget[0].LogicOp = D3D12_LOGIC_OP_XOR; break;
            case 5: one.NodeMask = 1; break;
            case 6: one.BlendState.RenderTarget[0].SrcBlend = D3D12_BLEND_SRC_ALPHA; break;
            case 7: one.DepthStencilState.StencilReadMask ^= 0x0f; break;
            case 8: one.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_GREATER; break;
            case 9: one.SampleMask ^= 2; break;
            case 10: one.BlendState.RenderTarget[0].RenderTargetWriteMask ^= 8; break;
            case 11: one.RasterizerState.DepthBias = 3; break;
            case 12: one.InputLayout = { &lower, 1 }; break;
            case 13: one.pRootSignature = twin; break;
            case 14: one.IBStripCutValue = D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_0xFFFF; break;
            case 15: one.RasterizerState.DepthClipEnable = !one.RasterizerState.DepthClipEnable; break;
            case 16: one.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE; break;
            case 17: one.BlendState.IndependentBlendEnable = !one.BlendState.IndependentBlendEnable; break;
            }
            ID3D12PipelineState *made = NULL, *got = (ID3D12PipelineState *)1;
            const HRESULT hr_made = device->CreateGraphicsPipelineState(&one, IID_PPV_ARGS(&made));
            if (made) made->Release();
            const HRESULT hr_got = own->LoadGraphicsPipeline(L"base", &one, IID_PPV_ARGS(&got));
            char what[64];
            snprintf(what, sizeof what, "library_changed_%s", names[i]);
            line(what, "makes=%08lx loads=%08lx out=%d", hr_made, hr_got, !got ? 0 : got == (ID3D12PipelineState *)1 ? 1 : 2);
            if (got && got != (ID3D12PipelineState *)1) got->Release();
        }
        ID3D12PipelineState *nobody = (ID3D12PipelineState *)1, *kind = (ID3D12PipelineState *)1;
        D3D12_COMPUTE_PIPELINE_STATE_DESC compute = {};
        compute.pRootSignature = root;
        const HRESULT hr_nobody = own->LoadGraphicsPipeline(L"nobody", &base, IID_PPV_ARGS(&nobody)), hr_kind = own->LoadComputePipeline(L"base", &compute, IID_PPV_ARGS(&kind));
        line("library_out", "nobody=%08lx/%d kind=%08lx/%d", hr_nobody, nobody == (ID3D12PipelineState *)1, hr_kind, kind == (ID3D12PipelineState *)1);
        // 程序都放掉了再拿：拿得到，能不能用另说。引用数只当线索
        const ULONG left = third ? third->Release() : 99;
        ID3D12PipelineState *late = NULL;
        const HRESULT hr_late = own->LoadGraphicsPipeline(L"base", &base, IID_PPV_ARGS(&late));
        const ULONG left_late = late ? late->Release() : 99;
        line("library_late", "%08lx left=%lu then=%lu", hr_late, left, left_late);
    }
    const SIZE_T size = library->GetSerializedSize();
    std::vector<BYTE> kept(size + 64, 0xcd);
    const HRESULT hr_small = library->Serialize(kept.data(), size - 1), hr_exact = library->Serialize(kept.data(), size);
    const bool over = kept[size] != 0xcd;
    const HRESULT hr_roomy = library->Serialize(kept.data(), size + 64);
    line("library_keep", "bare=%d grew=%d small=%08lx exact=%08lx over=%d roomy=%08lx", bare > 0, size > bare, hr_small, hr_exact, over, hr_roomy);
    line("info_library_keep", "bare=%u full=%u", (UINT)bare, (UINT)size);
    ID3D12PipelineLibrary *back = NULL, *cut = NULL, *longer = NULL;
    const HRESULT hr_back = device1->CreatePipelineLibrary(kept.data(), size, IID_PPV_ARGS(&back)), hr_cut = device1->CreatePipelineLibrary(kept.data(), size / 2, IID_PPV_ARGS(&cut)),
                  hr_longer = device1->CreatePipelineLibrary(kept.data(), size + 64, IID_PPV_ARGS(&longer));
    keep(back), keep(cut), keep(longer);
    line("library_back", "%08lx cut=%08lx longer=%08lx", hr_back, hr_cut, hr_longer);
    if (back) {
        ID3D12PipelineState *from_disk = loads("library_back_load", back);
        const HRESULT hr_there = back->StorePipeline(L"first", second), hr_new = back->StorePipeline(L"third", second);
        line("library_back_store", "there=%08lx new=%08lx same_size=%d", hr_there, hr_new, back->GetSerializedSize() > size);
        if (from_disk) loaded = from_disk;
    }
    // 从库里拿出来的一样能画
    if (loaded) {
        ID3DBlob *of_loaded = NULL;
        const HRESULT hr_of = loaded->GetCachedBlob(&of_loaded);
        line("library_loaded_blob", "%08lx some=%d", hr_of, of_loaded && of_loaded->GetBufferSize() > 0);
        keep(of_loaded);
    }
    // 按状态流拿
    ID3D12PipelineLibrary1 *library1 = NULL;
    if (SUCCEEDED(library->QueryInterface(IID_PPV_ARGS(&library1))) && keep(library1)) {
        struct alignas(void *) Root { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE; ID3D12RootSignature *value; };
        struct alignas(void *) Code { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type; D3D12_SHADER_BYTECODE value; };
        struct alignas(void *) Layout { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT; D3D12_INPUT_LAYOUT_DESC value; };
        struct alignas(void *) Shape { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY; D3D12_PRIMITIVE_TOPOLOGY_TYPE value; };
        struct alignas(void *) Formats { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS; D3D12_RT_FORMAT_ARRAY value; };
        struct alignas(void *) Raster { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER; D3D12_RASTERIZER_DESC value; };
        struct { Root root; Code vs, ps; Layout layout; Shape shape; Formats formats; Raster raster; } parts;
        parts.root.value = root;
        parts.vs = { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, pso.VS }, parts.ps = { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, { ps_strip_dxil, sizeof ps_strip_dxil } };
        parts.layout.value = pso.InputLayout, parts.shape.value = pso.PrimitiveTopologyType, parts.formats.value = {}, parts.formats.value.NumRenderTargets = 1, parts.formats.value.RTFormats[0] = pso.RTVFormats[0], parts.raster.value = pso.RasterizerState;
        const D3D12_PIPELINE_STATE_STREAM_DESC stream = { sizeof parts, &parts };
        ID3D12Device2 *device2 = NULL;
        device->QueryInterface(IID_PPV_ARGS(&device2)), keep(device2);
        ID3D12PipelineState *streamed = NULL, *got = NULL, *mixed = NULL;
        const HRESULT hr_made = device2 ? device2->CreatePipelineState(&stream, IID_PPV_ARGS(&streamed)) : E_FAIL;
        keep(streamed);
        const HRESULT hr_put = streamed ? library1->StorePipeline(L"stream", streamed) : E_FAIL, hr_got = library1->LoadPipeline(L"stream", &stream, IID_PPV_ARGS(&got)), hr_mixed = library1->LoadPipeline(L"first", &stream, IID_PPV_ARGS(&mixed));
        keep(got), keep(mixed);
        line("library_stream", "made=%08lx put=%08lx got=%08lx/%d mixed=%08lx/%d", hr_made, hr_put, hr_got, !!got, hr_mixed, !!mixed);
    }
    D3D12_FEATURE_DATA_SHADER_CACHE cache = {};
    hr = device->CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE, &cache, sizeof cache);
    line("library_support", "%08lx single=%d library=%d", hr, !!(cache.SupportFlags & D3D12_SHADER_CACHE_SUPPORT_SINGLE_PSO), !!(cache.SupportFlags & D3D12_SHADER_CACHE_SUPPORT_LIBRARY));
}

// 视图是一种形状、着色器里声明的是另一种（shapes.hlsl）。文档说要对得上，可真有引擎靠它：Godot 4.8 拿「只看一层的数组」视图给 Texture2D、RWTexture2D 用
static void view_shapes(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE code[4]; } ways[2] = {
        { "plain", { USUAL_CODE(shape_flat), USUAL_CODE(shape_array), USUAL_CODE(shape_cube), USUAL_CODE(shape_cubes) } },
        { "heap", { USUAL_CODE(shape_heap_flat), USUAL_CODE(shape_heap_array), USUAL_CODE(shape_heap_cube), USUAL_CODE(shape_heap_cubes) } },
    };
    static const char *const kinds[4] = { "flat", "array", "cube", "cubes" };
    static const char *const seen_as[7] = { "flat", "one", "three", "cube", "cubes", "swapped", "six" }, *const drawn_as[3] = { "flat", "one", "three" };
    const DXGI_FORMAT wide = DXGI_FORMAT_R32G32B32A32_FLOAT;
    for (const auto &way : ways) {
        char name[60];
        snprintf(name, sizeof name, "shape_%s", way.name);
        UseKept keep;
        Submit gpu;
        ClearHeaps heaps;
        UseViews colors;
        ID3D12RootSignature *root = NULL;
        ID3D12PipelineState *steps[4] = {};
        ID3D12GraphicsCommandList *list = NULL;
        ID3D12Resource *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 28 * 64, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                       *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, 28 * 64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)),
                       *source = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, wide, 4, 4, 8, 2, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET, NULL)),
                       *drawn[7] = {}; // 声明两种、视图三种各一张，最后一张给立方体那两种垫着
        bool made = answer && back && source && gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) && heaps.open(device, 14) && colors.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) &&
                    SUCCEEDED(device->CreateRootSignature(0, way.code[0].pShaderBytecode, way.code[0].BytecodeLength, IID_PPV_ARGS(&root))) && keep(root) &&
                    SUCCEEDED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))) && keep(list);
        for (UINT i = 0; i < 4 && made; i++) {
            D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
            pso.pRootSignature = root, pso.CS = way.code[i];
            made = SUCCEEDED(device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&steps[i]))) && keep(steps[i]);
        }
        for (UINT i = 0; i < 7 && made; i++)
            made = (drawn[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, wide, 4, 4, 8, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, NULL)));
        if (!made) {
            line(name, "setup failed");
            continue;
        }
        const auto cell = [&](UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ heaps.shown->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * heaps.step }; };
        // 第 s 层第 m 级全是 s * 10 + m + 1，后三个分量各多四分之一
        for (UINT s = 0; s < 8; s++)
            for (UINT m = 0; m < 2; m++) {
                D3D12_RENDER_TARGET_VIEW_DESC v = {};
                v.Format = wide, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray = { m, s, 1, 0 };
                const float shade = (float)(s * 10 + m + 1), four[4] = { shade, shade + 0.25f, shade + 0.5f, shade + 0.75f };
                device->CreateRenderTargetView(source, &v, colors.at[0]);
                list->ClearRenderTargetView(colors.at[0], four, 0, NULL);
            }
        barrier(list, source, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        for (UINT i = 0; i < 7; i++) {
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.Format = wide, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
            switch (i) {
            case 0: v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D = { 0, 2, 0, 0.0f }; break;
            case 2: v.Texture2DArray = { 0, 2, 1, 3, 0, 0.0f }; break;
            case 3: v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBE, v.TextureCube = { 0, 2, 0.0f }; break;
            case 4: v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBEARRAY, v.TextureCubeArray = { 0, 2, 1, 1, 0.0f }; break;
            case 5: v.Shader4ComponentMapping = D3D12_ENCODE_SHADER_4_COMPONENT_MAPPING(3, 0, 1, 2); [[fallthrough]]; // 转着换：换两遍就看得出来
            case 1: v.Texture2DArray = { 0, 2, 2, 1, 0, 0.0f }; break;
            default: v.Texture2DArray = { 0, 2, 1, 6, 0, 0.0f }; break;
            }
            device->CreateShaderResourceView(source, &v, cell(i));
        }
        for (UINT i = 0; i < 7; i++) { // 先整张清成 0
            const float zero[4] = {};
            D3D12_UNORDERED_ACCESS_VIEW_DESC all = {};
            all.Format = wide, all.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2DARRAY, all.Texture2DArray = { 0, 0, 8, 0 };
            heaps.view(device, 7 + i, drawn[i], all);
            list->SetDescriptorHeaps(1, &heaps.shown);
            list->ClearUnorderedAccessViewFloat(heaps.gpu(7 + i), heaps.cpu(7 + i), drawn[i], zero, 0, NULL);
        }
        HRESULT closed = list->Close();
        DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        for (UINT i = 0; i < 6; i++) { // 清完了再换成要考的视图：清的那几条已经做完
            D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
            v.Format = wide, v.ViewDimension = i % 3 ? D3D12_UAV_DIMENSION_TEXTURE2DARRAY : D3D12_UAV_DIMENSION_TEXTURE2D;
            if (i % 3) v.Texture2DArray = i % 3 == 1 ? D3D12_TEX2D_ARRAY_UAV{ 0, 2, 1, 0 } : D3D12_TEX2D_ARRAY_UAV{ 0, 1, 3, 0 };
            heaps.view(device, 7 + i, drawn[i], v);
        }
        list->Reset(gpu.allocator, NULL);
        list->SetDescriptorHeaps(1, &heaps.shown);
        list->SetComputeRootSignature(root);
        list->SetComputeRootUnorderedAccessView(3, answer->GetGPUVirtualAddress());
        for (UINT k = 0; k < 4; k++)
            for (UINT v = 0; v < 7; v++) {
                const UINT to = k < 2 && v < 3 ? 7 + k * 3 + v : 13;
                const UINT numbers[4] = { (k * 7 + v) * 64, v, to, 0x43fa0000 }; // 500
                list->SetPipelineState(steps[k]);
                list->SetComputeRoot32BitConstants(0, 4, numbers, 0);
                list->SetComputeRootDescriptorTable(1, heaps.gpu(v));
                list->SetComputeRootDescriptorTable(2, heaps.gpu(to));
                list->Dispatch(1, 1, 1);
            }
        Staged seen[6];
        for (UINT i = 0; i < 6; i++) barrier(list, drawn[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE), stage_readback(device, list, drawn[i], 0, 8, seen[i]);
        barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, answer, 0, 28 * 64);
        closed = list->Close();
        waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const UINT *words = NULL;
        if (FAILED(closed) || waited || FAILED(back->Map(0, NULL, (void **)&words)) || !words) {
            line(name, "close=%08lx wait=%lu", closed, waited);
            continue;
        }
        const auto number = [&](UINT i) { float f; memcpy(&f, &words[i], 4); return f; };
        for (UINT k = 0; k < 4; k++)
            for (UINT v = 0; v < 7; v++) {
                const UINT i = (k * 7 + v) * 16;
                // 立方体和二维混着用的没有定论（真 Windows 的软件渲染器把二维的当成六面都一样），只记不比；只剩同一族的互换
                const bool settled = k < 2 ? v != 3 && v != 4 : v == 3 || v == 4;
                snprintf(name, sizeof name, "%sshape_%s_%s_from_%s", settled ? "" : "info_", way.name, kinds[k], seen_as[v]);
                line(name, "first=%g,%g,%g,%g more=%g,%g,%g size=%u,%u,%u,%u", number(i), number(i + 1), number(i + 2), number(i + 3), number(i + 4), number(i + 5), number(i + 6), words[i + 8], words[i + 9],
                     words[i + 10], words[i + 11]);
                if (k > 1 || v > 2) continue;
                snprintf(name, sizeof name, "shape_%s_%s_onto_%s", way.name, kinds[k], drawn_as[v]);
                char text[200] = "";
                Staged &s = seen[k * 3 + v];
                if (FAILED(s.buffer->Map(0, NULL, (void **)&s.mapped)) || !s.mapped) continue;
                for (UINT z = 0; z < 8; z++) snprintf(text + strlen(text), sizeof text - strlen(text), "%s%g", z ? "," : "", ((const float *)s.at(z, 0, 1))[4]);
                line(name, "layers=%s size=%u,%u,%u", text, words[i + 12], words[i + 13], words[i + 14]);
            }
        back->Unmap(0, NULL);
    }
}

// 多重采样的质量档：0 到 NumQualityLevels - 1 以外还有两个写死的（d3d12.h 的 D3D12_STANDARD_MULTISAMPLE_PATTERN、D3D12_CENTER_MULTISAMPLE_PATTERN），Godot 4.8 一律用头一个
static void sample_qualities(ID3D12Device *device)
{
    static const struct { const char *name; UINT quality; } asked[5] = { { "zero", 0 }, { "standard", 0xffffffff }, { "center", 0xfffffffe }, { "one", 1 }, { "odd", 0xfffffffd } };
    ID3D12Device2 *device2 = NULL;
    device->QueryInterface(IID_PPV_ARGS(&device2));
    UseKept outer;
    outer(device2);
    for (const auto &q : asked) {
        char name[60], text[400] = "";
        UseKept keep;
        for (UINT count : { 1u, 2u, 4u }) // 8 倍的不是每块显卡都有
            for (UINT deep = 0; deep < 2; deep++) {
                D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, deep ? DXGI_FORMAT_D32_FLOAT : DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1,
                                                        deep ? D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL : D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
                desc.SampleDesc = { count, q.quality };
                HRESULT hr = E_FAIL;
                ID3D12Resource *made = keep(make_resource(device, desc, deep ? D3D12_RESOURCE_STATE_DEPTH_WRITE : D3D12_RESOURCE_STATE_RENDER_TARGET, &hr));
                const UINT told = made ? made->GetDesc().SampleDesc.Quality : 0;
                snprintf(text + strlen(text), sizeof text - strlen(text), " %ux%s=%08lx/%x%s", count, deep ? "deep" : "color", hr, told, device->GetResourceAllocationInfo(0, 1, &desc).SizeInBytes == ~0ull ? "!" : "");
            }
        snprintf(name, sizeof name, "samples_quality_%s", q.name);
        line(name, "%s", text + 1);
        // 放进堆里的那种建法
        D3D12_HEAP_DESC room = {};
        room.SizeInBytes = 16u << 20, room.Properties.Type = D3D12_HEAP_TYPE_DEFAULT, room.Alignment = D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT, room.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES;
        ID3D12Heap *heap = NULL;
        const HRESULT heaped = device->CreateHeap(&room, IID_PPV_ARGS(&heap));
        keep(heap);
        HRESULT placed[3] = { E_FAIL, E_FAIL, E_FAIL };
        for (UINT i = 0; i < 3 && heap; i++) {
            D3D12_RESOURCE_DESC desc = texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
            desc.SampleDesc = { 1u << i, q.quality };
            ID3D12Resource *made = NULL;
            placed[i] = device->CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, NULL, IID_PPV_ARGS(&made));
            keep(made);
        }
        snprintf(name, sizeof name, "samples_quality_%s_placed", q.name);
        line(name, "heap=%08lx 1x=%08lx 2x=%08lx 4x=%08lx", heaped, placed[0], placed[1], placed[2]);
    }
    // 拿来画：图、管线各写一种质量档，三角形的边上算出来几成
    for (UINT i = 0; i < 3; i++)
        for (UINT k = 0; k < 3; k++) {
            Submit gpu;
            Canvas canvas;
            Plain plain;
            UseKept keep;
            UseViews views;
            char name[60];
            snprintf(name, sizeof name, "samples_quality_%s_with_%s", asked[i].name, asked[k].name);
            if (!gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) || !canvas.open(device) || !views.open(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV)) return;
            D3D12_RESOURCE_DESC desc = canvas.target->GetDesc();
            desc.SampleDesc = { 4, asked[i].quality }, desc.MipLevels = 1;
            HRESULT hr = E_FAIL;
            ID3D12Resource *many = keep(make_resource(device, desc, D3D12_RESOURCE_STATE_RENDER_TARGET, &hr));
            const bool ready = plain.open(device, 4, 0xffffffff, { triangle_ps_dxil, sizeof triangle_ps_dxil }, asked[k].quality);
            ID3D12GraphicsCommandList *list = NULL;
            if (!many || !ready || FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
                line(name, "make=%08lx pipeline=%08lx", hr, plain.hr);
                continue;
            }
            keep(list);
            D3D12_RENDER_TARGET_VIEW_DESC view = {};
            view.Format = desc.Format, view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
            device->CreateRenderTargetView(many, &view, views.at[0]);
            const float black[4] = { 0, 0, 0, 1 };
            D3D12_VIEWPORT viewport = { 0.0f, 0.0f, 64.0f, 64.0f, 0.0f, 1.0f };
            D3D12_RECT scissor = { 0, 0, 64, 64 };
            list->RSSetViewports(1, &viewport), list->RSSetScissorRects(1, &scissor);
            list->OMSetRenderTargets(1, &views.at[0], FALSE, NULL);
            list->ClearRenderTargetView(views.at[0], black, 0, NULL);
            plain.set(list);
            list->DrawInstanced(6, 1, 0, 0);
            barrier(list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
            barrier(list, canvas.target, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST);
            list->ResolveSubresource(canvas.target, 0, many, 0, desc.Format);
            barrier(list, canvas.target, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET);
            canvas.end(list);
            const HRESULT closed = list->Close();
            const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
            BYTE *bytes = NULL;
            UINT shades[5] = {};
            if (SUCCEEDED(canvas.readback->Map(0, NULL, (void **)&bytes)) && bytes) {
                for (UINT y = 0; y < 64; y++)
                    for (UINT x = 0; x < 64; x++) shades[(bytes[canvas.footprint.Offset + y * canvas.footprint.Footprint.RowPitch + x * 4] + 32) / 64]++;
                canvas.readback->Unmap(0, NULL);
            }
            line(name, "close=%08lx wait=%lu none=%u one=%u two=%u three=%u all=%u", closed, waited, shades[0], shades[1], shades[2], shades[3], shades[4]);
        }
}

// 微软的编译器不生成、别家的（Mesa 从 SPIR-V 编 DXIL，Godot 就这样）到处用的整数指令：字节码是汇编文本装配的（others_bits.ll）
// 一条计算：t0 是给的数，u0 收答案，跑这么多个 1×1×1 的组
static bool compute_words(ID3D12Device *device, const char *what, D3D12_SHADER_BYTECODE code, const void *given, UINT given_bytes, UINT groups, UINT *out, UINT words)
{
    UseKept keep;
    Submit gpu;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *step = NULL;
    ID3D12GraphicsCommandList *list = NULL;
    D3D12_ROOT_PARAMETER parameters[2] = {};
    parameters[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV, parameters[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_UAV;
    D3D12_ROOT_SIGNATURE_DESC desc = {};
    desc.NumParameters = 2, desc.pParameters = parameters;
    ID3DBlob *blob = NULL;
    HRESULT hr = D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, NULL);
    if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
    if (blob) blob->Release();
    keep(root);
    D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
    pso.pRootSignature = root, pso.CS = code;
    if (SUCCEEDED(hr)) hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&step));
    keep(step);
    ID3D12Resource *in = keep(upload_bytes(device, given, given_bytes)),
                   *answer = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, words * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)),
                   *back = keep(make_buffer(device, D3D12_HEAP_TYPE_READBACK, words * 4, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
    if (FAILED(hr) || !in || !answer || !back || !gpu.open(device, D3D12_COMMAND_LIST_TYPE_DIRECT) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list)))) {
        line(what, "pipeline=%08lx", hr);
        return false;
    }
    keep(list);
    list->SetComputeRootSignature(root);
    list->SetPipelineState(step);
    list->SetComputeRootShaderResourceView(0, in->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(1, answer->GetGPUVirtualAddress());
    list->Dispatch(groups, 1, 1);
    barrier(list, answer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list->CopyBufferRegion(back, 0, answer, 0, words * 4);
    const HRESULT closed = list->Close();
    const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
    const UINT *said = NULL;
    if (FAILED(closed) || waited || FAILED(back->Map(0, NULL, (void **)&said)) || !said) {
        line(what, "close=%08lx wait=%lu", closed, waited);
        return false;
    }
    memcpy(out, said, words * 4);
    back->Unmap(0, NULL);
    return true;
}

static void other_compilers(ID3D12Device *device)
{
    static const UINT given[][4] = { // 前三个是宽、起点、数（取位），四个一起是宽、起点、插什么、插进哪（插位），后两个是乘、除、带进位的加减
        { 8, 4, 0x12345678, 0xffffffff }, { 0, 4, 0x12345678, 0xaaaaaaaa }, { 32, 0, 0x87654321, 7 },      { 32, 5, 0x87654321, 0x80000000 }, { 31, 1, 0xfffffffe, 3 },
        { 40, 36, 0x89abcdef, 0x13579bdf }, { 5, 30, 0xc0000000, 0 },       { 1, 31, 0x80000000, 1 },      { 16, 16, 0xffff8000, 0xffff },    { 0xffffffff, 0xffffffff, 0x80000001, 0x80000001 },
        { 64, 64, 0x7fffffff, 0x7fffffff }, { 4, 28, 0xf0000000, 0xfffffffe }, { 12, 24, 0xdeadbeef, 0x10 }, { 31, 0, 0xffffffff, 0xffffffff }, { 24, 8, 0, 0x12345678 }, { 3, 2, 0x55555555, 10 },
    };
    enum { cases = sizeof given / sizeof *given, outs = 20 };
    static UINT words[cases * outs];
    if (!compute_words(device, "others_bits", USUAL_CODE(others_bits), given, sizeof given, cases, words, cases * outs)) return;
    for (UINT i = 0; i < cases; i++) {
        const UINT *w = words + i * outs;
        char name[40];
        snprintf(name, sizeof name, "others_bits_%u", i);
        line(name, "ibfe=%x ubfe=%x bfi=%x imul=%x:%x umul=%x:%x udiv=%x:%x add=%x+%x sub=%x-%x fixed=%x,%x,%x,%x,%x", w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7], w[8], w[9], w[10], w[11], w[12], w[13], w[14],
             w[15], w[16], w[17]);
    }
}

// 局部数组在开头一格一格填、后面按动态下标读，八种填法（shaders/tables.py）；flat 是一条分支也没有的那份，later 就没人写了。一格一个字母：j 是 0，往前一个少 1，往后一个多 1，! 是 77，? 是不该有的数
static void local_tables(ID3D12Device *device, const char *group, D3D12_SHADER_BYTECODE code)
{
    static const struct {
        const char *name;
        UINT count;
    } tables[] = { { "near", 78 }, { "ints", 128 }, { "floats", 90 }, { "twice", 128 }, { "mixed", 128 }, { "later", 128 }, { "again", 100 }, { "half", 64 } };
    enum { threads = 128, outs = 8 };
    static UINT given[threads][4], words[threads * outs];
    for (UINT i = 0; i < threads; i++) given[i][0] = i, given[i][1] = i % 5, given[i][2] = i % 3 ? i : i * 37 + 5, given[i][3] = 0;
    if (!compute_words(device, group, code, given, sizeof given, threads, words, threads * outs)) return;
    const auto letter = [](int v) { return v == 77 ? '!' : v < -9 || v > 9 ? '?' : (char)('j' + v); };
    for (UINT t = 0; t < outs; t++) {
        char now[threads + 1] = {}, before[threads + 1] = {}, name[40];
        for (UINT i = 0; i < tables[t].count; i++) {
            const UINT w = words[i * outs + t];
            float f;
            memcpy(&f, &w, 4);
            now[i] = letter(t == 2 ? (f > -10 && f < 10 ? (int)(f * 2) : 99) : t == 6 ? (int)w >> 16 : (int)w), before[i] = letter((short)(w & 65535));
        }
        snprintf(name, sizeof name, "%s_%s", group, tables[t].name);
        line(name, t == 6 ? "cells=%s before=%s" : "cells=%s", now, before);
    }
}

static void fences_many(ID3D12Device *device)
{
    UseKept keep;
    ID3D12Device1 *device1 = NULL;
    ID3D12Fence *fences[3] = {};
    if (FAILED(device->QueryInterface(IID_PPV_ARGS(&device1))) || !keep(device1)) return line("fences", "no device1");
    for (ID3D12Fence *&each : fences)
        if (FAILED(device->CreateFence(5, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&each))) || !keep(each)) return line("fences", "setup failed");
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, NULL);
    const auto rung = [&](DWORD wait) { return WaitForSingleObject(event, wait) == WAIT_OBJECT_0 ? 1 : 0; };
    for (int any = 0; any < 2; any++) {
        const D3D12_MULTIPLE_FENCE_WAIT_FLAGS flags = any ? D3D12_MULTIPLE_FENCE_WAIT_FLAG_ANY : D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL;
        const char *name = any ? "any" : "all";
        for (ID3D12Fence *each : fences) each->Signal(5);
        const UINT64 done[3] = { 5, 3, 0 }, some[3] = { 5, 7, 9 }, later[3] = { 6, 7, 9 };
        const HRESULT hr_done = device1->SetEventOnMultipleFenceCompletion(fences, done, 3, flags, event);
        const int at_done = rung(2000), once = rung(50);
        const HRESULT hr_some = device1->SetEventOnMultipleFenceCompletion(fences, some, 3, flags, event);
        const int at_some = rung(any ? 2000 : 100);
        fences[1]->Signal(7);
        const int at_one = rung(100);
        fences[2]->Signal(9);
        const int at_all = rung(any ? 100 : 2000);
        fences[0]->Signal(5), fences[1]->Signal(5), fences[2]->Signal(5);
        const HRESULT hr_later = device1->SetEventOnMultipleFenceCompletion(fences, later, 3, flags, event);
        const int at_later = rung(100);
        fences[2]->Signal(9);
        const int later_one = rung(any ? 2000 : 100);
        fences[0]->Signal(6), fences[1]->Signal(7);
        const int later_all = rung(any ? 100 : 2000);
        line((std::string("fences_") + name).c_str(), "done=%08lx/%d/%d some=%08lx/%d/%d/%d later=%08lx/%d/%d/%d", hr_done, at_done, once, hr_some, at_some, at_one, at_all, hr_later, at_later, later_one, later_all);
        // 没给事件：等到了才回来
        struct Late { ID3D12Fence *const *fences; int any; } late = { fences, any };
        for (ID3D12Fence *each : fences) each->Signal(5);
        HANDLE thread = CreateThread(NULL, 0, [](void *given) -> DWORD {
            const Late &l = *(const Late *)given;
            Sleep(150), l.fences[1]->Signal(7);
            if (!l.any) l.fences[0]->Signal(6), Sleep(50), l.fences[2]->Signal(9);
            return 0;
        }, &late, 0, NULL);
        const ULONGLONG from = GetTickCount64();
        const HRESULT hr_block = device1->SetEventOnMultipleFenceCompletion(fences, later, 3, flags, NULL);
        const ULONGLONG took = GetTickCount64() - from;
        WaitForSingleObject(thread, 5000), CloseHandle(thread);
        line((std::string("fences_block_") + name).c_str(), "%08lx waited=%d values=%d", hr_block, took >= 100, fences[1]->GetCompletedValue() == 7);
        const HRESULT hr_none = device1->SetEventOnMultipleFenceCompletion(fences, later, 0, flags, event);
        const int at_none = rung(100);
        const HRESULT hr_single = device1->SetEventOnMultipleFenceCompletion(fences + 1, later + 1, 1, flags, event);
        line((std::string("fences_few_") + name).c_str(), "none=%08lx/%d single=%08lx/%d", hr_none, at_none, hr_single, rung(2000));
    }
    // 同一个围栏等两个数
    ID3D12Fence *twice[2] = { fences[0], fences[0] };
    const UINT64 both[2] = { 100, 101 };
    fences[0]->Signal(50);
    const HRESULT hr = device1->SetEventOnMultipleFenceCompletion(twice, both, 2, D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL, event);
    fences[0]->Signal(100);
    const int half = rung(100);
    fences[0]->Signal(101);
    line("fences_twice", "%08lx %d %d", hr, half, rung(2000));
    CloseHandle(event);
}

int main(int argc, char **argv)
{
    if (argc > 2 && (!strcmp(argv[1], "--long") || !strcmp(argv[1], "--store") || !strcmp(argv[1], "--draws") || !strcmp(argv[1], "--turns") || !strcmp(argv[1], "--typed") || !strcmp(argv[1], "--tess") || !strcmp(argv[1], "--patches"))) {
        IDXGIFactory4 *factory = NULL;
        IDXGIAdapter1 *adapter = NULL;
        ID3D12Device *device = NULL;
        if (FAILED(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory))) || FAILED(factory->EnumAdapters1(0, &adapter)) ||
            FAILED(D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device))))
            return 1;
        if (!strcmp(argv[1], "--store")) return store_rounds(device, (DWORD)atoi(argv[2]));
        if (!strcmp(argv[1], "--turns")) { // 只把 last_own_turns 反复跑这么多遍：错得很少的，跑一遍看不出来
            for (int i = 0; i < atoi(argv[2]); i++) own_turns(device);
            return 0;
        }
        if (!strcmp(argv[1], "--patches")) return patch_cost(device, (UINT)atoi(argv[2]), argc > 3 ? (float)atof(argv[3]) : 8, argc > 4);
        if (!strcmp(argv[1], "--typed")) { // 只问类型缓冲的界、原子操作的先后，问这么多遍
            for (int i = 0; i < atoi(argv[2]); i++) typed_edges(device), atomics_wait(device);
            return 0;
        }
        if (!strcmp(argv[1], "--tess")) { // 只问曲面细分的，问这么多遍
            for (int i = 0; i < atoi(argv[2]); i++) tessellation(device);
            return 0;
        }
        if (!strcmp(argv[1], "--draws")) return draw_cost(device, (UINT)atoi(argv[2]), argc > 3 ? (UINT)atoi(argv[3]) : 300);
        int result = long_dispatch(device, (UINT)atoi(argv[2]));
        if (argc > 3) Sleep((DWORD)atoi(argv[3])); // 再赖着不走这么多毫秒：看保险会不会把不退的进程停掉
        line("long_dispatch_left", "%d", result);
        return result;
    }
    bool warp = argc > 1 && !strcmp(argv[1], "--warp");
    IDXGIFactory4 *factory = NULL;
    HRESULT hr = CreateDXGIFactory2(0, IID_PPV_ARGS(&factory));
    line("factory", "hr=%08lx", hr);
    if (FAILED(hr)) return 1;
    IDXGIAdapter1 *adapter = NULL;
    hr = warp ? factory->EnumWarpAdapter(IID_PPV_ARGS(&adapter)) : factory->EnumAdapters1(0, &adapter);
    line("adapter", "hr=%08lx warp=%d", hr, warp);
    if (FAILED(hr)) return 1;
    DXGI_ADAPTER_DESC1 desc = {};
    adapter->GetDesc1(&desc);
    // 适配器的名字、显存每台机器不一样：前缀写成 info，比的时候跳过
    line("info_adapter", "%ls vendor=%04x device=%04x flags=%x video=%lluMB shared=%lluMB", desc.Description, desc.VendorId, desc.DeviceId,
         desc.Flags, (unsigned long long)desc.DedicatedVideoMemory >> 20, (unsigned long long)desc.SharedSystemMemory >> 20);

    // 显存预算（IDXGIAdapter3::QueryVideoMemoryInfo）：数每台机器不一样，只比答什么、预算是不是正的、用了的有没有超预算
    IDXGIAdapter3 *adapter3 = NULL;
    HRESULT hr_query = adapter->QueryInterface(IID_PPV_ARGS(&adapter3));
    if (SUCCEEDED(hr_query)) {
        DXGI_QUERY_VIDEO_MEMORY_INFO local = {}, non_local = {}, junk = {};
        HRESULT hr_local = adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &local);
        HRESULT hr_non_local = adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &non_local);
        HRESULT hr_node = adapter3->QueryVideoMemoryInfo(1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &junk);
        HRESULT hr_group = adapter3->QueryVideoMemoryInfo(0, (DXGI_MEMORY_SEGMENT_GROUP)7, &junk);
        // 不问结果指针给 NULL 的：真 Windows 不查这个参数，直接崩（第一次问就崩在这里）
        HRESULT hr_reserve = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, 1 << 20);
        DXGI_QUERY_VIDEO_MEMORY_INFO after = {};
        adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &after);
        HRESULT hr_too_much = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, after.AvailableForReservation + 1);
        line("video_memory", "local=%08lx non_local=%08lx node1=%08lx group7=%08lx budget_positive=%d within=%d reserve=%08lx reserved=%llu too_much=%08lx",
             hr_local, hr_non_local, hr_node, hr_group, local.Budget > 0, local.CurrentUsage <= local.Budget, hr_reserve,
             (unsigned long long)after.CurrentReservation, hr_too_much);
        line("info_video_memory", "local budget=%lluMB usage=%lluMB available=%lluMB non_local budget=%lluMB usage=%lluMB available=%lluMB",
             (unsigned long long)local.Budget >> 20, (unsigned long long)local.CurrentUsage >> 20, (unsigned long long)local.AvailableForReservation >> 20,
             (unsigned long long)non_local.Budget >> 20, (unsigned long long)non_local.CurrentUsage >> 20,
             (unsigned long long)non_local.AvailableForReservation >> 20);
        adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, 0);
        adapter3->Release();
    } else {
        line("video_memory", "adapter3=%08lx", hr_query);
    }

    static const struct { const char *name; D3D_FEATURE_LEVEL level; } levels[] = {
        { "11_0", D3D_FEATURE_LEVEL_11_0 }, { "12_0", D3D_FEATURE_LEVEL_12_0 },
        { "12_1", D3D_FEATURE_LEVEL_12_1 }, { "12_2", D3D_FEATURE_LEVEL_12_2 },
    };
    for (const auto &l : levels) {
        char name[32];
        snprintf(name, sizeof name, "can_create_%s", l.name);
        // 文档：ppDevice 给 NULL 只问建不建得成，成的话答 S_FALSE
        line(name, "hr=%08lx", D3D12CreateDevice(adapter, l.level, __uuidof(ID3D12Device), NULL));
    }
    ID3D12Device *device = NULL;
    hr = D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device));
    line("create_device", "hr=%08lx", hr);
    if (FAILED(hr)) return 1;
    line("node_count", "%u", device->GetNodeCount());
    {
        IDXGIAdapter3 *adapter3 = NULL;
        if (SUCCEEDED(adapter->QueryInterface(IID_PPV_ARGS(&adapter3)))) {
            DXGI_QUERY_VIDEO_MEMORY_INFO before = {}, after = {};
            adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &before);
            HRESULT hr_reserve = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, 1 << 20);
            adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &after);
            HRESULT hr_too_much = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, after.AvailableForReservation + 1);
            HRESULT hr_non_local = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, 1 << 20);
            HRESULT hr_zero = adapter3->SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, 0);
            line("video_memory_device", "available_positive=%d reserve=%08lx reserved=%llu too_much=%08lx non_local=%08lx zero=%08lx", before.AvailableForReservation > 0,
                 hr_reserve, (unsigned long long)after.CurrentReservation, hr_too_much, hr_non_local, hr_zero);
            adapter3->Release();
        }
    }
    features(device);
    clear_and_read_back(device);
    upload_and_read_back(device);
    ordinals();
    root_signature_bytes(device);
    draw_triangle(device);
    draw_quad(device);
    compute_write(device);
    compute_timed(device);
    shader_flow(device);
    shader_shared(device);
    shader_bits(device);
    shader_pixel(device);
    shader_atoms(device);
    shader_quad(device);
    shader_loops(device);
    shader_arrays(device);
    shader_heap(device);
    shader_compare(device);
    shader_unset(device);
    freed_views(device);
    shader_geometry(device);
    shader_layers(device);
    heap_placed(device);
    draw_depth(device);
    draw_indexed_and_indirect(device);
    dispatch_indirect(device);
    footprints(device);
    typeless_views(device);
    texture_shapes(device);
    texture_recast(device);
    early_tests(device);
    precise_tests(device);
    order_tests(device);
    order_queues(device);
    order_crowd(device);
    for (UINT round = 0; round < 4; round++) keep_compute(device, round);
    for (UINT round = 0; round < 6; round++) keep_draw(device, round);
    for (UINT round = 0; round < 2; round++) share_vertex(device, round);
    share_kinds(device, false);
    share_kinds(device, true);
    cas_outside(device, false);
    cas_outside(device, true);
    across_lists(device);
    pack_tests(device, false);
    pack_tests(device, true);
    pack_canvas(device);
    strict_tests(device);
    divide_tests(device);
    planes_tests(device);
    format_flags(device);
    typed_formats(device);
    format_uses(device);
    format_alpha(device);
    format_atomics(device);
    format_shapes(device);
    deep_create(device);
    layout_append(device);
    line_textures(device);
    wash_tests(device);
    wash_between_draws(device);
    stamp_tests(device);
    stamp_list_tests(device);
    line_up_tests(device);
    queries(device);
    fence_waits(device);
    private_data(device, factory, adapter);
    queue_wait(device);
    device_identity(device, adapter);
    swap_chain(device, factory);
    stamp_present(device, factory);
    swap_full(device, factory);
    swap_hook(device, factory);
    common_features(device);
    common_memory(device);
    common_lists(device);
    common_samples(device);
    common_sample_reads(device);
    common_waves(device);
    common_rects(device);
    common_planes(device);
    common_passes(device);
    pipeline_stream(device);
    uav_clear_buffers(device);
    uav_clear_textures(device);
    vertex_edges(device);
    compute_many_rw(device);
    vertex_numbers(device);
    spots(device);
    many_formats(device);
    many_depths(device);
    many_resolves(device);
    many_shaders(device);
    sample_masks(device);
    bare_targets(device);
    cross_targets(device);
    strip_cuts(device);
    strip_cuts_many(device);
    root_back();
    pipeline_library(device);
    fences_many(device);
    view_shapes(device);
    sample_qualities(device);
    other_compilers(device);
    local_tables(device, "others_table", USUAL_CODE(others_tables));
    local_tables(device, "others_flat", USUAL_CODE(others_flat));
    fresh_textures(device);
    indirect_args(device);
    many_viewports(device);
    tessellation(device);
    many_conditions(device);
    many_passes(device);
    many_bundles(device);
    arrays(device);
    usual_shadows(device);
    usual_counters(device);
    usual_counter_edges(device);
    usual_crowds(device);
    usual_again(device);
    typed_edges(device);
    atomics_wait(device);
    copied_arrays(device);
    usual_own(device);
    straight_own(device);
    own_turns(device);
    wide_atomics(device);
    last_flow(device);
    usual_edges(device);
    usual_spots(device);
    old_bytecode(device);
    line("release", "%lu", device->Release());
    printf("END\tok\n");
    return 0;
}
