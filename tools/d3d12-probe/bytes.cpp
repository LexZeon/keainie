// SPDX-License-Identifier: MIT
// 程序交回来的字节乱改了再喂：管线库（ID3D12PipelineLibrary 存出去的）、序列化的根签名。由 bytes.sh 开着内存检查编、跑。
// 改完重新盖上校验码：不盖的话头一道核对就挡掉了，后面查长度、查个数的代码一句也考不到。答什么都行，只是不许越界、不许要几个 GB 内存、收下的要能原样存出去
#include "pe/d3d12.cpp"
#include <cstdio>
#include <cstdlib>

static uint64_t seed = 1;
static uint32_t any(uint32_t below) // 0 到 below-1
{
    seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
    return (uint32_t)((seed >> 11) % below);
}
struct Bytes { // 正好这么大的一块：多读一个字节内存检查就停
    uint8_t *data;
    SIZE_T size;
    Bytes(const void *from, SIZE_T bytes) : data((uint8_t *)malloc(bytes ? bytes : 1)), size(bytes) { memcpy(data, from, bytes); }
    ~Bytes() { free(data); }
    Bytes(const Bytes &) = delete;
};
static void spoil(uint8_t *data, SIZE_T size) // 改几处：一位、一个字节、一个 32 位数（挑容易出事的）
{
    static const uint32_t bad[] = { 0, 1, 2, 7, 8, 0x7fffffff, 0x80000000, 0xffffffff, 0xfffffffe, 0xfffffff8, 0x40000000, 0x20000000, 0x15555556, 0x0aaaaaab, 0x10000 };
    for (uint32_t n = 1 + any(4); n--;) {
        const SIZE_T at = any((uint32_t)size);
        const uint32_t how = any(4);
        if (how == 0) data[at] ^= (uint8_t)(1u << any(8));
        else if (how == 1) data[at] = (uint8_t)any(256);
        else if (size >= 4) {
            const SIZE_T word = any((uint32_t)(size / 4)) * 4;
            const uint32_t value = how == 2 ? bad[any(sizeof bad / sizeof *bad)] : any((uint32_t)size + 32);
            memcpy(data + word, &value, 4);
        }
    }
}
static int wrong;
static void library(uint32_t turns)
{
    uint32_t taken = 0;
    for (uint32_t turn = 0; turn < turns; turn++) {
        PipelineLibrary *made = new PipelineLibrary;
        uint32_t kept = 0;
        for (uint32_t i = any(8) ? any(6) : any(120); i--;) { // 偶尔存一大堆：表要长大几回，名字的摘要也会撞到同一格
            WCHAR name[24];
            const UINT length = any(24);
            for (UINT k = 0; k < length; k++) name[k] = (WCHAR)('a' + any(3));
            Digest identity;
            identity.eat(i);
            const bool had = made->find(name, length) != NULL, took = made->add(name, length, identity, (BOOL)any(2), NULL) == S_OK;
            if (had == took) wrong++, printf("重名的收了，或者新名字没收\n");
            kept += took;
        }
        for (UINT i = 0; i < made->count; i++)
            if (made->find(made->entries[i].name, made->entries[i].length) != &made->entries[i]) wrong++, printf("存过的找不到\n");
        if (made->count != kept) wrong++, printf("条数不对\n");
        const SIZE_T size = made->GetSerializedSize();
        Bytes file(calloc(size, 1), size);
        if (made->Serialize(file.data, size) != S_OK) wrong++, printf("存不出去\n");
        made->Release();
        typedef PipelineLibrary::Head Head;
        if (uint32_t count = ((Head *)file.data)->count) { // 只把条数写少：后面几条不许悄悄没了
            Bytes fewer(file.data, size);
            ((Head *)fewer.data)->count = any(count);
            PipelineLibrary *short_one = new PipelineLibrary;
            if (short_one->read(fewer.data, size) == S_OK) wrong++, printf("条数写少了照收\n");
            short_one->Release();
        }
        const uint32_t how = any(8);
        SIZE_T given = size;
        if (how) {
            if (size > sizeof(Head) && any(4)) spoil(file.data + sizeof(Head), size - sizeof(Head));
            Head head;
            memcpy(&head, file.data, sizeof head);
            if (!any(3)) head.count = any(3) ? any(12) : 0xffffffffu - any(4);
            if (!any(3)) head.bytes = any(3) ? any((uint32_t)size + 16) : 0xffffffffu - any(16);
            if (!any(4)) given = any((uint32_t)size + 1);
            if (head.bytes >= sizeof head && head.bytes <= given) head.check = Digest(), head.check.eat(file.data + sizeof head, head.bytes - sizeof head);
            memcpy(file.data, &head, sizeof head);
        }
        Bytes exact(file.data, given);
        PipelineLibrary *back = new PipelineLibrary;
        const HRESULT hr = back->read(exact.data, exact.size);
        if (!how && hr != S_OK) wrong++, printf("没改过的读不回来 %08x\n", (unsigned)hr);
        if (hr == S_OK) {
            taken++;
            const SIZE_T again = back->GetSerializedSize();
            uint8_t *out = (uint8_t *)malloc(again);
            if (again > given || back->Serialize(out, again) != S_OK) wrong++, printf("收下的存不出去\n");
            free(out);
        }
        back->Release();
    }
    printf("管线库：改 %u 回，收下 %u 回\n", turns, taken);
}
static uint64_t look(const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *all) // 把读回来的每一格都碰一遍
{
    Digest seen;
    if (all->Version == D3D_ROOT_SIGNATURE_VERSION_1_0) {
        for (UINT i = 0; i < all->Desc_1_0.NumParameters; i++) {
            const D3D12_ROOT_PARAMETER &p = all->Desc_1_0.pParameters[i];
            seen.eat((uint64_t)p.ShaderVisibility);
            if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) seen.eat(p.DescriptorTable.pDescriptorRanges, p.DescriptorTable.NumDescriptorRanges * sizeof(D3D12_DESCRIPTOR_RANGE));
        }
        seen.eat(all->Desc_1_0.pStaticSamplers, all->Desc_1_0.NumStaticSamplers * sizeof(D3D12_STATIC_SAMPLER_DESC));
    } else {
        for (UINT i = 0; i < all->Desc_1_1.NumParameters; i++) {
            const D3D12_ROOT_PARAMETER1 &p = all->Desc_1_1.pParameters[i];
            seen.eat((uint64_t)p.ShaderVisibility);
            if (p.ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) seen.eat(p.DescriptorTable.pDescriptorRanges, p.DescriptorTable.NumDescriptorRanges * sizeof(D3D12_DESCRIPTOR_RANGE1));
        }
        seen.eat(all->Desc_1_1.pStaticSamplers, all->Desc_1_1.NumStaticSamplers * sizeof(D3D12_STATIC_SAMPLER_DESC));
    }
    return seen.a;
}
static void roots(uint32_t turns)
{
    uint32_t taken = 0;
    uint64_t seen = 0;
    for (uint32_t turn = 0; turn < turns; turn++) {
        D3D12_DESCRIPTOR_RANGE1 ranges[8] = {};
        D3D12_ROOT_PARAMETER1 params[6] = {};
        D3D12_STATIC_SAMPLER_DESC samplers[3] = {};
        const UINT many = any(7), sampled = any(4);
        UINT used = 0;
        for (UINT i = 0; i < many; i++) {
            const uint32_t kind = any(5);
            params[i].ParameterType = (D3D12_ROOT_PARAMETER_TYPE)kind;
            if (kind == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) {
                const UINT count = used < 8 ? any(3) % (9 - used) : 0;
                params[i].DescriptorTable = { count, ranges + used };
                for (UINT k = 0; k < count; k++, used++) ranges[used] = { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1 + any(4), 100 + used * 8, 0, D3D12_DESCRIPTOR_RANGE_FLAG_NONE, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };
            } else if (kind == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS) params[i].Constants = { i, 1, 1 + any(4) };
            else params[i].Descriptor = { i, 2, D3D12_ROOT_DESCRIPTOR_FLAG_NONE };
        }
        for (UINT i = 0; i < sampled; i++) samplers[i].Filter = D3D12_FILTER_MIN_MAG_MIP_POINT, samplers[i].AddressU = samplers[i].AddressV = samplers[i].AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP, samplers[i].ComparisonFunc = D3D12_COMPARISON_FUNC_NEVER, samplers[i].ShaderRegister = i;
        D3D12_VERSIONED_ROOT_SIGNATURE_DESC desc = {};
        desc.Version = D3D_ROOT_SIGNATURE_VERSION_1_1;
        desc.Desc_1_1 = { many, params, sampled, samplers, D3D12_ROOT_SIGNATURE_FLAG_NONE };
        ID3DBlob *blob = NULL, *said = NULL;
        if (FAILED(D3D12SerializeVersionedRootSignature(&desc, &blob, &said)) || !blob) {
            if (said) said->Release();
            wrong++, printf("序列化不了\n");
            continue;
        }
        Bytes file(blob->GetBufferPointer(), blob->GetBufferSize());
        blob->Release();
        const uint32_t how = any(8);
        SIZE_T given = file.size;
        if (how) {
            if (any(8)) spoil(file.data + 44, file.size - 44); // 前面是容器的头：盖章要用里头的总长，另外改
            else spoil(file.data + 20, 24);
            if (!any(6)) given = any((uint32_t)file.size + 1);
        }
        Bytes exact(file.data, given);
        if (how && given >= 32) {
            const uint32_t whole = dxbc::u32(exact.data + 24);
            if (whole >= 32 && whole <= given) dxbc::seal(exact.data, whole);
        }
        ID3D12VersionedRootSignatureDeserializer *reader = NULL;
        const HRESULT hr = D3D12CreateVersionedRootSignatureDeserializer(exact.data, exact.size, __uuidof(ID3D12VersionedRootSignatureDeserializer), (void **)&reader);
        if (!how && hr != S_OK) wrong++, printf("没改过的读不回来 %08x\n", (unsigned)hr);
        if (reader) {
            const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *back = NULL;
            taken++;
            memset(exact.data, 0xee, exact.size); // 程序读完就能放掉这块
            reader->GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_0, &back), seen ^= look(back);
            reader->GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1, &back), seen ^= look(back);
            reader->Release();
        }
    }
    printf("根签名：改 %u 回，收下 %u 回（%llx）\n", turns, taken, (unsigned long long)seen);
}
int main(int argc, char **argv)
{
    const uint32_t turns = argc > 1 ? (uint32_t)atoi(argv[1]) : 200000;
    if (argc > 2) seed = strtoull(argv[2], NULL, 10) | 1;
    library(turns);
    roots(turns);
    printf(wrong ? "错 %d 处\n" : "都对\n", wrong);
    return wrong != 0;
}
