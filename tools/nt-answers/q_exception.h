/* SPDX-License-Identifier: MIT
 * 异常怎么交给程序（ADR 0145：底座写异常以前，先让真 Windows 答）。只在整卷里问。
 * 依据都是公开文档：「AddVectoredExceptionHandler」「AddVectoredContinueHandler」「EXCEPTION_RECORD」「EXCEPTION_POINTERS」
 * 「CONTEXT」「RaiseException」「SetUnhandledExceptionFilter」「Thread Stack Size」，状态码见 [MS-ERREF] 的 NTSTATUS 表。
 *
 * 做法：用一条指令出错，处理函数记下看到的东西，把指令指针挪到下一条再接着执行（EXCEPTION_CONTINUE_EXECUTION）。
 * 出错那条指令前后的地址用汇编里的标号取，不靠猜指令有多长。地址本身每次不一样，答案只写「差多少」「对不对」。 */

#ifdef _WIN64
#define PC(c) ((c)->Rip)
#define SP(c) ((c)->Rsp)
#define BX(c) ((c)->Rbx)
#define DX(c) ((c)->Rdx)
#define CX "%%rcx"
#define MARK "lea 1f(%%rip), %%rax\n\tmov %%rax, %1\n\tlea 2f(%%rip), %%rax\n\tmov %%rax, %2\n\t"
#define SETUP "mov $0x7e57, %%ebx\n\txor %%edx, %%edx\n\tmov %3, %%rcx\n"
#define TAKE "mov %%rdx, %0"
/* 文档「CONTEXT (winnt.h)」：CONTEXT_AMD64 加上 CONTROL、INTEGER、SEGMENTS、FLOATING_POINT、DEBUG_REGISTERS；别的位（XSTATE 这类）看处理器 */
#define FLAG_BITS 0x10001F
#else
#define PC(c) ((c)->Eip)
#define SP(c) ((c)->Esp)
#define BX(c) ((c)->Ebx)
#define DX(c) ((c)->Edx)
#define CX "%%ecx"
#define MARK "movl $1f, %1\n\tmovl $2f, %2\n\t"
#define SETUP "mov $0x7e57, %%ebx\n\txor %%edx, %%edx\n\tmov %3, %%ecx\n"
#define TAKE "mov %%edx, %0"
/* CONTEXT_i386 加上 CONTROL、INTEGER、SEGMENTS、FLOATING_POINT、DEBUG_REGISTERS、EXTENDED_REGISTERS */
#define FLAG_BITS 0x1003F
#endif

/* 出错那条指令的地址、下一条的地址（汇编里填）；ex_next 不是 0 说明这次是我们故意的 */
static volatile ULONG_PTR ex_insn, ex_next;
static volatile int ex_call; /* 这次是 call 到不能执行的页：接着执行时照 ret 弹回 */
static struct {
    LONG hits;
    DWORD code, flags, params;
    ULONG_PTR info0, info1, address, pc;
    int bx, below, rec_on_stack, ctx_on_stack, ctx_align, nested, ret_ok;
    DWORD ctx_flags;
} ex;

static LONG CALLBACK on_exception(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord; CONTEXT *c = e->ContextRecord; volatile char here = 0;
    ULONG_PTR sp;

    if (!ex_next || r->ExceptionCode == 0x80000001) return EXCEPTION_CONTINUE_SEARCH;
    sp = SP(c);
    ex.hits++; ex.code = r->ExceptionCode; ex.flags = r->ExceptionFlags; ex.params = r->NumberParameters;
    ex.info0 = r->NumberParameters > 0 ? r->ExceptionInformation[0] : 99;
    ex.info1 = r->NumberParameters > 1 ? r->ExceptionInformation[1] : 0;
    ex.address = (ULONG_PTR)r->ExceptionAddress; ex.pc = PC(c);
    ex.bx = BX(c) == 0x7e57;
    /* 记录和上下文放在哪：出错的那个栈上、出错时的栈顶以下、处理函数自己的栈帧以上 */
    ex.below = (ULONG_PTR)&here < sp;
    ex.rec_on_stack = (ULONG_PTR)r > (ULONG_PTR)&here && (ULONG_PTR)r < sp;
    ex.ctx_on_stack = (ULONG_PTR)c > (ULONG_PTR)&here && (ULONG_PTR)c < sp;
    ex.ctx_align = (int)((ULONG_PTR)c & 0xf);
    ex.nested = r->ExceptionRecord != NULL;
    ex.ctx_flags = c->ContextFlags & FLAG_BITS;
    DX(c) = 0x5a5a; /* 改了的寄存器接着执行时生效没有 */
    if (ex_call) {
        ex.ret_ok = *(ULONG_PTR *)sp == ex_next;
        PC(c) = *(ULONG_PTR *)sp; SP(c) = sp + sizeof(void *);
    } else {
        PC(c) = ex_next;
    }
    ex_next = 0;
    return EXCEPTION_CONTINUE_EXECUTION;
}

