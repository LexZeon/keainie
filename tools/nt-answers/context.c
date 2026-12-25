// SPDX-License-Identifier: LGPL-2.1-or-later
// 一条线程的现场（GetThreadContext、SetThreadContext），两种位数各问一遍：各种 ContextFlags 各写哪几组；停在自己代码里的、停在系统
// 调用里的、自己的、还没跑的、别的进程的；换了还停着的再取是哪一份，换两次，恢复以后真的生不生效；放不进去的标志位、MXCSR 怎么处理；
// 64 位程序换 32 位程序的（Wow64GetThreadContext、Wow64SetThreadContext）；扩展寄存器（文档「Working with XState Context」）。
// 依据文档「CONTEXT structure」「GetThreadContext」「SetThreadContext」。跟着机器走的放 info_ 开头的行，不比。
// 编：gcc -O1 context.c（32 位的 i686-w64-mingw32-gcc）
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Context/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

// 一次只有一条线程用这几块：先照 in_ 把寄存器都放好，再转圈等 go（target 是空的）或者叫 target(args)，完了把寄存器都存进 out_
ULONG_PTR in_int[16], out_int[16], args[4], in_out_sp;
M128A in_xmm[16], out_xmm[16], kept_xmm[16];
DWORD in_mxcsr = 0x1f80, out_mxcsr, normal_mxcsr = 0x1f80;
WORD in_cw = 0x27f, out_cw, out_cs, out_ds, out_fs;
volatile DWORD go, up;
void *volatile target;
void hold(void);
extern char spin_from[], spin_to[], came_back[];

#ifdef _WIN64
enum { AX, CX, DX, BX, SP, BP, SI, DI, R8, R9, R10, R11, R12, R13, R14, R15, COUNT = 16, XMMS = 16 };
#define CTL CONTEXT_CONTROL
#define OTHER_ARCH 0x10007
#define PC Rip
#define STACK Rsp
#define MXCSR_OF(c) (c).MxCsr
#define CW_OF(c) (c).FltSave.ControlWord
#define XMM_OF(c) (c).FltSave.XmmRegisters
#define FLOATS CONTEXT_FLOATING_POINT
static DWORD64 *slot(CONTEXT *c, int i) { return &c->Rax + i; }
#define L(r, a) "movq " a "(%rip), %" r "\n"
#define T(r, a) "movq %" r ", " a "(%rip)\n"
__asm__(".text\n.globl hold\n.globl spin_from\n.globl spin_to\nhold:\n"
        "pushq %rbp\n pushq %rbx\n pushq %rdi\n pushq %rsi\n pushq %r12\n pushq %r13\n pushq %r14\n pushq %r15\n subq $0x28, %rsp\n"
        "movups %xmm6, kept_xmm+0x60(%rip)\n movups %xmm7, kept_xmm+0x70(%rip)\n movups %xmm8, kept_xmm+0x80(%rip)\n movups %xmm9, kept_xmm+0x90(%rip)\n"
        "movups %xmm10, kept_xmm+0xa0(%rip)\n movups %xmm11, kept_xmm+0xb0(%rip)\n movups %xmm12, kept_xmm+0xc0(%rip)\n movups %xmm13, kept_xmm+0xd0(%rip)\n"
        "movups %xmm14, kept_xmm+0xe0(%rip)\n movups %xmm15, kept_xmm+0xf0(%rip)\n"
        "movups in_xmm+0x10(%rip), %xmm1\n movups in_xmm+0x60(%rip), %xmm6\n movups in_xmm+0x70(%rip), %xmm7\n movups in_xmm+0xf0(%rip), %xmm15\n"
        "fninit\n fldcw in_cw(%rip)\n ldmxcsr in_mxcsr(%rip)\n movq %rsp, in_out_sp(%rip)\n"
        L("rbx", "in_int+24") L("rbp", "in_int+40") L("rsi", "in_int+48") L("rdi", "in_int+56")
        L("r12", "in_int+96") L("r13", "in_int+104") L("r14", "in_int+112") L("r15", "in_int+120")
        "cmpq $0, target(%rip)\n jne 2f\n"
        L("rax", "in_int") L("rcx", "in_int+8") L("rdx", "in_int+16") L("r8", "in_int+64") L("r9", "in_int+72") L("r10", "in_int+80") L("r11", "in_int+88")
        "movl $1, up(%rip)\nspin_from: cmpl $0, go(%rip)\n je spin_from\nspin_to: jmp 3f\n"
        "2:\n" L("rcx", "args") L("rdx", "args+8") L("r8", "args+16") L("r9", "args+24") "movl $1, up(%rip)\n callq *target(%rip)\n.globl came_back\ncame_back:\n3:\n"
        T("rax", "out_int") T("rcx", "out_int+8") T("rdx", "out_int+16") T("rbx", "out_int+24") T("rsp", "out_int+32") T("rbp", "out_int+40")
        T("rsi", "out_int+48") T("rdi", "out_int+56") T("r8", "out_int+64") T("r9", "out_int+72") T("r10", "out_int+80") T("r11", "out_int+88")
        T("r12", "out_int+96") T("r13", "out_int+104") T("r14", "out_int+112") T("r15", "out_int+120")
        "movups %xmm1, out_xmm+0x10(%rip)\n movups %xmm6, out_xmm+0x60(%rip)\n movups %xmm7, out_xmm+0x70(%rip)\n movups %xmm15, out_xmm+0xf0(%rip)\n"
        "fnstcw out_cw(%rip)\n stmxcsr out_mxcsr(%rip)\n movw %cs, out_cs(%rip)\n movw %ds, out_ds(%rip)\n movw %fs, out_fs(%rip)\n"
        "fninit\n ldmxcsr normal_mxcsr(%rip)\n movq in_out_sp(%rip), %rsp\n"
        "movups kept_xmm+0x60(%rip), %xmm6\n movups kept_xmm+0x70(%rip), %xmm7\n movups kept_xmm+0x80(%rip), %xmm8\n movups kept_xmm+0x90(%rip), %xmm9\n"
        "movups kept_xmm+0xa0(%rip), %xmm10\n movups kept_xmm+0xb0(%rip), %xmm11\n movups kept_xmm+0xc0(%rip), %xmm12\n movups kept_xmm+0xd0(%rip), %xmm13\n"
        "movups kept_xmm+0xe0(%rip), %xmm14\n movups kept_xmm+0xf0(%rip), %xmm15\n"
        "addq $0x28, %rsp\n popq %r15\n popq %r14\n popq %r13\n popq %r12\n popq %rsi\n popq %rdi\n popq %rbx\n popq %rbp\n ret\n");
