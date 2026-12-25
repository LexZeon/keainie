// SPDX-License-Identifier: LGPL-2.1-or-later
// 一边跑一边被别的线程挂起、取现场、原样放回去的线程：刚开始跑的、正在出异常的、正进出系统调用的、正在窗口过程里的、正退出的。
// 每一种来几千回，数有几回答得不对（取不了、Rip 是 0、栈顶不在栈里、该留着的寄存器不是它放的）；再是挂起满 127 次的、已经结束的，
// 停在等待里的要多久。依据文档「SuspendThread」「GetThreadContext」「SetThreadContext」。
// 编：gcc -O1 stopping.c -luser32（32 位的 i686-w64-mingw32-gcc）。带一个参数只做名字以它开头的那几样
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Stopping/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

#ifdef _WIN64
#define PC Rip
#define STACK Rsp
#define KEPT_A Rbx
#define KEPT_B Rsi
#else
#define PC Eip
#define STACK Esp
#define KEPT_A Ebx
#define KEPT_B Esi
#endif
#define A_IS 0x5a5a1111
#define B_IS 0x5a5a2222

// 该留着的寄存器里放好认得的数，一遍遍叫 what()，每回看它们还在不在；broken 数不在的
volatile LONG stop, rounds, broken;
FARPROC what;
void spin(void);
extern char spin_from[], spin_to[];
#ifdef _WIN64
__asm__(".text\n.globl spin\n.globl spin_from\n.globl spin_to\nspin:\n"
        "pushq %rbp\n pushq %rbx\n pushq %rsi\n pushq %rdi\n subq $0x28, %rsp\n movq %rsp, %rbp\n"
        "movl $0x5a5a1111, %ebx\n movl $0x5a5a2222, %esi\n"
        "spin_from:\n callq *what(%rip)\n"
        "cmpq $0x5a5a1111, %rbx\n jne 3f\n cmpq $0x5a5a2222, %rsi\n jne 3f\n cmpq %rsp, %rbp\n jne 3f\n"
        "2: lock incl rounds(%rip)\n cmpl $0, stop(%rip)\n je spin_from\n spin_to:\n"
        "movq %rbp, %rsp\n addq $0x28, %rsp\n popq %rdi\n popq %rsi\n popq %rbx\n popq %rbp\n ret\n"
        "3: lock incl broken(%rip)\n movl $0x5a5a1111, %ebx\n movl $0x5a5a2222, %esi\n movq %rbp, %rsp\n jmp 2b\n");
#else
__asm__(".text\n.globl _spin\n.globl _spin_from\n.globl _spin_to\n_spin:\n"
        "pushl %ebp\n pushl %ebx\n pushl %esi\n pushl %edi\n movl %esp, %ebp\n"
        "movl $0x5a5a1111, %ebx\n movl $0x5a5a2222, %esi\n"
        "_spin_from:\n calll *_what\n"
        "cmpl $0x5a5a1111, %ebx\n jne 3f\n cmpl $0x5a5a2222, %esi\n jne 3f\n cmpl %esp, %ebp\n jne 3f\n"
        "2: lock incl _rounds\n cmpl $0, _stop\n je _spin_from\n _spin_to:\n"
        "movl %ebp, %esp\n popl %edi\n popl %esi\n popl %ebx\n popl %ebp\n ret\n"
        "3: lock incl _broken\n movl $0x5a5a1111, %ebx\n movl $0x5a5a2222, %esi\n movl %ebp, %esp\n jmp 2b\n");
#endif