/* 每种用一条指令出错。出错前 ebx=0x7e57、edx=0、ecx=参数，再执行 before；接着执行后取 edx，看处理函数改的值进来没有 */
#define FAULT_AFTER(before, text, arg) \
    __asm__ volatile(MARK SETUP before "1:\t" text "\n2:\n\t" TAKE \
                     : "=r"(dx), "=m"(ex_insn), "=m"(ex_next) : "r"(arg) : "eax", "ebx", "ecx", "edx", "memory")
#define FAULT(text, arg) FAULT_AFTER("", text, arg)
enum { EX_READ, EX_WRITE, EX_CALL, EX_DIVIDE, EX_BREAK, EX_ILLEGAL, EX_PRIVILEGED, EX_OVERFLOW, EX_CONTROL, EX_MSR };
static ULONG_PTR fault(int kind, void *at)
{
    ULONG_PTR dx = 0;
    memset(&ex, 0, sizeof(ex)); ex_call = kind == EX_CALL;
    switch (kind) {
    case EX_READ: FAULT("movb (" CX "), %%al", at); break;
    case EX_WRITE: FAULT("movb $1, (" CX ")", at); break;
    case EX_CALL: FAULT("call *" CX, at); break;
    case EX_DIVIDE: FAULT("divl %%ecx", at); break;
    case EX_BREAK: FAULT("int3", at); break;
    case EX_ILLEGAL: FAULT("ud2", at); break;
    case EX_PRIVILEGED: FAULT("hlt", at); break;
    /* 商放不下：-2^31 除以 -1（Intel 手册卷 2「IDIV」：和除以零一样是 #DE） */
    case EX_OVERFLOW: FAULT_AFTER("mov $0x80000000, %%eax\n\tmov $-1, %%edx\n\t", "idivl %%ecx", at); break;
    /* 读控制寄存器 cr0、读 MSR：Intel 手册卷 3「Privileged Instructions」里的，不在 0 级执行就是 #GP(0) */
    case EX_CONTROL: FAULT(".byte 0x0f, 0x20, 0xc0", at); break;
    case EX_MSR: FAULT(".byte 0x0f, 0x32", at); break;
    }
    ex_call = 0;
    return dx;
}
/* address、pc：异常记录里出错的地址、上下文里的指令指针，各比出错的那条指令（跳进去的那一页）多多少 */
#define SAY_FAULT(id, at, from) \
    SAY(id, "hits=%ld code=%08lX flags=%lx params=%lu info0=%llx at_ok=%d address=%llx pc=%llx", (long)ex.hits, (unsigned long)ex.code, \
        (unsigned long)ex.flags, (unsigned long)ex.params, HEX(ex.info0), ex.info1 == (ULONG_PTR)(at), HEX(ex.address - (from)), HEX(ex.pc - (from)))

