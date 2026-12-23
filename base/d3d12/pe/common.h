// SPDX-License-Identifier: MIT
// Windows 那一半两个 dll 共用的：过桥（调 Mac 那一半）、「还没做」的桩怎么说、COM 对象的引用计数。
#pragma once
#include <windows.h>
#include <stdint.h>
#include <string.h>
#include <stdarg.h>
#include <new>
#include "../kgpu.h"

inline void kgpu_trace_later(const char *what);
inline void kgpu_trace_said(const char *what);
// wvsprintfA 最多写 1024 字节（连结尾的 0）：行缓冲按「前缀 + 1024 + 回车换行」开，多长的话都写不出界。
// 以前记录那一行只开了 320 字节，管线没建成的原因一长（缺的东西一串）就写出界、盖掉返回地址（v5-42 影之刃零上撞到）
#define KGPU_LINE_BYTES 1088
// 没做到的方法头一次被调到时说一行，之后不再说（桩在 stubs.py 生成的 stubs.h 里）
inline void kgpu_not_done(bool &said, const char *what)
{
    if (said) return;
    said = true;
    char line[KGPU_LINE_BYTES];
    int length = wsprintfA(line, "keainie-d3d12: 没做 %s", what);
    line[length++] = '\r';
    line[length++] = '\n';
    DWORD written;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), line, (DWORD)length, &written, NULL);
    kgpu_trace_later(what);
}

// 有话要说（比如管线为什么没建成）：每次都往标准错误打一行，探路记录开着也记一份
inline void kgpu_say(const char *format, ...)
{
    char line[KGPU_LINE_BYTES];
    int length = wsprintfA(line, "keainie-d3d12: ");
    va_list args;
    va_start(args, format);
    length += wvsprintfA(line + length, format, args);
    va_end(args);
    line[length++] = '\r';
    line[length++] = '\n';
    DWORD written;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), line, (DWORD)length, &written, NULL);
    line[length - 2] = 0;
    kgpu_trace_said(line + 15);
}

// 探路用的记录：环境变量 KEAINIE_D3D12_TRACE 设了才记，一行一件事（程序问了哪项功能、要了哪个我们没有的接口）。
// 用来让一个卡住的程序自己说出它按先后要什么（手册「攻影之刃零的短期计划」台阶 A）；平时不开，不花时间。
// 值是 1 就写标准错误；别的值当成文件名，接着往后写（经 Steam 这类启动器起的程序，标准错误常常没人接）
static inline HANDLE kgpu_trace_to()
{
    static HANDLE to = NULL;
    static LONG decided = 0;
    if (InterlockedCompareExchange(&decided, 1, 0) == 0) {
        char value[MAX_PATH];
        DWORD length = GetEnvironmentVariableA("KEAINIE_D3D12_TRACE", value, sizeof value);
        if (!length || length >= sizeof value) to = INVALID_HANDLE_VALUE;
        else if (!strcmp(value, "1")) to = GetStdHandle(STD_ERROR_HANDLE);
        else to = CreateFileA(value, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
        InterlockedExchange(&decided, 2);
    }
    while (decided != 2) Sleep(0);
    return to;
}
inline bool kgpu_tracing()
{
    HANDLE to = kgpu_trace_to();
    return to && to != INVALID_HANDLE_VALUE;
}
inline void kgpu_trace(const char *format, ...)
{
    if (!kgpu_tracing()) return;
    char line[KGPU_LINE_BYTES];
    int length = wsprintfA(line, "keainie-d3d12: %lu ", GetCurrentProcessId());
    va_list args;
    va_start(args, format);
    length += wvsprintfA(line + length, format, args);
    va_end(args);
    line[length++] = '\r';
    line[length++] = '\n';
    DWORD written;
    WriteFile(kgpu_trace_to(), line, (DWORD)length, &written, NULL);
}
// 诊断：KEAINIE_D3D12_FENCES=1（要和 KEAINIE_D3D12_TRACE 一起给）把交命令、推围栏、等围栏、围栏到了各记一行，带线程号和微秒。
// 看程序的一帧在等哪个围栏、是谁推的（v5-70：查游戏为什么总等显卡全做完才交下一帧）
inline void kgpu_fence_note(const char *what, const void *who, const void *fence, UINT64 value)
{
    static const bool on = [] {
        char text[8] = "";
        return GetEnvironmentVariableA("KEAINIE_D3D12_FENCES", text, sizeof text) && text[0] == '1';
    }();
    if (!on) return;
    LARGE_INTEGER now, each;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&each);
    UINT64 us = (UINT64)now.QuadPart * 1000000 / (UINT64)each.QuadPart;
    kgpu_trace("栏 %u.%06u %s %p %p %u 线程 %lu", (unsigned)(us / 1000000), (unsigned)(us % 1000000), what, who, fence, (unsigned)value, GetCurrentThreadId());
}
inline void kgpu_trace_later(const char *what)
{
    if (kgpu_tracing() && kgpu_trace_to() != GetStdHandle(STD_ERROR_HANDLE)) kgpu_trace("没做 %s", what);
}
inline void kgpu_trace_said(const char *what)
{
    if (kgpu_tracing() && kgpu_trace_to() != GetStdHandle(STD_ERROR_HANDLE)) kgpu_trace("%s", what);
}
inline void kgpu_trace_iid(const char *what, REFIID iid)
{
    kgpu_trace("%s {%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x}", what, iid.Data1, iid.Data2, iid.Data3, iid.Data4[0], iid.Data4[1], iid.Data4[2],
               iid.Data4[3], iid.Data4[4], iid.Data4[5], iid.Data4[6], iid.Data4[7]);
}

