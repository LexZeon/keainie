// SPDX-License-Identifier: MIT
// windows.h 里那几十样怎么做（只给探针在 Mac 上直接跑用，不进成品）。意思照公开文档（learn.microsoft.com 上各函数的页面），只做到探针用得着的份上。
#define WIN_PLAIN_PRINTF
#include "windows.h"
#include <dlfcn.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <fcntl.h>
#include <map>
#include <mutex>
#include <set>
#include <string>
#define BOOL OBJC_BOOL_win // Mac 自己的头文件也有这几个名字
#undef interface
#import <QuartzCore/QuartzCore.h>
#undef BOOL
typedef int WIN_BOOL;

// ---- 打字：自己认每一个 %，数按 Windows 的宽度取（long 是 32 位），再一个个交给系统的 snprintf ----
static std::string narrow(const WCHAR *text)
{
    std::string out;
    for (; text && *text; text++) { // 够探针用：基本平面里的字
        unsigned c = *text;
        if (c < 0x80) out += (char)c;
        else if (c < 0x800) out += (char)(0xc0 | c >> 6), out += (char)(0x80 | (c & 63));
        else out += (char)(0xe0 | c >> 12), out += (char)(0x80 | (c >> 6 & 63)), out += (char)(0x80 | (c & 63));
    }
    return out;
}
static std::string said(const char *format, va_list args)
{
    std::string out;
    char one[512];
    for (const char *at = format; *at;) {
        if (*at != '%') {
            out += *at++;
            continue;
        }
        std::string spec = "%";
        for (at++; *at && strchr("-+ #0123456789.*", *at); at++) {
            if (*at == '*') spec += std::to_string(va_arg(args, int));
            else spec += *at;
        }
        int longs = 0;
        bool size = false;
        for (; *at && strchr("lhzjt", *at); at++) longs += *at == 'l', size |= *at == 'z' || *at == 'j' || *at == 't';
        if (!strncmp(at, "I64", 3)) at += 3, longs = 2;
        const char what = *at ? *at++ : '%';
        if (what == '%') {
            out += '%';
        } else if (what == 's') {
            std::string text = longs ? narrow(va_arg(args, const WCHAR *)) : std::string();
            const char *plain = longs ? text.c_str() : va_arg(args, const char *);
            if (!plain) plain = "(null)";
            if (spec == "%") {
                out += plain;
            } else {
                snprintf(one, sizeof one, (spec + "s").c_str(), plain);
                out += one;
            }
        } else if (what == 'p') {
            snprintf(one, sizeof one, "%016llX", (unsigned long long)(uintptr_t)va_arg(args, void *));
            out += one;
        } else if (strchr("fFgGeEaA", what)) {
            snprintf(one, sizeof one, (spec + what).c_str(), va_arg(args, double));
            out += one;
        } else if (longs > 1 || size) {
            snprintf(one, sizeof one, (spec + "ll" + what).c_str(), va_arg(args, long long));
            out += one;
        } else { // d i u x X c
            snprintf(one, sizeof one, (spec + what).c_str(), va_arg(args, int));
            out += one;
        }
    }
    return out;
}
static int keep(char *to, size_t room, const std::string &text)
{
    if (room) {
        const size_t n = text.size() < room - 1 ? text.size() : room - 1;
        memcpy(to, text.data(), n);
        to[n] = 0;
    }
    return (int)text.size();
}
int win_vsnprintf(char *to, size_t room, const char *format, va_list args) { return keep(to, room, said(format, args)); }
int win_vprintf(const char *format, va_list args)
{
    const std::string text = said(format, args);
    return (int)fwrite(text.data(), 1, text.size(), stdout);
}
#define WITH_ARGS(call) va_list args; va_start(args, format); const int n = call; va_end(args); return n
int win_snprintf(char *to, size_t room, const char *format, ...) { WITH_ARGS(win_vsnprintf(to, room, format, args)); }
int win_printf(const char *format, ...) { WITH_ARGS(win_vprintf(format, args)); }
int wvsprintfA(LPSTR to, LPCSTR format, va_list args) // 文档：连结尾的 0 最多 1024 字节
{
    const int n = keep(to, 1024, said(format, args));
    return n < 1023 ? n : 1023;
}
int wsprintfA(LPSTR to, LPCSTR format, ...) { WITH_ARGS(wvsprintfA(to, format, args)); }
int _snwprintf(WCHAR *to, size_t room, const WCHAR *format, ...)
{
    va_list args;
    va_start(args, format);
    const std::string text = said(narrow(format).c_str(), args); // 只拿来写名字，全是英文
    va_end(args);
    size_t n = 0;
    for (; n < text.size() && n < room; n++) to[n] = (unsigned char)text[n];
    if (n < room) to[n] = 0;
    return text.size() <= room ? (int)text.size() : -1;
}
int lstrlenW(LPCWSTR text)
{
    int n = 0;
    while (text && text[n]) n++;
    return n;
}
LPSTR lstrcpynA(LPSTR to, LPCSTR from, int room) { return strlcpy(to, from ? from : "", (size_t)room), to; }
int lstrcmpiA(LPCSTR a, LPCSTR b) { return strcasecmp(a, b); }

