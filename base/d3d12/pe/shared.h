// SPDX-License-Identifier: MIT
// 几个设备、几个进程共用的贴图和围栏（文档「ID3D12Device::CreateSharedHandle」「ID3D12Device::OpenSharedHandle」）。
// 账在内核那一头：句柄、名字、权限走公开的 D3DKMT 系列调用（文档「D3DKMTCreateAllocation2」「D3DKMTOpenResourceFromNtHandle」
// 「D3DKMTShareObjects」「D3DKMTCreateSynchronizationObject2」）。内存是哪一块、围栏是哪个 Metal 事件，用 D3DKMTEscape
// （文档：用户态驱动和内核态驱动之间说自己的话）告诉底座，话的样子和 DXMT 那一头是一份约定（ADR 0404），所以 Direct3D 11 建的这里开得出来，
// 这里建的那边也开得出来。别的运行时不认这几句话的，共享就说做不到，不影响别的
#pragma once
#include "common.h"

namespace kmt {
typedef UINT Handle;
struct Name { USHORT length, room; WCHAR *text; };
struct Attributes { ULONG length; HANDLE root; Name *name; ULONG flags; void *security, *quality; };
struct FindAdapter { LUID luid; Handle adapter; };
struct CreateDevice { Handle adapter; UINT unused, flags; Handle device; void *command; UINT command_size; void *allocations; UINT allocations_size; void *patches; UINT patches_size; };
struct Standard { UINT type; SIZE_T size; UINT flags; };
struct Allocation { Handle handle; const void *memory; void *driver; UINT driver_size, source, flags; UINT64 address; ULONG_PTR priority, reserved[5]; };
struct Create { Handle device, resource, global; const void *data; UINT data_size; const Standard *standard; UINT driver_size, count; Allocation *allocations; UINT flags; HANDLE process; };
struct Opened { Handle handle; const void *driver; UINT driver_size; UINT64 address; ULONG_PTR reserved[6]; };
struct OpenGlobal { Handle device, global; UINT count; Opened *allocations; void *data; UINT data_size; void *driver; UINT driver_size; void *total; UINT total_size; Handle resource; };
struct OpenHandle { Handle device; HANDLE handle; UINT count; Opened *allocations; UINT data_size; void *data; UINT driver_size; void *driver; UINT total_size; void *total; Handle resource, mutex; void *mutex_data; UINT mutex_data_size; Handle sync; };
struct Destroy { Handle device, resource; const Handle *allocations; UINT count; };
struct SyncInfo { UINT type, flags; UINT64 about[8]; Handle global; };
struct CreateSync { Handle device; SyncInfo info; Handle sync; };
struct OpenSync { HANDLE handle; Handle device; UINT flags; Handle sync; UINT64 about[8]; };
struct FindName { DWORD access; Attributes *attributes; HANDLE handle; };
struct Escape { Handle adapter, device; UINT type, flags; void *data; UINT size; Handle context; };
struct Message { UINT mark, what, handle, kind; UINT64 value, milliseconds; }; // 底座 calls/dxgk.rs 认的一句话
static_assert(offsetof(CreateDevice, device) == 12 && sizeof(Create) == 0x48 && sizeof(OpenHandle) == 0x68 && sizeof(CreateSync) == 0x60 && sizeof(OpenSync) == 0x58 && sizeof(Message) == 32, "照文档的摆法");
enum { KEEP_SURFACE = 1, KEEP_OBJECT = 2, FIND = 3, SURFACE = 1, OBJECT = 2 };

// 跟着共享资源走的说明，和 DXMT 的一样长、一样摆：Direct3D 11 的描述（文档「D3D11_TEXTURE2D_DESC1」），另一头照它建一样的
struct About {
    UINT64 id; // 最低一位是 1 的是 Direct3D 11 建的；0 是这里建的，往上六位是 D3D12_RESOURCE_FLAGS
    UINT dimension; // D3D11_RESOURCE_DIMENSION；这里建的、十一那边不该开得出来的加 ONLY_HERE
    UINT desc[12];
    UINT mutex;
};
static_assert(sizeof(About) == 64, "和 DXMT 的 SharedResourceData 一样长");
enum { ONLY_HERE = 0x100 };
enum { WIDTH, HEIGHT, LEVELS, LAYERS, FORMAT, SAMPLES, QUALITY, USAGE, BIND, CPU, MISC, LAYOUT }; // 二维的 desc 各格

struct Calls {
    LONG(WINAPI *adapter)(FindAdapter *);
    LONG(WINAPI *device)(CreateDevice *);
    LONG(WINAPI *create)(Create *);
    LONG(WINAPI *open_global)(OpenGlobal *);
    LONG(WINAPI *open)(OpenHandle *);
    LONG(WINAPI *destroy)(const Destroy *);
    LONG(WINAPI *create_sync)(CreateSync *);
    LONG(WINAPI *open_sync)(OpenSync *);
    LONG(WINAPI *destroy_sync)(const Handle *);
    LONG(WINAPI *destroy_mutex)(const Handle *);
    LONG(WINAPI *share)(UINT, const Handle *, Attributes *, DWORD, HANDLE *);
    LONG(WINAPI *find)(FindName *);
    LONG(WINAPI *find_sync)(FindName *);
    LONG(WINAPI *escape)(const Escape *);
    Handle owner; // 这个进程的设备；0 是用不了

