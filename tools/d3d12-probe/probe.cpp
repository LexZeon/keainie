// SPDX-License-Identifier: MIT
// 最小的 D3D12 程序（里程碑 M7b：自己写 D3D12 → Metal）：问设备能建到哪一级、支持哪些功能，再走一遍最短的画图路：
// 命令队列、命令列表、围栏，把一张 64x64 的渲染目标清成一个颜色，拷到回读缓冲里读出一个像素。
// 每样打一行 `D3D12/<名字>\t<值>`，真 Windows（CI 上是 WARP 软件适配器）、默认运行时、DXMT 测试版、我们自己的实现都跑它，逐行比。
// 依据只有公开文档：Direct3D 12 的参考（D3D12CreateDevice、ID3D12Device::CheckFeatureSupport、D3D12_FEATURE 各项的结构）。
// 功能那些行是显卡的事，每台机器不一样，比的是「游戏要的那几样有没有」；清屏和回读那几行每台机器都该一样。
//
// 编：tools/d3d12-probe/build.sh <放哪>        跑：d3d12-probe.exe [--warp]（--warp 只用软件适配器）
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "shaders/triangle_dxil.h"
#include "shaders/quad_dxil.h"
#include "shaders/compute_dxil.h"

static void line(const char *name, const char *format, ...)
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

int main(int argc, char **argv)
{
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
    features(device);
    clear_and_read_back(device);
    upload_and_read_back(device);
    ordinals();
    root_signature_bytes(device);
    draw_triangle(device);
    draw_quad(device);
    compute_write(device);
    heap_placed(device);
    draw_depth(device);
    line("release", "%lu", device->Release());
    printf("END\tok\n");
    return 0;
}
