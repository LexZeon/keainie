/* SPDX-License-Identifier: MIT
 * ADR 0191：Rosetta 下 x86_64 程序碰到除以零、int3、ud2、特权指令时，macOS 给什么信号、si_code、陷阱号（Intel 手册卷 3 的向量号）、
 * 错误码，rip 和 si_addr 指在哪。底座照这个把信号对上 Windows 的状态码；macOS 换大版本时再跑一遍看变没变。
 * 编：clang -arch x86_64 -O1 -o traps traps.c && ./traps（只用公开接口：sigaction 和它给的 ucontext_t） */
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/ucontext.h>
static volatile unsigned long insn, next;
static void on(int sig, siginfo_t *info, void *ctx)
{
    ucontext_t *u = ctx; _STRUCT_MCONTEXT64 *m = u->uc_mcontext;
    printf("sig=%d code=%d trapno=%u err=%u cpu=%u rip=insn%+ld addr=insn%+ld\n", sig, info->si_code, m->__es.__trapno, m->__es.__err,
           m->__es.__cpu, (long)(m->__ss.__rip - insn), (long)((unsigned long)info->si_addr - insn));
    m->__ss.__rip = next;
}
#define T(text) __asm__ volatile("leaq 1f(%%rip), %%rax\n\tmovq %%rax, %0\n\tleaq 2f(%%rip), %%rax\n\tmovq %%rax, %1\n\txorl %%edx, %%edx\n\tmovl $5, %%eax\n\txorl %%ecx, %%ecx\n1:\t" text "\n2:\n" : "=m"(insn), "=m"(next) : : "rax", "rcx", "rdx", "memory")
int main(void)
{
    struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = on; sa.sa_flags = SA_SIGINFO;
    int sigs[] = { SIGFPE, SIGILL, SIGTRAP, SIGSEGV, SIGBUS };
    for (int i = 0; i < 5; i++) sigaction(sigs[i], &sa, NULL);
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("div: "); T("divl %%ecx");
    printf("int3: "); T("int3");
    printf("ud2: "); T("ud2");
    printf("hlt: "); T("hlt");
    printf("int 0x2d: "); T("int $0x2d");
    printf("cli: "); T("cli");
    printf("in: "); T("inb $0x60, %%al");
    printf("idiv overflow: "); __asm__ volatile("leaq 1f(%%rip), %%rax\n\tmovq %%rax, %0\n\tleaq 2f(%%rip), %%rax\n\tmovq %%rax, %1\n\tmovl $0x80000000, %%eax\n\tcltd\n\tmovl $-1, %%ecx\n1:\tidivl %%ecx\n2:\n" : "=m"(insn), "=m"(next) : : "rax", "rcx", "rdx", "memory");
    printf("rdmsr: "); T(".byte 0x0f, 0x32");
    printf("wrmsr: "); T(".byte 0x0f, 0x30");
    printf("mov cr0: "); T(".byte 0x0f, 0x20, 0xc0");
    printf("mov dr0: "); T(".byte 0x0f, 0x21, 0xc0");
    printf("clts: "); T(".byte 0x0f, 0x06");
    printf("wbinvd: "); T(".byte 0x0f, 0x09");
    printf("invd: "); T(".byte 0x0f, 0x08");
    printf("invlpg: "); T(".byte 0x0f, 0x01, 0x38");
    printf("lgdt: "); T(".byte 0x0f, 0x01, 0x10");
    printf("sti: "); T("sti");
    printf("out dx: "); T("outb %%al, %%dx");
    printf("insb: "); T(".byte 0x6c");
    printf("rex hlt: "); T(".byte 0x48, 0xf4");
    printf("noncanonical read: "); __asm__ volatile("leaq 1f(%%rip), %%rax\n\tmovq %%rax, %0\n\tleaq 2f(%%rip), %%rax\n\tmovq %%rax, %1\n\tmovabsq $0x8000000000000000, %%rcx\n1:\tmovb (%%rcx), %%al\n2:\n" : "=m"(insn), "=m"(next) : : "rax", "rcx", "rdx", "memory");
    printf("int 3 (cd 03): "); T(".byte 0xcd, 0x03");
    printf("done\n");
    return 0;
}
