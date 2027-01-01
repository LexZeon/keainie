// SPDX-License-Identifier: MIT
// 文档「ID3D12Device::CreateSharedHandle」「ID3D12Device::OpenSharedHandle」「ID3D11Device1::OpenSharedResource1」「ID3D11Device5::OpenSharedFence」
// 「IDXGIFactory2::CreateSwapChainForComposition」：Direct3D 12 和 11 用同一张贴图、同一个栅栏，拿命令队列建合成画布。
// 网页引擎、录屏、Skia 一类的程序都这样接。段：open make more uav align fence names comp chain。库：d3d11 d3d12 dxgi dcomp ole32 user32
#include <windows.h>
#include <d3d11_4.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <dcomp.h>
#include <stdio.h>
#include <string.h>

template <class T> static void drop(T *&p) { if (p) p->Release(); p = nullptr; }
#define OUT(p) __uuidof(**(&p)), (void **)&p

static ID3D11Device5 *d11; static ID3D11DeviceContext4 *c11;
static ID3D12Device *d12; static ID3D12CommandQueue *queue; static ID3D12CommandAllocator *room; static ID3D12GraphicsCommandList *list;
static ID3D12Fence *done; static UINT64 turn; static HANDLE rang;
static IDXGIFactory4 *factory; static IDXGIAdapter *adapter;

