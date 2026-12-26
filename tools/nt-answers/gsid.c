/* SPDX-License-Identifier: MIT
 * 直接从 gs（32 位是 fs）读自己的进程号、线程号，和 GetCurrentThreadId 一不一样：Qt 6 的 QThread::currentThreadId 就这么读
 * （qtbase 的 qthread.h），读错了每条线程都以为自己是主线程 */
#include <stdio.h>
#include <windows.h>
#include <intrin.h>
#ifdef _WIN64
#define PID() ((DWORD)__readgsqword(0x40))
#define TID() ((DWORD)__readgsqword(0x48))
#else
#define PID() (__readfsdword(0x20))
#define TID() (__readfsdword(0x24))
#endif
static LONG bad;
static void look(const char *when) { if (PID() != GetCurrentProcessId() || TID() != GetCurrentThreadId()) { if (!InterlockedIncrement(&bad) || bad == 1) printf("对不上 %s\n", when); } }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { look("窗口函数里"); return DefWindowProcA(w, m, a, b); }
static LONG CALLBACK veh(EXCEPTION_POINTERS *p) { look("异常处理里"); p->ContextRecord->EFlags &= ~0x100; return EXCEPTION_CONTINUE_EXECUTION; }
static VOID CALLBACK apc(ULONG_PTR a) { look("用户 APC 里"); }
static DWORD WINAPI work(void *p) { look("线程一开始"); for (int i = 0; i < 20000; i++) { if (!(i & 63)) Sleep(0); look("线程里"); } SleepEx(10, TRUE); return 0; }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); look("主线程一开始");
    AddVectoredExceptionHandler(1, veh); RaiseException(0xe0001234, 0, 0, 0); look("异常以后");
    WNDCLASSA c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = "gsid"; RegisterClassA(&c);
    HWND w = CreateWindowA("gsid", "", 0, 0, 0, 9, 9, 0, 0, 0, 0); SendMessageA(w, WM_USER, 0, 0); look("发完消息");
    HANDLE t[4]; for (int i = 0; i < 4; i++) { t[i] = CreateThread(0, 0, work, 0, 0, 0); QueueUserAPC(apc, t[i], 0); }
    WaitForMultipleObjects(4, t, TRUE, INFINITE); look("等完");
    printf("对不上 %ld 处\n", bad); return 0;
}
