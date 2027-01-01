// SPDX-License-Identifier: MIT
// 让 D3D12 探针（probe.cpp）和我们 Windows 那一半（base/d3d12/pe）直接编成 Mac 程序的一小块「Windows」：只有它们用到的那几十样，
// 照公开文档的名字和意思写，做事的在 win.mm。接口本身（ID3D12Device 这些）用 mingw-w64 的公开头文件。
// 凭什么要它：整套比对不用起英特尔程序、不用底座，几十秒跑完，还能开着苹果的命令检查、内存检查。过桥、装载这些只有真的 Windows 程序才走得到，
// 还是要 ours.sh。窗口是假的（有大小，没有画面），所以交换链那几行只看答什么，不看画面。
#pragma once
#include <stdint.h>
#include <stddef.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

// Windows 上 long 是 32 位
typedef int LONG, INT, BOOL, WINBOOL, HRESULT, NTSTATUS, INT32;
typedef unsigned int ULONG, UINT, DWORD, UINT32, COLORREF;
typedef unsigned char BYTE, UCHAR, UINT8, BOOLEAN, *LPBYTE;
typedef signed char INT8;
typedef char CHAR, *LPSTR;
typedef short SHORT, INT16;
typedef unsigned short USHORT, UINT16, WORD, ATOM;
typedef float FLOAT;
typedef double DOUBLE;
typedef long long LONGLONG, LONG64, INT64, LONG_PTR, INT_PTR, LPARAM, LRESULT;
typedef unsigned long long ULONGLONG, ULONG64, UINT64, DWORD64, ULONG_PTR, UINT_PTR, DWORD_PTR, WPARAM;
typedef size_t SIZE_T;
typedef wchar_t WCHAR, *LPWSTR; // 编的时候带 -fshort-wchar
typedef const wchar_t *LPCWSTR;
typedef const char *LPCSTR;
typedef void VOID, *PVOID, *LPVOID, *HANDLE, *HLOCAL;
typedef const void *LPCVOID;
typedef DWORD *LPDWORD;
static_assert(sizeof(WCHAR) == 2, "要带 -fshort-wchar 编");
#define __MSABI_LONG(x) x
#define DECLARE_HANDLE(name) typedef struct name##__ *name
DECLARE_HANDLE(HWND);
DECLARE_HANDLE(HDC);
DECLARE_HANDLE(HMONITOR);
DECLARE_HANDLE(HINSTANCE);
DECLARE_HANDLE(HMENU);
DECLARE_HANDLE(HICON);
DECLARE_HANDLE(HBRUSH);
typedef HINSTANCE HMODULE;
typedef HICON HCURSOR;
typedef int (*FARPROC)();
#define FAR
#define CONST const
#define __stdcall
#define __cdecl
#define WINAPI
#define APIENTRY
#define NTAPI
#define CALLBACK
#ifndef STDMETHODCALLTYPE // mac.sh 给 stubs.py 预处理的那一遍自己定成 mingw 的写法
#define STDMETHODCALLTYPE
#endif
#define FORCEINLINE static inline
#define DECLSPEC_NOVTABLE
#define DECLSPEC_UUID(x)
#define __C89_NAMELESS
#define __C89_NAMELESSUNIONNAME
#define __C89_NAMELESSUNIONNAME1
#define __C89_NAMELESSUNIONNAME2
#define __C89_NAMELESSUNIONNAME3
#define __C89_NAMELESSUNIONNAME4
#define __C89_NAMELESSUNIONNAME5
#define __C89_NAMELESSUNIONNAME6
#define __C89_NAMELESSUNIONNAME7
#define __C89_NAMELESSUNIONNAME8
#define __C89_NAMELESSSTRUCTNAME
#define __C89_NAMELESSSTRUCTNAME1
#define __C89_NAMELESSSTRUCTNAME2
#define __C89_NAMELESSSTRUCTNAME3
#define __C89_NAMELESSSTRUCTNAME4
#define __C89_NAMELESSSTRUCTNAME5
#define __C89_NAMELESSSTRUCTNAME6
#define __C89_NAMELESSSTRUCTNAME7
#define __C89_NAMELESSSTRUCTNAME8
#define DECLSPEC_SELECTANY
#define DUMMYUNIONNAME
#define DUMMYSTRUCTNAME
#define EXTERN_C extern "C"
#define STDMETHOD(name) virtual HRESULT name
#define STDMETHOD_(type, name) virtual type name
#define THIS_
#define THIS void
#define PURE = 0
#define interface struct
#define MIDL_INTERFACE(x) struct
#define BEGIN_INTERFACE
#define END_INTERFACE
#define DECLARE_INTERFACE(name) struct name
#define DECLARE_INTERFACE_(name, base) struct name : public base
#define WIDL_EXPLICIT_AGGREGATE_RETURNS // 返回结构的方法写成多一个指针参数的样子，和 mingw 编的一样
#define TRUE 1
#define FALSE 0
#define MAX_PATH 260
#define INFINITE 0xffffffffu
#define ARRAYSIZE(a) (sizeof(a) / sizeof *(a))
#define MAKEINTRESOURCEA(i) ((LPSTR)(ULONG_PTR)(WORD)(i))
#define DEFINE_ENUM_FLAG_OPERATORS(T) \
    extern "C++" { \
    inline constexpr T operator|(T a, T b) { return T((unsigned)a | (unsigned)b); } \
    inline constexpr T operator&(T a, T b) { return T((unsigned)a & (unsigned)b); } \
    inline constexpr T operator^(T a, T b) { return T((unsigned)a ^ (unsigned)b); } \
    inline constexpr T operator~(T a) { return T(~(unsigned)a); } \
    inline T &operator|=(T &a, T b) { return a = a | b; } \
    inline T &operator&=(T &a, T b) { return a = a & b; } \
    }