// ---- 内存 ----
HANDLE GetProcessHeap() { return (HANDLE)1; }
void *HeapAlloc(HANDLE, DWORD flags, SIZE_T bytes) { return flags & HEAP_ZERO_MEMORY ? calloc(1, bytes ? bytes : 1) : malloc(bytes ? bytes : 1); }
void *HeapReAlloc(HANDLE, DWORD, void *old, SIZE_T bytes) { return realloc(old, bytes ? bytes : 1); }
WIN_BOOL HeapFree(HANDLE, DWORD, void *block) { return free(block), TRUE; }
static std::mutex maps_lock;
static std::map<void *, SIZE_T> maps;
void *VirtualAlloc(void *, SIZE_T bytes, DWORD, DWORD)
{
    void *at = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (at == MAP_FAILED) return NULL;
    std::lock_guard<std::mutex> hold(maps_lock);
    maps[at] = bytes;
    return at;
}
WIN_BOOL VirtualFree(void *at, SIZE_T, DWORD)
{
    std::lock_guard<std::mutex> hold(maps_lock);
    auto one = maps.find(at);
    if (one == maps.end()) return FALSE;
    munmap(at, one->second);
    maps.erase(one);
    return TRUE;
}
WIN_BOOL VirtualProtect(void *, SIZE_T, DWORD, DWORD *) { return FALSE; } // 改机器码的题（swap_hook）写的是英特尔的，这里不做
WIN_BOOL FlushInstructionCache(HANDLE, LPCVOID, SIZE_T) { return TRUE; }

