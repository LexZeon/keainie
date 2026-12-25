/* SPDX-License-Identifier: MIT
 * 一条线程停在 DLL_THREAD_DETACH（或 DLL_THREAD_ATTACH）的通知里时，别的线程还能做什么（文档「DllMain entry point」：通知是一个一个来的，
 * 「Dynamic-Link Library Best Practices」：里面别等别的线程）。火狐的一条线程退出时在通知里等一把锁，拿着那把锁的线程正在
 * _beginthreadex 里问 GetModuleHandleExW。
 * 通知用 exe 自己的 TLS 回调收。每行一个答案：LL/<停在哪>/<做什么>\t<马上答的写答案，一秒没答的写 waits>。
 * LL/race：一条线程不停地装、卸一个 dll，另一条同时数模块（文档「EnumProcessModules」：这时可以失败、可以数不全；火狐的后台线程
 * 每装一个 dll 就数一遍）。只要数成了，头一个就是 exe，kernel32 也在。库：- */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <process.h>
#include <psapi.h>
#include <stdio.h>

static HANDLE inside, release; static volatile DWORD stop_at; static __thread int stops;
static void NTAPI told(PVOID module, DWORD reason, PVOID context)
{
    (void)module; (void)context;
    if (reason == stop_at && (reason == DLL_THREAD_ATTACH || stops)) { stop_at = 99; SetEvent(inside); WaitForSingleObject(release, INFINITE); }
}
PIMAGE_TLS_CALLBACK callback __attribute__((section(".CRT$XLD"), used)) = told;

static DWORD WINAPI leaves(void *a) { stops = a != NULL; return 0; }
static unsigned WINAPI nothing(void *a) { (void)a; return 0; }
static HMODULE kernel; static LONG (NTAPI *Lock)(ULONG, ULONG *, ULONG_PTR *), (NTAPI *Unlock)(ULONG, ULONG_PTR);
static HMODULE from(DWORD flags) { HMODULE m = 0; if (!GetModuleHandleExW(flags | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)&GetTickCount, &m)) return (HMODULE)1; return m; }

static int own_handle(void) { return GetModuleHandleW(NULL) != NULL; }
static int name_handle(void) { return GetModuleHandleW(L"kernel32.dll") == kernel; }
static int name_missing(void) { SetLastError(0); return GetModuleHandleW(L"not-there.dll") ? -1 : (int)GetLastError(); }
static int name_counted(void) { HMODULE m = 0; return GetModuleHandleExW(0, L"kernel32.dll", &m) && m == kernel; }
static int from_counted(void) { return from(0) != (HMODULE)1; }
static int from_unchanged(void) { return from(GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT) != (HMODULE)1; }
static int from_pinned(void) { return from(GET_MODULE_HANDLE_EX_FLAG_PIN) != (HMODULE)1; }
static int file_name(void) { WCHAR b[MAX_PATH]; return GetModuleFileNameW(kernel, b, MAX_PATH) > 10; }
static int proc_address(void) { return GetProcAddress(kernel, "GetTickCount64") != NULL; }
static int proc_forwarded(void) { return GetProcAddress(kernel, "HeapAlloc") != NULL; }
static int proc_missing(void) { SetLastError(0); return GetProcAddress(kernel, "NotThere") ? -1 : (int)GetLastError(); }
static int load_loaded(void) { return LoadLibraryW(L"kernel32.dll") == kernel; }
static int load_new(void) { return LoadLibraryW(L"version.dll") != NULL; }
static int load_missing(void) { SetLastError(0); return LoadLibraryW(L"not-there.dll") ? -1 : (int)GetLastError(); }
static int load_data(void) { return LoadLibraryExW(L"winhttp.dll", NULL, LOAD_LIBRARY_AS_DATAFILE) != NULL; }
static int free_counted(void) { return FreeLibrary(kernel); }
static int no_calls(void) { return DisableThreadLibraryCalls(GetModuleHandleW(L"kernelbase.dll")); }
static int resource(void) { return FindResourceW(kernel, MAKEINTRESOURCEW(1), (LPCWSTR)RT_VERSION) != NULL; }
static int message(void) { WCHAR b[300]; return FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, 5, 0x409, b, 300, NULL) > 0; }
static int function_table(void) { DWORD64 base = 0; return RtlLookupFunctionEntry((DWORD64)&told, &base, NULL) != NULL && base == (DWORD64)GetModuleHandleW(NULL); }
static int pc_header(void) { PVOID base = 0; return RtlPcToFileHeader((PVOID)&GetTickCount, &base) != NULL; }
static LONG CALLBACK over(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode != 0xE0001234) return EXCEPTION_CONTINUE_SEARCH; return EXCEPTION_CONTINUE_EXECUTION; }
static int raise_handled(void) { PVOID h = AddVectoredExceptionHandler(1, over); RaiseException(0xE0001234, 0, 0, NULL); return RemoveVectoredExceptionHandler(h) != 0; }
static int make_thread(void) { HANDLE t = CreateThread(NULL, 0, leaves, NULL, 0, NULL); return t != NULL; }
static int make_thread_ended(void) { HANDLE t = CreateThread(NULL, 0, leaves, NULL, 0, NULL); return WaitForSingleObject(t, INFINITE); }
static int make_thread_crt(void) { return _beginthreadex(NULL, 0, nothing, NULL, 0, NULL) != 0; }
static int lock_tried(void) { ULONG state = 9; ULONG_PTR cookie = 0; LONG r = Lock(2, &state, &cookie); if (r >= 0 && state == 1) Unlock(0, cookie); return r < 0 ? -1 : (int)state; }
static int lock_taken(void) { ULONG_PTR cookie = 0; LONG r = Lock(0, NULL, &cookie); if (r >= 0) Unlock(0, cookie); return r; }
static int enum_modules(void) { HMODULE m[1024]; DWORD size = 0; return K32EnumProcessModules(GetCurrentProcess(), m, sizeof m, &size) && m[0] == GetModuleHandleW(NULL); }
static int heap_made(void) { HANDLE h = HeapCreate(0, 0, 0); return HeapDestroy(h); }