// ---- 答案 ----
#define S_OK ((HRESULT)0)
#define S_FALSE ((HRESULT)1)
#define E_NOTIMPL ((HRESULT)0x80004001)
#define E_NOINTERFACE ((HRESULT)0x80004002)
#define E_POINTER ((HRESULT)0x80004003)
#define E_PENDING ((HRESULT)0x8000000a)
#define E_ABORT ((HRESULT)0x80004004)
#define E_FAIL ((HRESULT)0x80004005)
#define E_UNEXPECTED ((HRESULT)0x8000ffff)
#define E_ACCESSDENIED ((HRESULT)0x80070005)
#define E_OUTOFMEMORY ((HRESULT)0x8007000e)
#define E_INVALIDARG ((HRESULT)0x80070057)
#define SUCCEEDED(hr) ((HRESULT)(hr) >= 0)
#define FAILED(hr) ((HRESULT)(hr) < 0)
#define _HRESULT_TYPEDEF_(hr) ((HRESULT)hr)
#include <winerror-dxgi.h> // mac.sh 从 mingw 的 winerror.h 里挑出来的 DXGI_…、D3D… 那几行

// ---- GUID ----
typedef struct _GUID {
    DWORD Data1;
    WORD Data2, Data3;
    BYTE Data4[8];
} GUID, IID, CLSID, UUID;
#define REFGUID const GUID &
#define REFIID const IID &
#define REFCLSID const IID &
inline bool IsEqualGUID(const GUID &a, const GUID &b) { return !memcmp(&a, &b, sizeof a); }
inline bool operator==(const GUID &a, const GUID &b) { return IsEqualGUID(a, b); }
inline bool operator!=(const GUID &a, const GUID &b) { return !IsEqualGUID(a, b); }
#define IsEqualIID IsEqualGUID
#define DEFINE_GUID(name, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) extern "C++" { inline constexpr GUID name = { l, w1, w2, { b1, b2, b3, b4, b5, b6, b7, b8 } }; }
template <typename T> struct win_uuid;
#define __CRT_UUID_DECL(type, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) \
    extern "C++" { \
    template <> struct win_uuid<type> { static constexpr GUID value = { l, w1, w2, { b1, b2, b3, b4, b5, b6, b7, b8 } }; }; \
    template <> struct win_uuid<type *> : win_uuid<type> {}; \
    }
#define __uuidof(type) (win_uuid<__typeof(type)>::value)
struct IUnknown {
    virtual HRESULT QueryInterface(REFIID iid, void **out) = 0;
    virtual ULONG AddRef() = 0;
    virtual ULONG Release() = 0;
};
__CRT_UUID_DECL(IUnknown, 0x00000000, 0x0000, 0x0000, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46)
template <typename T> void **win_out(T **out)
{
    static_cast<IUnknown *>(*out); // 得是个接口
    return reinterpret_cast<void **>(out);
}
#define IID_PPV_ARGS(out) __uuidof(**(out)), win_out(out)