// 过桥照 Wine 的 unix 库那套办法（底座的 unix_libraries.rs 也认）：拿自己映像的开头问 NtQueryVirtualMemory 的 1000 类，
// 得到 Mac 那一半的表；以后带着它、编号、参数块调 ntdll 导出的 __wine_unix_call_dispatcher 指着的函数。
extern "C" NTSTATUS NTAPI NtQueryVirtualMemory(HANDLE, LPCVOID, int, PVOID, SIZE_T, SIZE_T *);
// 覆盖层（Steam 的、录屏的）把函数开头几个字节改成跳去它那里，开头的机器码它不认识就挂不上。带这个的函数以一条「什么都不做」的 8 字节打头，
// 改掉它正好（Wine 给同样的函数也用编译器的这个属性）。交换链、工厂、命令队列、没做的桩、dxgi 和 d3d12 的导出函数带；每帧调几万次的命令列表不带。
// 带的函数互相不直接调（各自调没带的那个去做事），不然钩子套着进两回（探针 swap_hook）
#define KGPU_HOOKED __attribute__((ms_hook_prologue)) __stdcall

typedef NTSTATUS(WINAPI *kgpu_dispatcher)(uint64_t, unsigned, void *);
inline uint64_t kgpu_table;
inline kgpu_dispatcher *kgpu_dispatch;

inline bool kgpu_attach(HINSTANCE self)
{
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    kgpu_dispatch = ntdll ? (kgpu_dispatcher *)(void *)GetProcAddress(ntdll, "__wine_unix_call_dispatcher") : NULL;
    if (!kgpu_dispatch || NtQueryVirtualMemory(GetCurrentProcess(), self, 1000, &kgpu_table, sizeof kgpu_table, NULL) < 0) {
        kgpu_table = 0;
        return false;
    }
    return true;
}

// 答 NTSTATUS；没接上 Mac 那一半（比如在真 Windows 上）答 STATUS_NOT_SUPPORTED
inline NTSTATUS kgpu_call(unsigned code, void *args)
{
    if (!kgpu_table) return (NTSTATUS)0xC00000BB;
    return (*kgpu_dispatch)(kgpu_table, code, args);
}

inline void kgpu_drop(uint64_t object)
{
    if (!object) return;
    struct kgpu_release args = { object };
    kgpu_call(KGPU_RELEASE, &args);
}

// 引用计数和 QueryInterface。所有接口都是一条继承链下来的，对象的地址对每个接口都一样
template <class Stub> struct Com : Stub {
    LONG refs = 1;
    virtual ~Com() {}
    // DXMT 的交换链切进独占全屏以后，每次上屏把给它的显示器当成自己的那种，调接口后面这一格要亮度曲线（它的 src/dxgi/dxgi_output.hpp）。
    // 程序要是把我们的显示器给了它（两种 D3D 混着用的），dxgi.cpp 的 Output 转给它那份的；别的对象答「没有」。次序不能挪；换 DXMT 版本要重看（both.exe full 会露）
    virtual const void *__stdcall dxmt_gamma() { return NULL; }
    virtual bool is(REFIID iid) = 0;
    // 引用还没掉到 0 才加一个（掉到 0 的正在析构，不能再给出去）。记着对象、不占引用的地方用
    bool add_ref_if_alive()
    {
        for (LONG now = refs; now > 0; now = refs)
            if (InterlockedCompareExchange(&refs, now + 1, now) == now) return true;
        return false;
    }
    ULONG __stdcall AddRef() override { return (ULONG)InterlockedIncrement(&refs); }
    ULONG __stdcall Release() override
    {
        ULONG left = (ULONG)InterlockedDecrement(&refs);
        if (!left) delete this;
        return left;
    }
    HRESULT __stdcall QueryInterface(REFIID iid, void **out) override
    {
        if (!out) return E_POINTER;
        if (IsEqualGUID(iid, __uuidof(IUnknown)) || is(iid)) {
            AddRef();
            *out = this;
            return S_OK;
        }
        *out = NULL;
        kgpu_trace_iid("要了我们没有的接口", iid);
        return E_NOINTERFACE;
    }
};

