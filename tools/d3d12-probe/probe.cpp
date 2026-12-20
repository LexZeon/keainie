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
    line("release", "%lu", device->Release());
    printf("END\tok\n");
    return 0;
}