// ---- 结构 ----
typedef struct tagRECT { LONG left, top, right, bottom; } RECT, *LPRECT;
typedef struct tagPOINT { LONG x, y; } POINT;
typedef struct tagSIZE { LONG cx, cy; } SIZE;
typedef struct _LUID { DWORD LowPart; LONG HighPart; } LUID;
typedef union _LARGE_INTEGER { struct { DWORD LowPart; LONG HighPart; }; LONGLONG QuadPart; } LARGE_INTEGER;
typedef struct _SECURITY_ATTRIBUTES { DWORD nLength; void *lpSecurityDescriptor; BOOL bInheritHandle; } SECURITY_ATTRIBUTES;
typedef LRESULT (*WNDPROC)(HWND, UINT, WPARAM, LPARAM);
typedef struct { UINT style; WNDPROC lpfnWndProc; int cbClsExtra, cbWndExtra; HINSTANCE hInstance; HICON hIcon; HCURSOR hCursor; HBRUSH hbrBackground; LPCWSTR lpszMenuName, lpszClassName; } WNDCLASSW;
typedef struct { HWND hwnd; UINT message; WPARAM wParam; LPARAM lParam; DWORD time; POINT pt; } MSG;
typedef struct tagMONITORINFO { DWORD cbSize; RECT rcMonitor, rcWork; DWORD dwFlags; } MONITORINFO;
typedef struct tagMONITORINFOEXW : tagMONITORINFO { WCHAR szDevice[32]; } MONITORINFOEXW;
typedef struct { WORD dmSize; DWORD dmPelsWidth, dmPelsHeight, dmDisplayFrequency; } DEVMODEW;
typedef struct _RTL_CRITICAL_SECTION_DEBUG *PRTL_CRITICAL_SECTION_DEBUG;
typedef struct { // 有的是写好开头几项的静态的，没叫过 InitializeCriticalSection：真的那把锁（最后一项）头一次进去时才建
    PRTL_CRITICAL_SECTION_DEBUG DebugInfo;
    LONG LockCount, RecursionCount;
    HANDLE OwningThread, LockSemaphore;
    ULONG_PTR SpinCount;
    void *made;
} CRITICAL_SECTION;
typedef struct { unsigned lock; } SRWLOCK;
#define SRWLOCK_INIT {}
typedef struct { LONG state; } INIT_ONCE;
#define INIT_ONCE_STATIC_INIT {}

// ---- 做事的（win.mm） ----
#define LMEM_ZEROINIT 0x40
#define HEAP_ZERO_MEMORY 8
#define MEM_COMMIT 0x1000
#define MEM_RESERVE 0x2000
#define MEM_RELEASE 0x8000
#define PAGE_READWRITE 4
#define PAGE_EXECUTE_READWRITE 0x40
HANDLE GetProcessHeap();
void *HeapAlloc(HANDLE, DWORD flags, SIZE_T bytes);
void *HeapReAlloc(HANDLE, DWORD flags, void *old, SIZE_T bytes);
BOOL HeapFree(HANDLE, DWORD, void *);
void *VirtualAlloc(void *, SIZE_T bytes, DWORD, DWORD);
BOOL VirtualFree(void *, SIZE_T, DWORD);
BOOL VirtualProtect(void *, SIZE_T, DWORD, DWORD *);
BOOL FlushInstructionCache(HANDLE, LPCVOID, SIZE_T);
void InitializeCriticalSection(CRITICAL_SECTION *);
void EnterCriticalSection(CRITICAL_SECTION *);
void LeaveCriticalSection(CRITICAL_SECTION *);
void DeleteCriticalSection(CRITICAL_SECTION *);
void AcquireSRWLockExclusive(SRWLOCK *);
void ReleaseSRWLockExclusive(SRWLOCK *);
BOOL InitOnceBeginInitialize(INIT_ONCE *, DWORD, BOOL *pending, void **);
BOOL InitOnceComplete(INIT_ONCE *, DWORD, void *);
BOOL ProcessIdToSessionId(DWORD, DWORD *);
inline LONG InterlockedIncrement(LONG volatile *v) { return __atomic_add_fetch(v, 1, __ATOMIC_SEQ_CST); }
inline LONG InterlockedDecrement(LONG volatile *v) { return __atomic_sub_fetch(v, 1, __ATOMIC_SEQ_CST); }
inline LONG InterlockedExchange(LONG volatile *v, LONG to) { return __atomic_exchange_n(v, to, __ATOMIC_SEQ_CST); }
inline LONG InterlockedExchangeAdd(LONG volatile *v, LONG more) { return __atomic_fetch_add(v, more, __ATOMIC_SEQ_CST); }
inline LONG64 InterlockedExchange64(LONG64 volatile *v, LONG64 to) { return __atomic_exchange_n(v, to, __ATOMIC_SEQ_CST); }
inline LONG64 InterlockedIncrement64(LONG64 volatile *v) { return __atomic_add_fetch(v, 1, __ATOMIC_SEQ_CST); }
inline LONG InterlockedCompareExchange(LONG volatile *v, LONG to, LONG was) { return __atomic_compare_exchange_n(v, &was, to, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST), was; }
inline LONG64 InterlockedCompareExchange64(LONG64 volatile *v, LONG64 to, LONG64 was) { return __atomic_compare_exchange_n(v, &was, to, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST), was; }
inline void *InterlockedCompareExchangePointer(void *volatile *v, void *to, void *was) { return __atomic_compare_exchange_n(v, &was, to, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST), was; }