template <class... Interfaces> inline bool one_of(REFIID iid) { return (IsEqualGUID(iid, __uuidof(Interfaces)) || ...); }

// 我们两个 dll 之间用的：向我们的工厂要它的第一块显卡。交换链找显示器要用，走公开的 EnumAdapters1 就踩进覆盖层挂的钩子里了（KGPU_HOOKED）
static const GUID KGPU_FIRST_ADAPTER = { 0x5f0c7a52, 0x1d3e, 0x4b0b, { 0x9a, 0x61, 0x3c, 0x8e, 0x27, 0xd4, 0x90, 0x1b } };

// 这个进程里建过 D3D12 设备没有。真 Windows 实测（answers 的 video_memory、video_memory_device）：
// 建设备以前 SetVideoMemoryReservation 连 1MB 都答 E_INVALIDARG，建了以后才认。dxgi.dll 和 d3d12.dll 不共用内存，
// 用一个带进程号的有名事件记下来：d3d12 头一次建成设备时建它、一直开着，dxgi 打得开就是建过
#include <stdio.h>
inline void kgpu_device_event_name(wchar_t *name, size_t room)
{
    _snwprintf(name, room, L"keainie-d3d12-device-%lu", GetCurrentProcessId());
    name[room - 1] = 0;
}

// 显卡的 LUID：只有一块显卡，两个 dll 各答同一个数（DXGI_ADAPTER_DESC 的 AdapterLuid、ID3D12Device::GetAdapterLuid）
// 数和 DXMT、底座的一样：MTLDevice 的 registryID 按字节反过来（MoltenVK 起的头），程序拿 D3D11 设备的 LUID 找得到我们这块显卡
static inline LUID kgpu_adapter_luid()
{
    static LONG64 kept = 0; // 一局里不会变，只问一次
    LONG64 value = InterlockedCompareExchange64(&kept, 0, 0);
    if (!value) {
        kgpu_device_info info;
        value = kgpu_call(KGPU_DEVICE_INFO, &info) >= 0 && info.found ? (LONG64)__builtin_bswap64(info.registry_id) : 1;
        InterlockedExchange64(&kept, value);
    }
    LUID luid = { (DWORD)value, (LONG)(value >> 32) };
    return luid;
}

// 私有数据（文档「ID3D12Object::SetPrivateData」「GetPrivateData」「SetPrivateDataInterface」，IDXGIObject 的同名方法一样）：
// 按 GUID 存一段字节或一个接口。接口存的时候 AddRef，读出来再 AddRef，换掉、删掉或者对象没了才 Release。答什么照真 Windows（探针 private_data）
struct PrivateData {
    struct Entry {
        GUID guid;
        UINT size;
        IUnknown *object; // 存的是接口时
        void *bytes;      // 存的是字节时
    };
    CRITICAL_SECTION lock;
    Entry *entries = NULL;
    UINT count = 0, room = 0;
    PrivateData() { InitializeCriticalSection(&lock); }
    ~PrivateData()
    {
        for (UINT i = 0; i < count; i++) drop(entries[i]);
        HeapFree(GetProcessHeap(), 0, entries);
        DeleteCriticalSection(&lock);
    }
    static void drop(Entry &entry)
    {
        if (entry.object) entry.object->Release();
        HeapFree(GetProcessHeap(), 0, entry.bytes);
    }
    // 先把新的备好再拿锁：换掉的旧接口在锁外 Release（它的析构可能又回到这里）
    HRESULT put(REFGUID guid, UINT size, const void *bytes, IUnknown *object)
    {
        Entry made = { guid, size, object, NULL };
        if (object) {
            made.size = sizeof object;
            object->AddRef();
        } else if (bytes && size) {
            made.bytes = HeapAlloc(GetProcessHeap(), 0, size);
            if (!made.bytes) return E_OUTOFMEMORY;
            memcpy(made.bytes, bytes, size);
        } else if (size) {
            return E_INVALIDARG;
        }
        bool removing = !object && !made.bytes;
        Entry old = {};
        bool replaced = false;
        EnterCriticalSection(&lock);
        UINT at = 0;
        while (at < count && !IsEqualGUID(entries[at].guid, guid)) at++;
        if (at < count) {
            old = entries[at];
            replaced = true;
            if (removing) entries[at] = entries[--count];
            else entries[at] = made;
        } else if (!removing) {
            if (count == room) {
                UINT bigger = room ? room * 2 : 4;
                void *moved = entries ? HeapReAlloc(GetProcessHeap(), 0, entries, bigger * sizeof *entries) : HeapAlloc(GetProcessHeap(), 0, bigger * sizeof *entries);
                if (!moved) {
                    LeaveCriticalSection(&lock);
                    drop(made);
                    return E_OUTOFMEMORY;
                }
                entries = (Entry *)moved;
                room = bigger;
            }
            entries[count++] = made;
        }
        LeaveCriticalSection(&lock);
        if (replaced) drop(old);
        return S_OK;
    }
    HRESULT get(REFGUID guid, UINT *size, void *out)
    {
        if (!size) return E_INVALIDARG;
        EnterCriticalSection(&lock);
        UINT at = 0;
        while (at < count && !IsEqualGUID(entries[at].guid, guid)) at++;
        HRESULT hr = S_OK;
        if (at == count) {
            *size = 0;
            hr = DXGI_ERROR_NOT_FOUND;
        } else if (!out) {
            *size = entries[at].size;
        } else if (*size < entries[at].size) {
            *size = entries[at].size;
            hr = DXGI_ERROR_MORE_DATA;
        } else {
            *size = entries[at].size;
            if (entries[at].object) {
                entries[at].object->AddRef();
                memcpy(out, &entries[at].object, sizeof entries[at].object);
            } else {
                memcpy(out, entries[at].bytes, entries[at].size);
            }
        }
        LeaveCriticalSection(&lock);
        return hr;
    }
};
#define KGPU_PRIVATE_DATA \
    PrivateData private_data; \
    HRESULT KGPU_HOOKED SetPrivateData(const GUID &guid, UINT size, const void *bytes) override { return private_data.put(guid, size, bytes, NULL); } \
    HRESULT KGPU_HOOKED SetPrivateDataInterface(const GUID &guid, const IUnknown *object) override \
    { \
        return private_data.put(guid, 0, NULL, const_cast<IUnknown *>(object)); \
    } \
    HRESULT KGPU_HOOKED GetPrivateData(const GUID &guid, UINT *size, void *out) override { return private_data.get(guid, size, out); }