static bool begin()
{
    HRESULT hr = CreateDXGIFactory2(0, OUT(factory)); if (FAILED(hr)) { printf("工厂 %08lx\n", hr); return false; }
    if (FAILED(factory->EnumAdapters(0, &adapter))) factory->EnumWarpAdapter(OUT(adapter));
    hr = D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, OUT(d12));
    if (FAILED(hr)) { drop(adapter); factory->EnumWarpAdapter(OUT(adapter)); hr = D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, OUT(d12)); }
    if (FAILED(hr)) { printf("十二 %08lx\n", hr); return false; }
    ID3D11Device *plain = nullptr; ID3D11DeviceContext *context = nullptr;
    hr = D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &plain, nullptr, &context);
    if (FAILED(hr)) { printf("十一 %08lx\n", hr); return false; }
    plain->QueryInterface(OUT(d11)); context->QueryInterface(OUT(c11)); drop(plain); drop(context);
    D3D12_COMMAND_QUEUE_DESC q = {}; d12->CreateCommandQueue(&q, OUT(queue));
    d12->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, OUT(room)); d12->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, room, nullptr, OUT(list));
    d12->CreateFence(0, D3D12_FENCE_FLAG_NONE, OUT(done)); rang = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    return d11 && c11 && list;
}
static void finish()
{
    list->Close(); ID3D12CommandList *all[] = {list}; queue->ExecuteCommandLists(1, all); queue->Signal(done, ++turn);
    if (done->GetCompletedValue() < turn) { done->SetEventOnCompletion(turn, rang); if (WaitForSingleObject(rang, 10000)) printf("没做完\n"); }
    room->Reset(); list->Reset(room, nullptr);
}
static void barrier(ID3D12Resource *r, D3D12_RESOURCE_STATES from, D3D12_RESOURCE_STATES to)
{
    D3D12_RESOURCE_BARRIER b = {}; b.Transition.pResource = r; b.Transition.StateBefore = from; b.Transition.StateAfter = to; b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    list->ResourceBarrier(1, &b);
}
static ID3D12Resource *buffer(UINT64 size, D3D12_HEAP_TYPE type, D3D12_RESOURCE_STATES state)
{
    D3D12_HEAP_PROPERTIES h = {type}; D3D12_RESOURCE_DESC d = {}; d.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER; d.Width = size; d.Height = d.DepthOrArraySize = d.MipLevels = 1; d.SampleDesc.Count = 1;
    d.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR; ID3D12Resource *r = nullptr; d12->CreateCommittedResource(&h, D3D12_HEAP_FLAG_NONE, &d, state, nullptr, OUT(r)); return r;
}
static UINT look12(ID3D12Resource *r, UINT x, UINT y)
{
    ID3D12Resource *back = buffer(65536, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
    barrier(r, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION to = {back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT}, from = {r, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
    to.PlacedFootprint.Footprint = {DXGI_FORMAT_B8G8R8A8_UNORM, 64, 32, 1, 256}; D3D12_BOX box = {0, 0, 0, 64, 32, 1};
    list->CopyTextureRegion(&to, 0, 0, 0, &from, &box); barrier(r, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON); finish();
    BYTE *p = nullptr; UINT got = 0; if (SUCCEEDED(back->Map(0, nullptr, (void **)&p))) { memcpy(&got, p + y * 256 + x * 4, 4); back->Unmap(0, nullptr); } drop(back); return got;
}
static void paint12(ID3D12Resource *r, UINT color)
{
    ID3D12Resource *up = buffer(65536, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ); UINT *p = nullptr; up->Map(0, nullptr, (void **)&p);
    for (int i = 0; i < 64 * 32; i++) p[i] = color + i; up->Unmap(0, nullptr);
    barrier(r, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
    D3D12_TEXTURE_COPY_LOCATION from = {up, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT}, to = {r, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
    from.PlacedFootprint.Footprint = {DXGI_FORMAT_B8G8R8A8_UNORM, 64, 32, 1, 256}; list->CopyTextureRegion(&to, 0, 0, 0, &from, nullptr);
    barrier(r, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON); finish(); drop(up);
}
static UINT look11(ID3D11Texture2D *t, UINT x, UINT y)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.MiscFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s = nullptr; UINT got = 0;
    if (FAILED(d11->CreateTexture2D(&d, nullptr, &s))) return 0xbad; c11->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m;
    if (SUCCEEDED(c11->Map(s, 0, D3D11_MAP_READ, 0, &m))) { memcpy(&got, (BYTE *)m.pData + y * m.RowPitch + x * 4, 4); c11->Unmap(s, 0); } drop(s); return got;
}
static void paint11(ID3D11Texture2D *t, UINT color)
{
    static UINT p[64 * 32]; for (int i = 0; i < 64 * 32; i++) p[i] = color + i; c11->UpdateSubresource(t, 0, nullptr, p, 256, 0); c11->Flush();
    D3D11_QUERY_DESC qd = {D3D11_QUERY_EVENT}; ID3D11Query *q = nullptr; d11->CreateQuery(&qd, &q); c11->End(q); while (c11->GetData(q, nullptr, 0, 0) == S_FALSE) Sleep(1); drop(q);
}
static void tell(ID3D12Resource *r)
{
    D3D12_RESOURCE_DESC d = r->GetDesc(); D3D12_HEAP_PROPERTIES h; D3D12_HEAP_FLAGS f = D3D12_HEAP_FLAG_NONE; HRESULT hr = r->GetHeapProperties(&h, &f);
    printf("  十二看：维%d %llux%u 层%u 级%u 格式%d 摆法%d 标志%x 对齐%llx | 堆 %08lx 类%d 页%d 池%d 标志%x\n", d.Dimension, d.Width, d.Height, d.DepthOrArraySize, d.MipLevels, d.Format, d.Layout, d.Flags, d.Alignment, hr, h.Type, h.CPUPageProperty, h.MemoryPoolPreference, f);
}
static void tell(ID3D11Texture2D *t)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); printf("  十一看：%ux%u 层%u 级%u 格式%d 用法%d 绑%x CPU%x 杂%x\n", d.Width, d.Height, d.ArraySize, d.MipLevels, d.Format, d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags);
}
template <class T> static ULONG refs(T *p) { p->AddRef(); return p->Release(); }

static void open()
{
    static const struct { const char *name; UINT misc, bind; } kinds[] = {
        {"NT＋共享", D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE},
        {"NT＋互斥", D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX | D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE},
        {"只读着色", D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_BIND_SHADER_RESOURCE},
        {"能乱序写", D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_BIND_UNORDERED_ACCESS | D3D11_BIND_SHADER_RESOURCE},
        {"老句柄", D3D11_RESOURCE_MISC_SHARED, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}};
    for (auto &k : kinds) {
        D3D11_TEXTURE2D_DESC d = {64, 32, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, k.bind, 0, k.misc}; ID3D11Texture2D *t = nullptr;
        HRESULT hr = d11->CreateTexture2D(&d, nullptr, &t); printf("%s：建 %08lx\n", k.name, hr); if (FAILED(hr)) continue;
        HANDLE h = nullptr; IDXGIResource1 *shared = nullptr; t->QueryInterface(OUT(shared));
        hr = k.misc & D3D11_RESOURCE_MISC_SHARED_NTHANDLE ? shared->CreateSharedHandle(nullptr, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, nullptr, &h) : shared->GetSharedHandle(&h);
        printf("  句柄 %08lx 有%d\n", hr, h != nullptr);
        IDXGIKeyedMutex *mutex = nullptr; t->QueryInterface(OUT(mutex)); if (mutex) mutex->AcquireSync(0, 1000);
        paint11(t, 0x11223300); if (mutex) mutex->ReleaseSync(0);
        ID3D12Resource *r = nullptr; hr = d12->OpenSharedHandle(h, OUT(r)); printf("  十二开 %08lx\n", hr);
        if (r) { tell(r); printf("  读到 %08x %08x\n", look12(r, 0, 0), look12(r, 5, 3)); paint12(r, 0x44556600); if (mutex) mutex->AcquireSync(0, 1000); printf("  写回 %08x %08x\n", look11(t, 0, 0), look11(t, 9, 31)); if (mutex) mutex->ReleaseSync(0);
            IDXGIKeyedMutex *m = nullptr; printf("  十二的认互斥 %08lx\n", r->QueryInterface(OUT(m))); drop(m);
            ID3D12Resource *again = nullptr; hr = d12->OpenSharedHandle(h, OUT(again)); printf("  再开 %08lx 同一个%d\n", hr, again == r); drop(again); }
        void *bad = (void *)1; hr = d12->OpenSharedHandle(h, __uuidof(ID3D12Fence), &bad); printf("  当栅栏开 %08lx 空%d\n", hr, !bad);
        bad = (void *)1; hr = d12->OpenSharedHandle(h, __uuidof(ID3D12Heap), &bad); printf("  当堆开 %08lx 空%d\n", hr, !bad); if (SUCCEEDED(hr) && bad) ((IUnknown *)bad)->Release();
        if (k.misc & D3D11_RESOURCE_MISC_SHARED_NTHANDLE) CloseHandle(h);
        drop(r); drop(mutex); drop(shared); drop(t);
    }
    ID3D12Resource *r = (ID3D12Resource *)1; printf("空句柄 %08lx\n", d12->OpenSharedHandle(nullptr, OUT(r)));
    r = (ID3D12Resource *)1; printf("别的句柄 %08lx", d12->OpenSharedHandle(rang, OUT(r))); printf(" 空%d\n", !r);
}
static void make(int part) // 一段三种：WARP 上「能乱序写、没说同时能用」的会丢设备，单独一段
{
    static const struct { const char *name; D3D12_HEAP_FLAGS heap; D3D12_RESOURCE_FLAGS flags; DXGI_FORMAT format; UINT levels, layers; } kinds[] = {
        {"同时能用", D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1},
        {"能画", D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1},
        {"什么都不要", D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_FLAG_NONE, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1},
        {"能乱序写", D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, DXGI_FORMAT_R8G8B8A8_UNORM, 1, 1},
        {"两级两层", D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, DXGI_FORMAT_B8G8R8A8_UNORM, 2, 2},
        {"没说共享", D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1}};
    for (auto &k : kinds) {
        const int at = (int)(&k - kinds); if (part != (at < 3 ? 0 : at == 3 ? 2 : 1)) continue;
        D3D12_HEAP_PROPERTIES h = {D3D12_HEAP_TYPE_DEFAULT}; D3D12_RESOURCE_DESC d = {}; d.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D; d.Width = 64; d.Height = 32; d.DepthOrArraySize = k.layers; d.MipLevels = k.levels;
        d.Format = k.format; d.SampleDesc.Count = 1; d.Flags = k.flags; ID3D12Resource *r = nullptr;
        HRESULT hr = d12->CreateCommittedResource(&h, k.heap, &d, D3D12_RESOURCE_STATE_COMMON, nullptr, OUT(r)); printf("%s：建 %08lx\n", k.name, hr); if (!r) continue; tell(r);
        HANDLE handle = (HANDLE)1; hr = d12->CreateSharedHandle(r, nullptr, GENERIC_ALL, nullptr, &handle); printf("  句柄 %08lx 有%d\n", hr, handle != nullptr);
        if (SUCCEEDED(hr)) {
            if (k.levels == 1) paint12(r, 0x21324300); ID3D11Texture2D *t = nullptr; hr = d11->OpenSharedResource1(handle, OUT(t)); printf("  十一开 %08lx\n", hr);
            if (t) { tell(t); if (k.levels == 1) { printf("  读到 %08x %08x\n", look11(t, 0, 0), look11(t, 5, 3)); paint11(t, 0x54657600); printf("  写回 %08x %08x\n", look12(r, 0, 0), look12(r, 9, 31)); } }
            drop(t); ID3D12Resource *same = nullptr; hr = d12->OpenSharedHandle(handle, OUT(same)); printf("  自己再开 %08lx 同一个%d\n", hr, same == r); if (same) tell(same); drop(same); CloseHandle(handle);
        }
        handle = (HANDLE)1; hr = d12->CreateSharedHandle(r, nullptr, 0, nullptr, &handle); printf("  什么权限都不要 %08lx 有%d\n", hr, handle != nullptr); if (SUCCEEDED(hr)) CloseHandle(handle);
        handle = (HANDLE)1; hr = d12->CreateSharedHandle(r, nullptr, GENERIC_READ, nullptr, &handle); printf("  只读 %08lx 有%d\n", hr, handle != nullptr); if (SUCCEEDED(hr)) CloseHandle(handle);
        drop(r);
    }
    if (part != 1) return;
    D3D12_HEAP_DESC hd = {65536 * 4, {D3D12_HEAP_TYPE_DEFAULT}, 0, D3D12_HEAP_FLAG_SHARED | D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES}; ID3D12Heap *heap = nullptr; HRESULT hr = d12->CreateHeap(&hd, OUT(heap)); printf("共享的堆 %08lx\n", hr);
    if (heap) { HANDLE handle = nullptr; hr = d12->CreateSharedHandle(heap, nullptr, GENERIC_ALL, nullptr, &handle); printf("  句柄 %08lx 有%d\n", hr, handle != nullptr); ID3D12Heap *same = nullptr; if (handle) { hr = d12->OpenSharedHandle(handle, OUT(same)); printf("  再开 %08lx 同一个%d\n", hr, same == heap); drop(same); CloseHandle(handle); } drop(heap); }
    HANDLE handle = (HANDLE)1; hr = d12->CreateSharedHandle(queue, nullptr, GENERIC_ALL, nullptr, &handle); printf("拿队列 %08lx 有%d\n", hr, handle != nullptr);
}
static void fence()
{
    ID3D12Fence *f = nullptr; HRESULT hr = d12->CreateFence(3, D3D12_FENCE_FLAG_SHARED, OUT(f)); printf("十二建 %08lx\n", hr); HANDLE h = nullptr; hr = d12->CreateSharedHandle(f, nullptr, GENERIC_ALL, nullptr, &h); printf("句柄 %08lx 有%d\n", hr, h != nullptr);
    ID3D11Fence *g = nullptr; hr = d11->OpenSharedFence(h, OUT(g)); printf("十一开 %08lx\n", hr);
    if (g) { printf("到 %llu\n", g->GetCompletedValue()); queue->Signal(f, 5); g->SetEventOnCompletion(5, rang); printf("十二放十一等 %lu", WaitForSingleObject(rang, 5000)); printf(" 到 %llu\n", g->GetCompletedValue());
        c11->Signal(g, 7); c11->Flush(); f->SetEventOnCompletion(7, rang); printf("十一放十二等 %lu", WaitForSingleObject(rang, 5000)); printf(" 到 %llu\n", f->GetCompletedValue());
        queue->Wait(f, 9); queue->Signal(done, ++turn); done->SetEventOnCompletion(turn, rang); printf("没放以前 %d\n", WaitForSingleObject(rang, 200) != 0); c11->Signal(g, 9); c11->Flush(); printf("放了以后 %lu\n", WaitForSingleObject(rang, 5000)); }
    ID3D12Fence *same = nullptr; hr = d12->OpenSharedHandle(h, OUT(same)); printf("自己再开 %08lx 同一个%d 到 %llu\n", hr, same == f, same ? same->GetCompletedValue() : 0); drop(same);
    void *bad = (void *)1; hr = d12->OpenSharedHandle(h, __uuidof(ID3D12Resource), &bad); printf("当贴图开 %08lx 空%d\n", hr, !bad); CloseHandle(h); drop(g); drop(f);
    hr = d12->CreateFence(0, D3D12_FENCE_FLAG_NONE, OUT(f)); h = (HANDLE)1; hr = d12->CreateSharedHandle(f, nullptr, GENERIC_ALL, nullptr, &h); printf("没说共享的 %08lx 有%d\n", hr, h != nullptr); drop(f);
    hr = d11->CreateFence(2, D3D11_FENCE_FLAG_SHARED, OUT(g)); printf("十一建 %08lx\n", hr); h = nullptr; hr = g->CreateSharedHandle(nullptr, GENERIC_ALL, nullptr, &h); printf("句柄 %08lx\n", hr);
    hr = d12->OpenSharedHandle(h, OUT(f)); printf("十二开 %08lx 到 %llu\n", hr, f ? f->GetCompletedValue() : 0);
    if (f) { f->Signal(4); printf("十二放 %llu\n", g->GetCompletedValue()); ID3D12Fence1 *one = nullptr; if (SUCCEEDED(f->QueryInterface(OUT(one)))) printf("标志 %x\n", one->GetCreationFlags()); drop(one); } CloseHandle(h); drop(f); drop(g);
}
static void names()
{
    D3D12_HEAP_PROPERTIES hp = {D3D12_HEAP_TYPE_DEFAULT}; D3D12_RESOURCE_DESC d = {}; d.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D; d.Width = 64; d.Height = 32; d.DepthOrArraySize = d.MipLevels = 1; d.Format = DXGI_FORMAT_B8G8R8A8_UNORM; d.SampleDesc.Count = 1; d.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    ID3D12Resource *r = nullptr; d12->CreateCommittedResource(&hp, D3D12_HEAP_FLAG_SHARED, &d, D3D12_RESOURCE_STATE_COMMON, nullptr, OUT(r)); HANDLE h = nullptr, again = (HANDLE)1, found = (HANDLE)1;
    HRESULT hr = d12->CreateSharedHandle(r, nullptr, GENERIC_ALL, L"KeainieShare12", &h); printf("起名 %08lx\n", hr); hr = d12->CreateSharedHandle(r, nullptr, GENERIC_ALL, L"KeainieShare12", &again); printf("重名 %08lx 有%d\n", hr, again != nullptr);
    hr = d12->OpenSharedHandleByName(L"KeainieShare12", GENERIC_ALL, &found); printf("按名字找 %08lx 有%d\n", hr, found != nullptr); ID3D12Resource *same = nullptr; if (SUCCEEDED(hr)) { hr = d12->OpenSharedHandle(found, OUT(same)); printf("开 %08lx 同一个%d\n", hr, same == r); drop(same); CloseHandle(found); }
    ID3D11Texture2D *t = nullptr; hr = d11->OpenSharedResourceByName(L"KeainieShare12", DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, OUT(t)); printf("十一按名字 %08lx\n", hr); drop(t);
    found = (HANDLE)1; hr = d12->OpenSharedHandleByName(L"KeainieNobody", GENERIC_ALL, &found); printf("没有的 %08lx 有%d\n", hr, found != nullptr); found = (HANDLE)1; hr = d12->OpenSharedHandleByName(L"KeainieShare12", 0, &found); printf("不要权限 %08lx 有%d\n", hr, found != nullptr); CloseHandle(h);
    hr = d12->OpenSharedHandleByName(L"KeainieShare12", GENERIC_ALL, &found); printf("关了以后 %08lx\n", hr); drop(r);
}
static DXGI_SWAP_CHAIN_DESC1 usual() { DXGI_SWAP_CHAIN_DESC1 d = {}; d.Width = 64; d.Height = 32; d.Format = DXGI_FORMAT_B8G8R8A8_UNORM; d.SampleDesc.Count = 1; d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT; d.BufferCount = 2; d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL; d.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED; return d; }
static void comp()
{
    static const struct { const char *name; void (*change)(DXGI_SWAP_CHAIN_DESC1 &); } ways[] = {
        {"平常", [](DXGI_SWAP_CHAIN_DESC1 &) {}}, {"丢弃", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD; }}, {"老丢弃", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.SwapEffect = DXGI_SWAP_EFFECT_DISCARD; }}, {"老按次序", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.SwapEffect = DXGI_SWAP_EFFECT_SEQUENTIAL; }},
        {"不管透明", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.AlphaMode = DXGI_ALPHA_MODE_IGNORE; }}, {"没说透明", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.AlphaMode = DXGI_ALPHA_MODE_UNSPECIFIED; }}, {"直的透明", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.AlphaMode = DXGI_ALPHA_MODE_STRAIGHT; }},
        {"不拉伸", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Scaling = DXGI_SCALING_NONE; }}, {"按比例", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Scaling = DXGI_SCALING_ASPECT_RATIO_STRETCH; }}, {"宽零", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Width = 0; }}, {"一张", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferCount = 1; }}, {"十六张", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferCount = 16; }}, {"十七张", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferCount = 17; }},
        {"多采样", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.SampleDesc.Count = 4; }}, {"RGBA", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Format = DXGI_FORMAT_R8G8B8A8_UNORM; }}, {"十位", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Format = DXGI_FORMAT_R10G10B10A2_UNORM; }}, {"半浮点", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Format = DXGI_FORMAT_R16G16B16A16_FLOAT; }}, {"SRGB", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Format = DXGI_FORMAT_B8G8R8A8_UNORM_SRGB; }},
        {"不说用处", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferUsage = 0; }}, {"能读", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferUsage |= DXGI_USAGE_SHADER_INPUT; }}, {"能乱序写", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.BufferUsage |= DXGI_USAGE_UNORDERED_ACCESS; }}, {"能撕", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING; }}, {"能等", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT; }}, {"立体", [](DXGI_SWAP_CHAIN_DESC1 &d) { d.Stereo = TRUE; }}};
    for (auto &w : ways) {
        DXGI_SWAP_CHAIN_DESC1 d = usual(); w.change(d); IDXGISwapChain1 *c = (IDXGISwapChain1 *)1; HRESULT hr = factory->CreateSwapChainForComposition(queue, &d, nullptr, &c); printf("%s %08lx 空%d", w.name, hr, !c);
        if (SUCCEEDED(hr) && c) { DXGI_SWAP_CHAIN_DESC1 g; c->GetDesc1(&g); ID3D12Resource *b = nullptr; c->GetBuffer(0, OUT(b)); printf(" | %ux%u 格式%d 用处%x 张%u 拉%d 效%d 透%d 标%x", g.Width, g.Height, g.Format, g.BufferUsage, g.BufferCount, g.Scaling, g.SwapEffect, g.AlphaMode, g.Flags); if (b) { D3D12_RESOURCE_DESC r = b->GetDesc(); printf(" 贴图标志%x", r.Flags); } drop(b); drop(c); }
        printf("\n");
    }
    DXGI_SWAP_CHAIN_DESC1 d = usual(); IDXGISwapChain1 *c = (IDXGISwapChain1 *)1; printf("拿设备 %08lx", factory->CreateSwapChainForComposition(d12, &d, nullptr, &c)); printf(" 空%d\n", !c); printf("不给地方 %08lx\n", factory->CreateSwapChainForComposition(queue, &d, nullptr, nullptr));
    D3D12_COMMAND_QUEUE_DESC q = {D3D12_COMMAND_LIST_TYPE_COMPUTE}; ID3D12CommandQueue *other = nullptr; d12->CreateCommandQueue(&q, OUT(other)); c = (IDXGISwapChain1 *)1; HRESULT hr = factory->CreateSwapChainForComposition(other, &d, nullptr, &c); printf("计算队列 %08lx 空%d\n", hr, !c); if (SUCCEEDED(hr)) drop(c); drop(other);
}
static void clear(ID3D12Resource *r, const float *color)
{
    static ID3D12DescriptorHeap *views; if (!views) { D3D12_DESCRIPTOR_HEAP_DESC h = {D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1}; d12->CreateDescriptorHeap(&h, OUT(views)); } D3D12_CPU_DESCRIPTOR_HANDLE at = views->GetCPUDescriptorHandleForHeapStart();
    d12->CreateRenderTargetView(r, nullptr, at); barrier(r, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET); list->ClearRenderTargetView(at, color, 0, nullptr); barrier(r, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT); finish();
}
static void chain()
{
    DXGI_SWAP_CHAIN_DESC1 d = usual(); d.BufferCount = 3; IDXGISwapChain1 *c = nullptr; ULONG before = refs(queue); HRESULT hr = factory->CreateSwapChainForComposition(queue, &d, nullptr, &c); printf("建 %08lx 队列多拿%d\n", hr, refs(queue) > before); if (!c) return;
    IDXGISwapChain3 *c3 = nullptr; printf("三代 %08lx\n", c->QueryInterface(OUT(c3))); IDXGISwapChain4 *c4 = nullptr; printf("四代 %08lx\n", c->QueryInterface(OUT(c4))); drop(c4); IUnknown *u = nullptr;
    printf("拿设备 %08lx", c->GetDevice(__uuidof(ID3D12Device), (void **)&u)); drop(u); printf(" 拿队列 %08lx", c->GetDevice(__uuidof(ID3D12CommandQueue), (void **)&u)); printf(" 同一个%d", u == queue); drop(u); printf(" 拿DXGI设备 %08lx", c->GetDevice(__uuidof(IDXGIDevice), (void **)&u)); drop(u); printf(" 拿十一 %08lx\n", c->GetDevice(__uuidof(ID3D11Device), (void **)&u)); drop(u);
    HWND w = (HWND)1; printf("窗口 %08lx 空%d\n", c->GetHwnd(&w), !w); BOOL full = TRUE; IDXGIOutput *o = nullptr; printf("全屏吗 %08lx %d\n", c->GetFullscreenState(&full, &o), full); drop(o); printf("切全屏 %08lx\n", c->SetFullscreenState(TRUE, nullptr)); printf("撤出全屏 %08lx\n", c->SetFullscreenState(FALSE, nullptr));
    ID3D12Resource *b[3] = {}; for (int i = 0; i < 3; i++) printf("缓冲%d %08lx ", i, c->GetBuffer(i, OUT(b[i]))); ID3D12Resource *four = (ID3D12Resource *)1; printf("缓冲3 %08lx 空%d 互不相同%d\n", c->GetBuffer(3, OUT(four)), !four, b[0] != b[1] && b[1] != b[2]); ID3D11Texture2D *t = (ID3D11Texture2D *)1; printf("当十一的要 %08lx", c->GetBuffer(0, OUT(t))); printf(" 空%d\n", !t); if (b[0]) tell(b[0]);
    for (int i = 0; i < 5; i++) { UINT at = c3->GetCurrentBackBufferIndex(); float color[] = {i * 0.25f, 0.5f, 0, 1}; clear(b[at], color); printf("第%d张 在%u 交 %08lx", i, at, c->Present(1, 0)); UINT n = 9; printf(" 数 %08lx", c->GetLastPresentCount(&n)); printf(" %u\n", n); }
    { UINT at = c3->GetCurrentBackBufferIndex(); printf("交完后备那张的颜色 %08x\n", look12(b[at], 3, 3)); }
    printf("隔5 %08lx 先试 %08lx 隔零能撕 %08lx 重来 %08lx\n", c->Present(5, 0), c->Present(0, DXGI_PRESENT_TEST), c->Present(0, DXGI_PRESENT_ALLOW_TEARING), c->Present(0, DXGI_PRESENT_RESTART));
    { RECT r = {0, 0, 8, 8}; DXGI_PRESENT_PARAMETERS p = {1, &r}; printf("只交一块 %08lx\n", c->Present1(1, 0, &p)); }
    printf("拿着缓冲改大小 %08lx\n", c->ResizeBuffers(0, 32, 16, DXGI_FORMAT_UNKNOWN, 0)); for (auto &each : b) drop(each); finish(); printf("放了再改 %08lx\n", c->ResizeBuffers(0, 32, 16, DXGI_FORMAT_UNKNOWN, 0)); DXGI_SWAP_CHAIN_DESC1 g; c->GetDesc1(&g); printf("%ux%u 张%u 格式%d 在%u\n", g.Width, g.Height, g.BufferCount, g.Format, c3->GetCurrentBackBufferIndex());
    printf("改成零 %08lx\n", c->ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, 0)); c->GetDesc1(&g); printf("%ux%u\n", g.Width, g.Height); printf("改张数 %08lx\n", c->ResizeBuffers(2, 32, 16, DXGI_FORMAT_R8G8B8A8_UNORM, 0)); c->GetDesc1(&g); printf("张%u 格式%d\n", g.BufferCount, g.Format);
    { UINT nodes[2] = {1, 1}; IUnknown *queues[2] = {queue, queue}; printf("换队列 %08lx\n", c3->ResizeBuffers1(2, 32, 16, DXGI_FORMAT_UNKNOWN, 0, nodes, queues)); } printf("要的一块 %08lx ", c3->SetSourceSize(16, 8)); UINT x = 0, y = 0; printf("%08lx", c3->GetSourceSize(&x, &y)); printf(" %ux%u\n", x, y); DXGI_MATRIX_3X2_F m = {2, 0, 0, 2, 1, 1}; printf("变换 %08lx\n", c3->SetMatrixTransform(&m)); printf("转 %08lx\n", c->SetRotation(DXGI_MODE_ROTATION_ROTATE90)); UINT ok = 0; printf("色彩 %08lx", c3->CheckColorSpaceSupport(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, &ok)); printf(" %u 设 %08lx\n", ok, c3->SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)); printf("等的句柄 %d 最多几张 %08lx\n", c3->GetFrameLatencyWaitableObject() != nullptr, c3->SetMaximumFrameLatency(1));
    IDCompositionDevice *dc = nullptr; hr = DCompositionCreateDevice(nullptr, OUT(dc)); printf("合成器 %08lx\n", hr); if (dc) { IDCompositionVisual *v = nullptr; dc->CreateVisual(&v); ULONG had = refs(c); hr = v->SetContent(c); printf("挂上 %08lx 引用多%ld\n", hr, (long)(refs(c) - had)); printf("交给合成器 %08lx 再交一张 %08lx\n", dc->Commit(), c->Present(1, 0)); drop(v); drop(dc); }
    drop(c3); printf("放掉剩 %lu\n", c->Release()); c = nullptr; finish(); printf("队列还了%d\n", refs(queue) == before);
}
static void align() // GetDesc 答的对齐：给 0 的填上了没有
{
    static const struct { const char *name; D3D12_RESOURCE_DIMENSION kind; UINT64 align, width; UINT height, samples; D3D12_RESOURCE_FLAGS flags; } kinds[] = {
        {"缓冲", D3D12_RESOURCE_DIMENSION_BUFFER, 0, 256, 1, 1, D3D12_RESOURCE_FLAG_NONE}, {"缓冲说了", D3D12_RESOURCE_DIMENSION_BUFFER, 65536, 256, 1, 1, D3D12_RESOURCE_FLAG_NONE},
        {"小贴图", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 16, 16, 1, D3D12_RESOURCE_FLAG_NONE}, {"小贴图说小", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 4096, 16, 16, 1, D3D12_RESOURCE_FLAG_NONE},
        {"大贴图", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 1024, 1024, 1, D3D12_RESOURCE_FLAG_NONE}, {"能画", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 64, 64, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET},
        {"多采样", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 64, 64, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET}, {"大多采样", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 1024, 1024, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET},
        {"多采样说小", D3D12_RESOURCE_DIMENSION_TEXTURE2D, 65536, 64, 64, 4, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET}, {"一维", D3D12_RESOURCE_DIMENSION_TEXTURE1D, 0, 64, 1, 1, D3D12_RESOURCE_FLAG_NONE}, {"三维", D3D12_RESOURCE_DIMENSION_TEXTURE3D, 0, 16, 16, 1, D3D12_RESOURCE_FLAG_NONE}};
    for (auto &k : kinds) for (int placed = 0; placed < 2; placed++) {
        D3D12_RESOURCE_DESC d = {}; d.Dimension = k.kind; d.Alignment = k.align; d.Width = k.width; d.Height = k.height; d.DepthOrArraySize = k.kind == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 4 : 1; d.MipLevels = 1; d.SampleDesc.Count = k.samples; d.Flags = k.flags;
        if (k.kind == D3D12_RESOURCE_DIMENSION_BUFFER) d.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR; else d.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        D3D12_HEAP_PROPERTIES h = {D3D12_HEAP_TYPE_DEFAULT}; ID3D12Resource *r = nullptr; HRESULT hr; ID3D12Heap *heap = nullptr;
        if (placed) {
            D3D12_HEAP_DESC hd = {32 << 20, {D3D12_HEAP_TYPE_DEFAULT}, D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT, k.kind == D3D12_RESOURCE_DIMENSION_BUFFER ? D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS : k.flags ? D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES : D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES};
            d12->CreateHeap(&hd, OUT(heap)); hr = heap ? d12->CreatePlacedResource(heap, 0, &d, D3D12_RESOURCE_STATE_COMMON, nullptr, OUT(r)) : E_FAIL;
        } else hr = d12->CreateCommittedResource(&h, D3D12_HEAP_FLAG_NONE, &d, D3D12_RESOURCE_STATE_COMMON, nullptr, OUT(r));
        printf("%s%s %08lx", k.name, placed ? "摆的" : "", hr); if (r) { d = r->GetDesc(); D3D12_HEAP_PROPERTIES own; D3D12_HEAP_FLAGS flags; r->GetHeapProperties(&own, &flags); printf(" 对齐%llx 级%u 堆标志%x", d.Alignment, d.MipLevels, flags); } printf("\n"); drop(r); drop(heap);
    }
}
int main(int argc, char **argv)
{
    const char *what = argc > 1 ? argv[1] : "open"; setvbuf(stdout, nullptr, _IONBF, 0); CoInitializeEx(nullptr, COINIT_MULTITHREADED); if (!begin()) return 1;
    if (!strcmp(what, "open")) open(); else if (!strcmp(what, "make")) make(0); else if (!strcmp(what, "more")) make(1); else if (!strcmp(what, "uav")) make(2); else if (!strcmp(what, "align")) align(); else if (!strcmp(what, "fence")) fence(); else if (!strcmp(what, "names")) names(); else if (!strcmp(what, "comp")) comp(); else if (!strcmp(what, "chain")) chain();
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