/* RaiseException 交过来的；还有处理函数的先后 */
static volatile char ex_order[8];
static volatile int ex_order_n;
static void order(char who) { if (ex_order_n < 7) ex_order[ex_order_n++] = who; }
static LONG CALLBACK on_raise(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord; DWORD i;
    if (r->ExceptionCode != 0xE0001234) return EXCEPTION_CONTINUE_SEARCH;
    ex.hits++; ex.flags = r->ExceptionFlags; ex.params = r->NumberParameters; ex.nested = r->ExceptionRecord != NULL;
    ex.info0 = 0; for (i = 0; i < r->NumberParameters && i < 15; i++) ex.info0 = ex.info0 * 3 + r->ExceptionInformation[i];
    return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK first_says_search(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == 0xE0001235) order('B'); return EXCEPTION_CONTINUE_SEARCH; }
static LONG CALLBACK last_says_continue(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != 0xE0001235) return EXCEPTION_CONTINUE_SEARCH;
    order('A'); return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK continue_handler(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == 0xE0001235) order('C'); return EXCEPTION_CONTINUE_SEARCH; }
/* 第三十三批：「继续」的处理函数里排在前面的说接着执行，后面的还问不问 */
static LONG CALLBACK says_continue(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != 0xE0001236) return EXCEPTION_CONTINUE_SEARCH;
    order('A'); return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK continue_says_continue(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != 0xE0001236) return EXCEPTION_CONTINUE_SEARCH;
    order('C'); return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK continue_says_search(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == 0xE0001236) order('D'); return EXCEPTION_CONTINUE_SEARCH; }

/* 栈用完：开一条线程一直往下递归。处理函数记下数，换到一块备用的栈上，等主线程查完那几页再结束这条线程。
 * 「保底」见文档「SetThreadStackGuarantee」：栈用完时还留多少给处理异常用 */
