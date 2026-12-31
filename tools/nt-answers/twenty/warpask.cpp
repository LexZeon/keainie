// SPDX-License-Identifier: MIT
// 显卡设备上两个没有公开文档的口子，软件显卡（WARP）和别的设备各答不答有。命令口子只有软件显卡才有：我们不是它，
// 头两种设备上要不到、和那三台没有显卡的真 Windows 不同是应该的，空设备那三回要一样。
#include <windows.h>
#include <initializer_list>
#include <stdio.h>
#include <d3d11.h>
static const GUID ONE = {0xf13ebcd1, 0x672c, 0x4f8b, {0xa6, 0x31, 0x95, 0x39, 0xca, 0x74, 0x8d, 0x71}};
static const GUID TWO = {0x26c5dc23, 0xe49c, 0x4b0a, {0x8f, 0x79, 0xe7, 0xb1, 0xac, 0x80, 0x4d, 0x32}};
typedef HRESULT (STDMETHODCALLTYPE *slot)(void *, DWORD *);
int main()
{
    static const struct { D3D_DRIVER_TYPE type; const char *name; } kinds[] = {{D3D_DRIVER_TYPE_HARDWARE, "hardware"}, {D3D_DRIVER_TYPE_WARP, "warp"}, {D3D_DRIVER_TYPE_NULL, "null"}};
    setvbuf(stdout, 0, _IONBF, 0);
    for (auto &k : kinds) for (UINT flags : {0u, 1u, 0x20u})
    {
        ID3D11Device *dev = 0; IUnknown *one = 0;
        HRESULT hr = D3D11CreateDevice(0, k.type, 0, flags, 0, 0, D3D11_SDK_VERSION, &dev, 0, 0);
        printf("%s flags %x: create %08lx\n", k.name, flags, hr); if (FAILED(hr)) continue;
        hr = dev->QueryInterface(ONE, (void **)&one); printf("  the port %08lx\n", hr);
        if (one) { DWORD x[32]; for (auto &v : x) v = 0xcccccccc; x[0] = 0; hr = (*(slot **)one)[3](one, x); printf("  command 0: %08lx, then %lx %lx %lx\n", hr, x[1], x[2], x[3]); one->Release(); }
        IUnknown *two = 0; hr = dev->QueryInterface(TWO, (void **)&two); printf("  the room port %08lx\n", hr); if (two) two->Release();
        dev->Release();
    }
    printf("done\n"); return 0;
}