static const int stays[] = {BX, BP, SI, DI, R12, R13, R14, R15};
static const int others[] = {AX, CX, DX, R8, R9, R10, R11};
#else
enum { DI, SI, BX, DX, CX, AX, BP, COUNT = 7, XMMS = 8 };
#define CTL CONTEXT_CONTROL
#define OTHER_ARCH 0x100007
#define PC Eip
#define STACK Esp
#define MXCSR_OF(c) (*(DWORD *)((c).ExtendedRegisters + 0x18))
#define CW_OF(c) ((c).FloatSave.ControlWord & 0xffff)
#define XMM_OF(c) ((M128A *)((c).ExtendedRegisters + 0xa0))
#define FLOATS (CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS)
static DWORD *slot(CONTEXT *c, int i) { return i == BP ? &c->Ebp : &c->Edi + i; }
#define L(r, a) "movl _" a ", %" r "\n"
#define T(r, a) "movl %" r ", _" a "\n"
__asm__(".text\n.globl _hold\n.globl _spin_from\n.globl _spin_to\n_hold:\n"
        "pushl %ebp\n pushl %ebx\n pushl %edi\n pushl %esi\n"
        "movups _in_xmm+0x10, %xmm1\n movups _in_xmm+0x60, %xmm6\n movups _in_xmm+0x70, %xmm7\n"
        "fninit\n fldcw _in_cw\n ldmxcsr _in_mxcsr\n movl %esp, _in_out_sp\n"
        L("edi", "in_int") L("esi", "in_int+4") L("ebx", "in_int+8") L("ebp", "in_int+24")
        "cmpl $0, _target\n jne 2f\n"
        L("edx", "in_int+12") L("ecx", "in_int+16") L("eax", "in_int+20")
        "movl $1, _up\n_spin_from: cmpl $0, _go\n je _spin_from\n_spin_to: jmp 3f\n"
        "2: cmpl $3, _args+12\n jne 4f\n pushl _args+8\n4: pushl _args+4\n pushl _args\n movl $1, _up\n calll *_target\n.globl _came_back\n_came_back:\n3:\n"
        T("edi", "out_int") T("esi", "out_int+4") T("ebx", "out_int+8") T("edx", "out_int+12") T("ecx", "out_int+16") T("eax", "out_int+20") T("ebp", "out_int+24")
        "movups %xmm1, _out_xmm+0x10\n movups %xmm6, _out_xmm+0x60\n movups %xmm7, _out_xmm+0x70\n"
        "fnstcw _out_cw\n stmxcsr _out_mxcsr\n movw %cs, _out_cs\n movw %ds, _out_ds\n movw %fs, _out_fs\n"
        "fninit\n ldmxcsr _normal_mxcsr\n movl _in_out_sp, %esp\n popl %esi\n popl %edi\n popl %ebx\n popl %ebp\n ret\n");
static const int stays[] = {BX, BP, SI, DI};
static const int others[] = {AX, CX, DX};
#endif
#define OF(a) (sizeof(a) / sizeof((a)[0]))
#define EVERY (CONTEXT_FULL | CONTEXT_SEGMENTS | CONTEXT_DEBUG_REGISTERS | FLOATS)

static CONTEXT c __attribute__((aligned(64)));
static LONG(WINAPI *wait_for)(HANDLE, BOOLEAN, LARGE_INTEGER *);

static int filled(const void *at, size_t size)
{
    for (size_t i = 0; i < size; i++)
        if (((const BYTE *)at)[i] != 0xcc) return 1;
    return 0;
}
#define FILLED(field) filled(&c.field, sizeof c.field)

static void never(void) { say("never", "跑到了"); }

// 停在系统调用里的 32 位线程，标志里的 PF、AF 是 64 位那边自己算过东西留下的，跟着栈在哪走：不看
static DWORD flags_of(int asleep) { return sizeof(void *) == 4 && asleep ? c.EFlags & ~0x14u : c.EFlags; }