#define SYNCHRONIZE 0x100000
#define WAIT_OBJECT_0 0
#define WAIT_TIMEOUT 0x102
#define WAIT_FAILED 0xffffffffu
#define DUPLICATE_SAME_ACCESS 2
#define EVENT_ALL_ACCESS 0x1f0003
typedef DWORD (*LPTHREAD_START_ROUTINE)(void *);
HANDLE CreateEventW(SECURITY_ATTRIBUTES *, BOOL manual, BOOL set, LPCWSTR name);
HANDLE OpenEventW(DWORD, BOOL, LPCWSTR name);
HANDLE CreateSemaphoreW(SECURITY_ATTRIBUTES *, LONG, LONG, LPCWSTR);
BOOL ReleaseSemaphore(HANDLE, LONG, LONG *);
BOOL SetEvent(HANDLE);
BOOL ResetEvent(HANDLE);
BOOL CloseHandle(HANDLE);
BOOL DuplicateHandle(HANDLE, HANDLE from, HANDLE, HANDLE *to, DWORD, BOOL, DWORD);
DWORD WaitForSingleObject(HANDLE, DWORD ms);
DWORD WaitForMultipleObjects(DWORD count, const HANDLE *, BOOL all, DWORD ms);
HANDLE CreateThread(SECURITY_ATTRIBUTES *, SIZE_T, LPTHREAD_START_ROUTINE, void *, DWORD, DWORD *);
void Sleep(DWORD ms);
DWORD GetTickCount();
ULONGLONG GetTickCount64();
BOOL QueryPerformanceCounter(LARGE_INTEGER *);
BOOL QueryPerformanceFrequency(LARGE_INTEGER *);
HANDLE GetCurrentProcess();
DWORD GetCurrentProcessId();
DWORD GetCurrentThreadId();
void ExitProcess(UINT);
BOOL TerminateProcess(HANDLE, UINT);

