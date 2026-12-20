// SPDX-License-Identifier: MIT
// Windows 那一半两个 dll 共用的：过桥（调 Mac 那一半）、「还没做」的桩怎么说、COM 对象的引用计数。
#pragma once
#include <windows.h>
#include <stdint.h>
#include <string.h>
#include <new>
#include "../kgpu.h"

// 没做到的方法头一次被调到时说一行，之后不再说（桩在 stubs.py 生成的 stubs.h 里）
inline void kgpu_not_done(bool &said, const char *what)
{
    if (said) return;
    said = true;
    char line[160];
    int length = wsprintfA(line, "keainie-d3d12: 没做 %s\r\n", what);
    DWORD written;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), line, (DWORD)length, &written, NULL);
}

// 过桥照 Wine 的 unix 库那套办法（底座的 unix_libraries.rs 也认）：拿自己映像的开头问 NtQueryVirtualMemory 的 1000 类，
// 得到 Mac 那一半的表；以后带着它、编号、参数块调 ntdll 导出的 __wine_unix_call_dispatcher 指着的函数。
extern "C" NTSTATUS NTAPI NtQueryVirtualMemory(HANDLE, LPCVOID, int, PVOID, SIZE_T, SIZE_T *);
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
    virtual bool is(REFIID iid) = 0;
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
        return E_NOINTERFACE;
    }
};

template <class... Interfaces> inline bool one_of(REFIID iid) { return (IsEqualGUID(iid, __uuidof(Interfaces)) || ...); }