// 五组各看几格：这一组一格也没写的打 kept。asleep 是停在系统调用里的（2 是自己的），调用里可以随便改的几个放 info_
static void show(const char *name, int asleep)
{
    char label[80], text[600];
    int n = 0;
    snprintf(label, sizeof label, "%s_control", name);
    if (!FILLED(PC) && !FILLED(STACK) && !FILLED(EFlags) && !FILLED(SegCs) && !FILLED(SegSs)) say(label, "kept");
    else {
        char *pc = (char *)(ULONG_PTR)c.PC;
        ULONG_PTR sp = (ULONG_PTR)c.STACK;
        say(label, "pc=%d sp=%d flags=%lx cs=%d ss=%d", asleep ? !(pc >= spin_from && pc < spin_to) && pc != NULL : pc >= spin_from && pc < spin_to,
            asleep ? sp < in_out_sp && sp > in_out_sp - 0x4000 : sp == in_out_sp, flags_of(asleep), c.SegCs != 0 && FILLED(SegCs), c.SegSs != 0 && FILLED(SegSs));
    }
    snprintf(label, sizeof label, "%s_integer", name);
    int any = 0;
    for (int i = 0; i < COUNT; i++)
#ifdef _WIN64
        if (i != SP)
#endif
            any |= filled(slot(&c, i), sizeof(ULONG_PTR));
    if (!any) say(label, "kept");
    else {
        for (size_t i = 0; i < OF(stays); i++) {
            // 32 位自己取自己的：ebp 是 kernelbase.dll 里那一层的
            if (sizeof(void *) == 4 && asleep == 2 && stays[i] == BP) n += snprintf(text + n, sizeof text - n, " -");
            else n += snprintf(text + n, sizeof text - n, " %llx", (ULONGLONG)*slot(&c, stays[i]));
        }
        say(label, "%s", text + 1);
        n = 0;
        for (size_t i = 0; i < OF(others); i++) n += snprintf(text + n, sizeof text - n, " %llx", (ULONGLONG)*slot(&c, others[i]));
        snprintf(label, sizeof label, "%s%s_volatile", asleep ? "info_" : "", name);
        say(label, "%s", text + 1);
    }
    snprintf(label, sizeof label, "%s_segments", name);
    if (!FILLED(SegDs) && !FILLED(SegEs) && !FILLED(SegFs) && !FILLED(SegGs)) say(label, "kept");
    else say(label, "%d%d%d%d", FILLED(SegDs), FILLED(SegEs), FILLED(SegFs), FILLED(SegGs));
    snprintf(label, sizeof label, "%s_float", name);
#ifdef _WIN64
    if (!FILLED(MxCsr) && !FILLED(FltSave)) say(label, "kept");
    else {
        say(label, "mxcsr=%lx,%lx cw=%x xmm6=%llx xmm15=%llx", c.MxCsr, c.FltSave.MxCsr, c.FltSave.ControlWord, XMM_OF(c)[6].Low, XMM_OF(c)[15].Low);
        snprintf(label, sizeof label, "%s%s_xmm1", asleep ? "info_" : "", name);
        say(label, "%llx", XMM_OF(c)[1].Low);
    }
#else
    if (!FILLED(FloatSave)) say(label, "kept");
    else say(label, "cw=%x", (int)CW_OF(c));
    snprintf(label, sizeof label, "%s_extended", name);
    if (!FILLED(ExtendedRegisters)) say(label, "kept");
    else {
        // 高 16 位里有几位跟着处理器走
        say(label, "mxcsr=%lx cw=%x xmm6=%llx", MXCSR_OF(c) & 0xffff, *(WORD *)c.ExtendedRegisters, XMM_OF(c)[6].Low);
        snprintf(label, sizeof label, "%s%s_xmm1", asleep ? "info_" : "", name);
        say(label, "%llx", XMM_OF(c)[1].Low);
    }
#endif
    snprintf(label, sizeof label, "%s_debug", name);
    if (!FILLED(Dr0) && !FILLED(Dr1) && !FILLED(Dr2) && !FILLED(Dr3) && !FILLED(Dr6) && !FILLED(Dr7)) say(label, "kept");
    else {
        // Dr6、Dr7 里有几位是处理器自己置的：只看断在哪几处、开了哪几处和各是什么条件
        say(label, "%s%llx %llx %llx %llx %llx %llx", c.Dr0 == (ULONG_PTR)never ? "never " : "", c.Dr0 == (ULONG_PTR)never ? 0 : (ULONGLONG)c.Dr0, (ULONGLONG)c.Dr1, (ULONGLONG)c.Dr2,
            (ULONGLONG)c.Dr3, (ULONGLONG)c.Dr6 & 0xf, (ULONGLONG)c.Dr7 & 0xffff00ff);
        snprintf(label, sizeof label, "info_%s_dr67", name);
        say(label, "%llx %llx", (ULONGLONG)c.Dr6, (ULONGLONG)c.Dr7);
    }
}

static BOOL get(HANDLE t, DWORD flags)
{
    memset(&c, 0xcc, sizeof c);
    c.ContextFlags = flags;
    SetLastError(0);
    return GetThreadContext(t, &c);
}
static void look(HANDLE t, const char *name, DWORD flags, int asleep)
{
    BOOL ok = get(t, flags);
    say(name, "%d error=%lu flags=%lx", ok, GetLastError(), c.ContextFlags);
    show(name, asleep);
}

// 各种 ContextFlags：成不成、答回来的 ContextFlags、写了哪几组
static void combinations(HANDLE t, const char *name)
{
    static const DWORD all[] = {CONTEXT_CONTROL & ~0xffffu, CONTEXT_CONTROL, CONTEXT_INTEGER, CONTEXT_SEGMENTS, CONTEXT_FLOATING_POINT, CONTEXT_DEBUG_REGISTERS,
        CONTEXT_CONTROL | CONTEXT_INTEGER, CONTEXT_FULL, CONTEXT_CONTROL | CONTEXT_FLOATING_POINT, EVERY, 0, 0xb, 0x1f, OTHER_ARCH, CONTEXT_FULL | 0x200000,
        CONTEXT_FULL | 0x80, CONTEXT_FULL | 0x40000000, CONTEXT_INTEGER | 0x40000000, CONTEXT_FULL | 0x80000000,
#ifdef __i386__
        CONTEXT_EXTENDED_REGISTERS, CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS,
#endif
    };
    for (size_t i = 0; i < OF(all); i++) {
        char label[80];
        BOOL ok = get(t, all[i]);
        DWORD error = GetLastError();
        snprintf(label, sizeof label, "%s_flags_%lx", name, all[i]);
        say(label, "%d error=%lu flags=%lx %s%s%s%s%s%s", ok, error, c.ContextFlags, FILLED(PC) || FILLED(STACK) || FILLED(EFlags) || FILLED(SegCs) || FILLED(SegSs) ? "c" : "-",
            filled(slot(&c, BX), sizeof(ULONG_PTR)) || filled(slot(&c, AX), sizeof(ULONG_PTR)) || filled(slot(&c, BP), sizeof(ULONG_PTR)) ? "i" : "-",
            FILLED(SegDs) || FILLED(SegGs) ? "s" : "-",
#ifdef _WIN64
            FILLED(FltSave) || FILLED(MxCsr) ? "f" : "-", "",
#else
            FILLED(FloatSave) ? "f" : "-", FILLED(ExtendedRegisters) ? "e" : "-",
#endif
            FILLED(Dr0) || FILLED(Dr7) ? "d" : "-");
    }
#ifdef __i386__
    get(t, CONTEXT_CONTROL);
    say(name, "bp_with_control=%d", FILLED(Ebp));
#endif
}

static void set(HANDLE t, const char *name, DWORD flags)
{
    c.ContextFlags = flags;
    SetLastError(0);
    BOOL ok = SetThreadContext(t, &c);
    say(name, "%d error=%lu", ok, GetLastError());
}
static void after(const char *name, int asleep)
{
    char text[600], label[80];
    int n = 0;
    for (size_t i = 0; i < OF(stays); i++) n += snprintf(text + n, sizeof text - n, " %llx", (ULONGLONG)out_int[stays[i]]);
    say(name, "%s", text + 1);
    n = 0;
    for (size_t i = 0; i < OF(others); i++) n += snprintf(text + n, sizeof text - n, " %llx", (ULONGLONG)out_int[others[i]]);
    snprintf(label, sizeof label, "%s%s_volatile", asleep ? "info_" : "", name);
    say(label, "%s", text + 1);
    snprintf(label, sizeof label, "%s_result", name);
    say(label, "%llx", (ULONGLONG)out_int[AX]);
    snprintf(label, sizeof label, "%s_float", name);
    say(label, "mxcsr=%lx cw=%x xmm6=%llx xmm7=%llx xmm15=%llx", out_mxcsr, out_cw, out_xmm[6].Low, out_xmm[7].Low, out_xmm[15].Low);
}