// 该留着的寄存器全放上各不一样的数，一遍遍叫 what()：mixed 是哪几个不对了，按位
volatile LONG mixed;
void spin_all(void);
#ifdef _WIN64
// 数在 marks 里：rbx、rsi、rdi、r12～r15，再是 xmm6～xmm15（低 8 个字节）
unsigned long long marks[17], after_call[17];
__asm__(".text\n.globl spin_all\nspin_all:\n"
        "pushq %rbp\n pushq %rbx\n pushq %rsi\n pushq %rdi\n pushq %r12\n pushq %r13\n pushq %r14\n pushq %r15\n subq $0xc8, %rsp\n movq %rsp, %rbp\n"
        "movups %xmm6, 0x20(%rsp)\n movups %xmm7, 0x30(%rsp)\n movups %xmm8, 0x40(%rsp)\n movups %xmm9, 0x50(%rsp)\n movups %xmm10, 0x60(%rsp)\n"
        "movups %xmm11, 0x70(%rsp)\n movups %xmm12, 0x80(%rsp)\n movups %xmm13, 0x90(%rsp)\n movups %xmm14, 0xa0(%rsp)\n movups %xmm15, 0xb0(%rsp)\n"
        "1: leaq marks(%rip), %rax\n movq (%rax), %rbx\n movq 8(%rax), %rsi\n movq 16(%rax), %rdi\n movq 24(%rax), %r12\n movq 32(%rax), %r13\n movq 40(%rax), %r14\n movq 48(%rax), %r15\n"
        "movq 56(%rax), %xmm6\n movq 64(%rax), %xmm7\n movq 72(%rax), %xmm8\n movq 80(%rax), %xmm9\n movq 88(%rax), %xmm10\n movq 96(%rax), %xmm11\n movq 104(%rax), %xmm12\n movq 112(%rax), %xmm13\n movq 120(%rax), %xmm14\n movq 128(%rax), %xmm15\n"
        "callq *what(%rip)\n"
        "leaq after_call(%rip), %rax\n movq %rbx, (%rax)\n movq %rsi, 8(%rax)\n movq %rdi, 16(%rax)\n movq %r12, 24(%rax)\n movq %r13, 32(%rax)\n movq %r14, 40(%rax)\n movq %r15, 48(%rax)\n"
        "movq %xmm6, 56(%rax)\n movq %xmm7, 64(%rax)\n movq %xmm8, 72(%rax)\n movq %xmm9, 80(%rax)\n movq %xmm10, 88(%rax)\n movq %xmm11, 96(%rax)\n movq %xmm12, 104(%rax)\n movq %xmm13, 112(%rax)\n movq %xmm14, 120(%rax)\n movq %xmm15, 128(%rax)\n"
        "xorl %ecx, %ecx\n 2: movq (%rax,%rcx,8), %rdx\n leaq marks(%rip), %r8\n cmpq (%r8,%rcx,8), %rdx\n je 3f\n lock btsl %ecx, mixed(%rip)\n lock incl broken(%rip)\n 3: incl %ecx\n cmpl $17, %ecx\n jne 2b\n"
        "lock incl rounds(%rip)\n cmpl $0, stop(%rip)\n je 1b\n"
        "movups 0x20(%rsp), %xmm6\n movups 0x30(%rsp), %xmm7\n movups 0x40(%rsp), %xmm8\n movups 0x50(%rsp), %xmm9\n movups 0x60(%rsp), %xmm10\n"
        "movups 0x70(%rsp), %xmm11\n movups 0x80(%rsp), %xmm12\n movups 0x90(%rsp), %xmm13\n movups 0xa0(%rsp), %xmm14\n movups 0xb0(%rsp), %xmm15\n"
        "addq $0xc8, %rsp\n popq %r15\n popq %r14\n popq %r13\n popq %r12\n popq %rdi\n popq %rsi\n popq %rbx\n popq %rbp\n ret\n");
// 取到的里面，别的寄存器的数跑到这个寄存器里的
static int misplaced(const CONTEXT *c)
{
    const DWORD64 now[7] = {c->Rbx, c->Rsi, c->Rdi, c->R12, c->R13, c->R14, c->R15};
    int i, j, n = 0;
    for (i = 0; i < 7; i++) for (j = 0; j < 7; j++) n += i != j && now[i] == marks[j];
    return n;
}
#else
// ebx、esi、edi
unsigned marks[3];
__asm__(".text\n.globl _spin_all\n_spin_all:\n pushl %ebp\n pushl %ebx\n pushl %esi\n pushl %edi\n"
        "1: movl _marks, %ebx\n movl _marks+4, %esi\n movl _marks+8, %edi\n calll *_what\n"
        "cmpl _marks, %ebx\n je 2f\n lock orl $1, _mixed\n lock incl _broken\n 2: cmpl _marks+4, %esi\n je 3f\n lock orl $2, _mixed\n lock incl _broken\n"
        "3: cmpl _marks+8, %edi\n je 4f\n lock orl $4, _mixed\n lock incl _broken\n"
        "4: lock incl _rounds\n cmpl $0, _stop\n je 1b\n popl %edi\n popl %esi\n popl %ebx\n popl %ebp\n ret\n");
