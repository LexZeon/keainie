// SPDX-License-Identifier: MIT
/* 上一次的错误号，不经 GetLastError、直接从线程块里读写的程序看得对吗。三种读写混着用：
   gs：gs:[0x68]（32 位是 fs:[0x34]），Unity 的 Mono 编出来的代码这么读（公开源码 mono/mini/mini-amd64.c 的 emit_get_last_error）；
   api：SetLastError、GetLastError；
   teb：拿着 gs:[0x30] 的指针写，Go 的运行时叫系统接口前后这么清、这么读（公开源码 runtime/sys_windows_amd64.s 的 asmstdcall）。
   另问一格：文档「NT_TIB」的 ArbitraryUserPointer，留给程序用的，Go 拿它放自己的线程（runtime/sys_windows_amd64.s 的 wintls）。
   只问公开文档里的接口；线程块的位置照上面两份源码。库：-luser32 -lgdi32 -lws2_32
   mix/teb_gs_at_once 在底座上对不上：经指针写的，要过一次系统调用 gs 里才跟上（ADR 0405）。 */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <errno.h>
#ifdef _WIN64
static inline DWORD gs(void) { DWORD v; __asm__ volatile("movl %%gs:0x68,%0" : "=r"(v)); return v; }
static inline void put(DWORD v) { __asm__ volatile("movl %0,%%gs:0x68" : : "r"(v)); }
static volatile DWORD *teb(void) { char *t; __asm__ volatile("movq %%gs:0x30,%0" : "=r"(t)); return (volatile DWORD *)(t + 0x68); }
static inline ULONG_PTR user(void) { ULONG_PTR v; __asm__ volatile("movq %%gs:0x28,%0" : "=r"(v)); return v; }
static inline void put_user(ULONG_PTR v) { __asm__ volatile("movq %0,%%gs:0x28" : : "r"(v)); }
#else
static inline ULONG_PTR user(void) { ULONG_PTR v; __asm__ volatile("movl %%fs:0x14,%0" : "=r"(v)); return v; }
static inline void put_user(ULONG_PTR v) { __asm__ volatile("movl %0,%%fs:0x14" : : "r"(v)); }
static inline DWORD gs(void) { DWORD v; __asm__ volatile("movl %%fs:0x34,%0" : "=r"(v)); return v; }
static inline void put(DWORD v) { __asm__ volatile("movl %0,%%fs:0x34" : : "r"(v)); }
static volatile DWORD *teb(void) { char *t; __asm__ volatile("movl %%fs:0x18,%0" : "=r"(t)); return (volatile DWORD *)(t + 0x34); }
#endif

/* 叫一个接口，马上直接读，再问 GetLastError、再经指针读 */
#define ASK(name, call) do { SetLastError(77); int r_ = !!(call); DWORD g_ = gs(), a_ = GetLastError(), t_ = *teb(); \
    printf("call/%s\t%s\tgs=%lu api=%lu teb=%lu\n", name, r_ ? "yes" : "no", g_, a_, t_); } while (0)

static DWORD seen[8];
static volatile LONG stop, wrong, rounds;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != 0xe0001234) return EXCEPTION_CONTINUE_SEARCH;
    seen[0] = gs();
    if (e->ExceptionRecord->ExceptionInformation[0]) put(e->ExceptionRecord->ExceptionInformation[1]);
    else SetLastError(e->ExceptionRecord->ExceptionInformation[1]);
    return EXCEPTION_CONTINUE_EXECUTION;
}
/* 真的出错（不是 RaiseException）：信号那条路 */
static volatile int *bad;
static LONG CALLBACK fault(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
    seen[0] = gs();
    seen[1] = GetLastError();
    DWORD old;
    VirtualProtect((void *)bad, 4096, PAGE_READWRITE, &old);
    put(seen[2]);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void CALLBACK apc(ULONG_PTR v) { seen[0] = gs(); put((DWORD)v); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m != WM_APP) return DefWindowProcA(w, m, a, b);
    seen[0] = gs();
    if (b) put((DWORD)a); else SetLastError((DWORD)a);
    return 1;
}
static ULONG_PTR user_there;
static DWORD WINAPI fresh(void *p) { user_there = user(); put_user(99); seen[0] = gs(); seen[1] = GetLastError(); put(91); Sleep(1); seen[2] = GetLastError(); return 0; (void)p; }
static void *main_fiber;
static void CALLBACK fiber(void *p) { seen[0] = gs(); put(64); SwitchToFiber(main_fiber); (void)p; }