static void prepare(void *function)
{
    for (int i = 0; i < 16; i++) in_int[i] = (ULONG_PTR)0x1000 + i, in_xmm[i].Low = 0x2000 + i, in_xmm[i].High = 0x3000 + i;
#ifdef _WIN64
    for (int i = 0; i < 16; i++) in_int[i] |= 0x7700000000000000;
#endif
    in_mxcsr = 0x1fa0, in_cw = 0x7f;
    up = go = 0;
    memset(out_int, 0, sizeof out_int);
    target = function;
}
static DWORD WINAPI holds(void *p)
{
    (void)p;
    hold();
    return 5;
}

// 停着的：各种取法，再一样一样换，每换一样取一回全的
static void parked(const char *who, int asleep)
{
    char name[80];
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    prepare(asleep ? (void *)wait_for : NULL);
    args[0] = (ULONG_PTR)event, args[1] = 0, args[2] = 0, args[3] = 3;
    HANDLE t = CreateThread(NULL, 0, holds, NULL, 0, NULL);
    while (!up) Sleep(1);
    Sleep(50);
#define N(x) (snprintf(name, sizeof name, "%s_%s", who, x), name)
    // 没挂起的也能取（文档说取到的不可靠）：停在系统调用里的一直在那，看得准
    if (asleep) look(t, N("running"), EVERY, asleep);
    say(N("suspend"), "%lu", SuspendThread(t));
    combinations(t, who);
    look(t, N("first"), EVERY, asleep);

    // 只换整数：别的几格放的乱数不该进去
    memset(&c, 0xab, sizeof c);
    for (int i = 0; i < COUNT; i++) *slot(&c, i) = 0x4000 + i;
    set(t, N("set_integer"), CONTEXT_INTEGER);
    look(t, N("integer_set"), EVERY, asleep);
    // 再换一次，只有 bx 不一样
    *slot(&c, BX) = 0x5555;
    set(t, N("set_twice"), CONTEXT_INTEGER);
    look(t, N("twice_set"), CONTEXT_CONTROL | CONTEXT_INTEGER, asleep);

    // 只换控制：整数、浮点放乱数；标志能进去的有哪几位（TF 也在里面，看完马上换掉）
    get(t, CONTEXT_CONTROL);
    ULONG_PTR pc = (ULONG_PTR)c.PC, sp = (ULONG_PTR)c.STACK;
    DWORD flags = c.EFlags, cs = c.SegCs, ss = c.SegSs;
    memset(&c, 0xab, sizeof c);
    c.PC = pc, c.STACK = sp, c.EFlags = 0xffffffff, c.SegCs = 0x1234, c.SegSs = 0x5678;
#ifdef __i386__
    c.Ebp = 0x6666;
#endif
    set(t, N("set_control"), CONTEXT_CONTROL);
    look(t, N("control_set"), EVERY, asleep);
    say(N("control_set_selectors"), "cs=%d ss=%d", c.SegCs == cs, c.SegSs == ss);
    c.EFlags = 0;
    set(t, N("set_flags_0"), CONTEXT_CONTROL);
    get(t, CONTEXT_CONTROL);
    say(N("flags_0_set"), "%lx", c.EFlags);
    c.PC = pc, c.STACK = sp, c.EFlags = (asleep ? flags & ~0x14u : flags) | 1, c.SegCs = cs, c.SegSs = ss;
    set(t, N("set_carry"), CONTEXT_CONTROL);
    get(t, CONTEXT_CONTROL);
    say(N("carry_set"), "%lx", flags_of(asleep));

    // 只换浮点：MXCSR 两处写得不一样，保留的位写 1
    get(t, FLOATS);
    XMM_OF(c)[6].Low = 0x6006, XMM_OF(c)[1].Low = 0x6001;
#ifdef _WIN64
    XMM_OF(c)[15].Low = 0x600f;
    c.MxCsr = 0x1fc0, c.FltSave.MxCsr = 0x9f80, c.FltSave.ControlWord = 0x37f;
#else
    c.FloatSave.ControlWord = 0xffff037f, *(WORD *)c.ExtendedRegisters = 0x17f, MXCSR_OF(c) = 0x1fc0;
#endif
    set(t, N("set_float"), FLOATS);
    look(t, N("float_set"), EVERY, asleep);
    MXCSR_OF(c) = 0xffffffff;
#ifdef _WIN64
    c.FltSave.MxCsr = 0xffffffff;
#endif
    set(t, N("set_mxcsr_all"), FLOATS);
    get(t, FLOATS);
    say(N("mxcsr_all_set"), "%lx", MXCSR_OF(c) & 0xffff);
    say(asleep ? "info_asleep_mxcsr" : "info_busy_mxcsr", "%lx", MXCSR_OF(c));
#ifdef __i386__
    // 只给老的那一格（FloatSave）、只给新的那一格（ExtendedRegisters）
    get(t, FLOATS);
    c.FloatSave.ControlWord = 0xffff027f, *(WORD *)c.ExtendedRegisters = 0x17f, MXCSR_OF(c) = 0x1f80;
    set(t, N("set_old_float"), CONTEXT_FLOATING_POINT);
    look(t, N("old_float_set"), FLOATS, asleep);
    get(t, FLOATS);
    c.FloatSave.ControlWord = 0xffff027f, *(WORD *)c.ExtendedRegisters = 0x17f, MXCSR_OF(c) = 0x1fc0;
    set(t, N("set_extended"), CONTEXT_EXTENDED_REGISTERS);
    look(t, N("extended_set"), FLOATS, asleep);
#endif
    get(t, FLOATS);
    MXCSR_OF(c) = 0x9fc0;
#ifdef _WIN64
    c.FltSave.MxCsr = 0x9fc0;
#endif
    set(t, N("set_mxcsr"), FLOATS);

    // 只换段：放乱数
    get(t, EVERY);
    DWORD ds = c.SegDs, es = c.SegEs, fs = c.SegFs, gs = c.SegGs;
    c.SegDs = 0x11, c.SegEs = 0x12, c.SegFs = 0x13, c.SegGs = 0x14;
    set(t, N("set_segments"), CONTEXT_SEGMENTS);
    get(t, EVERY);
    say(N("segments_set"), "%d%d%d%d", c.SegDs == ds, c.SegEs == es, c.SegFs == fs, c.SegGs == gs);
    c.SegDs = ds, c.SegEs = es, c.SegFs = fs, c.SegGs = gs;
    set(t, N("set_segments_back"), CONTEXT_SEGMENTS);

    // 只换调试：Dr0 是个从来不执行的地方，Dr7 开着它；地址不许在系统那一半
    get(t, CONTEXT_DEBUG_REGISTERS);
    c.Dr0 = (ULONG_PTR)never, c.Dr1 = 0x1111, c.Dr2 = 0, c.Dr3 = 0, c.Dr6 = 0xffffffff, c.Dr7 = 1;
    set(t, N("set_debug"), CONTEXT_DEBUG_REGISTERS);
    get(t, CONTEXT_DEBUG_REGISTERS);
    say(N("debug_set"), "%d %llx %llx %llx", (ULONG_PTR)c.Dr0 == (ULONG_PTR)never, (ULONGLONG)c.Dr1, (ULONGLONG)c.Dr6, (ULONGLONG)c.Dr7 & 0xffff00ff);
    c.Dr0 = (ULONG_PTR)0xffff800000001000ull, c.Dr6 = 0, c.Dr7 = 0;
    set(t, N("set_debug_far"), CONTEXT_DEBUG_REGISTERS);
    get(t, CONTEXT_DEBUG_REGISTERS);
    say(N("debug_far_set"), "%llx %llx %llx", (ULONGLONG)c.Dr0, (ULONGLONG)c.Dr6, (ULONGLONG)c.Dr7 & 0xffff00ff);
    c.Dr0 = (ULONG_PTR)never, c.Dr1 = 0, c.Dr2 = c.Dr3 = c.Dr6 = 0, c.Dr7 = 1;
    set(t, N("set_debug_again"), CONTEXT_DEBUG_REGISTERS);
    look(t, N("last"), EVERY, asleep);

    // 恢复一下再停：取到的还是换过的（它没再动过寄存器）
    say(N("resume"), "%lu", ResumeThread(t));
    Sleep(50);
    say(N("suspend_again"), "%lu", SuspendThread(t));
    look(t, N("again"), EVERY, asleep);
    memset(&c, 0, sizeof c);
    set(t, N("set_debug_off"), CONTEXT_DEBUG_REGISTERS);
    get(t, CONTEXT_CONTROL);
    c.EFlags = 0x202;
    set(t, N("set_flags_back"), CONTEXT_CONTROL);
    ResumeThread(t);
    go = 1;
    SetEvent(event);
    DWORD wait = WaitForSingleObject(t, 5000), exit = 0;
    GetExitCodeThread(t, &exit);
    say(N("done"), "%lu exit=%lu", wait, exit);
    after(N("after"), asleep);
    if (wait) TerminateThread(t, 0);
    CloseHandle(t);
    CloseHandle(event);
}

