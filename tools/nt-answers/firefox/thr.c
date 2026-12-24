/* 新线程一开头看到的东西：线程局部变量的指针（gs:0x58 和 TEB 里那一格一样不一样、TLS 回调里能不能用）、预留得很小的栈 */
#include <windows.h>
#include <stdio.h>
#include <intrin.h>

/* 放进 .tls 节的变量；mingw 的 tlssup.c 给出 _tls_used、_tls_index。GCC 自己的 __thread 不走这条路，所以手工取 */
__attribute__((section(".tls$M"), used)) int tls_value = 0x1234;
extern char _tls_start;
extern ULONG _tls_index;
static volatile LONG attach, attach_same, attach_value;
static ULONG64 gs58(void) { return __readgsqword(0x58); }
static ULONG64 teb58(void) { return *(ULONG64 *)(__readgsqword(0x30) + 0x58); }
static int *mine(void) { return (int *)(((char **)gs58())[_tls_index] + ((char *)&tls_value - &_tls_start)); }
static void NTAPI on_tls(PVOID module, DWORD reason, PVOID reserved)
{
    (void)module; (void)reserved;
    if (reason != DLL_THREAD_ATTACH) return;
    InterlockedIncrement(&attach);
    if (gs58() && gs58() == teb58()) { InterlockedIncrement(&attach_same); if (*mine() == 0x1234) InterlockedIncrement(&attach_value); }
}
__attribute__((section(".CRT$XLM"), used)) PIMAGE_TLS_CALLBACK callback_entry = on_tls;

struct seen { ULONG64 reserve, below, commit; int same, value, deep; };
static int __attribute__((noinline)) deep(int left)
{
    volatile char page[4096]; page[0] = (char)left;
    return left ? deep(left - 1) + page[0] - page[0] + 1 : 1;
}
static DWORD WINAPI thread(void *p)
{
    struct seen *s = p; MEMORY_BASIC_INFORMATION m; NT_TIB *tib = (NT_TIB *)__readgsqword(0x30);
    s->same = gs58() == teb58(); s->value = *mine(); *mine() = 5;
    VirtualQuery(&m, &m, sizeof(m));
    s->reserve = (ULONG64)tib->StackBase - (ULONG64)m.AllocationBase;
    s->below = (ULONG64)&m - (ULONG64)m.AllocationBase;
    s->deep = deep(8); /* 用掉 32 KB 多一点：64 KB 的栈也够 */
    return 7;
}
static void one(const char *name, SIZE_T size, DWORD flags)
{
    struct seen s = { 0 }; DWORD code = 0, id; HANDLE t = CreateThread(NULL, size, thread, &s, flags, &id);
    if (!t) { printf("答 %s 建不了 %lu\n", name, GetLastError()); return; }
    WaitForSingleObject(t, 10000); GetExitCodeThread(t, &code); CloseHandle(t);
    printf("答 %s 预留=%llx 离底不到两页=%d 同=%d 值=%x 深=%d 退出=%lu\n", name, s.reserve, s.below < 0x2000, s.same, s.value, s.deep, code);
    fflush(stdout);
}
int main(void)
{
    int i;
    one("reserve_64k", 0x10000, STACK_SIZE_PARAM_IS_A_RESERVATION);
    one("reserve_4k", 0x1000, STACK_SIZE_PARAM_IS_A_RESERVATION);
    one("reserve_68k", 0x11000, STACK_SIZE_PARAM_IS_A_RESERVATION);
    one("reserve_128k", 0x20000, STACK_SIZE_PARAM_IS_A_RESERVATION);
    one("commit_64k", 0x10000, 0);
    one("default", 0, 0);
    attach = attach_same = attach_value = 0;
    for (i = 0; i < 50; i++) { HANDLE t = CreateThread(NULL, 0, thread, &(struct seen){ 0 }, 0, NULL); WaitForSingleObject(t, 10000); CloseHandle(t); }
    printf("答 tls_callback 50 条里来了=%ld 指针一样=%ld 初值对=%ld\n", attach, attach_same, attach_value);
    return 0;
}
