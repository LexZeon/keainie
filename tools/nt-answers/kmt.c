// SPDX-License-Identifier: MIT
// D3DKMT 建设备、占显示源（wined3d 建 Direct3D 9 时先做这几样）。结构照 learn.microsoft.com 的 d3dkmthk.h 文档写的，只问状态码。
// 占的是 EXCLUSIVE 也只是记账，不换显示模式；最后都放掉
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef struct { WCHAR DeviceName[32]; UINT hAdapter; LUID AdapterLuid; UINT VidPnSourceId; } OpenGdi;
typedef struct { UINT hAdapter; } CloseA;
typedef struct { union { UINT hAdapter; void *pAdapter; } u; UINT Flags; UINT hDevice; void *pCommandBuffer; UINT CommandBufferSize; void *pAllocationList; UINT AllocationListSize; void *pPatch; UINT PatchSize; } CreateD;
typedef struct { UINT hDevice; } DestroyD;
typedef struct { UINT hDevice; const UINT *pType; const UINT *pVidPnSourceId; UINT VidPnSourceCount; } SetOwner;
typedef LONG (WINAPI *Fn)(void *);
static Fn openGdi, closeA, createD, destroyD, setOwner;
static UINT dev(const char *name, UINT adapter) {
    CreateD c; memset(&c, 0, sizeof c); c.u.hAdapter = adapter; c.hDevice = 0x5a5a;
    LONG s = createD(&c); printf("%s\tstatus=%08lx handle=%s\n", name, s, c.hDevice == 0x5a5a ? "untouched" : c.hDevice ? "some" : "zero");
    return s ? 0 : c.hDevice;
}
static void own(const char *name, UINT device, UINT type, UINT source) {
    SetOwner o = {device, &type, &source, 1}; printf("%s\tstatus=%08lx\n", name, setOwner(&o));
}
static void drop(const char *name, UINT device) { SetOwner o = {device, 0, 0, 0}; printf("%s\tstatus=%08lx\n", name, setOwner(&o)); }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    HMODULE g = LoadLibraryA("gdi32.dll");
    openGdi = (Fn)(void *)GetProcAddress(g, "D3DKMTOpenAdapterFromGdiDisplayName"); closeA = (Fn)(void *)GetProcAddress(g, "D3DKMTCloseAdapter");
    createD = (Fn)(void *)GetProcAddress(g, "D3DKMTCreateDevice"); destroyD = (Fn)(void *)GetProcAddress(g, "D3DKMTDestroyDevice");
    setOwner = (Fn)(void *)GetProcAddress(g, "D3DKMTSetVidPnSourceOwner");
    printf("exports\t%d%d%d%d%d\n", !!openGdi, !!closeA, !!createD, !!destroyD, !!setOwner);
    if (!openGdi || !closeA || !createD || !destroyD || !setOwner) return 0;
    OpenGdi o; memset(&o, 0, sizeof o); lstrcpyW(o.DeviceName, L"\\\\.\\DISPLAY1");
    printf("open\tstatus=%08lx\n", openGdi(&o)); UINT src = o.VidPnSourceId;
    dev("create_zero", 0); dev("create_bad", 0x1234);
    UINT a = dev("create", o.hAdapter), b = dev("create_again", o.hAdapter); printf("differ\t%d\n", a != b);
    // 桌面自己占着的时候要共用会被拒，放掉独占以后一小会儿又准：跟着时候走，只看看
    own("info_shared_a", a, 1, src); own("info_shared_b", b, 1, src); drop("drop_first_a", a); drop("drop_first_b", b);
    own("exclusive_b", b, 2, src);
    own("exclusive_a", a, 2, src); own("shared_a_after_exclusive", a, 1, src); drop("drop_b", b); drop("drop_a", a); drop("drop_a_again", a);
    own("free_exclusive_a", a, 2, src); own("exclusive_a_again", a, 2, src); own("held_shared_b", b, 1, src); own("held_exclusive_b", b, 2, src);
    own("held_emulated_b", b, 3, src); own("exclusive_to_shared_a", a, 1, src); drop("drop_a_2", a);
    own("free_shared_b", b, 1, src); own("held_shared_exclusive_a", a, 2, src); own("held_shared_shared_a", a, 1, src); drop("drop_b_2", b); drop("drop_a_3", a);
    own("free_emulated_a", a, 3, src); own("emulated_shared_b", b, 1, src); own("emulated_exclusive_b", b, 2, src); own("emulated_to_exclusive_a", a, 2, src); drop("drop_a_4", a); drop("drop_b_4", b);
    own("unowned_a", a, 0, src); own("type_9", a, 9, src); drop("drop_a_5", a);
    own("bad_source", a, 1, 99); own("bad_device", 0x1234, 1, src); own("zero_device", 0, 1, src);
    SetOwner n = {a, 0, 0, 1}; printf("null_arrays\tstatus=%08lx\n", setOwner(&n)); drop("drop_zero", 0);
    own("exclusive_a_2", a, 2, src); DestroyD d = {a}; printf("destroy_a\tstatus=%08lx\n", destroyD(&d));
    own("exclusive_b_after_destroy", b, 2, src); drop("drop_b_5", b); printf("destroy_a_again\tstatus=%08lx\n", destroyD(&d));
    CloseA c = {o.hAdapter}; printf("close\tstatus=%08lx\n", closeA(&c)); own("shared_b_adapter_closed", b, 1, src); dev("create_closed", o.hAdapter);
    d.hDevice = b; printf("destroy_b\tstatus=%08lx\n", destroyD(&d)); d.hDevice = 0; printf("destroy_zero\tstatus=%08lx\n", destroyD(&d));
    return 0;
}