static int misplaced(const CONTEXT *c)
{
    const DWORD now[3] = {c->Ebx, c->Esi, c->Edi};
    int i, j, n = 0;
    for (i = 0; i < 3; i++) for (j = 0; j < 3; j++) n += i != j && now[i] == marks[j];
    return n;
}
#endif

static volatile ULONG_PTR low, high;
static void where_is_my_stack(void)
{
    ULONG_PTR a, b;
    GetCurrentThreadStackLimits(&a, &b);
    low = a, high = b;
}

static DWORD WINAPI spins(void *none) { (void)none; where_is_my_stack(); spin(); return 0; }
static DWORD WINAPI spins_all(void *none) { (void)none; where_is_my_stack(); spin_all(); return 0; }
static DWORD WINAPI over(void *none) { (void)none; return 7; }
static DWORD WINAPI sleeps(void *none) { (void)none; where_is_my_stack(); rounds = 1; Sleep(INFINITE); return 0; }

static HMODULE ntdll;
static int in_module(HMODULE m, ULONG_PTR at)
{
    IMAGE_NT_HEADERS *n = (IMAGE_NT_HEADERS *)((char *)m + ((IMAGE_DOS_HEADER *)m)->e_lfanew);
    return at >= (ULONG_PTR)m && at < (ULONG_PTR)m + n->OptionalHeader.SizeOfImage;
}

struct count { int no_suspend, no_get, no_set, zero, outside, stray, kept; };
// 挂起、取、（放回去）、恢复一回。kept：这条线程一直在 spin 里，两个留着的寄存器总该是它放的；near：Rip 总该在自己或者 ntdll 里
static void once(HANDLE t, struct count *c, int set, int kept, int near_home)
{
    CONTEXT now;
    if (SuspendThread(t) == (DWORD)-1) { c->no_suspend++; return; }
    memset(&now, 0, sizeof now);
    now.ContextFlags = CONTEXT_FULL;
    if (!GetThreadContext(t, &now)) c->no_get++;
    else {
        c->zero += !now.PC;
        c->outside += high && !(now.STACK >= low && now.STACK <= high);
        c->kept += kept && (now.KEPT_A != A_IS || now.KEPT_B != B_IS);
        c->stray += near_home && !in_module(ntdll, now.PC) && !in_module(GetModuleHandleW(NULL), now.PC);
        if (set) c->no_set += !SetThreadContext(t, &now);
    }
    ResumeThread(t);
}
static void tell(const char *name, const struct count *c)
{
    say(name, "no_suspend=%d no_get=%d no_set=%d pc_is_0=%d sp_outside=%d pc_elsewhere=%d kept_wrong=%d broken=%ld", c->no_suspend, c->no_get, c->no_set, c->zero, c->outside, c->stray, c->kept, broken);
}
static HANDLE start(LPTHREAD_START_ROUTINE f)
{
    HANDLE t;
    stop = rounds = broken = 0, low = high = 0;
    t = CreateThread(NULL, 0, f, NULL, 0, NULL);
    while (!rounds) Sleep(1);
    return t;
}
static void finish(HANDLE t) { stop = 1; WaitForSingleObject(t, 20000); CloseHandle(t); }

static int wanted(int argc, char **argv, const char *name) { return argc < 2 || !strncmp(name, argv[1], strlen(argv[1])); }

// 一直在进出系统调用的线程
static void calling(const char *name, const char *function, int set, int times)
{
    struct count c = {0};
    HANDLE t;
    int i;
    what = GetProcAddress(ntdll, function);
    t = start(spins);
    for (i = 0; i < times; i++) once(t, &c, set, 1, 1);
    finish(t);
#ifndef _WIN64
    c.stray = 0; // 32 位的停在 wow64 换 64 位的那一小段里，那里不在自己的 dll 里
#endif
    tell(name, &c);
}

