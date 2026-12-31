/* msctf.dll 的 TF_Notify：没有公开文档。几个参数（32 位上看栈退多少）、平常答什么 */
#include <windows.h>
#include <stdio.h>
#ifdef __i386__
typedef LRESULT (WINAPI *notify)(HWND, UINT, WPARAM);
#define NOTIFY(w, m, l) f(w, m, l)
#else /* Server 2025 的 64 位读第四个，不给会崩；给 0 和 2022 答得一样 */
typedef LRESULT (WINAPI *notify)(HWND, UINT, WPARAM, LPARAM);
#define NOTIFY(w, m, l) f(w, m, l, 0)
#endif
#ifdef __i386__
/* 压六个 0 再叫，回来看栈退了多少 */
unsigned takes(void *f);
__asm__(".globl _takes\n_takes: pushl %ebp\n movl %esp,%ebp\n pushl %esi\n movl 8(%ebp),%eax\n pushl $0\n pushl $0\n pushl $0\n pushl $0\n pushl $0\n pushl $0\n movl %esp,%esi\n call *%eax\n movl %esp,%eax\n subl %esi,%eax\n leal -4(%ebp),%esp\n popl %esi\n popl %ebp\n ret\n");
#endif
static LONG WINAPI crash(EXCEPTION_POINTERS *e) { printf("crash %lx\n", e->ExceptionRecord->ExceptionCode); ExitProcess(3); }
int main(void)
{
    HMODULE m = LoadLibraryA("msctf.dll"); notify f; HWND w; UINT msgs[] = {WM_NULL, 1, WM_SETFOCUS, WM_KILLFOCUS, WM_KEYDOWN, WM_CHAR, WM_LBUTTONDOWN, WM_POINTERUPDATE, WM_POINTERDOWN, WM_POINTERUP, WM_POINTERLEAVE, WM_IME_SETCONTEXT, 0xffff}; int i, k;
    const char *names[] = {"TF_Notify", "TF_CreateThreadMgr", "TF_GetThreadMgr", "TF_CanUninitialize", "TF_IsCtfmonRunning", "TF_PostAllThreadMsg", "TF_GetInputScope", "TF_GetInitSystemFlags", "TF_IsFullScreenWindowActivated", "SetInputScope", "TF_Bogus"};
    setvbuf(stdout, 0, _IONBF, 0); SetUnhandledExceptionFilter(crash);
    for (i = 0; i < 11; ++i) printf("%s %d\n", names[i], GetProcAddress(m, names[i]) != 0);
    f = (notify)GetProcAddress(m, "TF_Notify"); if (!f) return 0;
#ifdef __i386__
    printf("takes %u bytes\n", takes(f));
#endif
    w = CreateWindowA("static", "x", WS_POPUP | WS_VISIBLE, 10, 10, 100, 100, 0, 0, 0, 0); SetForegroundWindow(w); SetFocus(w);
    for (k = 0; k < 3; ++k) for (i = 0; i < 13; ++i)
    {
        LRESULT r; SetLastError(0xbeef); r = NOTIFY(k == 0 ? w : k == 1 ? 0 : (HWND)0x1234, msgs[i], 0x20160001);
        printf("%s %x: %Ix error %lu\n", k == 0 ? "window" : k == 1 ? "none" : "junk", msgs[i], r, GetLastError());
    }
    return 0;
}
