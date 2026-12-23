// SPDX-License-Identifier: MIT
// 老字节码（fxc 编的，着色器模型 5.0、5.1）的题：shaders/old.hlsl 每个入口跑一遍，一个操作一行答案。probe.cpp 的一部分，只在那里用。
// 输入都挑成算得准的数（二进制里正好、贴图正好落在四分之一格上）；各家允许差一点的（三角、开方、除法）只比头几位。
#pragma once
#include "shaders/old_dxbc.h"
#define OLD_CODE(name) D3D12_SHADER_BYTECODE { old_##name##_dxbc, sizeof old_##name##_dxbc }

// digits：几位有效数字；负的是凑到几分之一格（插值、贴图正好落在格上，各家差的那一丁点不能让它进到旁边一格）
static void old_number(char *said, size_t room, float v, int digits)
{
    const size_t at = strlen(said);
    if (v != v) snprintf(said + at, room - at, "nan");
    else if (digits < 0) snprintf(said + at, room - at, "%g", v < 0 ? -floor(-(double)v * -digits + 0.25) / -digits : floor((double)v * -digits + 0.25) / -digits);
    else snprintf(said + at, room - at, "%.*g", digits, v == 0 ? 0.0 : (double)v); // 零不分正负
}
// 一格 16 字节答案，几趟并排。digits 是 0 的照位写；OLD_HALVES 是半精度的位，NaN 里带什么各家不一样
enum { OLD_HALVES = 100 };
static void old_row(const char *name, const UINT *answer, UINT threads, UINT wide, UINT nth, int digits)
{
    char said[600] = "";
    for (UINT t = 0; t < threads; t++)
        for (UINT c = 0; c < 4; c++) {
            const UINT *v = answer + (t * wide + nth) * 4 + c;
            snprintf(said + strlen(said), sizeof said - strlen(said), "%s", c ? "," : t ? " | " : "");
            if (digits == OLD_HALVES && (*v & 0x7fff) > 0x7c00) strcat(said, "nan");
            else if (digits && digits != OLD_HALVES) old_number(said, sizeof said, *(const float *)v, digits);
            else snprintf(said + strlen(said), sizeof said - strlen(said), "%x", *v);
        }
    line(name, "%s", said);
}
static BYTE old_byte(const void *value, UINT b) { return ((const BYTE *)value)[b]; }
static WORD old_half(float v) // 只给算得准的数用：正好能放进半精度
{
    UINT b;
    memcpy(&b, &v, 4);
    return v == 0 ? 0 : (WORD)((b >> 16 & 0x8000) | (((b >> 23 & 255) - 112) << 10) | (b >> 13 & 0x3ff));
}
static BYTE old_texel(UINT mip, UINT z, UINT row, UINT b) // RGBA16F：第几级 100，层 200（层数多的只有一级），行 8，列 1，分量 0.25
{
    const WORD v = old_half((float)(mip * 100 + z * 200 + row * 8 + b / 8) + 0.25f * (float)(b % 8 / 2));
    return old_byte(&v, b % 2);
}

struct OldNumbers { // old.hlsl 的 b0
    float f[8][4];
    int n[8][4];
    UINT u[8][4];
    UINT which;
    float scale, spare[2];
};
static const OldNumbers old_numbers = {
    { { 1.5f, -2.25f, 3.5f, 0.75f }, { -0.5f, 2.5f, 3.5f, -4.75f }, { INFINITY, -0.0f, NAN, 0.0009765625f }, { 0.25f, -7.5f, 50.5f, 2.0f },
      { 0.34375f, 0.46875f, 0.5f, 1.0f }, { 0.53125f, 0.21875f, -1.0f, 0.25f }, { 0.71875f, 0.15625f, 2.0f, 0.5f }, { 0.90625f, 0.84375f, -1.0f, -4.0f } },
    { { 7, -9, 100000, -2147483647 - 1 }, { 3, 4, -7, 31 }, { -5, 33, 0x7fffffff, -1 }, { 1, -2, 12345, -6 }, { 1, 0, -3, 5 }, { -2, 2, 1, 1 }, { 7, -8, 0, 0 }, { 9, 1, 0, 0 } },
    { { 12, 0x7f800001, 0x00000123, 0xffff3c00 }, { 5, 0, 0xdeadbeef, 0x80000001 }, { 0x12345678, 0x00010000, 1, 0x7bff }, { 0, 0xffffffff, 0x8000, 0x3555 },
      { 3, 7, 0xfedcba98, 2 }, {}, {}, {} },
    2, 2.0f, { -0.25f, 0.25f },
};
// b1。8 到 11 行是正着放的变换，12 到 15 行是带透视的（w 从 0.5 到 1.5）；按 & 15 走循环的会碰到第 5 行的负数
static const float old_lines[16][4] = {
    { 1, 0.5f, 2, 1 }, { 2, 1, 2, 1 }, { 3, 1.5f, 2, 1 }, { 4, 2, 2, 1 }, { 5, 2.5f, 2, 1 }, { -1, 3, 2, 1 }, { 7, 3.5f, 2, 1 }, { 8, 4, 2, 1 },
    { 1, 0, 0, 0 }, { 0, 1, 0, 0 }, { 0, 0, 0.5f, 0.25f }, { 0, 0, 0, 1 }, { 1, 0, 0, 0 }, { 0, 1, 0, 0 }, { 0, 0, 0.5f, 0.25f }, { 0.5f, 0, 0, 1 },
};