// 停在系统调用里的换了去处：等着的还等不等
static volatile LONG landed;
static void landing(void)
{
    landed = 1;
    ExitThread(7);
}
static void redirected(void)
{
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    prepare((void *)wait_for);
    args[0] = (ULONG_PTR)event, args[1] = 0, args[2] = 0, args[3] = 3;
    HANDLE t = CreateThread(NULL, 0, holds, NULL, 0, NULL);
    while (!up) Sleep(1);
    Sleep(50);
    SuspendThread(t);
    get(t, CONTEXT_CONTROL);
    c.PC = (ULONG_PTR)landing;
    c.STACK = (c.STACK & ~(ULONG_PTR)15) - 0x108;
    set(t, "redirect", CONTEXT_CONTROL);
    ResumeThread(t);
    DWORD before = WaitForSingleObject(t, 300);
    say("redirect_before", "%lu landed=%ld", before, landed);
    SetEvent(event);
    DWORD wait = WaitForSingleObject(t, 5000), exit = 0;
    GetExitCodeThread(t, &exit);
    say("redirect_after", "%lu landed=%ld exit=%lu", wait, landed, exit);
    if (wait) TerminateThread(t, 0);
    CloseHandle(t);
    CloseHandle(event);
}

// 自己的：取，再一组一组换
static void own(void)
{
    prepare((void *)GetThreadContext);
    memset(&c, 0xcc, sizeof c);
    c.ContextFlags = EVERY;
    args[0] = (ULONG_PTR)GetCurrentThread(), args[1] = (ULONG_PTR)&c, args[3] = 2;
    hold();
    say("own_get", "%d flags=%lx cs=%d ds=%d fs=%d", (int)out_int[AX], c.ContextFlags, c.SegCs == out_cs, c.SegDs == out_ds, c.SegFs == out_fs);
    show("own", 2);
    combinations(GetCurrentThread(), "own");

    static const struct { const char *name; DWORD flags; } sets[] = {{"own_set_integer", CONTEXT_INTEGER}, {"own_set_float", FLOATS}, {"own_set_segments", CONTEXT_SEGMENTS},
        {"own_set_debug", CONTEXT_DEBUG_REGISTERS}, {"own_set_nothing", CONTEXT_CONTROL & ~0xffffu}};
    for (size_t i = 0; i < OF(sets); i++) {
        get(GetCurrentThread(), EVERY);
        for (int j = 0; j < COUNT; j++) *slot(&c, j) = 0x4000 + j;
        XMM_OF(c)[6].Low = 0x6006;
        MXCSR_OF(c) = 0x9fc0;
#ifdef _WIN64
        c.FltSave.MxCsr = 0x9fc0, c.FltSave.ControlWord = 0x37f;
        XMM_OF(c)[15].Low = 0x600f;
#else
        c.FloatSave.ControlWord = 0xffff037f, *(WORD *)c.ExtendedRegisters = 0x37f;
#endif
        c.Dr0 = c.Dr1 = c.Dr2 = c.Dr3 = c.Dr6 = c.Dr7 = 0;
        c.ContextFlags = sets[i].flags;
        prepare((void *)SetThreadContext);
        args[0] = (ULONG_PTR)GetCurrentThread(), args[1] = (ULONG_PTR)&c, args[3] = 2;
        hold();
        after(sets[i].name, 1);
    }

    // 不经 kernel32.dll，直接叫：ax 是给的还是答的；连控制那组一起给，从给的地方接着跑（回到叫完那一处）
    LONG(WINAPI *direct)(HANDLE, CONTEXT *) = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtSetContextThread");
    ULONG_PTR sp = in_out_sp;
    for (int all = 0; all < 2; all++) {
        get(GetCurrentThread(), EVERY);
        for (int j = 0; j < COUNT; j++) *slot(&c, j) = 0x4000 + j;
        XMM_OF(c)[6].Low = 0x6006;
        MXCSR_OF(c) = 0x9fc0;
#ifdef _WIN64
        c.FltSave.MxCsr = 0x9fc0, c.FltSave.ControlWord = 0x37f;
        XMM_OF(c)[15].Low = 0x600f;
#else
        c.FloatSave.ControlWord = 0xffff037f, *(WORD *)c.ExtendedRegisters = 0x37f;
#endif
        c.PC = (ULONG_PTR)came_back, c.STACK = sp, c.EFlags = 0x202;
        c.Dr0 = c.Dr1 = c.Dr2 = c.Dr3 = c.Dr6 = c.Dr7 = 0;
        c.ContextFlags = all ? EVERY : CONTEXT_INTEGER;
        prepare((void *)direct);
        args[0] = (ULONG_PTR)GetCurrentThread(), args[1] = (ULONG_PTR)&c, args[3] = 2;
        hold();
        after(all ? "own_direct_all" : "own_direct_integer", 1);
        say(all ? "own_direct_all_sp" : "own_direct_integer_sp", "%d", in_out_sp == sp);
    }
}