// ---- 锁 ----
static pthread_mutex_t *lock_of(CRITICAL_SECTION *lock)
{
    void *made = __atomic_load_n(&lock->made, __ATOMIC_ACQUIRE);
    if (made) return (pthread_mutex_t *)made;
    pthread_mutex_t *fresh = new pthread_mutex_t;
    pthread_mutexattr_t again;
    pthread_mutexattr_init(&again);
    pthread_mutexattr_settype(&again, PTHREAD_MUTEX_RECURSIVE); // 同一条线程能进两回
    pthread_mutex_init(fresh, &again);
    pthread_mutexattr_destroy(&again);
    if (__atomic_compare_exchange_n(&lock->made, &made, (void *)fresh, false, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return fresh;
    pthread_mutex_destroy(fresh); // 别的线程先建好了
    delete fresh;
    return (pthread_mutex_t *)made;
}
void InitializeCriticalSection(CRITICAL_SECTION *lock) { memset(lock, 0, sizeof *lock), lock_of(lock); }
void EnterCriticalSection(CRITICAL_SECTION *lock) { pthread_mutex_lock(lock_of(lock)); }
void LeaveCriticalSection(CRITICAL_SECTION *lock) { pthread_mutex_unlock(lock_of(lock)); }
void DeleteCriticalSection(CRITICAL_SECTION *lock)
{
    pthread_mutex_destroy(lock_of(lock));
    delete lock_of(lock);
    lock->made = NULL;
}
#include <os/lock.h>
static_assert(sizeof(os_unfair_lock) == sizeof(SRWLOCK), "一把读写锁就是一把系统的锁（只用到独占）");
void AcquireSRWLockExclusive(SRWLOCK *lock) { os_unfair_lock_lock((os_unfair_lock *)lock); }
void ReleaseSRWLockExclusive(SRWLOCK *lock) { os_unfair_lock_unlock((os_unfair_lock *)lock); }
static pthread_mutex_t once_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t once_done = PTHREAD_COND_INITIALIZER;
WIN_BOOL InitOnceBeginInitialize(INIT_ONCE *once, DWORD, WIN_BOOL *pending, void **)
{
    pthread_mutex_lock(&once_lock);
    while (once->state == 1) pthread_cond_wait(&once_done, &once_lock);
    *pending = once->state == 0;
    if (*pending) once->state = 1;
    pthread_mutex_unlock(&once_lock);
    return TRUE;
}
WIN_BOOL ProcessIdToSessionId(DWORD, DWORD *session) { return *session = 1, TRUE; }
WIN_BOOL InitOnceComplete(INIT_ONCE *once, DWORD, void *)
{
    pthread_mutex_lock(&once_lock);
    once->state = 2;
    pthread_cond_broadcast(&once_done);
    pthread_mutex_unlock(&once_lock);
    return TRUE;
}

// ---- 句柄：事件、信号量、线程、文件都是一个数到 0 才放掉的对象；复制句柄就是多数一个 ----
struct Kept {
    int refs = 1;
    bool resets = false; // 等到一次就减一（自动的事件、信号量）
    int count = 0;       // 大于 0 是到了
    int most = 1;
    int file = -1;
    std::string name;
};
static pthread_mutex_t kept_lock = PTHREAD_MUTEX_INITIALIZER; // 一把锁管全部：一次等好几个的就好写
static pthread_cond_t kept_changed = PTHREAD_COND_INITIALIZER;
static std::mutex names_lock;
static std::map<std::string, Kept *> names;
static Kept *of(HANDLE handle) { return handle && handle != INVALID_HANDLE_VALUE ? (Kept *)handle : NULL; }
static void put(Kept *one, int count)
{
    pthread_mutex_lock(&kept_lock);
    one->count = count < one->most ? count : one->most;
    pthread_cond_broadcast(&kept_changed);
    pthread_mutex_unlock(&kept_lock);
}
static void drop(Kept *one)
{
    {
        std::lock_guard<std::mutex> hold(names_lock);
        if (--one->refs) return;
        if (!one->name.empty()) names.erase(one->name);
    }
    if (one->file > 2) close(one->file);
    delete one;
}
HANDLE CreateEventW(SECURITY_ATTRIBUTES *, WIN_BOOL manual, WIN_BOOL set, LPCWSTR name)
{
    std::lock_guard<std::mutex> hold(names_lock);
    const std::string key = narrow(name);
    auto at = names.find(key);
    if (!key.empty() && at != names.end()) return at->second->refs++, at->second;
    Kept *one = new Kept;
    one->resets = !manual;
    one->count = set != 0;
    one->name = key;
    if (!key.empty()) names[key] = one;
    return one;
}
HANDLE OpenEventW(DWORD, WIN_BOOL, LPCWSTR name)
{
    std::lock_guard<std::mutex> hold(names_lock);
    auto at = names.find(narrow(name));
    return at == names.end() ? NULL : (at->second->refs++, at->second);
}
HANDLE CreateSemaphoreW(SECURITY_ATTRIBUTES *, LONG count, LONG most, LPCWSTR)
{
    Kept *one = new Kept;
    one->resets = true;
    one->count = count;
    one->most = most;
    return one;
}
WIN_BOOL ReleaseSemaphore(HANDLE handle, LONG more, LONG *before)
{
    Kept *one = of(handle);
    if (!one) return FALSE;
    pthread_mutex_lock(&kept_lock);
    const bool fits = one->count + more <= one->most;
    if (before) *before = one->count;
    if (fits) one->count += more;
    pthread_cond_broadcast(&kept_changed);
    pthread_mutex_unlock(&kept_lock);
    return fits;
}
WIN_BOOL SetEvent(HANDLE handle) { return of(handle) ? put(of(handle), 1), TRUE : FALSE; }
WIN_BOOL ResetEvent(HANDLE handle) { return of(handle) ? put(of(handle), 0), TRUE : FALSE; }
WIN_BOOL CloseHandle(HANDLE handle) { return of(handle) ? drop(of(handle)), TRUE : FALSE; }
WIN_BOOL DuplicateHandle(HANDLE, HANDLE from, HANDLE, HANDLE *to, DWORD, WIN_BOOL, DWORD)
{
    Kept *one = of(from);
    if (!one) return FALSE;
    std::lock_guard<std::mutex> hold(names_lock);
    one->refs++;
    *to = one;
    return TRUE;
}
DWORD WaitForMultipleObjects(DWORD count, const HANDLE *handles, WIN_BOOL all, DWORD ms)
{
    const uint64_t end = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) + (uint64_t)ms * 1000000;
    for (DWORD i = 0; i < count; i++)
        if (!of(handles[i])) return WAIT_FAILED;
    DWORD got = WAIT_TIMEOUT;
    pthread_mutex_lock(&kept_lock);
    for (;;) {
        DWORD there = 0, first = count;
        for (DWORD i = count; i-- > 0;)
            if (of(handles[i])->count > 0) there++, first = i;
        if (all ? there == count : there > 0) {
            for (DWORD i = 0; i < count; i++)
                if ((all || i == first) && of(handles[i])->resets) of(handles[i])->count--;
            got = WAIT_OBJECT_0 + (all ? 0 : first);
            break;
        }
        if (ms == INFINITE) {
            pthread_cond_wait(&kept_changed, &kept_lock);
            continue;
        }
        const uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
        if (now >= end) break;
        const struct timespec left = { (time_t)((end - now) / 1000000000), (long)((end - now) % 1000000000) };
        pthread_cond_timedwait_relative_np(&kept_changed, &kept_lock, &left);
    }
    pthread_mutex_unlock(&kept_lock);
    return got;
}
DWORD WaitForSingleObject(HANDLE handle, DWORD ms) { return WaitForMultipleObjects(1, &handle, FALSE, ms); }
struct Start {
    LPTHREAD_START_ROUTINE run;
    void *self;
    Kept *handle;
};
static void *run_thread(void *raw)
{
    const Start start = *(Start *)raw;
    delete (Start *)raw;
    @autoreleasepool {
        start.run(start.self);
    }
    put(start.handle, 1); // 线程结束，等它的就等到了
    drop(start.handle);
    return NULL;
}
DWORD GetCurrentThreadId()
{
    uint64_t id = 0;
    pthread_threadid_np(NULL, &id);
    return (DWORD)id;
}
HANDLE CreateThread(SECURITY_ATTRIBUTES *, SIZE_T, LPTHREAD_START_ROUTINE run, void *self, DWORD, DWORD *id)
{
    Kept *one = new Kept;
    one->refs = 2;
    pthread_attr_t how;
    pthread_attr_init(&how);
    pthread_attr_setdetachstate(&how, PTHREAD_CREATE_DETACHED);
    pthread_attr_setstacksize(&how, 8 << 20);
    pthread_t thread;
    const int failed = pthread_create(&thread, &how, run_thread, new Start{ run, self, one });
    pthread_attr_destroy(&how);
    if (failed) return NULL;
    if (id) *id = 1;
    return one;
}

// ---- 时间 ----
void Sleep(DWORD ms) { ms ? (void)usleep(ms * 1000) : (void)sched_yield(); }
ULONGLONG GetTickCount64() { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1000000; }
DWORD GetTickCount() { return (DWORD)GetTickCount64(); }
WIN_BOOL QueryPerformanceFrequency(LARGE_INTEGER *each) { return each->QuadPart = 10000000, TRUE; } // 和 Windows 10 起一样，一格 100 纳秒
WIN_BOOL QueryPerformanceCounter(LARGE_INTEGER *now) { return now->QuadPart = (LONGLONG)(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 100), TRUE; }

// ---- 进程、文件、环境变量 ----
HANDLE GetCurrentProcess() { return INVALID_HANDLE_VALUE; }
DWORD GetCurrentProcessId() { return (DWORD)getpid(); }
void ExitProcess(UINT code)
{
    fflush(NULL);
    _exit((int)code);
}
WIN_BOOL TerminateProcess(HANDLE, UINT code)
{
    ExitProcess(code);
    return TRUE;
}
HANDLE GetStdHandle(DWORD which)
{
    static Kept *const both[2] = { [] { Kept *one = new Kept; one->file = 1; return one; }(), [] { Kept *one = new Kept; one->file = 2; return one; }() };
    return both[which == STD_ERROR_HANDLE];
}
HANDLE CreateFileA(LPCSTR path, DWORD access, DWORD, void *, DWORD how, DWORD, HANDLE)
{
    const int file = open(path, O_WRONLY | O_CREAT | (how == CREATE_NEW ? O_EXCL : 0) | (access & FILE_APPEND_DATA ? O_APPEND : 0), 0644);
    if (file < 0) return INVALID_HANDLE_VALUE;
    Kept *one = new Kept;
    one->file = file;
    return one;
}
WIN_BOOL WriteFile(HANDLE handle, LPCVOID bytes, DWORD size, DWORD *done, void *)
{
    Kept *one = of(handle);
    const ssize_t n = one && one->file > 0 ? write(one->file, bytes, size) : -1;
    if (done) *done = n < 0 ? 0 : (DWORD)n;
    return n == (ssize_t)size;
}
DWORD GetEnvironmentVariableA(LPCSTR name, LPSTR to, DWORD room)
{
    const char *text = getenv(name);
    if (!text) return 0;
    const DWORD n = (DWORD)strlen(text);
    if (n >= room) return n + 1;
    memcpy(to, text, n + 1);
    return n;
}
WIN_BOOL SetEnvironmentVariableW(LPCWSTR name, LPCWSTR value) { return !setenv(narrow(name).c_str(), narrow(value).c_str(), 1); }

// ---- 装载：dxgi.dll、d3d12.dll 各是旁边一个 .dylib（mac.sh 编的，里面带着自己那份 Mac 那一半）；别的都当没有 ----
static struct {
    IMAGE_DOS_HEADER dos;
    IMAGE_NT_HEADERS nt;
} program = { { sizeof(IMAGE_DOS_HEADER) }, {} };
static HMODULE library(LPCWSTR wide, int how)
{
    const std::string name = narrow(wide);
    if (name == "ntdll.dll") return (HMODULE)RTLD_DEFAULT;
    if (name != "dxgi.dll" && name != "d3d12.dll") return NULL;
    return (HMODULE)dlopen(("@rpath/" + name.substr(0, name.size() - 4) + ".dylib").c_str(), RTLD_NOW | how);
}
HMODULE GetModuleHandleW(LPCWSTR name) { return name ? library(name, RTLD_NOLOAD) : (HMODULE)&program; }
HMODULE LoadLibraryW(LPCWSTR name) { return library(name, 0); }
FARPROC GetProcAddress(HMODULE module, LPCSTR name)
{
    static const struct { int ordinal; const char *name; } numbered[] = {
#include "ordinals.h" // mac.sh 从 .def 里抄出来的
    };
    if ((uintptr_t)name < 0x10000) {
        const char *found = NULL;
        for (const auto &one : numbered)
            if (one.ordinal == (int)(uintptr_t)name) found = one.name;
        if (!found) return NULL;
        name = found;
    }
    return (FARPROC)dlsym(module, name);
}
WIN_BOOL DisableThreadLibraryCalls(HMODULE) { return TRUE; }
// 过桥：每个 .dylib 装上时拿自己那张表当「映像的开头」（dll.cpp），这里原样还给它，调的时候照编号调
typedef NTSTATUS (*unix_entry)(void *);
extern "C" __attribute__((visibility("default"))) NTSTATUS NtQueryVirtualMemory(HANDLE, LPCVOID self, int, void *out, SIZE_T, SIZE_T *)
{
    memcpy(out, &self, sizeof self);
    return 0;
}
static NTSTATUS call_unix(uint64_t table, unsigned code, void *args) { return ((const unix_entry *)table)[code](args); }
extern "C" __attribute__((visibility("default"))) NTSTATUS (*const __wine_unix_call_dispatcher)(uint64_t, unsigned, void *) = call_unix;

// ---- 假的窗口：有位置、大小、样式，没有画面。边框照 Windows 平常的宽窄（左右下 8、上 31） ----
struct Window {
    RECT at;
    LONG style, more;
    DWORD thread;
};
static std::recursive_mutex windows_lock;
static std::set<Window *> windows;
#define WITH_WINDOW(window, otherwise) \
    std::lock_guard<std::recursive_mutex> hold(windows_lock); \
    Window *w = (Window *)(window); \
    if (!windows.count(w)) return otherwise
static const RECT screen = { 0, 0, 2560, 1440 };
static RECT frame_of(LONG style) { return style & WS_THICKFRAME ? RECT{ 8, 31, 8, 8 } : RECT{ 0, 0, 0, 0 }; }
ATOM RegisterClassW(const WNDCLASSW *) { return 1; }
HWND CreateWindowExW(DWORD more, LPCWSTR, LPCWSTR, DWORD style, int x, int y, int width, int height, HWND, HMENU, HINSTANCE, void *)
{
    std::lock_guard<std::recursive_mutex> hold(windows_lock);
    Window *w = new Window{ { x, y, x + width, y + height }, (LONG)style, (LONG)more, GetCurrentThreadId() };
    windows.insert(w);
    return (HWND)w;
}
WIN_BOOL DestroyWindow(HWND window)
{
    WITH_WINDOW(window, FALSE);
    windows.erase(w);
    delete w;
    return TRUE;
}
WIN_BOOL IsWindow(HWND window)
{
    WITH_WINDOW(window, FALSE);
    return TRUE;
}
WIN_BOOL ShowWindow(HWND, int) { return FALSE; }
LRESULT DefWindowProcW(HWND, UINT, WPARAM, LPARAM) { return 0; }
WIN_BOOL PeekMessageW(MSG *, HWND, UINT, UINT, UINT) { return FALSE; }
LRESULT DispatchMessageW(const MSG *) { return 0; }
WIN_BOOL GetWindowRect(HWND window, RECT *out)
{
    WITH_WINDOW(window, FALSE);
    *out = w->at;
    return TRUE;
}
WIN_BOOL GetClientRect(HWND window, RECT *out)
{
    WITH_WINDOW(window, FALSE);
    const RECT f = frame_of(w->style);
    const LONG width = w->at.right - w->at.left - f.left - f.right, height = w->at.bottom - w->at.top - f.top - f.bottom;
    *out = { 0, 0, width > 0 ? width : 0, height > 0 ? height : 0 };
    return TRUE;
}
WIN_BOOL AdjustWindowRectEx(RECT *rect, DWORD style, WIN_BOOL, DWORD)
{
    const RECT f = frame_of((LONG)style);
    rect->left -= f.left, rect->top -= f.top, rect->right += f.right, rect->bottom += f.bottom;
    return TRUE;
}
WIN_BOOL AdjustWindowRect(RECT *rect, DWORD style, WIN_BOOL menu) { return AdjustWindowRectEx(rect, style, menu, 0); }
WIN_BOOL SetWindowPos(HWND window, HWND, int x, int y, int width, int height, UINT flags)
{
    WITH_WINDOW(window, FALSE);
    if (flags & SWP_NOMOVE) x = w->at.left, y = w->at.top;
    if (flags & SWP_NOSIZE) width = w->at.right - w->at.left, height = w->at.bottom - w->at.top;
    w->at = { x, y, x + width, y + height };
    return TRUE;
}
LONG GetWindowLongW(HWND window, int which)
{
    WITH_WINDOW(window, 0);
    return which == GWL_STYLE ? w->style : which == GWL_EXSTYLE ? w->more : 0;
}
LONG SetWindowLongW(HWND window, int which, LONG value)
{
    WITH_WINDOW(window, 0);
    LONG &at = which == GWL_STYLE ? w->style : w->more;
    const LONG was = at;
    at = value;
    return was;
}
HMENU GetMenu(HWND) { return NULL; }
DWORD GetWindowThreadProcessId(HWND window, DWORD *process)
{
    WITH_WINDOW(window, 0);
    if (process) *process = GetCurrentProcessId();
    return w->thread;
}
WIN_BOOL EqualRect(const RECT *a, const RECT *b) { return !memcmp(a, b, sizeof *a); }
int GetSystemMetrics(int which) { return which == SM_CXSCREEN ? screen.right : which == SM_CYSCREEN ? screen.bottom : 0; }
HMONITOR MonitorFromWindow(HWND, DWORD) { return (HMONITOR)1; }
WIN_BOOL EnumDisplayMonitors(HDC, const RECT *, MONITORENUMPROC each, LPARAM self)
{
    RECT whole = screen;
    return each((HMONITOR)1, NULL, &whole, self);
}
WIN_BOOL GetMonitorInfoW(HMONITOR monitor, MONITORINFO *info)
{
    if (monitor != (HMONITOR)1) return FALSE;
    info->rcMonitor = info->rcWork = screen;
    info->dwFlags = MONITORINFOF_PRIMARY;
    if (info->cbSize == sizeof(MONITORINFOEXW)) memcpy(((MONITORINFOEXW *)info)->szDevice, L"\\\\.\\DISPLAY1", 13 * sizeof(WCHAR));
    return TRUE;
}
WIN_BOOL EnumDisplaySettingsW(LPCWSTR, DWORD which, DEVMODEW *mode)
{
    if (which && which != ENUM_CURRENT_SETTINGS) return FALSE;
    mode->dmPelsWidth = screen.right, mode->dmPelsHeight = screen.bottom, mode->dmDisplayFrequency = 60;
    return TRUE;
}
// 交换链要的那几个（unix/gpu.mm 的 window_attach 按名字找）：给它一个不在任何窗口里的 Metal 层
extern "C" {
#define SHOWN __attribute__((visibility("default")))
struct win_data { void *hwnd, *cocoa_window, *cocoa_view, *client_cocoa_view; };
SHOWN win_data *get_win_data(void *window)
{
    WITH_WINDOW(window, NULL);
    return new win_data{ window, window, window, window };
}
SHOWN void release_win_data(win_data *data) { delete data; }
SHOWN void *macdrv_view_create_metal_view(void *, void *) { return (void *)CFBridgingRetain([CAMetalLayer layer]); }
SHOWN void *macdrv_view_get_metal_layer(void *view) { return view; }
SHOWN void macdrv_view_release_metal_view(void *view) { CFRelease(view); }
}