#define F(n) {#n, n}
static struct { const char *name; int (*call)(void); HANDLE go, done, thread; int answer; } all[] = {
    F(own_handle), F(name_handle), F(name_missing), F(name_counted), F(from_counted), F(from_unchanged), F(from_pinned), F(file_name), F(proc_address),
    F(proc_forwarded), F(proc_missing), F(load_loaded), F(load_new), F(load_missing), F(load_data), F(free_counted), F(no_calls), F(resource), F(message),
    F(function_table), F(pc_header), F(raise_handled), F(make_thread), F(make_thread_ended), F(make_thread_crt), F(lock_tried), F(lock_taken), F(heap_made), F(enum_modules)};
enum { COUNT = sizeof all / sizeof *all };
static DWORD WINAPI does(void *a) { int i = (int)(INT_PTR)a; WaitForSingleObject(all[i].go, INFINITE); all[i].answer = all[i].call(); SetEvent(all[i].done); return 0; }

static void phase(const char *name, DWORD reason)
{
    int i; HANDLE stuck;
    for (i = 0; i < COUNT; i++) {
        all[i].go = CreateEventW(NULL, FALSE, FALSE, NULL); all[i].done = CreateEventW(NULL, TRUE, FALSE, NULL);
        all[i].thread = CreateThread(NULL, 0, does, (void *)(INT_PTR)i, 0, NULL);
    }
    Sleep(300); /* 每条都过了自己的 DLL_THREAD_ATTACH */
    ResetEvent(release); ResetEvent(inside); stop_at = reason;
    stuck = CreateThread(NULL, 0, leaves, (void *)1, 0, NULL);
    printf("LL/%s/stopped\t%ld\n", name, WaitForSingleObject(inside, 5000));
    for (i = 0; i < COUNT; i++) {
        SetEvent(all[i].go);
        if (WaitForSingleObject(all[i].done, 1000)) printf("LL/%s/%s\twaits\n", name, all[i].name); else printf("LL/%s/%s\t%d\n", name, all[i].name, all[i].answer);
        fflush(stdout);
    }
    SetEvent(release);
    printf("LL/%s/stuck_ends\t%ld\n", name, WaitForSingleObject(stuck, 5000));
    for (i = 0; i < COUNT; i++) if (WaitForSingleObject(all[i].done, 5000)) printf("LL/%s/%s_after\tstill waits\n", name, all[i].name); else printf("LL/%s/%s_after\t%d\n", name, all[i].name, all[i].answer);
    fflush(stdout);
}
static volatile LONG racing = 1;
static DWORD WINAPI comes_and_goes(void *a)
{
    (void)a;
    while (racing) { HMODULE m = LoadLibraryW(L"cabinet.dll"); if (!m || !FreeLibrary(m)) return 1; }
    return GetModuleHandleW(L"cabinet.dll") != NULL;
}
static void race(void)
{
    static HMODULE m[1024]; HANDLE other = CreateThread(NULL, 0, comes_and_goes, NULL, 0, NULL);
    DWORD start = GetTickCount(), size, i, code = 9, counted = 0, first = 0, known = 0;
    while (GetTickCount() - start < 1500) {
        size = 0;
        if (!K32EnumProcessModules(GetCurrentProcess(), m, sizeof m, &size)) continue;
        counted++; first += m[0] == GetModuleHandleW(NULL);
        for (i = 0; i < size / sizeof *m && m[i] != kernel; i++) ;
        known += i < size / sizeof *m;
    }
    racing = 0; WaitForSingleObject(other, 5000); GetExitCodeThread(other, &code);
    printf("LL/race/counted\t%d\nLL/race/exe_first\t%d\nLL/race/kernel32_there\t%d\nLL/race/unloaded\t%ld\n", counted > 0, first == counted, known == counted, code);
}
int main(void)
{
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    kernel = GetModuleHandleW(L"kernel32.dll"); LoadLibraryW(L"kernel32.dll");
    Lock = (void *)GetProcAddress(ntdll, "LdrLockLoaderLock"); Unlock = (void *)GetProcAddress(ntdll, "LdrUnlockLoaderLock");
    inside = CreateEventW(NULL, TRUE, FALSE, NULL); release = CreateEventW(NULL, TRUE, FALSE, NULL);
    phase("detach", DLL_THREAD_DETACH); phase("attach", DLL_THREAD_ATTACH); race();
    fflush(stdout); _exit(0);
}