// 还没跑的：全取一回；换两次；浮点换了，跑起来头一眼看到的
static WORD seen_cw;
static DWORD seen_mxcsr;
static volatile ULONG_PTR seen;
static DWORD WINAPI fresh_one(void *p)
{
    __asm__ volatile("fnstcw %0\n stmxcsr %1" : "=m"(seen_cw), "=m"(seen_mxcsr));
    seen = (ULONG_PTR)p;
    return 0;
}
static void fresh(void)
{
    HANDLE t = CreateThread(NULL, 0, fresh_one, (void *)0x123, CREATE_SUSPENDED, NULL);
    in_out_sp = 0;
    get(t, EVERY);
    say("fresh_control", "flags=%lx", c.EFlags);
#ifdef _WIN64
    say("fresh_float", "mxcsr=%lx,%lx cw=%x", c.MxCsr, c.FltSave.MxCsr, c.FltSave.ControlWord);
    c.Rdx = 0x456;
    set(t, "fresh_set", CONTEXT_INTEGER);
    get(t, EVERY);
    say("fresh_get", "%llx", c.Rdx);
    c.Rdx = 0x789;
    c.MxCsr = c.FltSave.MxCsr = 0x9fc0, c.FltSave.ControlWord = 0x37f;
    set(t, "fresh_set_again", CONTEXT_INTEGER | CONTEXT_FLOATING_POINT);
    get(t, EVERY);
    say("fresh_get_again", "%llx mxcsr=%lx cw=%x", c.Rdx, c.MxCsr, c.FltSave.ControlWord);
#else
    say("fresh_float", "cw=%lx mxcsr=%lx cw=%x", c.FloatSave.ControlWord, MXCSR_OF(c), *(WORD *)c.ExtendedRegisters);
    c.Ebx = 0x456;
    set(t, "fresh_set", CONTEXT_INTEGER);
    get(t, EVERY);
    say("fresh_get", "%lx", c.Ebx);
    c.Ebx = 0x789;
    c.FloatSave.ControlWord = 0xffff037f, *(WORD *)c.ExtendedRegisters = 0x37f, MXCSR_OF(c) = 0x9fc0;
    set(t, "fresh_set_again", CONTEXT_INTEGER | FLOATS);
    get(t, EVERY);
    say("fresh_get_again", "%lx mxcsr=%lx cw=%x", c.Ebx, MXCSR_OF(c), (int)CW_OF(c));
#endif
    ResumeThread(t);
    DWORD wait = WaitForSingleObject(t, 5000);
    say("fresh_ran", "%lu %llx mxcsr=%lx cw=%x", wait, (ULONGLONG)seen, seen_mxcsr, seen_cw);
    CloseHandle(t);
}

// 别的进程的：开着自己当孩子，主线程在转圈；它的那几格在两边同一个地址
static void elsewhere(const char *self)
{
    char line[600];
    STARTUPINFOA s = {.cb = sizeof s};
    PROCESS_INFORMATION child;
    snprintf(line, sizeof line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &s, &child)) {
        say("child", "没开成 %lu", GetLastError());
        return;
    }
    // 还没跑的主线程
    in_out_sp = 0;
    BOOL ok = get(child.hThread, EVERY);
    say("child_fresh", "%d flags=%lx pc=%d sp=%d", ok, c.EFlags, c.PC != 0, c.STACK != 0);
    ResumeThread(child.hThread);
    DWORD ready = 0;
    for (int i = 0; i < 2000 && !ready; i++) {
        Sleep(5);
        ReadProcessMemory(child.hProcess, (void *)&up, &ready, sizeof ready, NULL);
    }
    Sleep(50);
    ReadProcessMemory(child.hProcess, &in_out_sp, &in_out_sp, sizeof in_out_sp, NULL);
    say("child_suspend", "%lu ready=%lu", SuspendThread(child.hThread), ready);
    look(child.hThread, "child_first", EVERY, 0);
    for (int i = 0; i < COUNT; i++) *slot(&c, i) = 0x4000 + i;
    set(child.hThread, "child_set", CONTEXT_INTEGER);
    look(child.hThread, "child_set_get", CONTEXT_CONTROL | CONTEXT_INTEGER, 0);
    *slot(&c, BX) = 0x5555;
    set(child.hThread, "child_set_twice", CONTEXT_INTEGER);
    look(child.hThread, "child_twice", CONTEXT_CONTROL | CONTEXT_INTEGER, 0);
    DWORD one = 1;
    WriteProcessMemory(child.hProcess, (void *)&go, &one, sizeof one, NULL);
    ResumeThread(child.hThread);
    DWORD wait = WaitForSingleObject(child.hProcess, 10000), exit = 0;
    GetExitCodeProcess(child.hProcess, &exit);
    say("child_done", "%lu exit=%lx", wait, exit);
    if (wait) TerminateProcess(child.hProcess, 0);
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
}