// 一直读空指针、由向量化异常处理跳过去的线程
static volatile LONG faults;
extern char fault_at[], fault_next[];
void read_nowhere(void);
#ifdef _WIN64
__asm__(".globl read_nowhere\n.globl fault_at\n.globl fault_next\nread_nowhere:\n xorl %eax, %eax\n fault_at: movl (%rax), %ecx\n fault_next: ret\n");
#else
__asm__(".globl _read_nowhere\n.globl _fault_at\n.globl _fault_next\n_read_nowhere:\n xorl %eax, %eax\n _fault_at: movl (%eax), %ecx\n _fault_next: ret\n");
#endif
static LONG CALLBACK skip(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || e->ContextRecord->PC != (ULONG_PTR)fault_at) return EXCEPTION_CONTINUE_SEARCH;
    InterlockedIncrement(&faults);
    e->ContextRecord->PC = (ULONG_PTR)fault_next;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void faulting(const char *name, int get, int set, int times)
{
    struct count c = {0};
    HANDLE t;
    int i;
    LONG all;
    void *h = AddVectoredExceptionHandler(1, skip);
    what = (FARPROC)read_nowhere;
    faults = 0;
    t = start(spins);
    for (i = 0; i < times; i++) {
        if (get) once(t, &c, set, 0, 0);
        else { SuspendThread(t); ResumeThread(t); }
        if (i % 16 == 0) SwitchToThread();
    }
    finish(t);
    all = rounds - faults;
    RemoveVectoredExceptionHandler(h);
    tell(name, &c);
    say(name, "lost=%ld", all);
}

// 一直停在断点上、由向量化异常处理跳过去的线程。处理器停下时已经越过 int3，漏掉的不会再停一次
static LONG CALLBACK step_over(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_BREAKPOINT) return EXCEPTION_CONTINUE_SEARCH;
    InterlockedIncrement(&faults);
    e->ContextRecord->PC++;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void break_here(void) { __asm__ volatile("int3"); }
static void breaking(const char *name, int get, int set, int gap, int times)
{
    struct count c = {0};
    HANDLE t;
    int i, j;
    void *h = AddVectoredExceptionHandler(1, step_over);
    what = (FARPROC)break_here;
    faults = 0;
    t = start(spins);
    for (i = 0; i < times; i++) {
        if (get) once(t, &c, set, 0, 0);
        else { SuspendThread(t); ResumeThread(t); }
        for (j = 0; j < gap; j++) YieldProcessor();
        if (i % 16 == 0) SwitchToThread();
    }
    finish(t);
    RemoveVectoredExceptionHandler(h);
    tell(name, &c);
    say(name, "lost=%ld", rounds - faults);
}

// 刚开始跑的：几千条马上返回的线程，隔一小会儿取一次
static void newborn(const char *name, int suspend, int times)
{
    int i, j, gone = 0, other = 0, bad = 0, codes = 0, stuck = 0;
    DWORD last = 0;
    ULONGLONG slowest = 0;
    for (i = 0; i < times; i++) {
        CONTEXT now;
        ULONGLONG before;
        DWORD code = 0;
        HANDLE t = CreateThread(NULL, 0, over, NULL, 0, NULL);
        for (j = 0; j < (i % 97) * 40; j++) YieldProcessor();
        memset(&now, 0, sizeof now);
        now.ContextFlags = CONTEXT_FULL;
        before = GetTickCount64();
        if (suspend) SuspendThread(t);
        if (!GetThreadContext(t, &now)) { if (GetLastError() == ERROR_GEN_FAILURE) gone++; else other++, last = GetLastError(); }
        else bad += !now.PC || !now.STACK;
        if (suspend) ResumeThread(t);
        before = GetTickCount64() - before;
        if (before > slowest) slowest = before;
        if (WaitForSingleObject(t, 20000)) stuck++;
        GetExitCodeThread(t, &code);
        codes += code != 7;
        CloseHandle(t);
    }
    say(name, "stuck=%d pc_or_sp_is_0=%d wrong_code=%d within_a_second=%d", stuck, bad, codes, slowest < 1000);
    // 正结束着的取不了：64 位都答 31，32 位还有别的
    say(name, "info_gone=%d other=%d last=%lu slowest=%d", gone, other, last, (int)slowest);
}