/* 一条线程自己记着该是几，三种写法轮着来，中间隔着系统调用；别的线程同时挂起它、换它的寄存器。0 也要试：Mac 那边的原值多半是 0 */
static DWORD WINAPI own(void *p)
{
    DWORD salt = (DWORD)(ULONG_PTR)p, n = 0;
    HANDLE e = CreateEventA(0, TRUE, TRUE, 0);
    while (!stop) {
        DWORD v = n % 3 ? salt + n % 1000 : 0;
        switch (n % 4) {
        case 0: put(v); break;
        case 1: SetLastError(v); break;
        case 2: SetLastError(v + 5000); put(v); break;
        case 3: SetLastError(v + 5000); *teb() = v; break;
        }
        if (n % 5 != 4) { SetEvent(e); ResetEvent(e); }
        if (GetLastError() != v) InterlockedIncrement(&wrong);
        if (n % 5 != 4 && gs() != v) InterlockedIncrement(&wrong);
        n++;
    }
    InterlockedExchangeAdd(&rounds, n > 1000);
    CloseHandle(e);
    return 0;
}

int main(void)
{
    WSADATA wsa;
    DWORD size, old;
    WCHAR name[64];
    setvbuf(stdout, 0, _IONBF, 0);
    WSAStartup(0x202, &wsa);
    HMODULE k = GetModuleHandleA("kernel32"), n = GetModuleHandleA("ntdll");
    WIN32_FILE_ATTRIBUTE_DATA q;
    WIN32_FIND_DATAA fd;
    char path[MAX_PATH];

    ASK("attributes_none", GetFileAttributesExA("C:\\nothing-here.txt", 0, &q));
    ASK("attributes_no_folder", GetFileAttributesExA("C:\\nodir\\x.txt", 0, &q));
    ASK("attributes_there", GetFileAttributesExA("C:\\windows", 0, &q));
    ASK("open_none", CreateFileA("C:\\nothing-here.txt", GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0) != INVALID_HANDLE_VALUE);
    ASK("delete_none", DeleteFileA("C:\\nothing-here.txt"));
    ASK("find_none", FindFirstFileA("C:\\nothing-*.zzz", &fd) != INVALID_HANDLE_VALUE);
    ASK("folder_there", CreateDirectoryA("C:\\windows", 0));
    ASK("close_bad", CloseHandle((HANDLE)0xdead0));
    ASK("wait_bad", WaitForSingleObject((HANDLE)0xdead0, 0) != WAIT_FAILED);
    HANDLE m1 = CreateMutexA(0, FALSE, "Local\\kk-gserror");
    ASK("mutex_twice", CreateMutexA(0, FALSE, "Local\\kk-gserror"));
    ASK("load_none", LoadLibraryA("kk-nothing.dll"));
    ASK("module_none", GetModuleHandleA("kk-nothing.dll"));
    ASK("entry_none", GetProcAddress(k, "KkNothing"));
    ASK("free_bad", VirtualFree((void *)0x123000, 0, MEM_RELEASE));
    ASK("tls_get", TlsGetValue(TlsAlloc()) == 0);
    ASK("tls_bad", TlsGetValue(5000));
    ASK("resource_none", FindResourceA(0, "KKNOTHING", "KKNOTHING"));
    ASK("environment_none", GetEnvironmentVariableA("KK_NOTHING", path, sizeof path));
    size = 1;
    ASK("computer_short", GetComputerNameW(name, &size));
    ASK("wide_short", MultiByteToWideChar(CP_ACP, 0, "abcdef", -1, name, 2));
    ASK("window_bad", GetWindowTextA((HWND)0xdead0, path, sizeof path));
    ASK("destroy_bad", DestroyWindow((HWND)0xdead0));
    ASK("class_none", CreateWindowA("KkNothing", "", 0, 0, 0, 1, 1, 0, 0, 0, 0));
    ASK("socket_bad", closesocket((SOCKET)0xdead0) == 0);
    ASK("wsa_set", (WSASetLastError(10035), 1));
    ASK("nt_set", (((void (WINAPI *)(DWORD))GetProcAddress(n, "RtlSetLastWin32Error"))(1414), 1));
    ASK("nt_status", (((void (WINAPI *)(LONG))GetProcAddress(n, "RtlSetLastWin32ErrorAndNtStatusFromNtStatus"))((LONG)0xC0000034), 1));
    ASK("restore", (((void (WINAPI *)(DWORD))GetProcAddress(k, "RestoreLastError"))(1515), 1));
    ASK("errno_keeps", (errno, 1));
    CloseHandle(m1);

    /* 三种写法混着来，看最后一次写的算不算 */
    ULONG (WINAPI *nt)(void) = (void *)GetProcAddress(n, "RtlGetLastWin32Error");
    HANDLE ready = CreateEventA(0, TRUE, TRUE, 0);
    SetLastError(1); put(2); printf("mix/api_gs\tapi=%lu nt=%lu\n", GetLastError(), nt());
    SetLastError(1); *teb() = 3; printf("mix/api_teb\tapi=%lu nt=%lu\n", GetLastError(), nt());
    SetLastError(0); SetLastError(7); *teb() = 0; printf("mix/zero_7_teb0\tapi=%lu\n", GetLastError());
    SetLastError(0); WaitForSingleObject(ready, 0); SetLastError(7); *teb() = 0; WaitForSingleObject(ready, 0); printf("mix/go\tteb=%lu gs=%lu api=%lu\n", *teb(), gs(), GetLastError());
    SetLastError(5); WaitForSingleObject(ready, 0); put(0); WaitForSingleObject(ready, 0); printf("mix/gs_zero\tteb=%lu gs=%lu api=%lu\n", *teb(), gs(), GetLastError());
    SetLastError(5); WaitForSingleObject(ready, 0); SetLastError(7); put(4); WaitForSingleObject(ready, 0); printf("mix/api_gs_wait\tteb=%lu gs=%lu api=%lu\n", *teb(), gs(), GetLastError());
    put(8); SetLastError(9); printf("mix/gs_api\tgs=%lu teb=%lu\n", gs(), *teb());
    put(8); *teb() = 9; SetLastError(10); printf("mix/all\tgs=%lu teb=%lu\n", gs(), *teb());
    put(12); GetFileAttributesA("C:\\nothing-here.txt"); printf("mix/gs_then_fail\tgs=%lu teb=%lu\n", gs(), *teb());
    put(13); (void)errno; printf("mix/gs_errno\tgs=%lu api=%lu\n", gs(), GetLastError());
    SetLastError(1); *teb() = 14; printf("mix/teb_gs_at_once\tgs=%lu\n", gs());

    /* 异常：处理函数里看得见出事以前的，改了的带得回来 */
    void *v = AddVectoredExceptionHandler(1, handler);
    for (int direct = 0; direct < 2; direct++) {
        ULONG_PTR info[2] = { direct, 22 + direct };
        SetLastError(21); put(20);
        RaiseException(0xe0001234, 0, 2, info);
        printf("raise/%s\tinside=%lu after=%lu\n", direct ? "gs" : "api", seen[0], gs());
    }
    RemoveVectoredExceptionHandler(v);
    v = AddVectoredExceptionHandler(1, fault);
    for (int zero = 0; zero < 2; zero++) {
        bad = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_NOACCESS);
        seen[2] = zero ? 0 : 24;
        SetLastError(25); put(zero ? 0 : 23);
        *bad = 1;
        old = gs();
        printf("fault/%s\tinside=%lu,%lu after=%lu api=%lu\n", zero ? "zero" : "plain", seen[0], seen[1], old, GetLastError());
    }
    RemoveVectoredExceptionHandler(v);

    SetLastError(30);
    QueueUserAPC(apc, GetCurrentThread(), 32);
    put(31);
    SleepEx(0, TRUE);
    old = gs();
    printf("apc\tinside=%lu after=%lu api=%lu\n", seen[0], old, GetLastError());

    WNDCLASSA c = { .lpfnWndProc = proc, .lpszClassName = "KkGsError", .hInstance = GetModuleHandleA(0) };
    RegisterClassA(&c);
    HWND w = CreateWindowA("KkGsError", "", WS_POPUP, 0, 0, 10, 10, 0, 0, c.hInstance, 0);
    for (int direct = 0; direct < 2; direct++) {
        put(41);
        SendMessageA(w, WM_APP, 42 + direct, direct);
        old = gs();
        printf("window/%s\tinside=%lu after=%lu api=%lu\n", direct ? "gs" : "api", seen[0], old, GetLastError());
        /* 从系统里面叫出来的那一种：贴出去、取回来再发 */
        MSG msg;
        PostMessageA(w, WM_APP, 44 + direct, direct);
        if (PeekMessageA(&msg, w, WM_APP, WM_APP, PM_REMOVE)) { put(43); DispatchMessageA(&msg); }
        old = gs();
        printf("window/posted_%s\tinside=%lu after=%lu api=%lu\n", direct ? "gs" : "api", seen[0], old, GetLastError());
    }
    DestroyWindow(w);

    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    printf("user/start\tgs=%lu teb=%lu\n", (DWORD)user(), (DWORD)(ULONG_PTR)tib->ArbitraryUserPointer);
    put_user(71); WaitForSingleObject(ready, 0);
    printf("user/gs\tgs=%lu teb=%lu\n", (DWORD)user(), (DWORD)(ULONG_PTR)tib->ArbitraryUserPointer);
    tib->ArbitraryUserPointer = (void *)72; WaitForSingleObject(ready, 0);
    printf("user/teb\tgs=%lu teb=%lu\n", (DWORD)user(), (DWORD)(ULONG_PTR)tib->ArbitraryUserPointer);

    put(51);
    HANDLE t = CreateThread(0, 0, fresh, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    printf("thread\tstarts=%lu,%lu its_own=%lu ours=%lu\n", seen[0], seen[1], seen[2], gs());
    printf("user/thread\tstarts=%lu ours=%lu\n", (DWORD)user_there, (DWORD)user());
    put_user(0);
    CloseHandle(t);

    main_fiber = ConvertThreadToFiber(0);
    void *f = CreateFiber(0, fiber, 0);
    put(63);
    SwitchToFiber(f);
    printf("fiber\tinside=%lu back=%lu\n", seen[0], gs());
    DeleteFiber(f);
    ConvertFiberToThread();

    /* 三条线程各写各的，这边不停地挂起、取、换它们的寄存器 */
    HANDLE all[3];
    for (int i = 0; i < 3; i++) all[i] = CreateThread(0, 0, own, (void *)(ULONG_PTR)(10000 * (i + 1)), 0, 0);
    DWORD until = GetTickCount() + 1500;
    LONG held = 0;
    for (int i = 0; (LONG)(GetTickCount() - until) < 0; i++) {
        CONTEXT x = { .ContextFlags = CONTEXT_FULL };
        if (SuspendThread(all[i % 3]) == (DWORD)-1) break;
        if (GetThreadContext(all[i % 3], &x) && i % 2) SetThreadContext(all[i % 3], &x);
        ResumeThread(all[i % 3]);
        held++;
        if (i % 16 == 0) Sleep(0);
    }
    stop = 1;
    WaitForMultipleObjects(3, all, TRUE, INFINITE);
    printf("crowd\twrong=%ld busy=%ld held=%s\n", wrong, rounds, held > 100 ? "yes" : "no");
    return 0;
}