#ifdef _WIN64
// 64 位程序看 32 位程序的（装载程序、钩子库都这样换入口）
static void narrow(void)
{
    char line[MAX_PATH + 40];
    GetWindowsDirectoryA(line, MAX_PATH);
    strcat(line, "\\SysWOW64\\hostname.exe");
    STARTUPINFOA s = {.cb = sizeof s};
    PROCESS_INFORMATION child;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, NULL, NULL, &s, &child)) {
        say("narrow", "没开成 %lu", GetLastError());
        return;
    }
    WOW64_CONTEXT n;
    memset(&n, 0xcc, sizeof n);
    n.ContextFlags = WOW64_CONTEXT_ALL;
    SetLastError(0);
    BOOL ok = Wow64GetThreadContext(child.hThread, &n);
    say("narrow_first", "%d error=%lu flags=%lx ax=%d bx=%d pc=%d sp=%d ef=%lx cs=%d cw=%lx mxcsr=%lx", ok, GetLastError(), n.ContextFlags, n.Eax != 0, n.Ebx != 0, n.Eip != 0,
        n.Esp != 0, n.EFlags, n.SegCs != 0, n.FloatSave.ControlWord, *(DWORD *)(n.ExtendedRegisters + 0x18));
    DWORD entry = n.Eax;
    n.Eax = 0x1234, n.Ecx = 0x4321;
    n.ContextFlags = WOW64_CONTEXT_INTEGER;
    ok = Wow64SetThreadContext(child.hThread, &n);
    say("narrow_set", "%d", ok);
    memset(&n, 0xcc, sizeof n);
    n.ContextFlags = WOW64_CONTEXT_INTEGER;
    ok = Wow64GetThreadContext(child.hThread, &n);
    say("narrow_get", "%d ax=%lx cx=%lx pc=%lx", ok, n.Eax, n.Ecx, n.Eip);
    n.Eax = entry;
    ok = Wow64SetThreadContext(child.hThread, &n);
    memset(&n, 0xcc, sizeof n);
    n.ContextFlags = WOW64_CONTEXT_INTEGER;
    Wow64GetThreadContext(child.hThread, &n);
    say("narrow_get_again", "%d %d", ok, n.Eax == entry);
    // 用 64 位的取：停在 ntdll.dll 里
    ok = get(child.hThread, CONTEXT_FULL);
    say("narrow_wide", "%d pc=%d", ok, c.Rip != 0);
    // 自己是 64 位的，叫 Wow64GetThreadContext 取自己的
    n.ContextFlags = WOW64_CONTEXT_FULL;
    SetLastError(0);
    ok = Wow64GetThreadContext(GetCurrentThread(), &n);
    say("narrow_own", "%d error=%lu", ok, GetLastError());
    TerminateProcess(child.hProcess, 3);
    WaitForSingleObject(child.hProcess, 5000);
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
}
#else
// 32 位程序叫 Wow64 开头的那两个：和不带的一样
static void narrow(void)
{
    BOOL(WINAPI *gets)(HANDLE, CONTEXT *) = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "Wow64GetThreadContext");
    BOOL(WINAPI *sets)(HANDLE, CONTEXT *) = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "Wow64SetThreadContext");
    say("narrow_there", "%d %d", gets != NULL, sets != NULL);
    if (!gets || !sets) return;
    HANDLE t = CreateThread(NULL, 0, fresh_one, (void *)0x123, CREATE_SUSPENDED, NULL);
    memset(&c, 0xcc, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    SetLastError(0);
    BOOL ok = gets(t, &c);
    say("narrow_first", "%d error=%lu bx=%lx", ok, GetLastError(), c.Ebx);
    c.Ebx = 0x456;
    SetLastError(0);
    ok = sets(t, &c);
    say("narrow_set", "%d error=%lu", ok, GetLastError());
    get(t, CONTEXT_INTEGER);
    say("narrow_get", "%lx", c.Ebx);
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    say("narrow_ran", "%lx", (long)seen);
    CloseHandle(t);
}
#endif

// 扩展寄存器：处理器有 AVX 的才有后面几行
static void extended(void)
{
    HMODULE k = GetModuleHandleA("kernel32.dll");
    DWORD64(WINAPI *enabled)(void) = (void *)GetProcAddress(k, "GetEnabledXStateFeatures");
    BOOL(WINAPI *initialize)(void *, DWORD, CONTEXT **, DWORD *) = (void *)GetProcAddress(k, "InitializeContext");
    BOOL(WINAPI *mask)(CONTEXT *, DWORD64) = (void *)GetProcAddress(k, "SetXStateFeaturesMask");
    BOOL(WINAPI *masked)(CONTEXT *, DWORD64 *) = (void *)GetProcAddress(k, "GetXStateFeaturesMask");
    void *(WINAPI *locate)(CONTEXT *, DWORD, DWORD *) = (void *)GetProcAddress(k, "LocateXStateFeature");
    say("extended_there", "%d%d%d%d%d", enabled != NULL, initialize != NULL, mask != NULL, masked != NULL, locate != NULL);
    if (!enabled || !initialize || !mask || !masked || !locate) return;
    DWORD64 features = enabled();
    say("info_extended_features", "%llx", features);
    DWORD size = 0;
    SetLastError(0);
    BOOL ok = initialize(NULL, CONTEXT_FULL | (CONTEXT_CONTROL & ~0xffffu) | 0x40, NULL, &size);
    say("info_extended_size", "%d error=%lu %lu", ok, GetLastError(), size);
    if (!(features & 4)) return;
    BYTE *room = calloc(1, size + 64);
    CONTEXT *x = NULL;
    ok = initialize(room, EVERY | 0x40, &x, &size);
    say("extended_initialize", "%d flags=%lx", ok, x ? x->ContextFlags : 0);
    if (!ok) return;
    prepare(NULL);
    HANDLE t = CreateThread(NULL, 0, holds, NULL, 0, NULL);
    while (!up) Sleep(1);
    Sleep(50);
    SuspendThread(t);
    ok = mask(x, 4);
    SetLastError(0);
    BOOL got = GetThreadContext(t, x);
    DWORD64 now = 0;
    masked(x, &now);
    DWORD length = 0;
    M128A *high = locate(x, 2, &length);
    say("extended_get", "%d %d error=%lu flags=%lx mask=%llx length=%lu", ok, got, GetLastError(), x->ContextFlags, now, length);
    if (high) {
        // 高半截先写一个，再取回来
        mask(x, 4);
        for (int i = 0; i < XMMS; i++) high[i].Low = 0x8800 + i, high[i].High = 0x9900 + i;
        ok = SetThreadContext(t, x);
        memset(high, 0, length);
        mask(x, 4);
        got = GetThreadContext(t, x);
        masked(x, &now);
        say("extended_set", "%d %d mask=%llx %llx %llx", ok, got, now, high[6].Low, (ULONGLONG)high[6].High);
    }
    go = 1;
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
}

