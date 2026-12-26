/* 线程号在线程数据块里的那一格（64 位 gs:0x48、32 位 fs:0x24）程序自己直接读，不叫 GetCurrentThreadId：Qt 6 判断
   「是不是同一条线程」就是这样读的。哪条线程、什么时候读，都要和 GetCurrentThreadId 一样 */
#include <windows.h>
#include <stdio.h>
#ifdef _WIN64
static DWORD direct(void) { unsigned long long v; __asm__ volatile("movq %%gs:0x48,%0" : "=r"(v)); return (DWORD)v; }
#else
static DWORD direct(void) { DWORD v; __asm__ volatile("movl %%fs:0x24,%0" : "=r"(v)); return v; }
#endif
#define SAY(what) printf("%s %d %d\n", what, direct() == GetCurrentThreadId(), direct() != 0)
static HANDLE go, done; static volatile DWORD seen[8]; static volatile LONG next;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { if (m == WM_USER) { SAY((const char *)b); return 7; } return DefWindowProcA(w, m, a, b); }
static LONG CALLBACK fault(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode != 0xE0001234) return EXCEPTION_CONTINUE_SEARCH; SAY("in_handler"); return EXCEPTION_CONTINUE_EXECUTION; }
static void CALLBACK apc(ULONG_PTR p) { (void)p; SAY("in_apc"); }
static DWORD CALLBACK many(void *p) { (void)p; seen[InterlockedIncrement(&next) - 1] = direct(); WaitForSingleObject(go, 5000); return direct() == GetCurrentThreadId(); }
static DWORD CALLBACK sends(void *p) { SAY("other_thread"); SendMessageA(p, WM_USER, 0, (LPARAM)"proc_for_another_thread"); SAY("after_send"); return 0; }
static DWORD CALLBACK spins(void *p) { while (!*(volatile LONG *)p) { if (direct() != GetCurrentThreadId()) return 0; } return 1; }
static void CALLBACK timer(void *p, BOOLEAN b) { (void)p; (void)b; SAY("pool_thread"); SetEvent(done); }
int main(void)
{
    WNDCLASSA c = {0}; HWND w; HANDLE t[8]; DWORD i, k, code, right = 0, distinct = 1; volatile LONG stop = 0; MSG m; HANDLE q; void *h; CONTEXT x;
    setvbuf(stdout, NULL, _IONBF, 0);
    go = CreateEventA(0, 1, 0, 0); done = CreateEventA(0, 0, 0, 0);
    SAY("main"); Sleep(1); SAY("after_wait");
    h = AddVectoredExceptionHandler(1, fault); RaiseException(0xE0001234, 0, 0, 0); RemoveVectoredExceptionHandler(h); SAY("after_exception");
    QueueUserAPC(apc, GetCurrentThread(), 0); SleepEx(0, 1); SAY("after_apc");
    c.lpfnWndProc = proc; c.lpszClassName = "tid"; RegisterClassA(&c); w = CreateWindowA("tid", "", WS_POPUP, 0, 0, 10, 10, 0, 0, 0, 0);
    SendMessageA(w, WM_USER, 0, (LPARAM)"in_proc"); SAY("after_proc");
    t[0] = CreateThread(0, 0, sends, w, 0, 0);
    while (MsgWaitForMultipleObjects(1, t, 0, 5000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
    CloseHandle(t[0]); SAY("after_other_thread");
    for (i = 0; i < 8; i++) t[i] = CreateThread(0, 0, many, 0, 0, 0);
    while (next < 8) Sleep(1);
    SetEvent(go); WaitForMultipleObjects(8, t, 1, 5000);
    for (i = 0; i < 8; i++) { GetExitCodeThread(t[i], &code); right += code == 1; CloseHandle(t[i]); for (k = 0; k < i; k++) if (seen[i] == seen[k]) distinct = 0; }
    printf("eight_threads %lu distinct=%lu\n", (unsigned long)right, (unsigned long)distinct);
    /* 一边不停地读，一边被挂起、取寄存器、放开 */
    t[0] = CreateThread(0, 0, spins, (void *)&stop, 0, 0);
    for (i = 0; i < 300; i++) { SuspendThread(t[0]); x.ContextFlags = CONTEXT_CONTROL; GetThreadContext(t[0], &x); ResumeThread(t[0]); if (i % 50 == 0) Sleep(1); }
    stop = 1; WaitForSingleObject(t[0], 5000); GetExitCodeThread(t[0], &code); printf("suspended %lu\n", (unsigned long)code);
    CreateTimerQueueTimer(&q, 0, timer, 0, 1, 0, 0); WaitForSingleObject(done, 5000); SAY("end");
    return 0;
}