static struct { LONG hits; DWORD code, params; ULONG_PTR info0, at, limit, base, fault_sp, handler_sp; } deep_ex;
static __attribute__((aligned(16))) char spare_stack[0x4000];
static HANDLE deep_done, deep_checked;
static void WINAPI wait_then_leave(void) { SetEvent(deep_done); WaitForSingleObject(deep_checked, 10000); ExitThread(0x77); }
static LONG CALLBACK on_overflow(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord; CONTEXT *c = e->ContextRecord; NT_TIB *tib = (NT_TIB *)NtCurrentTeb();

    if (r->ExceptionCode != 0xC00000FD) return EXCEPTION_CONTINUE_SEARCH;
    deep_ex.hits++; deep_ex.code = r->ExceptionCode; deep_ex.params = r->NumberParameters;
    deep_ex.info0 = r->NumberParameters > 0 ? r->ExceptionInformation[0] : 99;
    deep_ex.at = r->NumberParameters > 1 ? r->ExceptionInformation[1] : 0;
    deep_ex.limit = (ULONG_PTR)tib->StackLimit; deep_ex.base = (ULONG_PTR)tib->StackBase;
    /* 只给 answers.exe machine 看（不算答案）：出事时栈到哪了，处理函数开始跑时栈到哪了 */
    deep_ex.fault_sp = SP(c); deep_ex.handler_sp = (ULONG_PTR)&r;
    SP(c) = (ULONG_PTR)(spare_stack + sizeof(spare_stack) - 0x108); /* 像刚被 call 进来：栈顶再往下 8 是返回地址的位置 */
    PC(c) = (ULONG_PTR)wait_then_leave;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static volatile int deep_on = 1; /* 编译器看不出递归会停，免得它报「无限递归」或者改成循环 */
static int deep(int n)
{
    volatile char pad[0x400];
    pad[0] = (char)n;
    return deep_on ? deep(n + 1) + pad[0] : pad[0];
}
static DWORD WINAPI deep_thread(void *guarantee)
{
    ULONG g = (ULONG)(ULONG_PTR)guarantee;
    if (g && !SetThreadStackGuarantee(&g)) return 0x55;
    return (DWORD)deep(0);
}
static DWORD WINAPI guarantee_of_new_thread(void *set)
{
    ULONG g = (ULONG)(ULONG_PTR)set;
    if (g && !SetThreadStackGuarantee(&g)) return 0xeeeeeeee;
    g = 0;
    return SetThreadStackGuarantee(&g) ? g : 0xffffffff;
}
static DWORD guarantee_in_thread(ULONG set)
{
    HANDLE t = CreateThread(NULL, 0, guarantee_of_new_thread, (void *)(ULONG_PTR)set, 0, NULL); DWORD g = 0;
    if (t) { WaitForSingleObject(t, 10000); GetExitCodeThread(t, &g); CloseHandle(t); }
    return g;
}
/* 开一条预留 reserve 的线程把栈用完；答：报了几次、报的什么、报的地址和当时的 StackLimit 离预留的底各几页、线程的退出码；
 * 再从底往上 8 页各是什么样（r 只预留，c 能读写，g 保护页，x 别的） */
struct overflow { ULONG_PTR fault_left, limit_left; int reserve_ok; DWORD exit; char pages[9]; };
static struct overflow overflow(SIZE_T reserve, ULONG guarantee)
{
    struct overflow o; HANDLE t; MEMORY_BASIC_INFORMATION m; ULONG_PTR bottom = 0; int i;

    memset(&o, 0, sizeof(o)); memset(o.pages, '-', 8); memset(&deep_ex, 0, sizeof(deep_ex));
    ResetEvent(deep_done); ResetEvent(deep_checked);
    t = CreateThread(NULL, reserve, deep_thread, (void *)(ULONG_PTR)guarantee, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    if (!t) return o;
    if (WaitForSingleObject(deep_done, 10000) == WAIT_OBJECT_0 && VirtualQuery((void *)deep_ex.limit, &m, sizeof(m))) {
        bottom = (ULONG_PTR)m.AllocationBase;
        o.reserve_ok = deep_ex.base - bottom == reserve;
        o.fault_left = (deep_ex.at & ~(ULONG_PTR)0xfff) - bottom; o.limit_left = deep_ex.limit - bottom;
        for (i = 0; i < 8; i++) {
            if (!VirtualQuery((char *)bottom + i * 0x1000, &m, sizeof(m))) continue;
            o.pages[i] = m.State == MEM_RESERVE ? 'r' : m.State != MEM_COMMIT ? '?' : m.Protect & PAGE_GUARD ? 'g' : m.Protect == PAGE_READWRITE ? 'c' : 'x';
        }
    }
    SetEvent(deep_checked);
    WaitForSingleObject(t, 10000); GetExitCodeThread(t, &o.exit); CloseHandle(t);
    return o;
}

/* 没人接的异常（子进程 probe.exe crash 里）：顶层的过滤函数说「执行处理」，进程就结束，退出码是什么。
 * 不问没装过滤函数的：那要看机器上错误报告怎么设，CI 上可能卡住 */
static LONG WINAPI top_filter(EXCEPTION_POINTERS *e) { (void)e; return EXCEPTION_EXECUTE_HANDLER; }
static int crash(void)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    SetUnhandledExceptionFilter(top_filter);
    RaiseException(0xE0000042, 0, 0, NULL);
    return 1;
}
static ULONG crash_exit_code(void)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH + 32]; STARTUPINFOW si; PROCESS_INFORMATION pi; ULONG code;

    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH + 32, L"\"%ls\" crash", exe);
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 0xffffffff;
    CloseHandle(pi.hThread);
    code = exit_code(pi.hProcess);
    TerminateProcess(pi.hProcess, 1); /* 10 秒还没结束（exit_code 答 103）也别留着 */
    CloseHandle(pi.hProcess);
    return code;
}