    void load(const LUID &luid)
    {
        HMODULE gdi = LoadLibraryW(L"gdi32.dll");
        if (!gdi) return;
        bool all = true;
        auto need = [&](auto &at, const char *name) { at = (decltype(+at))(void *)GetProcAddress(gdi, name), all &= at != NULL; };
        need(adapter, "D3DKMTOpenAdapterFromLuid");
        need(device, "D3DKMTCreateDevice");
        need(create, "D3DKMTCreateAllocation2");
        need(open_global, "D3DKMTOpenResource2");
        need(open, "D3DKMTOpenResourceFromNtHandle");
        need(destroy, "D3DKMTDestroyAllocation");
        need(create_sync, "D3DKMTCreateSynchronizationObject2");
        need(open_sync, "D3DKMTOpenSyncObjectFromNtHandle2");
        need(destroy_sync, "D3DKMTDestroySynchronizationObject");
        need(destroy_mutex, "D3DKMTDestroyKeyedMutex");
        need(share, "D3DKMTShareObjects");
        need(find, "D3DKMTOpenNtHandleFromName");
        need(find_sync, "D3DKMTOpenSyncObjectNtHandleFromName");
        need(escape, "D3DKMTEscape");
        FindAdapter found = { luid, 0 };
        LONG status = all ? adapter(&found) : -1;
        CreateDevice made = {};
        made.adapter = found.adapter;
        if (!status) status = device(&made);
        if (!status) owner = made.device;
        else kgpu_trace("共享用不了：函数%s齐，答 %08lx", all ? "" : "不", status);
    }
};

static Calls the_calls;
static INIT_ONCE calls_once = INIT_ONCE_STATIC_INIT;
static const Calls &calls_for(LUID luid)
{
    BOOL pending = FALSE;
    InitOnceBeginInitialize(&calls_once, 0, &pending, NULL);
    if (pending) the_calls.load(luid), InitOnceComplete(&calls_once, 0, NULL);
    return the_calls;
}

inline bool say(const Calls &calls, Message &message)
{
    message.mark = 0x4d544b4b;
    Escape escape = {};
    escape.data = &message, escape.size = sizeof message; // type 0 是 D3DKMT_ESCAPE_DRIVERPRIVATE
    return !calls.escape(&escape);
}

// 名字放在哪：和 CreateEvent 这一类起的名字在一个地方
struct Named {
    WCHAR path[32 + MAX_PATH];
    Name name;
    Attributes attributes = {};
    Named(const SECURITY_ATTRIBUTES *security, const WCHAR *given)
    {
        attributes.length = sizeof attributes;
        if (security) {
            attributes.security = security->lpSecurityDescriptor;
            if (security->bInheritHandle) attributes.flags |= 2; // OBJ_INHERIT
        }
        if (!given || !*given) return;
        DWORD session = 0;
        ProcessIdToSessionId(GetCurrentProcessId(), &session);
        _snwprintf(path, ARRAYSIZE(path), L"\\Sessions\\%lu\\BaseNamedObjects\\%ls", session, given);
        path[ARRAYSIZE(path) - 1] = 0;
        name.text = path, name.length = (USHORT)(lstrlenW(path) * sizeof(WCHAR)), name.room = name.length + sizeof(WCHAR);
        attributes.name = &name;
        attributes.flags |= 0x40; // OBJ_CASE_INSENSITIVE
    }
};
} // namespace kmt