#define STD_OUTPUT_HANDLE ((DWORD)-11)
#define STD_ERROR_HANDLE ((DWORD)-12)
#define INVALID_HANDLE_VALUE ((HANDLE)(LONG_PTR)-1)
#define FILE_APPEND_DATA 4
#define GENERIC_WRITE 0x40000000
#define GENERIC_ALL 0x10000000
#define STACK_SIZE_PARAM_IS_A_RESERVATION 0x10000
#define ERROR_INVALID_HANDLE 6
#define HRESULT_FROM_WIN32(x) ((HRESULT)((x) & 0xffff | 0x80070000))
#define FILE_SHARE_READ 1
#define FILE_SHARE_WRITE 2
#define CREATE_NEW 1
#define OPEN_ALWAYS 4
#define FILE_ATTRIBUTE_NORMAL 0x80
HANDLE GetStdHandle(DWORD);
HANDLE CreateFileA(LPCSTR, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
BOOL WriteFile(HANDLE, LPCVOID, DWORD, DWORD *, void *);
DWORD GetEnvironmentVariableA(LPCSTR, LPSTR, DWORD);
BOOL SetEnvironmentVariableW(LPCWSTR, LPCWSTR);
int lstrlenW(LPCWSTR);
LPSTR lstrcpynA(LPSTR to, LPCSTR from, int room);
int lstrcmpiA(LPCSTR, LPCSTR);

#define DLL_PROCESS_ATTACH 1
HMODULE GetModuleHandleW(LPCWSTR);
HMODULE LoadLibraryW(LPCWSTR);
FARPROC GetProcAddress(HMODULE, LPCSTR);
BOOL DisableThreadLibraryCalls(HMODULE);
// 只够 dxgi.cpp 看「主程序的导入表里有没有 d3d12.dll」：假的主程序一张表也没有
typedef struct { LONG e_lfanew; } IMAGE_DOS_HEADER;
typedef struct { DWORD VirtualAddress, Size; } IMAGE_DATA_DIRECTORY;
typedef struct { struct { DWORD SizeOfImage; IMAGE_DATA_DIRECTORY DataDirectory[16]; } OptionalHeader; } IMAGE_NT_HEADERS;
typedef struct { DWORD OriginalFirstThunk, TimeDateStamp, ForwarderChain, Name, FirstThunk; } IMAGE_IMPORT_DESCRIPTOR;
typedef struct { union { DWORD AllAttributes; struct { DWORD RvaBased : 1; }; } Attributes; DWORD DllNameRVA, rest[6]; } IMAGE_DELAYLOAD_DESCRIPTOR;
#define IMAGE_DIRECTORY_ENTRY_IMPORT 1
#define IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT 13

// ---- 假的窗口和屏幕 ----
#define WS_OVERLAPPEDWINDOW 0x00cf0000
#define WS_POPUP 0x80000000
#define WS_VISIBLE 0x10000000
#define WS_CAPTION 0x00c00000
#define WS_THICKFRAME 0x00040000
#define GWL_STYLE (-16)
#define GWL_EXSTYLE (-20)
#define SW_SHOWNOACTIVATE 4
#define SW_SHOW 5
#define SWP_NOSIZE 1
#define SWP_NOMOVE 2
#define SWP_NOZORDER 4
#define SWP_NOACTIVATE 0x10
#define SWP_FRAMECHANGED 0x20
#define SWP_ASYNCWINDOWPOS 0x4000
#define SM_CXSCREEN 0
#define SM_CYSCREEN 1
#define PM_REMOVE 1
#define MONITOR_DEFAULTTONEAREST 2
#define MONITORINFOF_PRIMARY 1
#define ENUM_CURRENT_SETTINGS ((DWORD)-1)
typedef BOOL (*MONITORENUMPROC)(HMONITOR, HDC, LPRECT, LPARAM);
ATOM RegisterClassW(const WNDCLASSW *);
HWND CreateWindowExW(DWORD, LPCWSTR, LPCWSTR, DWORD style, int x, int y, int width, int height, HWND, HMENU, HINSTANCE, void *);
BOOL DestroyWindow(HWND);
BOOL IsWindow(HWND);
BOOL ShowWindow(HWND, int);
LRESULT DefWindowProcW(HWND, UINT, WPARAM, LPARAM);
BOOL PeekMessageW(MSG *, HWND, UINT, UINT, UINT);
LRESULT DispatchMessageW(const MSG *);
BOOL GetClientRect(HWND, RECT *);
BOOL GetWindowRect(HWND, RECT *);
BOOL AdjustWindowRect(RECT *, DWORD, BOOL);
BOOL AdjustWindowRectEx(RECT *, DWORD, BOOL, DWORD);
BOOL SetWindowPos(HWND, HWND, int, int, int, int, UINT);
LONG GetWindowLongW(HWND, int);
LONG SetWindowLongW(HWND, int, LONG);
HMENU GetMenu(HWND);
DWORD GetWindowThreadProcessId(HWND, DWORD *);
BOOL EqualRect(const RECT *, const RECT *);
int GetSystemMetrics(int);
HMONITOR MonitorFromWindow(HWND, DWORD);
BOOL EnumDisplayMonitors(HDC, const RECT *, MONITORENUMPROC, LPARAM);
BOOL GetMonitorInfoW(HMONITOR, MONITORINFO *);
BOOL EnumDisplaySettingsW(LPCWSTR, DWORD, DEVMODEW *);

// ---- 打字 ----
// Windows 上 long 是 32 位，%lx、%lu 读的是 32 位的数；Mac 上是 64 位。打以前把单个的 l 去掉（ll 留着）
int win_vsnprintf(char *to, size_t room, const char *format, va_list args);
int win_snprintf(char *to, size_t room, const char *format, ...);
int win_vprintf(const char *format, va_list args);
int win_printf(const char *format, ...);
int wsprintfA(LPSTR to, LPCSTR format, ...);  // 最多写 1024 字节
int wvsprintfA(LPSTR to, LPCSTR format, va_list args);
int _snwprintf(WCHAR *to, size_t room, const WCHAR *format, ...);
#ifndef WIN_PLAIN_PRINTF
#define snprintf win_snprintf
#define vsnprintf win_vsnprintf
#define printf win_printf
#define vprintf win_vprintf
#endif