/* 栈用完：STATUS_STACK_OVERFLOW 只报一次，报的时候离预留的底还有几页。在子进程 probe.exe overflow 里跑（ADR 0153） */
static void q_overflow(void)
{
    PVOID handler; struct overflow o;

    handler = AddVectoredExceptionHandler(1, on_overflow);
    deep_done = CreateEventW(NULL, TRUE, FALSE, NULL); deep_checked = CreateEventW(NULL, TRUE, FALSE, NULL);
    o = overflow(0x40000, 0);
    SAY("exception/stack_overflow", "hits=%ld code=%08lX params=%lu info0=%llx fault_left=%llx limit_left=%llx exit=%lx", (long)deep_ex.hits,
        (unsigned long)deep_ex.code, (unsigned long)deep_ex.params, HEX(deep_ex.info0), HEX(o.fault_left), HEX(o.limit_left), (unsigned long)o.exit);
    SAY("exception/stack_overflow_pages", "reserve_ok=%d pages=%s", o.reserve_ok, o.pages);
    /* 预留的大小不同、改过保底时，报的地方变不变 */
#define OVERFLOW(id, reserve, guarantee) do { o = overflow(reserve, guarantee); \
        SAY(id, "hits=%ld fault_left=%llx limit_left=%llx exit=%lx reserve_ok=%d pages=%s", (long)deep_ex.hits, HEX(o.fault_left), HEX(o.limit_left), \
            (unsigned long)o.exit, o.reserve_ok, o.pages); } while (0)
    OVERFLOW("exception/stack_overflow_64k", 0x10000, 0);
    OVERFLOW("exception/stack_overflow_1m", 0x100000, 0);
    OVERFLOW("exception/stack_overflow_guarantee_8k", 0x40000, 0x2000);
    OVERFLOW("exception/stack_overflow_guarantee_20k", 0x40000, 0x5000);
    OVERFLOW("exception/stack_overflow_guarantee_odd", 0x40000, 0x2345);
    /* 比 64 位不设时的 2 页还小：是取大的那个，还是照设的来 */
    OVERFLOW("exception/stack_overflow_guarantee_4k", 0x40000, 0x1000);
    RemoveVectoredExceptionHandler(handler);
    CloseHandle(deep_done); CloseHandle(deep_checked);
}
/* 系统开着哪些扩展寄存器（文档「GetEnabledXStateFeatures」），位和 XCR0 的一样：第 17、18 位是 AMX 的 tile 配置和
 * tile 数据（Intel 手册卷 1 第 13 章「Managing State Using the XSAVE Feature Set」） */
#define XSTATE_AMX 0x60000ull
static ULONG64 enabled_xstate(void)
{
    DWORD64 (WINAPI *features)(void) = (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "GetEnabledXStateFeatures");
    return features ? features() : 0;
}
/* 开子进程 probe.exe overflow，把它答的原样抄过来（去掉 \r），答子进程的退出码 */
static ULONG overflow_in_child(void)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH + 32]; STARTUPINFOW si; PROCESS_INFORMATION pi; SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE };
    HANDLE rd, wr; char buf[4096]; DWORD n, i, code = 0xffffffff;

    if (!CreatePipe(&rd, &wr, &sa, 0)) return 0xfffffffe;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si); si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr; si.hStdError = GetStdHandle(STD_ERROR_HANDLE); si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH + 32, L"\"%ls\" overflow", exe);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { CloseHandle(rd); CloseHandle(wr); return 0xffffffff; }
    CloseHandle(wr); CloseHandle(pi.hThread);
    while (ReadFile(rd, buf, sizeof(buf), &n, NULL) && n)
        for (i = 0; i < n; i++) if (buf[i] != '\r') putchar(buf[i]);
    CloseHandle(rd);
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) TerminateProcess(pi.hProcess, 1);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    return code;
}

