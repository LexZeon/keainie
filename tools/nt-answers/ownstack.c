/* 程序自己给的栈往下长：纤程的栈、自己要来一块换上去的栈（MSYS2/Cygwin 的运行时这么做：线程块里的 StackBase、StackLimit、
 * DeallocationStack 改成新的，栈底下面放一页保护页）。真 Windows 认哪几格、保护页碰到了交不交给程序、碰完以后低头在哪、长到底怎样。
 * 顺带：直接从 gs 取的和经线程块地址取的一样不一样（文档「NT_TIB」、winnt.h 的 GetCurrentFiber 就地展开成取 gs:0x20）。
 * 编：x86_64-w64-mingw32-gcc -O1 -o ownstack.exe ownstack.c ；真 Windows：bash tools/ask-windows/ask.sh tools/nt-answers/ownstack.c "" "" */
#include <windows.h>
#include <stdio.h>
#include <intrin.h>
#define P 0x1000ull
#define SIZE 0x10000ull /* 底座把预留超过 64 KB 的栈先往下提交好（space.rs 的 lay_stack），小的一页一页长，规矩和大的一样 */
#define ALLOC_AT 0x1478 /* DeallocationStack：64 位线程块里那一块栈的开头，MSYS2 的公开源码里用它（winsup/cygwin/local_includes/ntdll.h） */
#define F(at) (*(char **)((char *)NtCurrentTeb() + (at)))
typedef struct { char *base, *limit; DWORD guards, others, over; int gs; } Seen;
static volatile DWORD guards, others, over; static ULONGLONG over_at; static char *over_limit;
ULONGLONG saved_sp, saved_bp, back_at;
static LONG CALLBACK veh(EXCEPTION_POINTERS *e) {
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (code == STATUS_GUARD_PAGE_VIOLATION) { guards++; return EXCEPTION_CONTINUE_EXECUTION; }
    if (code == EXCEPTION_STACK_OVERFLOW || code == EXCEPTION_ACCESS_VIOLATION) {
        over = code; over_at = e->ExceptionRecord->ExceptionInformation[1]; over_limit = F(0x10);
        if (!back_at) { printf("答 坏在别处 %lx %llx\n", code, over_at); ExitProcess(7); }
        e->ContextRecord->Rsp = saved_sp; e->ContextRecord->Rbp = saved_bp; e->ContextRecord->Rip = back_at; return EXCEPTION_CONTINUE_EXECUTION;
    }
    others++; return EXCEPTION_CONTINUE_SEARCH;
}
/* 一页一页往下碰，一共 n 页 */
static __attribute__((noinline)) int deep(int n) { volatile char a[P - 64]; a[0] = (char)n; int r = n > 1 ? deep(n - 1) : 0; return r + a[0]; }
static Seen see(void) {
    Seen s = { F(8), F(0x10), guards, others, over, (__readgsqword(8) == (ULONGLONG)F(8)) * 4 + (__readgsqword(0x10) == (ULONGLONG)F(0x10)) * 2 + (__readgsqword(0x20) == (ULONGLONG)F(0x20)) };
    guards = others = over = 0; return s;
}
static void say(const char *who, Seen s, char *base) {
    printf("答 %s ", who);
    if ((ULONGLONG)(base - s.limit) <= SIZE * 16 && base >= s.limit) printf("低头 栈底-%llx", (ULONGLONG)(base - s.limit)); else printf("低头 不在这块里");
    printf(" 保护页异常 %lu 别的 %lu 坏了 %lx gs一样 %d\n", s.guards, s.others, s.over, s.gs);
}
static void page(const char *who, char *p) {
    MEMORY_BASIC_INFORMATION m; VirtualQuery(p, &m, sizeof m);
    printf("答 %s 状态 %lx 保护 %lx\n", who, m.State, m.State == MEM_COMMIT ? m.Protect : 0);
}
/* 换到一块自己的栈上叫 f；栈用完了从 veh 直接回到 9: */
static __attribute__((noinline)) void on(char *top, void (*f)(void)) {
    __asm__ volatile("pushq %%rbp\n\tpushq %%rbx\n\tmovq %%rsp, saved_sp(%%rip)\n\tmovq %%rbp, saved_bp(%%rip)\n\tleaq 9f(%%rip), %%rax\n\tmovq %%rax, back_at(%%rip)\n\t"
        "movq %0, %%rsp\n\tsubq $0x40, %%rsp\n\tcall *%1\n9:\tmovq saved_sp(%%rip), %%rsp\n\tpopq %%rbx\n\tpopq %%rbp\n\tmovq $0, back_at(%%rip)"
        : : "c"(top), "d"(f) : "rax", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15", "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "memory", "cc");
}
static Seen first, then; static int pages;
/* 改了线程块以后还没做过系统调用时，直接从 gs 取的跟没跟上：底座里那几格是抄来的一份，要过一次系统调用才跟上，写在 info_ 行 */
static int soon;
static void body(void) { soon = see().gs; Sleep(0); first = see(); deep(pages); then = see(); }
/* set：1 改 StackBase，2 改 StackLimit，4 改 DeallocationStack；commit 先提交几页；n 往下碰几页 */
static void own(const char *who, int set, int commit, int n) {
    char *b = F(8), *l = F(0x10), *d = F(ALLOC_AT), *mem = VirtualAlloc(0, SIZE, MEM_RESERVE, PAGE_READWRITE), *top = mem + SIZE;
    VirtualAlloc(top - commit * P, commit * P, MEM_COMMIT, PAGE_READWRITE);
    VirtualAlloc(top - (commit + 1) * P, P, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD);
    if (!(set & 1)) VirtualAlloc(mem, SIZE - (commit + 2) * P, MEM_COMMIT, PAGE_READWRITE); /* 不替我们长的也走得下去；中间空一页看得出长没长 */
    pages = n; memset(&first, 0, sizeof first); memset(&then, 0, sizeof then); guards = others = over = 0;
    if (set & 1) F(8) = top;
    if (set & 2) F(0x10) = top - commit * P;
    if (set & 4) F(ALLOC_AT) = mem;
    on(top, body);
    F(8) = b; F(0x10) = l; F(ALLOC_AT) = d;
    printf("info_%s_马上看 gs一样 %d\n", who, soon); say(who, first, top);
    if (over) printf("答 %s 到底了 %lx 碰的 开头+%llx 低头 开头+%llx 保护页异常 %lu\n", who, over, over_at ? (over_at & ~(P - 1)) - (ULONGLONG)mem : 0, (ULONGLONG)(over_limit - mem) > SIZE ? 0xbad : (ULONGLONG)(over_limit - mem), guards);
    else say(who, then, top);
    page(who, top - (commit + 1) * P); page(who, top - (commit + 2) * P); page(who, top - (commit + 3) * P); VirtualFree(mem, 0, MEM_RELEASE);
}
static DWORD WINAPI thread(void *p) { own("线程换三格", 7, 1, 6); return 0; }
static void *main_fiber; static int same, given; static char *fiber_base; static MEMORY_BASIC_INFORMATION under;
static void CALLBACK fiber(void *p) {
    same = GetCurrentFiber() == F(0x20) && GetCurrentFiber() != main_fiber; given = GetFiberData() == (void *)&main_fiber; fiber_base = F(8);
    first = see(); deep(40); then = see(); VirtualQuery(F(0x10) - 1, &under, sizeof under);
    SwitchToFiber(main_fiber);
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); AddVectoredExceptionHandler(1, veh);
    Seen s = see(); printf("答 主线程 gs一样 %d\n", s.gs);
    own("换三格", 7, 1, 6); own("换三格先提交 4 页", 7, 4, 5); own("没碰到保护页", 7, 8, 3); own("长到底", 7, 1, 40);
    own("只换栈底低头", 3, 1, 1); own("只换栈底", 1, 1, 1); own("只换低头", 2, 1, 1); own("只换那一块", 4, 1, 1); own("都不换", 0, 1, 1);
    HANDLE t = CreateThread(0, 0, thread, 0, 0, 0); WaitForSingleObject(t, INFINITE);
    main_fiber = ConvertThreadToFiber(0); s = see(); printf("答 变成纤程 GetCurrentFiber 对 %d gs一样 %d\n", GetCurrentFiber() == main_fiber, s.gs);
    void *f = CreateFiber(0x1000, fiber, &main_fiber); SwitchToFiber(f); s = see();
    printf("答 纤程 GetCurrentFiber 对 %d 参数对 %d\n", same, given); printf("答 纤程刚进来 gs一样 %d 异常 %lu\n", first.gs, first.guards);
    printf("info_纤程刚进来 低头 栈底-%llx\n", (ULONGLONG)(fiber_base - first.limit));
    printf("答 纤程往下 40 页 低头 够低 %d 保护页异常 %lu gs一样 %d 下面那页 %lx %lx\n", fiber_base - then.limit >= 40 * P, then.guards, then.gs, under.State, under.Protect);
    printf("答 回来 GetCurrentFiber 对 %d gs一样 %d\n", GetCurrentFiber() == main_fiber, s.gs);
    DeleteFiber(f); ConvertFiberToThread(); s = see(); printf("答 变回线程 纤程是空的 %d gs一样 %d\n", GetCurrentFiber() == 0, s.gs);
    /* 两边谁写的，过一次系统调用另一边都看得到 */
    __writegsqword(0x20, 0x1234); Sleep(0); printf("答 直接写 gs 的 %d\n", F(0x20) == (char *)0x1234); __writegsqword(0x20, 0); Sleep(0);
    F(0x20) = (char *)0x4321; Sleep(0); printf("答 经线程块写的 %d\n", __readgsqword(0x20) == 0x4321); F(0x20) = 0; Sleep(0);
    return 0;
}