// 在系统叫的窗口过程里一直进出系统调用
static LRESULT CALLBACK procedure(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_ENABLE) { spin(); return 0; }
    return DefWindowProcW(w, m, a, b);
}
static DWORD WINAPI inside(void *none)
{
    WNDCLASSW c = {0};
    HWND w;
    (void)none;
    where_is_my_stack();
    c.lpfnWndProc = procedure, c.hInstance = GetModuleHandleW(NULL), c.lpszClassName = L"stopping";
    RegisterClassW(&c);
    w = CreateWindowExW(0, L"stopping", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
    EnableWindow(w, FALSE);
    DestroyWindow(w);
    return 0;
}

// 一遍遍叫一个要系统回调窗口过程的函数：回调里带着结果回去（NtCallbackReturn），不回到原处
static HWND window;
static volatile LONG told;
static LRESULT CALLBACK counts(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_ENABLE) { told++; return 0; }
    return DefWindowProcW(w, m, a, b);
}
static void enable_twice(void) { EnableWindow(window, FALSE); EnableWindow(window, TRUE); }
static DWORD WINAPI calls_back(void *none)
{
    WNDCLASSW c = {0};
    (void)none;
    where_is_my_stack();
    c.lpfnWndProc = counts, c.hInstance = GetModuleHandleW(NULL), c.lpszClassName = L"counts";
    RegisterClassW(&c);
    window = CreateWindowExW(0, L"counts", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
    told = 0;
    spin();
    DestroyWindow(window);
    return 0;
}

// 一遍遍给自己排一个调用、马上跑掉
static volatile LONG ran;
static void CALLBACK runs(ULONG_PTR none) { (void)none; ran++; }
static void queue_and_run(void) { QueueUserAPC(runs, GetCurrentThread(), 0); SleepEx(0, TRUE); }

static void through(const char *name, void (*function)(void), LPTHREAD_START_ROUTINE thread, volatile LONG *done, int each)
{
    struct count c = {0};
    HANDLE t;
    int i;
    what = (FARPROC)function;
    ran = 0;
    t = start(thread);
    for (i = 0; i < 4000; i++) once(t, &c, 1, 0, 0);
    finish(t);
    tell(name, &c);
    say(name, "lost=%ld", rounds * each - *done);
}

// 同一样，该留着的寄存器全看：取到的有没有串位，调用回来以后还是不是自己的
static void queued_registers(const char *name, int set, DWORD most)
{
    int wrong = 0, failed = 0, i;
    unsigned seed = 1;
    DWORD began;
    HANDLE t;
    for (i = 0; i < (int)(sizeof marks / sizeof marks[0]); i++) marks[i] = (0x5a5a0001u + (unsigned)i) * (sizeof marks[0] == 8 ? 0x100000001ull : 1);
    what = (FARPROC)queue_and_run;
    ran = 0, mixed = 0;
    t = start(spins_all);
    began = GetTickCount();
    while (GetTickCount() - began < most) {
        CONTEXT now;
        volatile unsigned j;
        seed = seed * 1103515245 + 12345;
        for (j = 0; j < seed >> 20; j++) { }
        memset(&now, 0, sizeof now);
        now.ContextFlags = CONTEXT_FULL;
        SuspendThread(t);
        if (!GetThreadContext(t, &now)) failed++;
        else {
            wrong += misplaced(&now);
            if (set) failed += !SetThreadContext(t, &now);
        }
        ResumeThread(t);
    }
    finish(t);
    say(name, "failed=%d misplaced=%d broken=%ld which=%lx lost=%ld", failed, wrong, broken, mixed, rounds - ran);
}

static int by_time(const void *a, const void *b) { double d = *(const double *)a - *(const double *)b; return d < 0 ? -1 : d > 0; }

int main(int argc, char **argv)
{
    ntdll = GetModuleHandleW(L"ntdll.dll");
    if (wanted(argc, argv, "newborn")) { newborn("newborn", 0, 4000); newborn("newborn_suspended", 1, 4000); }
    if (wanted(argc, argv, "faulting")) { faulting("faulting", 0, 0, 6000); faulting("faulting_get", 1, 0, 3000); faulting("faulting_put_back", 1, 1, 3000); }
    if (wanted(argc, argv, "breaking")) { breaking("breaking", 0, 0, 0, 4000); breaking("breaking_now_and_then", 0, 0, 3000, 4000); breaking("breaking_put_back", 1, 1, 0, 3000); }
    if (wanted(argc, argv, "calling")) {
        calling("calling_yield", "NtYieldExecution", 0, 4000);
        calling("calling_yield_put_back", "NtYieldExecution", 1, 4000);
        calling("calling_processor", "NtGetCurrentProcessorNumber", 1, 4000);
        calling("calling_nothing", "RtlGetCurrentPeb", 1, 4000);
    }
    if (wanted(argc, argv, "inside")) {
        struct count c = {0};
        HANDLE t;
        int i;
        what = GetProcAddress(ntdll, "NtYieldExecution");
        t = start(inside);
        for (i = 0; i < 3000; i++) once(t, &c, 1, 1, 0);
        finish(t);
        tell("inside_a_window_procedure", &c);
    }
    if (wanted(argc, argv, "returning")) through("returning_put_back", enable_twice, calls_back, &told, 2);
    if (wanted(argc, argv, "queued")) through("queued_put_back", queue_and_run, spins, &ran, 1);
    if (wanted(argc, argv, "registers")) { queued_registers("registers_queued", 0, 4000); queued_registers("registers_queued_put_back", 1, 4000); }
    if (wanted(argc, argv, "full")) {
        HANDLE t = start(sleeps);
        CONTEXT now;
        DWORD code = 0, n = 0;
        BOOL got, set;
        while (SuspendThread(t) != (DWORD)-1) n++;
        code = GetLastError();
        memset(&now, 0, sizeof now);
        now.ContextFlags = CONTEXT_FULL;
        got = GetThreadContext(t, &now);
        set = SetThreadContext(t, &now);
        say("full", "suspended=%lu then=%lu get=%d set=%d", n, code, got, set);
        n = ResumeThread(t);
        got = GetThreadContext(t, &now);
        say("full_less_one", "was=%lu get=%d", n, got);
    }
    if (wanted(argc, argv, "over")) {
        HANDLE t = CreateThread(NULL, 0, over, NULL, 0, NULL);
        CONTEXT now;
        BOOL got;
        DWORD e;
        WaitForSingleObject(t, INFINITE);
        memset(&now, 0, sizeof now);
        now.ContextFlags = CONTEXT_FULL;
        SetLastError(0), got = GetThreadContext(t, &now), e = GetLastError();
        say("over_get", "%d %lu", got, e);
        GetThreadContext(GetCurrentThread(), &now);
        SetLastError(0), got = SetThreadContext(t, &now), e = GetLastError();
        say("over_set", "%d %lu", got, e);
        SetLastError(0), e = SuspendThread(t);
        say("over_suspend", "%ld %lu", (long)e, GetLastError());
    }
    if (wanted(argc, argv, "asleep")) {
        static double took[501];
        LARGE_INTEGER f, a, b;
        struct count c = {0};
        HANDLE t = start(sleeps);
        int i;
        Sleep(20);
        QueryPerformanceFrequency(&f);
        for (i = 0; i < 501; i++) {
            QueryPerformanceCounter(&a);
            once(t, &c, 0, 0, 0);
            QueryPerformanceCounter(&b);
            took[i] = (double)(b.QuadPart - a.QuadPart) * 1e6 / (double)f.QuadPart;
        }
        qsort(took, 501, sizeof took[0], by_time);
        tell("asleep", &c);
        say("asleep_soon", "median_under_a_millisecond=%d", took[250] < 1000);
        say("asleep_soon", "info_median=%.0f most=%.0f", took[250], took[500]);
    }
    say("END", "ok");
    return 0;
}