struct OldRoom {
    ID3D12Device *device = NULL;
    Submit gpu;
    UseKept keep, more;
    UseViews colors, depths;
    ID3D12GraphicsCommandList *list = NULL;
    ID3D12RootSignature *root = NULL;
    ID3D12DescriptorHeap *views = NULL, *samplers = NULL;
    ID3D12Resource *numbers = NULL, *lines = NULL, *many = NULL, *results = NULL, *back = NULL;
    Staged up[10];
    enum { ANSWER = 0, ANSWER_BYTES = 16384, PUT = 16384, TALLY = 20480, MORE = 24576, LESS = 28672, COUNTS = 32768, BYTES = 49152 }; // 可读写的都在一个缓冲里
    D3D12_CPU_DESCRIPTOR_HANDLE at(UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ views->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) }; }
    D3D12_CPU_DESCRIPTOR_HANDLE pen(UINT i) { return D3D12_CPU_DESCRIPTOR_HANDLE{ samplers->GetCPUDescriptorHandleForHeapStart().ptr + (SIZE_T)i * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) }; }
    void structured(UINT where, UINT offset, UINT count, UINT stride, UINT counter)
    {
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, v.Buffer.FirstElement = offset / stride, v.Buffer.NumElements = count, v.Buffer.StructureByteStride = stride, v.Buffer.CounterOffsetInBytes = counter;
        device->CreateUnorderedAccessView(results, counter ? results : NULL, &v, at(where));
    }
    bool open(ID3D12Device *d)
    {
        device = d;
        if (!gpu.open(d, D3D12_COMMAND_LIST_TYPE_DIRECT) || !colors.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_RTV) || !depths.open(d, D3D12_DESCRIPTOR_HEAP_TYPE_DSV) ||
            FAILED(d->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, gpu.allocator, NULL, IID_PPV_ARGS(&list))))
            return false;
        keep(list);
        D3D12_DESCRIPTOR_HEAP_DESC desc = { D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 64, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&views)))) return false;
        keep(views);
        desc = { D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, 4, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0 };
        if (FAILED(d->CreateDescriptorHeap(&desc, IID_PPV_ARGS(&samplers)))) return false;
        keep(samplers);
        for (UINT i = 0; i < 4; i++) { // 平常的线性、比较；后两个给 5.1 的数组：线性、点
            D3D12_SAMPLER_DESC s = {};
            s.Filter = i == 1 ? D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT : i == 3 ? D3D12_FILTER_MIN_MAG_MIP_POINT : D3D12_FILTER_MIN_MAG_MIP_LINEAR;
            s.AddressU = s.AddressV = s.AddressW = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
            s.ComparisonFunc = i == 1 ? D3D12_COMPARISON_FUNC_LESS_EQUAL : D3D12_COMPARISON_FUNC_NEVER, s.MaxLOD = D3D12_FLOAT32_MAX;
            d->CreateSampler(&s, pen(i));
        }
        BYTE wide[512] = {};
        memcpy(wide, &old_numbers, sizeof old_numbers);
        numbers = keep(upload_bytes(d, wide, sizeof wide)), lines = keep(upload_bytes(d, old_lines, sizeof old_lines));
        BYTE start[BYTES] = {};
        UINT *w = (UINT *)start;
        w[0] = 999, w[1] = (UINT)-100;
        for (UINT i = 0; i < 16; i++) w[TALLY / 4 + i] = i == 2 ? 0xffffffff : i == 3 ? 4 : 0;
        for (UINT i = 0; i < 64; i++) w[LESS / 4 + i] = i * i;
        w[COUNTS / 4 + 2048] = 40; // 第三个计数器：LESS 里有 40 个
        ID3D12Resource *first = keep(upload_bytes(d, start, sizeof start));
        results = keep(make_buffer(d, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST));
        back = keep(make_buffer(d, D3D12_HEAP_TYPE_READBACK, BYTES, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST));
        if (!numbers || !lines || !first || !results || !back) return false;
        list->CopyBufferRegion(results, 0, first, 0, BYTES);
        barrier(list, results, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        return true;
    }
    ID3D12Resource *picture(D3D12_RESOURCE_DIMENSION dimension, DXGI_FORMAT format, UINT w, UINT h, UINT16 layers, UINT16 mips, D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE)
    {
        return more(make_resource(device, texture_desc(dimension, format, w, h, layers, mips, flags), D3D12_RESOURCE_STATE_COPY_DEST));
    }
    // 5.0 的十三种只读、八种可读写
    bool pictures()
    {
        const DXGI_FORMAT half = DXGI_FORMAT_R16G16B16A16_FLOAT;
        const D3D12_RESOURCE_DIMENSION flat = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        ID3D12Resource *t[9] = { picture(flat, half, 8, 8, 1, 4), picture(flat, half, 8, 8, 3, 1), picture(flat, half, 4, 4, 6, 1), picture(D3D12_RESOURCE_DIMENSION_TEXTURE3D, half, 8, 8, 4, 1),
                                 picture(flat, DXGI_FORMAT_R32G32B32A32_UINT, 8, 2, 1, 1), picture(flat, DXGI_FORMAT_R32_TYPELESS, 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL),
                                 picture(D3D12_RESOURCE_DIMENSION_TEXTURE1D, DXGI_FORMAT_R16G16_FLOAT, 8, 1, 1, 2), picture(flat, half, 4, 4, 12, 1), picture(D3D12_RESOURCE_DIMENSION_TEXTURE1D, DXGI_FORMAT_R32_FLOAT, 8, 1, 2, 1) };
        for (ID3D12Resource *one : t)
            if (!one) return false;
        // 层数多的那几张：第几个子资源就是第几层，一层加 200；一共就几百，半精度放得下（四分之一一格的要小于 512，多的只比整数）
        const auto layers = [](UINT sub, UINT z, UINT row, UINT b) { return old_texel(0, 0, row + (sub + z) * 5, b); };
        const auto wholes = [](UINT, UINT, UINT row, UINT b) { const UINT v = b / 4 * 0x1111111 + row * 0x80000000u; return old_byte(&v, b % 4); };
        const auto deep = [](UINT, UINT, UINT row, UINT b) { const float v = (float)((b / 4 + row * 3) % 8) / 8; return old_byte(&v, b % 4); };
        const auto pairs = [](UINT sub, UINT, UINT, UINT b) { const WORD v = old_half((float)(sub * 50 + b / 4) + 0.5f * (float)(b % 4 / 2)); return old_byte(&v, b % 2); };
        const auto singles = [](UINT sub, UINT, UINT, UINT b) { const float v = (float)(sub * 50 + b / 4) + 0.125f; return old_byte(&v, b % 4); };
        bool ok = stage_upload(device, list, t[0], 0, 4, up[0], old_texel) && stage_upload(device, list, t[1], 0, 3, up[1], layers) && stage_upload(device, list, t[2], 0, 6, up[2], layers) &&
                  stage_upload(device, list, t[3], 0, 1, up[3], layers) && stage_upload(device, list, t[4], 0, 1, up[4], wholes) && stage_upload(device, list, t[5], 0, 1, up[5], deep) &&
                  stage_upload(device, list, t[6], 0, 2, up[6], pairs) && stage_upload(device, list, t[7], 0, 8, up[7], layers) && stage_upload(device, list, t[7], 8, 4, up[8], layers) &&
                  stage_upload(device, list, t[8], 0, 2, up[9], singles);
        if (!ok) return false;
        static const D3D12_RESOURCE_STATES seen = (D3D12_RESOURCE_STATES)(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        for (ID3D12Resource *one : t) barrier(list, one, D3D12_RESOURCE_STATE_COPY_DEST, seen);
        D3D12_RESOURCE_DESC dots = texture_desc(flat, half, 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        dots.SampleDesc.Count = 4;
        many = more(make_resource(device, dots, D3D12_RESOURCE_STATE_RENDER_TARGET));
        float small[64];
        for (UINT i = 0; i < 64; i++) small[i] = (float)i + 0.5f;
        UINT items[60];
        for (UINT i = 0; i < 10; i++) {
            const float place[3] = { (float)i, (float)i + 0.25f, (float)i + 0.5f };
            memcpy(items + i * 6, place, 12), items[i * 6 + 3] = i * 7, items[i * 6 + 4] = (UINT)(-(int)i), items[i * 6 + 5] = i + 50;
        }
        BYTE colors_[64];
        for (UINT i = 0; i < 64; i++) colors_[i] = (BYTE)(i * 51 % 256);
        ID3D12Resource *raw = more(upload_bytes(device, small, sizeof small)), *made = more(upload_bytes(device, items, sizeof items)), *typed = more(upload_bytes(device, colors_, sizeof colors_));
        if (!many || !raw || !made || !typed) return false;
        for (UINT k = 0; k < 13; k++) {
            D3D12_SHADER_RESOURCE_VIEW_DESC v = {};
            v.Format = half, v.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            ID3D12Resource *of = NULL;
            switch (k) {
            case 0: of = t[0], v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D.MipLevels = 4; break;
            case 1: of = t[1], v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray.MipLevels = 1, v.Texture2DArray.ArraySize = 3; break;
            case 2: of = t[2], v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBE, v.TextureCube.MipLevels = 1; break;
            case 3: of = t[3], v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D, v.Texture3D.MipLevels = 1; break;
            case 4: of = many, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DMS; break;
            case 5: of = t[4], v.Format = DXGI_FORMAT_R32G32B32A32_UINT, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D.MipLevels = 1; break;
            case 6: of = t[5], v.Format = DXGI_FORMAT_R32_FLOAT, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D, v.Texture2D.MipLevels = 1; break;
            case 7: of = typed, v.Format = DXGI_FORMAT_R8G8B8A8_UNORM, v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Buffer.FirstElement = 3, v.Buffer.NumElements = 9; break;
            case 8: of = raw, v.Format = DXGI_FORMAT_R32_TYPELESS, v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Buffer.FirstElement = 4, v.Buffer.NumElements = 40, v.Buffer.Flags = D3D12_BUFFER_SRV_FLAG_RAW; break;
            case 9: of = made, v.Format = DXGI_FORMAT_UNKNOWN, v.ViewDimension = D3D12_SRV_DIMENSION_BUFFER, v.Buffer.FirstElement = 2, v.Buffer.NumElements = 7, v.Buffer.StructureByteStride = 24; break;
            case 10: of = t[6], v.Format = DXGI_FORMAT_R16G16_FLOAT, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE1D, v.Texture1D.MipLevels = 2; break;
            case 11: of = t[7], v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBEARRAY, v.TextureCubeArray.MipLevels = 1, v.TextureCubeArray.NumCubes = 2; break;
            default: of = t[8], v.Format = DXGI_FORMAT_R32_FLOAT, v.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE1DARRAY, v.Texture1DArray.MipLevels = 1, v.Texture1DArray.ArraySize = 2; break;
            }
            device->CreateShaderResourceView(of, &v, at(k));
        }
        return true;
    }
    ID3D12Resource *wrote[3] = {}; // out2、marks、out3
    bool writable()
    {
        wrote[0] = more(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32G32B32A32_FLOAT, 16, 4, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        wrote[1] = more(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R32_UINT, 16, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_COPY_DEST));
        wrote[2] = more(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, DXGI_FORMAT_R32_FLOAT, 8, 2, 4, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS), D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        if (!wrote[0] || !wrote[1] || !wrote[2] || !stage_upload(device, list, wrote[1], 0, 1, blank, [](UINT, UINT, UINT, UINT) { return (BYTE)0; })) return false;
        barrier(list, wrote[1], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        device->CreateUnorderedAccessView(wrote[0], NULL, NULL, at(13));
        D3D12_UNORDERED_ACCESS_VIEW_DESC v = {};
        v.Format = DXGI_FORMAT_R32_TYPELESS, v.ViewDimension = D3D12_UAV_DIMENSION_BUFFER, v.Buffer.NumElements = ANSWER_BYTES / 4, v.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
        device->CreateUnorderedAccessView(results, NULL, &v, at(14));
        structured(15, 16392, 48, 24, COUNTS); // 24 字节一项，起点要是整数项：683 * 24
        v.Format = DXGI_FORMAT_R32_UINT, v.Buffer = { TALLY / 4, 16, 0, 0, D3D12_BUFFER_UAV_FLAG_NONE };
        device->CreateUnorderedAccessView(results, NULL, &v, at(16));
        device->CreateUnorderedAccessView(wrote[1], NULL, NULL, at(17));
        structured(18, MORE, 64, 4, COUNTS + 4096), structured(19, LESS, 64, 4, COUNTS + 8192);
        device->CreateUnorderedAccessView(wrote[2], NULL, NULL, at(20));
        return true;
    }
    Staged blank;
    bool signature(const D3D12_ROOT_PARAMETER *params, UINT count)
    {
        const D3D12_ROOT_SIGNATURE_DESC desc = { count, params, 0, NULL, D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT };
        ID3DBlob *blob = NULL, *errors = NULL;
        HRESULT hr = D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &errors);
        if (SUCCEEDED(hr)) hr = device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), IID_PPV_ARGS(&root));
        if (errors) errors->Release();
        if (blob) blob->Release();
        return SUCCEEDED(hr) && keep(root);
    }
    bool ordinary() // b0、b1；t0 到 t12 和 u0 到 u7 一张表；s0、s1 一张表
    {
        const D3D12_DESCRIPTOR_RANGE both[2] = { { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 13, 0, 0, 0 }, { D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 8, 0, 0, 13 } }, taste = { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 2, 0, 0, 0 };
        D3D12_ROOT_PARAMETER p[4] = {};
        p[0].ParameterType = p[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV, p[1].Descriptor.ShaderRegister = 1;
        p[2].ParameterType = p[3].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        p[2].DescriptorTable = { 2, both }, p[3].DescriptorTable = { 1, &taste };
        return signature(p, 4);
    }
    void bind(bool draws)
    {
        ID3D12DescriptorHeap *both[2] = { views, samplers };
        list->SetDescriptorHeaps(2, both);
        const D3D12_GPU_DESCRIPTOR_HANDLE table = views->GetGPUDescriptorHandleForHeapStart(), taste = samplers->GetGPUDescriptorHandleForHeapStart();
        if (draws) {
            list->SetGraphicsRootSignature(root);
            list->SetGraphicsRootConstantBufferView(0, numbers->GetGPUVirtualAddress()), list->SetGraphicsRootConstantBufferView(1, lines->GetGPUVirtualAddress());
            list->SetGraphicsRootDescriptorTable(2, table), list->SetGraphicsRootDescriptorTable(3, taste);
        } else {
            list->SetComputeRootSignature(root);
            list->SetComputeRootConstantBufferView(0, numbers->GetGPUVirtualAddress()), list->SetComputeRootConstantBufferView(1, lines->GetGPUVirtualAddress());
            list->SetComputeRootDescriptorTable(2, table), list->SetComputeRootDescriptorTable(3, taste);
        }
    }
    bool compute(const char *name, D3D12_SHADER_BYTECODE code, UINT groups)
    {
        D3D12_COMPUTE_PIPELINE_STATE_DESC pso = {};
        pso.pRootSignature = root, pso.CS = code;
        ID3D12PipelineState *made = NULL;
        const HRESULT hr = device->CreateComputePipelineState(&pso, IID_PPV_ARGS(&made));
        if (FAILED(hr)) return line(name, "pipeline=%08lx", hr), false;
        list->SetPipelineState(keep(made));
        list->Dispatch(groups, 1, 1);
        D3D12_RESOURCE_BARRIER all = {};
        all.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        list->ResourceBarrier(1, &all);
        return true;
    }
    const UINT *run(const char *name) // 跑完，答可读写那个缓冲的内容
    {
        barrier(list, results, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        list->CopyBufferRegion(back, 0, results, 0, BYTES);
        const HRESULT closed = list->Close();
        const DWORD waited = SUCCEEDED(closed) ? gpu.run(list) : ~0u;
        const UINT *v = NULL;
        if (!waited && SUCCEEDED(back->Map(0, NULL, (void **)&v)) && v) return v;
        line(name, "close=%08lx wait=%lu removed=%08lx", closed, waited, device->GetDeviceRemovedReason());
        return NULL;
    }
};
// 一个计算着色器跑四趟，一个操作一行。digits：每个操作比几位有效数字，0 是照位比
static void old_compute(ID3D12Device *device, const char *name, D3D12_SHADER_BYTECODE code, const BYTE *digits, UINT count)
{
    OldRoom r;
    char said[60];
    if (!r.open(device) || !r.ordinary() || !r.pictures() || !r.writable()) return line(name, "setup failed");
    static const D3D12_RESOURCE_STATES seen = (D3D12_RESOURCE_STATES)(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    D3D12_RENDER_TARGET_VIEW_DESC v = {};
    v.Format = DXGI_FORMAT_R16G16B16A16_FLOAT, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    device->CreateRenderTargetView(r.many, &v, r.colors.at[0]);
    const float grey[4] = { 0.5f, 1.5f, 2.5f, 3.5f };
    r.list->ClearRenderTargetView(r.colors.at[0], grey, 0, NULL);
    barrier(r.list, r.many, D3D12_RESOURCE_STATE_RENDER_TARGET, seen);
    r.bind(false);
    if (!r.compute(name, code, 4)) return;
    const UINT *answer = r.run(name);
    for (UINT i = 0; answer && i < count; i++) {
        snprintf(said, sizeof said, "%s_%02u", name, i);
        old_row(said, answer, 4, 48, i, digits[i]);
    }
}
static void old_writes(ID3D12Device *device)
{
    OldRoom r;
    Staged seen[3];
    char said[900] = "", name[60];
    if (!r.open(device) || !r.ordinary() || !r.pictures() || !r.writable()) return line("old_write", "setup failed");
    static const D3D12_RESOURCE_STATES state = (D3D12_RESOURCE_STATES)(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    D3D12_RENDER_TARGET_VIEW_DESC v = {};
    v.Format = DXGI_FORMAT_R16G16B16A16_FLOAT, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    device->CreateRenderTargetView(r.many, &v, r.colors.at[0]);
    const float black[4] = {};
    r.list->ClearRenderTargetView(r.colors.at[0], black, 0, NULL);
    barrier(r.list, r.many, D3D12_RESOURCE_STATE_RENDER_TARGET, state);
    r.bind(false);
    if (!r.compute("old_write", OLD_CODE(write), 2)) return;
    for (UINT i = 0; i < 3; i++) {
        barrier(r.list, r.wrote[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, r.list, r.wrote[i], 0, 1, seen[i]);
    }
    const UINT *w = r.run("old_write");
    if (!w) return;
    for (Staged &one : seen)
        if (FAILED(one.buffer->Map(0, NULL, (void **)&one.mapped))) return line("old_write", "map failed");
    line("old_write_raw", "%d,%d,%u | %x,%x,%x,%x %x,%x,%x,%x %x,%x,%x,%x | %x,%x,%x,%x %x,%x,%x,%x %x,%x,%x,%x", (int)w[0], (int)w[1], w[2], w[4], w[5], w[6], w[7], w[8], w[9], w[10], w[11], w[12], w[13],
         w[14], w[15], w[16], w[17], w[18], w[19], w[20], w[21], w[22], w[23], w[24], w[25], w[26], w[27]);
    const UINT *t = w + r.TALLY / 4;
    line("old_write_tally", "%u,%x,%x,%u,%u,%u,%u", t[0], t[1], t[2], t[3], t[4], t[5], t[6]);
    line("old_write_counters", "%u,%u,%u", w[r.COUNTS / 4], w[r.COUNTS / 4 + 1024], w[r.COUNTS / 4 + 2048]);
    UINT total = 0, twice = 0;
    for (UINT i = 0; i < 64; i++) { // 添的次序不定：比总和，再看有没有丢的、重的
        total += w[r.MORE / 4 + i];
        for (UINT k = 0; k < i; k++) twice += i < 32 && w[r.MORE / 4 + i] == w[r.MORE / 4 + k];
    }
    line("old_write_append", "sum=%u twice=%u", total, twice);
    for (UINT i = 0; i < 48; i += i == 33 ? 7 : i == 40 ? 8 : 11) {
        const UINT *p = w + (16392 + i * 24) / 4;
        const float *f = (const float *)p;
        snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u:%g,%g,%g,%d,%d,%d", i ? " " : "", i, (double)f[0], (double)f[1], (double)f[2], (int)p[3], (int)p[4], (int)p[5]);
    }
    line("old_write_items", "%s", said);
    for (UINT row = 0; row < 2; row++) {
        said[0] = 0;
        for (UINT x = 0; x < 16; x += 3)
            for (UINT c = 0; c < 4; c++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%g", c ? "," : x ? " " : "", (double)((const float *)seen[0].at(0, 0, row))[x * 4 + c]);
        snprintf(name, sizeof name, "old_write_picture_%u", row);
        line(name, "%s", said);
    }
    for (UINT row = 0; row < 5; row++) {
        said[0] = 0;
        for (UINT x = 0; x < 16; x++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%x", x ? "," : "", ((const UINT *)seen[1].at(0, 0, row))[x]);
        snprintf(name, sizeof name, "old_write_marks_%u", row);
        line(name, "%s", said);
    }
    said[0] = 0;
    for (UINT z = 0; z < 2; z++)
        for (UINT y = 0; y < 2; y++)
            for (UINT x = 0; x < 8; x++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%g", x ? "," : z + y ? " " : "", (double)((const float *)seen[2].at(0, z, y))[x]);
    line("old_write_volume", "%s", said);
}
// 画：顶点属性、插值、贴图、深度、丢弃、正反面；四倍采样的各写各的；先测深度的；几何着色器；输出按下标写
static void old_draws(ID3D12Device *device)
{
    OldRoom r;
    static const D3D12_RESOURCE_STATES state = (D3D12_RESOURCE_STATES)(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    static const struct Corner {
        float place[3], uv[2];
        BYTE bones[4];
        float color[4];
    } corners[12] = {
#define OLD_CORNER(x, y, first) { { x, y, 0.5f }, { (x + 1) / 2, (1 - y) / 2 }, { first, first + 1, first + 2, first + 3 }, { x * 3, y, 0.5f, x } }
        OLD_CORNER(-1, 1, 8), OLD_CORNER(1, 1, 8), OLD_CORNER(-1, -1, 8), OLD_CORNER(1, 1, 8), OLD_CORNER(-1, -1, 8), OLD_CORNER(1, -1, 8), // 前三个是正面，后三个是反面
        OLD_CORNER(-1, 1, 12), OLD_CORNER(1, 1, 12), OLD_CORNER(-1, -1, 12), OLD_CORNER(1, 1, 12), OLD_CORNER(-1, -1, 12), OLD_CORNER(1, -1, 12),
    };
    static const D3D12_INPUT_ELEMENT_DESC layout[4] = {
        { "POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "BLENDINDICES", 0, DXGI_FORMAT_R8G8B8A8_UINT, 0, 20, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
        { "COLOR", 1, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 24, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0 },
    };
    if (!r.open(device) || !r.ordinary() || !r.pictures() || !r.writable()) return line("old_draw", "setup failed");
    const DXGI_FORMAT wide = DXGI_FORMAT_R32G32B32A32_FLOAT, half = DXGI_FORMAT_R16G16B16A16_FLOAT;
    enum { ALL, LEVEL, DOTS, EARLY, GEOMETRY, SPREAD, FOUR, DEEPER, NEARER, THIN, WAYS };
    static const char *const names[WAYS] = { "old_draw_all", "old_draw_level", "old_draw_dots", "old_draw_early", "old_draw_geometry", "old_draw_spread", "old_draw_four", "old_draw_deeper", "old_draw_nearer", "old_draw_thin" };
    ID3D12PipelineState *ways[WAYS] = {};
    for (UINT i = 0; i < WAYS; i++) {
        static const D3D12_SHADER_BYTECODE paints[WAYS] = { OLD_CODE(ps), OLD_CODE(level), OLD_CODE(dots), OLD_CODE(early), OLD_CODE(thin), OLD_CODE(spread_ps), OLD_CODE(four_ps), OLD_CODE(deeper), OLD_CODE(nearer), OLD_CODE(thin) };
        D3D12_SHADER_BYTECODE vs = OLD_CODE(vs);
        const bool alone = i == SPREAD || i == EARLY || i == DEEPER || i == NEARER;
        if (alone) vs = OLD_CODE(spread_vs); // 一整个三角形：斜边上的像素 WARP 会多跑
        if (i == FOUR) vs = OLD_CODE(four_vs); // 着色器模型 4 的三样一起
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(r.root, vs, paints[i], i == DOTS ? half : wide);
        if (!alone) pso.InputLayout = { layout, 4 };
        if (i == GEOMETRY) pso.GS = OLD_CODE(gs);
        if (i == FOUR) pso.GS = OLD_CODE(four_gs);
        if (i == DOTS) pso.SampleDesc.Count = 4;
        if (i == ALL) pso.NumRenderTargets = 3, pso.RTVFormats[1] = DXGI_FORMAT_R32G32_FLOAT, pso.RTVFormats[2] = DXGI_FORMAT_R32_UINT;
        if (i == ALL || (alone && i != SPREAD)) pso.DSVFormat = DXGI_FORMAT_D32_FLOAT, pso.DepthStencilState.DepthEnable = TRUE, pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS, pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        const HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&ways[i]));
        if (FAILED(hr)) line(names[i], "pipeline=%08lx", hr);
        r.keep(ways[i]);
    }
    // 目标：头三张一起画，3 是几何着色器的，4 是细节层，5 是解析出来的，6 是按下标的，7 是先测深度的，8 是着色器模型 4 的
    enum { TARGETS = 9 };
    UseKept keep;
    ID3D12Resource *shown[TARGETS] = {}, *deep = NULL, *guarded = NULL;
    static const DXGI_FORMAT formats[TARGETS] = { wide, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32_UINT, wide, wide, half, wide, wide, wide };
    const float none[4] = { -1, -1, -1, -1 }, zero[4] = {};
    for (UINT i = 0; i < TARGETS; i++) {
        shown[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, formats[i], i == 4 ? 24 : i == 8 ? 16 : 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!shown[i]) return line("old_draw", "no targets");
        device->CreateRenderTargetView(shown[i], NULL, r.colors.at[i]);
        r.list->ClearRenderTargetView(r.colors.at[i], formats[i] == DXGI_FORMAT_R32_UINT ? zero : none, 0, NULL);
    }
    deep = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_D32_FLOAT, 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
    if (!deep) return line("old_draw", "no depth");
    guarded = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_D32_FLOAT, 8, 8, 1, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL), D3D12_RESOURCE_STATE_DEPTH_WRITE));
    if (!guarded) return line("old_draw", "no depth");
    device->CreateDepthStencilView(deep, NULL, r.depths.at[0]), device->CreateDepthStencilView(guarded, NULL, r.depths.at[1]);
    for (UINT i = 0; i < 2; i++) r.list->ClearDepthStencilView(r.depths.at[i], D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
    D3D12_RENDER_TARGET_VIEW_DESC v = {};
    v.Format = half, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    device->CreateRenderTargetView(r.many, &v, r.colors.at[9]);
    r.list->ClearRenderTargetView(r.colors.at[9], zero, 0, NULL);
    ID3D12Resource *vertices = keep(upload_bytes(device, corners, sizeof corners));
    if (!vertices) return line("old_draw", "no vertices");
    const D3D12_VERTEX_BUFFER_VIEW view = { vertices->GetGPUVirtualAddress(), sizeof corners, sizeof corners[0] };
    r.bind(true);
    r.list->IASetVertexBuffers(0, 1, &view);
    r.list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    const auto draw = [&](UINT way, const D3D12_CPU_DESCRIPTOR_HANDLE *targets, UINT count, const D3D12_CPU_DESCRIPTOR_HANDLE *depth, float x, UINT vertices_, UINT first, float size = 8, LONG wide_ = 8) {
        if (!ways[way]) return;
        const D3D12_VIEWPORT viewport = { x, 0, size, size, 0, 1 };
        const D3D12_RECT scissor = { (LONG)x, 0, (LONG)x + wide_, 8 };
        r.list->RSSetViewports(1, &viewport), r.list->RSSetScissorRects(1, &scissor);
        r.list->OMSetRenderTargets(count, targets, FALSE, depth);
        r.list->SetPipelineState(ways[way]);
        r.list->DrawInstanced(vertices_, 1, first, 0);
    };
    // 贴图里 t4 是多重采样的那张，这一段正往里画：别的像素着色器没用到它
    draw(ALL, r.colors.at, 3, &r.depths.at[0], 0, 6, 0);
    draw(GEOMETRY, r.colors.at + 3, 1, NULL, 0, 6, 0);
    draw(LEVEL, r.colors.at + 4, 1, NULL, 0, 6, 0);
    draw(LEVEL, r.colors.at + 4, 1, NULL, 8, 6, 6); // 带透视的
    draw(LEVEL, r.colors.at + 4, 1, NULL, 16, 6, 0, 64); // 放大了八倍的：细节层是负的
    draw(DOTS, r.colors.at + 9, 1, NULL, 0, 6, 0);
    draw(SPREAD, r.colors.at + 6, 1, NULL, 0, 3, 0);
    draw(FOUR, r.colors.at + 8, 1, NULL, 0, 6, 0);
    draw(THIN, r.colors.at + 8, 1, NULL, 8, 6, 6); // 带透视的，插值方式各样都有
    draw(NEARER, r.colors.at + 7, 1, &r.depths.at[1], 0, 3, 0);
    draw(DEEPER, r.colors.at + 7, 1, &r.depths.at[1], 0, 3, 0, 8, 4); // 左半边：测的是着色器写的 0.5，比刚写的 0.125 远，画不上
    r.list->ClearDepthStencilView(r.depths.at[1], D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
    draw(DEEPER, r.colors.at + 7, 1, &r.depths.at[1], 0, 3, 0);
    draw(NEARER, r.colors.at + 7, 1, &r.depths.at[1], 0, 3, 0, 8, 4);
    draw(EARLY, r.colors.at + 7, 1, &r.depths.at[0], 0, 3, 0);
    barrier(r.list, r.many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
    barrier(r.list, shown[5], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST);
    r.list->ResolveSubresource(shown[5], 0, r.many, 0, half);
    barrier(r.list, r.many, D3D12_RESOURCE_STATE_RESOLVE_SOURCE, state);
    r.bind(false); // 四倍采样的单个采样点：读贴图的那个计算着色器第 5 格读的就是它
    if (!r.compute("old_draw", OLD_CODE(read), 4)) return;
    Staged seen[TARGETS], depth, guard;
    for (UINT i = 0; i < TARGETS; i++) {
        barrier(r.list, shown[i], i == 5 ? D3D12_RESOURCE_STATE_RESOLVE_DEST : D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, r.list, shown[i], 0, 1, seen[i]);
    }
    barrier(r.list, deep, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    barrier(r.list, guarded, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE);
    stage_readback(device, r.list, deep, 0, 1, depth), stage_readback(device, r.list, guarded, 0, 1, guard);
    const UINT *w = r.run("old_draw");
    if (!w) return;
    for (Staged &one : seen)
        if (!one.buffer || FAILED(one.buffer->Map(0, NULL, (void **)&one.mapped))) return line("old_draw", "map failed");
    if (!depth.buffer || FAILED(depth.buffer->Map(0, NULL, (void **)&depth.mapped)) || !guard.buffer || FAILED(guard.buffer->Map(0, NULL, (void **)&guard.mapped))) return line("old_draw", "map failed");
    static const UINT spots[8][2] = { { 0, 0 }, { 2, 1 }, { 4, 1 }, { 3, 3 }, { 6, 4 }, { 2, 6 }, { 4, 6 }, { 7, 7 } };
    char said[900];
    for (UINT part = 0; part < 4; part++) {
        static const char *const parts[4] = { "first", "second", "third", "depth" };
        said[0] = 0;
        for (const UINT(&at)[2] : spots) {
            if (said[0]) strcat(said, " ");
            const float *f = (const float *)(part == 3 ? depth : seen[part]).at(0, 0, at[1]) + at[0] * (part == 0 ? 4 : part == 1 ? 2 : 1);
            for (UINT c = 0; c < (part == 0 ? 4u : part == 1 ? 2u : 1u); c++) {
                if (c) strcat(said, ",");
                if (part == 2) snprintf(said + strlen(said), sizeof said - strlen(said), "%x", *(const UINT *)f);
                else old_number(said, sizeof said, f[c], part ? -8 : -4);
            }
        }
        char name[60];
        snprintf(name, sizeof name, "%s_%s", names[ALL], parts[part]);
        line(name, "%s", said);
    }
    for (UINT k = 0; k < 8; k++) {
        static const UINT which[8] = { 4, 4, 5, 6, 3, 8, 4, 8 };
        static const char *const what[8] = { "old_draw_level", "old_draw_perspective", "old_draw_dots", "old_draw_spread", "old_draw_geometry", "old_draw_four", "old_draw_magnified", "old_draw_between" };
        said[0] = 0;
        for (const UINT(&at)[2] : spots) {
            if (k == 2 && at[0] == 2 && at[1] == 6) continue; // 剪裁距离切掉一角的三角形，WARP 拆成两个，接缝正好穿过这个像素
            if (said[0]) strcat(said, " ");
            for (UINT c = k == 1 ? 2 : 0; c < 4; c++) { // 带透视的不比细节层
                float one;
                if (k == 2) {
                    const WORD h = ((const WORD *)seen[5].at(0, 0, at[1]))[at[0] * 4 + c];
                    const UINT bits = h & 0x7fff ? (UINT)(h & 0x8000) << 16 | (UINT)((h >> 10 & 31) + 112) << 23 | (UINT)(h & 0x3ff) << 13 : 0;
                    memcpy(&one, &bits, 4);
                } else one = ((const float *)seen[which[k]].at(0, 0, at[1]))[(at[0] + (k == 1 || k == 7 ? 8 : k == 6 ? 16 : 0)) * 4 + c];
                if (c > (k == 1 ? 2u : 0u)) strcat(said, ",");
                old_number(said, sizeof said, one, k == 4 || k == 5 ? -8 : k == 7 ? -6 : 3); // 带透视的那行凑到 1/6：三位有效数字有一个正好在进位的边上
            }
        }
        line(what[k], "%s", said);
    }
    said[0] = 0;
    for (UINT x = 0; x < 8; x++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%g", x ? "," : "", (double)((const float *)guard.at(0, 0, 3))[x]);
    line("old_draw_conservative", "%s", said);
    old_row("old_draw_one_dot", w, 4, 48, 5, 4);
    line("old_draw_early", "%u", w[r.TALLY / 4 + 6]);
}
// 形状：按下标挑输入换个位置插值；两组剪裁距离（几何着色器读了再改）；条带的领头顶点、层号、图元号、喂给几何着色器的次序
static void old_shapes(ID3D12Device *device)
{
    OldRoom r;
    if (!r.open(device) || !r.ordinary() || !r.pictures() || !r.writable()) return line("old_shape", "setup failed");
    const DXGI_FORMAT wide = DXGI_FORMAT_R32G32B32A32_FLOAT;
    enum { EVAL, CUT, CUT_AGAIN, SHEET, EVAL_PLAIN, CUT_ROWS, CUT_ROWS_OUT, BELT, ORDER, WAYS }; // CUT_ROWS 是 DXIL 的，搭这里的画法
    static const char *const names[WAYS] = { "info_old_eval_index", "old_clip_groups", "old_clip_groups_gs", "old_strip_first", "old_eval", "old_clip_rows", "info_old_clip_rows_out", "old_strip_out", "old_strip_in" };
    static const D3D12_SHADER_BYTECODE corners[WAYS] = { OLD_CODE(lanes_vs), OLD_CODE(cut_vs), OLD_CODE(cut_vs), OLD_CODE(sheet_vs), OLD_CODE(lanes_vs), USUAL_CODE(usual_rows_vs), USUAL_CODE(usual_rows_vs), OLD_CODE(sheet_vs), OLD_CODE(sheet_vs) };
    static const D3D12_SHADER_BYTECODE shapes[WAYS] = { {}, {}, OLD_CODE(cut_gs), {}, {}, USUAL_CODE(usual_rows_gs), USUAL_CODE(usual_rows_gs_out), OLD_CODE(belt_gs), OLD_CODE(order_gs) };
    static const D3D12_SHADER_BYTECODE paints[WAYS] = { OLD_CODE(eval), OLD_CODE(cut_ps), OLD_CODE(cut_ps), OLD_CODE(sheet_ps), OLD_CODE(eval_plain), USUAL_CODE(usual_rows_ps), USUAL_CODE(usual_rows_ps), OLD_CODE(belt_ps), OLD_CODE(belt_ps) };
    ID3D12PipelineState *ways[WAYS] = {};
    for (UINT i = 0; i < WAYS; i++) {
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(r.root, corners[i], paints[i], wide);
        pso.GS = shapes[i];
        const HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&ways[i]));
        if (FAILED(hr)) line(names[i], "pipeline=%08lx", hr);
        r.keep(ways[i]);
    }
    enum { LAYERS = 7 }; // 头一张前七层各画一样；第二张前四层是出条带的，第五层是喂条带的
    UseKept keep;
    ID3D12Resource *sheets[2] = {}; // 头一张一层一样；第二张整个当数组画
    const float none[4] = { -1, -1, -1, -1 };
    for (UINT i = 0; i < 2; i++) {
        sheets[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, wide, 8, 8, LAYERS, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        if (!sheets[i]) return line("old_shape", "no targets");
        for (UINT k = 0; k < (i ? 1u : 7u); k++) {
            D3D12_RENDER_TARGET_VIEW_DESC v = {};
            v.Format = wide, v.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY, v.Texture2DArray.FirstArraySlice = k, v.Texture2DArray.ArraySize = i ? (UINT)LAYERS : 1;
            device->CreateRenderTargetView(sheets[i], &v, r.colors.at[i * 7 + k]);
            r.list->ClearRenderTargetView(r.colors.at[i * 7 + k], none, 0, NULL);
        }
    }
    r.bind(true);
    const D3D12_VIEWPORT viewport = { 0, 0, 8, 8, 0, 1 };
    const D3D12_RECT scissor = { 0, 0, 8, 8 };
    r.list->RSSetViewports(1, &viewport), r.list->RSSetScissorRects(1, &scissor);
    for (UINT i = 0; i < WAYS; i++) {
        if (!ways[i]) continue;
        r.list->IASetPrimitiveTopology(i == SHEET || i == ORDER ? D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP : D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        r.list->OMSetRenderTargets(1, &r.colors.at[i < BELT ? i : 7], FALSE, NULL);
        r.list->SetPipelineState(ways[i]);
        r.list->DrawInstanced(i == SHEET || i == ORDER ? 6 : 3, 1, 0, 0);
    }
    Staged seen[2];
    for (UINT i = 0; i < 2; i++) {
        barrier(r.list, sheets[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stage_readback(device, r.list, sheets[i], 0, LAYERS, seen[i]);
    }
    if (!r.run("old_shape")) return;
    for (Staged &one : seen)
        if (!one.buffer || FAILED(one.buffer->Map(0, NULL, (void **)&one.mapped))) return line("old_shape", "map failed");
    const auto pixel = [&](UINT sheet, UINT layer, UINT x, UINT y) { return (const float *)seen[sheet].at(layer, 0, y) + x * 4; };
    char said[900];
    for (UINT way = EVAL; way <= CUT_ROWS_OUT; way++) { // 切掉的是 -1
        if (way == SHEET) continue;
        static const UINT spots[9][2] = { { 1, 1 }, { 2, 1 }, { 2, 0 }, { 6, 1 }, { 5, 3 }, { 7, 3 }, { 3, 6 }, { 4, 7 }, { 5, 6 } };
        said[0] = 0;
        for (const UINT(&at)[2] : spots) {
            if (said[0]) strcat(said, " ");
            for (UINT c = 0; c < 4; c++) {
                if (c) strcat(said, ",");
                old_number(said, sizeof said, pixel(0, way, at[0], at[1])[c], -8);
            }
        }
        line(names[way], "%s", said);
    }
    said[0] = 0;
    for (UINT y = 1; y < 8; y += 5)
        for (UINT x = 0; x < 8; x++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%g", x ? "," : y > 1 ? " " : "", (double)pixel(0, SHEET, x, y)[0]);
    line(names[SHEET], "%s", said);
    said[0] = 0;
    for (UINT layer = 0; layer < 4; layer++) {
        UINT count = 0;
        const float *first = none;
        for (UINT i = 0; i < 64; i++)
            if (pixel(1, layer, i % 8, i / 8)[3] == 1 && !count++) first = pixel(1, layer, i % 8, i / 8);
        snprintf(said + strlen(said), sizeof said - strlen(said), "%s%u:%g,%g,%g", layer ? " " : "", count, (double)first[0], (double)first[1], (double)first[2]);
    }
    line(names[BELT], "%s", said);
    said[0] = 0;
    for (UINT i = 0; i < 4; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%g,%g", i ? " " : "", (double)pixel(1, 4, i * 2, 0)[0], (double)pixel(1, 4, i * 2, 0)[1]);
    line(names[ORDER], "%s", said);
}
// 5.1：资源数组、寄存器空间、不限个数的数组、带下标的常量缓冲
static void old_arrays(ID3D12Device *device)
{
    OldRoom r;
    UseKept keep;
    if (!r.open(device)) return line("old_51", "setup failed");
    const D3D12_DESCRIPTOR_RANGE both[3] = { { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 8, 0, 1, 0 }, { D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 4, 0, 1, 8 }, { D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 0, 1, 12 } };
    const D3D12_DESCRIPTOR_RANGE endless = { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, UINT_MAX, 0, 2, 0 }, taste = { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 2, 0, 1, 0 };
    D3D12_ROOT_PARAMETER p[6] = {};
    p[0].ParameterType = p[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV, p[1].Descriptor.ShaderRegister = 1;
    p[2].ParameterType = p[3].ParameterType = p[4].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    p[2].DescriptorTable = { 3, both }, p[3].DescriptorTable = { 1, &endless }, p[4].DescriptorTable = { 1, &taste };
    p[5].ParameterType = D3D12_ROOT_PARAMETER_TYPE_UAV, p[5].Descriptor.ShaderRegister = 1;
    if (!r.signature(p, 6)) return line("old_51", "no root signature");
    ID3D12Resource *small[10] = {};
    for (UINT i = 0; i < 10; i++) {
        small[i] = keep(make_resource(device, texture_desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R16G16B16A16_FLOAT, 4, 2, 1, 1), D3D12_RESOURCE_STATE_COPY_DEST));
        if (!small[i] || !stage_upload(device, r.list, small[i], 0, 1, r.up[i], [i](UINT, UINT, UINT row, UINT b) { return old_texel(0, 0, row + i * 3, b); })) return line("old_51", "no textures");
        barrier(r.list, small[i], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
    }
    for (UINT i = 0; i < 18; i++) { // 八张给有数的，十张倒着给不限个数的
        const D3D12_SHADER_RESOURCE_VIEW_DESC v = use_srv(DXGI_FORMAT_R16G16B16A16_FLOAT, 0, 1, 0);
        device->CreateShaderResourceView(small[i < 8 ? i : 17 - i], &v, r.at(i < 8 ? i : i + 7));
    }
    float sets[256] = {};
    for (UINT i = 0; i < 4; i++) sets[i * 64] = (float)i + 0.5f, sets[i * 64 + 1] = (float)i * 2, sets[i * 64 + 2] = -(float)i, ((UINT *)sets)[i * 64 + 3] = i * 11 + 1;
    ID3D12Resource *constants = keep(upload_bytes(device, sets, sizeof sets));
    if (!constants) return line("old_51", "no constants");
    for (UINT i = 0; i < 4; i++) {
        const D3D12_CONSTANT_BUFFER_VIEW_DESC v = { constants->GetGPUVirtualAddress() + i * 256, 256 };
        device->CreateConstantBufferView(&v, r.at(8 + i));
    }
    for (UINT i = 0; i < 3; i++) r.structured(12 + i, r.MORE + i * 64, 16, 4, i == 1 ? r.COUNTS : 0);
    ID3D12DescriptorHeap *heaps[2] = { r.views, r.samplers };
    D3D12_GPU_DESCRIPTOR_HANDLE table = r.views->GetGPUDescriptorHandleForHeapStart(), pens = r.samplers->GetGPUDescriptorHandleForHeapStart();
    r.list->SetDescriptorHeaps(2, heaps);
    r.list->SetComputeRootSignature(r.root);
    r.list->SetComputeRootConstantBufferView(0, r.numbers->GetGPUVirtualAddress()), r.list->SetComputeRootConstantBufferView(1, r.lines->GetGPUVirtualAddress());
    r.list->SetComputeRootDescriptorTable(2, table);
    table.ptr += 15ull * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV), pens.ptr += 2ull * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
    r.list->SetComputeRootDescriptorTable(3, table), r.list->SetComputeRootDescriptorTable(4, pens);
    r.list->SetComputeRootUnorderedAccessView(5, r.results->GetGPUVirtualAddress());
    if (!r.compute("old_51", OLD_CODE(51), 1)) return;
    const UINT *w = r.run("old_51");
    for (UINT i = 0; w && i < 5; i++) {
        char name[60];
        snprintf(name, sizeof name, "old_51_%u", i);
        old_row(name, w, 4, 48, i, 6);
    }
    if (!w) return;
    char said[300] = "";
    for (UINT i = 0; i < 48; i++) snprintf(said + strlen(said), sizeof said - strlen(said), "%s%x", i % 16 ? "," : i ? " " : "", w[r.MORE / 4 + i]);
    line("old_51_bins", "%s counter=%u", said, w[r.COUNTS / 4]);
}
// 四个采样点的目标：签名里有采样点号、程序没用的跑几回；问的采样点号过了界
static void old_dots(ID3D12Device *device)
{
    static const struct { const char *name; D3D12_SHADER_BYTECODE ps; } cases[] = { { "old_dots_idle", OLD_CODE(idle) }, { "old_dots_busy", OLD_CODE(busy) }, { "old_dots_over", OLD_CODE(places_over) } };
    for (const auto &c : cases) {
        char said[300] = "";
        Many m;
        UseKept keep;
        if (!m.open(device)) return line(c.name, "setup failed");
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pso = use_drawing(m.root, OLD_CODE(idle_vs), c.ps, DXGI_FORMAT_R32G32B32A32_FLOAT);
        pso.SampleDesc.Count = 4;
        ID3D12PipelineState *paint = NULL;
        const HRESULT hr = device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&paint));
        ID3D12Resource *many = keep(make_resource(device, many_desc(2, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_RENDER_TARGET));
        ID3D12Resource *count = keep(make_buffer(device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        if (!keep(paint) || !many || !count) {
            line(c.name, "pipeline=%08lx", hr);
            continue;
        }
        m.view(m.colors.at[0], many, DXGI_FORMAT_R32G32B32A32_FLOAT);
        const float black[4] = {};
        m.list->ClearRenderTargetView(m.colors.at[0], black, 0, NULL);
        m.canvas(&m.colors.at[0], NULL);
        m.list->SetGraphicsRootUnorderedAccessView(2, count->GetGPUVirtualAddress());
        m.list->SetPipelineState(paint);
        m.list->DrawInstanced(3, 1, 0, 0);
        barrier(m.list, many, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE), barrier(m.list, count, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        m.read(0, many, DXGI_FORMAT_R32G32B32A32_FLOAT);
        m.list->CopyBufferRegion(m.back, 16 * 64, count, 0, 256);
        m.run();
        snprintf(said, sizeof said, "count=%d ", m.values[16][0]);
        many_said(said, sizeof said, "", m.values[0], 4), m.trouble(said, sizeof said);
        line(c.name, "%s", said);
    }
}
static void old_bytecode(ID3D12Device *device)
{
    static const BYTE reals[35] = { 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 4, 4, 4, 4, 4, 4, 4, 6, 6, 6, 6, 6, 6, OLD_HALVES, 6, 0, 0, 4, 4, 6, 4, 0, 4, 4 };
    static const BYTE wholes[33] = { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 6 };
    static const BYTE steps[3] = { 6, 6, 6 };
    static const BYTE reads[33] = { 6, 6, 6, 6, 6, 6, 0, 5, 6, 6, 6, 0, 5, 5, 3, 5, 3, 3, 5, 5, 5, 5, 5, 5, 0, 0, 0, 0, 0, 0, 4, 5, 6 };
    old_compute(device, "old_float", OLD_CODE(float), reals, 35);
    old_compute(device, "old_strict", OLD_CODE(float_strict), reals, 35);
    old_compute(device, "old_whole", OLD_CODE(whole), wholes, 33);
    old_compute(device, "old_flow", OLD_CODE(flow), steps, 3);
    old_compute(device, "old_plain", OLD_CODE(flow_plain), steps, 3);
    old_compute(device, "old_read", OLD_CODE(read), reads, 33);
    static const BYTE rests[9] = { 5, 0, 0, 0, 0, 0, 0, 0, 6 };
    old_compute(device, "old_rest", OLD_CODE(rest), rests, 9);
    static const BYTE leaves[2] = {}, nans[11] = { 6, 6, 6, 6, 4, 6, 4, 4, 6, 6, 6 };
    old_compute(device, "old_leave", OLD_CODE(leave), leaves, 1);
    old_compute(device, "old_chain", OLD_CODE(chain), leaves, 2);
    old_compute(device, "old_nan", OLD_CODE(nan), nans, 11);
    old_compute(device, "old_nan_strict", OLD_CODE(nan_strict), nans, 11);
    static const BYTE sizes[6] = { 0, 0, 0, 0, 0, 6 };
    old_compute(device, "old_sizes", OLD_CODE(sizes), sizes, 6);
    old_compute(device, "last_sizes", USUAL_CODE(usual_sizes), sizes, 4);
    old_dots(device);
    old_writes(device);
    old_draws(device);
    old_shapes(device);
    old_arrays(device);
}