// 探路用：环境变量 KEAINIE_D3D12_DUMP 给一个文件夹（Windows 路径）时，翻译不了的着色器字节存进去（名字是内容的摘要），
// 好拿翻译器在 Mac 上直接试。默认关；只存程序交给我们的字节，存在用户自己指的地方
inline void kgpu_dump_shader(const void *bytes, SIZE_T size);
// 只存点了名的：KEAINIE_D3D12_DUMP_WANT 里写着这个着色器的名字（字节的 FNV-1a，16 位十六进制，和存下来的文件名一样）才存。
// 名字从 KEAINIE_D3D12_SUBMIT_LOG 的记录里来：先看是哪个着色器出的事，下一遍只把它存下来
// 写 * 是都存（存过的不重写）：拿整个程序的着色器离线翻一遍用。进了游戏才建的那些也要，光存加载时的会漏一大半（v5-69：一帧 698 个漏了 419 个）
inline void kgpu_dump_wanted(const void *bytes, SIZE_T size)
{
    static char want[2048];
    static LONG read;
    if (!read) {
        GetEnvironmentVariableA("KEAINIE_D3D12_DUMP_WANT", want, sizeof want);
        read = 1;
    }
    if (!want[0] || !bytes || !size) return;
    uint64_t hash = 1469598103934665603ull; // FNV-1a
    for (SIZE_T i = 0; i < size; i++) hash = (hash ^ ((const uint8_t *)bytes)[i]) * 1099511628211ull;
    char name[20];
    wsprintfA(name, "%08lx%08lx", (unsigned long)(hash >> 32), (unsigned long)hash);
    if (want[0] == '*' || strstr(want, name)) kgpu_dump_shader(bytes, size);
}
inline void kgpu_dump_shader(const void *bytes, SIZE_T size)
{
    if (!bytes || !size) return;
    char dir[MAX_PATH];
    DWORD length = GetEnvironmentVariableA("KEAINIE_D3D12_DUMP", dir, sizeof dir);
    if (!length || length >= sizeof dir - 32) return;
    uint64_t hash = 1469598103934665603ull; // FNV-1a
    for (SIZE_T i = 0; i < size; i++) hash = (hash ^ ((const uint8_t *)bytes)[i]) * 1099511628211ull;
    char path[MAX_PATH];
    wsprintfA(path, "%s\\%08lx%08lx.dxbc", dir, (unsigned long)(hash >> 32), (unsigned long)hash);
    HANDLE file = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) return; // 存过了
    DWORD written;
    WriteFile(file, bytes, (DWORD)size, &written, NULL);
    CloseHandle(file);
}