static void q_exception(void)
{
    void *handler = AddVectoredExceptionHandler(1, on_exception), *h1, *h2, *h3;
    char *page = take(0x2000, MEM_RESERVE | MEM_COMMIT), *reserved; ULONG old; SIZE_T n; void *at; ULONG_PTR dx, args[20];
    ULONG g; int i;

    /* 读一页只预留的：文档「EXCEPTION_RECORD」说第一个参数 0 是读、1 是写、8 是执行（DEP），第二个是地址 */
    reserved = take(0x10000, MEM_RESERVE);
    dx = fault(EX_READ, reserved + 0x10);
    SAY_FAULT("exception/read_reserved", reserved + 0x10, ex_insn);
    /* 怎么交过来的：记录和上下文在哪、带哪些寄存器、改了的寄存器接着执行时生效没有。这几样和是哪种异常无关，只问一次 */
    SAY("exception/delivery", "below=%d rec_on_stack=%d ctx_on_stack=%d ctx_align=%x nested=%d bx=%d flags=%lx changed_dx=%d", ex.below, ex.rec_on_stack,
        ex.ctx_on_stack, ex.ctx_align, ex.nested, ex.bx, (unsigned long)ex.ctx_flags, dx == 0x5a5a);
    give(reserved);
    /* 写只读的页：写完以后那页还是只读 */
    at = page + 0x1000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old);
    fault(EX_WRITE, page + 0x1000);
    SAY_FAULT("exception/write_readonly", page + 0x1000, ex_insn);
    SAY("exception/write_readonly_after", "prot=%lx value=%d", prot_of(page + 0x1000), page[0x1000]);
    /* 跳进不能执行的页（DEP）：出错的地址就是那一页，接着执行时照 ret 弹回去 */
    at = page; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
    page[0] = (char)0xc3;
    fault(EX_CALL, page);
    SAY_FAULT("exception/call_no_execute", page, (ULONG_PTR)page);
    SAY("exception/call_no_execute_return", "ret_ok=%d", ex.ret_ok);
    give(page);
    /* 除以零、断点、坏指令、特权指令：状态码、参数，出错的地址和指令指针各指在哪。后三道（ADR 0191）：除法的商放不下，
     * 另两种特权指令（Rosetta 报的信号和 hlt 不一样） */
    fault(EX_DIVIDE, NULL); SAY_FAULT("exception/divide_by_zero", 0, ex_insn);
    fault(EX_BREAK, NULL); SAY_FAULT("exception/breakpoint", 0, ex_insn);
    fault(EX_ILLEGAL, NULL); SAY_FAULT("exception/illegal_instruction", 0, ex_insn);
    fault(EX_PRIVILEGED, NULL); SAY_FAULT("exception/privileged_instruction", 0, ex_insn);
    fault(EX_OVERFLOW, (void *)-1); SAY_FAULT("exception/divide_overflow", 0, ex_insn);
    fault(EX_CONTROL, NULL); SAY_FAULT("exception/privileged_control_register", 0, ex_insn);
    fault(EX_MSR, NULL); SAY_FAULT("exception/privileged_msr", 0, ex_insn);
    RemoveVectoredExceptionHandler(handler);

    /* RaiseException：参数原样带到，处理函数说接着执行就从 RaiseException 返回 */
    handler = AddVectoredExceptionHandler(1, on_raise);
    for (i = 0; i < 20; i++) args[i] = (ULONG_PTR)(i + 1);
    memset(&ex, 0, sizeof(ex));
    RaiseException(0xE0001234, 0, 2, args);
    SAY("exception/raise", "hits=%ld flags=%lx params=%lu sum=%llx nested=%d", (long)ex.hits, (unsigned long)ex.flags, (unsigned long)ex.params, HEX(ex.info0), ex.nested);
    /* 参数多于 15 个（EXCEPTION_MAXIMUM_PARAMETERS）：文档说按 15 个算 */
    memset(&ex, 0, sizeof(ex));
    RaiseException(0xE0001234, 0, 20, args);
    SAY("exception/raise_too_many", "hits=%ld params=%lu sum=%llx", (long)ex.hits, (unsigned long)ex.params, HEX(ex.info0));
    /* 文档说标志是 0 或 EXCEPTION_NONCONTINUABLE（1）：给了别的位，处理函数看到的是什么 */
    memset(&ex, 0, sizeof(ex));
    RaiseException(0xE0001234, 0x10, 0, NULL);
    SAY("exception/raise_other_flag", "hits=%ld flags=%lx", (long)ex.hits, (unsigned long)ex.flags);
    RemoveVectoredExceptionHandler(handler);

    /* 先后：后加、排在最前的先问；有人说接着执行以后，再问「继续」的处理函数 */
    ex_order_n = 0; memset((void *)ex_order, 0, sizeof(ex_order));
    h1 = AddVectoredExceptionHandler(0, last_says_continue);
    h2 = AddVectoredExceptionHandler(1, first_says_search);
    h3 = AddVectoredContinueHandler(0, continue_handler);
    RaiseException(0xE0001235, 0, 0, NULL);
    SAY("exception/handler_order", "%s", (const char *)ex_order);
    RemoveVectoredExceptionHandler(h1); RemoveVectoredExceptionHandler(h2); RemoveVectoredContinueHandler(h3);
    ex_order_n = 0; memset((void *)ex_order, 0, sizeof(ex_order));
    h1 = AddVectoredExceptionHandler(1, says_continue);
    h2 = AddVectoredContinueHandler(1, continue_says_continue);
    h3 = AddVectoredContinueHandler(0, continue_says_search);
    RaiseException(0xE0001236, 0, 0, NULL);
    SAY("exception/continue_handler_stops", "%s", (const char *)ex_order);
    RemoveVectoredExceptionHandler(h1); RemoveVectoredContinueHandler(h2); RemoveVectoredContinueHandler(h3);

    /* 第三十三批：64 位上 RaiseException 交来的标志多了 0x80。直接叫 RtlRaiseException（文档「RtlRaiseException function」）
     * 看是不是它加的，程序给的别的标志它留不留（RaiseException 只留 EXCEPTION_NONCONTINUABLE，见 raise_other_flag） */
    { void (WINAPI *rtl_raise)(EXCEPTION_RECORD *) = (void (WINAPI *)(EXCEPTION_RECORD *))(void *)
          GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlRaiseException");
      EXCEPTION_RECORD r;
      handler = AddVectoredExceptionHandler(1, on_raise);
      memset(&r, 0, sizeof(r)); r.ExceptionCode = 0xE0001234; r.ExceptionAddress = (void *)rtl_raise;
      memset(&ex, 0, sizeof(ex));
      rtl_raise(&r);
      SAY("exception/rtl_raise", "hits=%ld flags=%lx", (long)ex.hits, (unsigned long)ex.flags);
      memset(&r, 0, sizeof(r)); r.ExceptionCode = 0xE0001234; r.ExceptionFlags = 0x10; r.ExceptionAddress = (void *)rtl_raise;
      memset(&ex, 0, sizeof(ex));
      rtl_raise(&r);
      SAY("exception/rtl_raise_other_flag", "hits=%ld flags=%lx", (long)ex.hits, (unsigned long)ex.flags);
      RemoveVectoredExceptionHandler(handler); }

    /* 栈用完的那几道在子进程里问（ADR 0153）：有的机器上交异常时栈不够，整个进程会被结束，只丢这一组 */
    { ULONG code = overflow_in_child(); /* 先跑完、把它答的抄过来，再打这一道 */
      ULONG64 xstate = enabled_xstate();
      /* 开着 AMX 的机器上，64 位的这组题真 Windows 自己就把子进程结束了（ADR 0187）：交异常要连 tile 寄存器一起放到栈上，
       * 默认的保底放不下。只有这一种情况说「这台答不了」，答题那边比的时候跳过这一组；没开 AMX 却崩了，照旧算答案变了 */
      if (code == 0xC00000FD && (xstate & XSTATE_AMX))
          SAY("exception/stack_overflow*", "not_on_this_machine xstate=%llx exit=%lx", HEX(xstate), (unsigned long)code);
      else SAY("exception/stack_overflow_process", "exit=%lx", code); }
    /* 保底是多少：给 0 就答现在的（文档「SetThreadStackGuarantee」）；设了以后再问 */
    g = 0;
    SAY("exception/stack_guarantee", "ok=%d main=%lx new_thread=%lx", SetThreadStackGuarantee(&g), g, (unsigned long)guarantee_in_thread(0));
    SAY("exception/stack_guarantee_after_set", "odd=%lx small=%lx", (unsigned long)guarantee_in_thread(0x2345), (unsigned long)guarantee_in_thread(0x1000));

    /* 没人接：顶层过滤函数说「执行处理」时进程的退出码 */
    SAY("exception/unhandled_with_filter", "exit=%lx", crash_exit_code());
}