// x87 的寄存器：栈上放着 π、1，停下来取、把栈顶换成 2，恢复以后取出来的是哪两个；停在自己代码里的、停在系统调用里的、自己的、出了异常
// 处理的函数看到的和换掉的
#ifdef _WIN64
#define X87(c) ((BYTE *)&(c)->FltSave)
#define SKIP(c) ((c)->Rip += 2)
#else
#define X87(c) ((BYTE *)(c)->ExtendedRegisters)
#define SKIP(c) ((c)->Eip += 2)
#endif
static BYTE left[2][16];
static WORD left_status;
#define PUSHED __asm__ volatile("fninit\n fld1\n fldpi")
#define POPPED __asm__ volatile("fstpt %0\n fstpt %1\n fnstsw %2\n fninit" : "=m"(left[0]), "=m"(left[1]), "=m"(left_status))

static void ten(char *to, const BYTE *at)
{
    snprintf(to, 24, "%04x:%016llx", *(const WORD *)(at + 8), *(const ULONGLONG *)at);
}
static void floats_in(const char *name, const CONTEXT *c)
{
    const BYTE *fx = X87(c);
    char first[24], second[24];
    ten(first, fx + 0x20), ten(second, fx + 0x30);
    // 状态字里只看栈顶在哪（11～13 位）；0x04 是哪几格有东西
    say(name, "top=%d tag=%x %s %s", *(const WORD *)(fx + 2) >> 11 & 7, fx[4], first, second);
#ifdef __i386__
    char old[60];
    snprintf(old, sizeof old, "%s_old", name);
    ten(first, c->FloatSave.RegisterArea), ten(second, c->FloatSave.RegisterArea + 10);
    if (c->ContextFlags & 8 & ~0x10000) say(old, "top=%d tag=%x %s %s", (int)(c->FloatSave.StatusWord >> 11 & 7), (int)(c->FloatSave.TagWord & 0xffff), first, second);
#endif
}
static void two(CONTEXT *c)
{
    static const BYTE number[10] = {0, 0, 0, 0, 0, 0, 0, 0x80, 0, 0x40};
    memcpy(X87(c) + 0x20, number, 10);
#ifdef __i386__
    memcpy(c->FloatSave.RegisterArea, number, 10);
#endif
}
static DWORD WINAPI stacked(void *event)
{
    PUSHED;
    up = 1;
    if (event) wait_for(event, TRUE, NULL);
    else while (!go) {}
    POPPED;
    return 0;
}
static LONG CALLBACK caught(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_ILLEGAL_INSTRUCTION) return EXCEPTION_CONTINUE_SEARCH;
    __asm__ volatile("fninit\n fldz\n fldz\n fldz");
    c = *e->ContextRecord;
    two(e->ContextRecord);
    SKIP(e->ContextRecord);
    __asm__ volatile("fninit");
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void popped(const char *name)
{
    char first[24], second[24];
    ten(first, left[0]), ten(second, left[1]);
    say(name, "%s %s top=%d", first, second, left_status >> 11 & 7);
}
static void x87(void)
{
    char name[60];
    for (int asleep = 0; asleep < 2; asleep++) {
        const char *who = asleep ? "x87_asleep" : "x87_busy";
        HANDLE event = asleep ? CreateEventW(NULL, TRUE, FALSE, NULL) : NULL;
        up = go = 0;
        memset(left, 0, sizeof left);
        HANDLE t = CreateThread(NULL, 0, stacked, event, 0, NULL);
        while (!up) Sleep(1);
        Sleep(50);
        SuspendThread(t);
        get(t, FLOATS);
        floats_in(N("got"), &c);
        two(&c);
        set(t, N("set"), FLOATS);
        get(t, FLOATS);
        floats_in(N("now"), &c);
        go = 1;
        if (event) SetEvent(event);
        ResumeThread(t);
        WaitForSingleObject(t, 5000);
        popped(N("left"));
        CloseHandle(t);
    }
    // 自己取自己的、换自己的
    const char *who = "x87_own";
    static CONTEXT mine __attribute__((aligned(64)));
    memset(&mine, 0xcc, sizeof mine);
    mine.ContextFlags = FLOATS;
    memset(left, 0, sizeof left);
    PUSHED;
    GetThreadContext(GetCurrentThread(), &mine);
    POPPED;
    floats_in(N("got"), &mine);
    popped(N("left"));
    two(&mine);
    PUSHED;
    SetThreadContext(GetCurrentThread(), &mine);
    POPPED;
    popped(N("set_left"));
    who = "x87_fault";
    void *handler = AddVectoredExceptionHandler(1, caught);
    memset(left, 0, sizeof left);
    memset(&c, 0xcc, sizeof c);
    PUSHED;
    __asm__ volatile("ud2");
    POPPED;
    RemoveVectoredExceptionHandler(handler);
    floats_in(N("got"), &c);
    popped(N("left"));
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) {
        prepare(NULL);
        hold();
        return (int)(out_int[BX] + (out_int[SI] << 16));
    }
    wait_for = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtWaitForSingleObject");
    parked("busy", 0);
    parked("asleep", 1);
    redirected();
    own();
    fresh();
    elsewhere(argv[0]);
    narrow();
    extended();
    x87();
    say("end", "ok");
    return 0;
}
