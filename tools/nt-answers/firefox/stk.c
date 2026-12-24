/* 64 KB 小栈的线程，提交大小从一页到几乎整块（exe 头的预留是 64 KB，编的时候给 --stack 0x10000,0x1000）：递归到底，
 * 收得到 STATUS_STACK_OVERFLOW 的收到以后线程自己退出，最底下一页一直碰不得；提交得太多、放不下保护页的（0xE000），
 * 栈用完整个进程就没了，所以另开一个自己来试。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static volatile DWORD code;
static volatile ULONG_PTR where;
static char *bottom;
static int untouchable(void)
{
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(bottom, &m, sizeof(m));
    return m.State != MEM_COMMIT || (m.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0;
}
static LONG CALLBACK on_exception(EXCEPTION_POINTERS *e)
{
    code = e->ExceptionRecord->ExceptionCode;
    where = e->ExceptionRecord->ExceptionInformation[1];
    ExitThread(77);
}
static int __attribute__((noinline)) deep(int left)
{
    volatile char used[256];
    memset((char *)used, 0x5a, sizeof(used));
    return left ? deep(left - 1) + used[1] : used[3];
}
static volatile int held;
static DWORD WINAPI thread(void *unused)
{
    MEMORY_BASIC_INFORMATION m;
    (void)unused;
    VirtualQuery(&m, &m, sizeof(m));
    bottom = m.AllocationBase;
    held = untouchable();
    deep(100000);
    return 5;
}
static void one(SIZE_T commit)
{
    DWORD left = 0;
    HANDLE t;
    code = 0; where = 0; held = -1;
    t = CreateThread(NULL, commit, thread, NULL, 0, NULL);
    if (!t) { printf("答 small_stack_%llx 建不了 %lu\n", (unsigned long long)commit, GetLastError()); return; }
    WaitForSingleObject(t, 20000); GetExitCodeThread(t, &left); CloseHandle(t);
    printf("答 small_stack_%llx 最底一页碰不得=%d 退出=%lu 异常=%08lx 在栈里=%d\n", (unsigned long long)commit, held, left, code,
        where >= (ULONG_PTR)bottom && where < (ULONG_PTR)bottom + 0x10000);
    fflush(stdout);
}
int main(int argc, char **argv)
{
    static const SIZE_T sizes[] = { 0x1000, 0xa000, 0xb000, 0xc000, 0xd000 };
    char self[MAX_PATH + 8];
    STARTUPINFOA si = { .cb = sizeof(si) };
    PROCESS_INFORMATION pi;
    DWORD left = 0, i;
    AddVectoredExceptionHandler(1, on_exception);
    if (argc > 1 && !strcmp(argv[1], "e000")) {
        one(0xe000);
        return 3;
    }
    for (i = 0; i < sizeof(sizes) / sizeof(sizes[0]); i++) one(sizes[i]);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    strcat(self, " e000");
    SetErrorMode(SEM_NOGPFAULTERRORBOX);
    if (!CreateProcessA(NULL, self, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("答 small_stack_e000 开不了自己 %lu\n", GetLastError()); return 1; }
    WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &left);
    printf("答 small_stack_e000 活到最后=%d\n", left == 3 || left == STILL_ACTIVE);
    return 0;
}
