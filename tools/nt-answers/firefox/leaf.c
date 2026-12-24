/* 程序自己生成的代码（没有展开信息、不在哪个 dll 里）里出错：照 x64 的规矩当叶函数展开，外面那一层的处理函数接得到 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static volatile LONG seen, seen_code;
EXCEPTION_DISPOSITION handler(EXCEPTION_RECORD *rec, void *frame, CONTEXT *ctx, void *dispatch)
{
    (void)frame; (void)dispatch;
    if (rec->ExceptionFlags & (2 | 4)) return ExceptionContinueSearch;
    seen++; seen_code = (LONG)rec->ExceptionCode;
    ctx->Rip += 3; ctx->Rax = 42; /* 跳过 mov (%rax),%rax */
    return ExceptionContinueExecution;
}
int guarded(int (*f)(void));
__asm__(".globl guarded\n.seh_proc guarded\nguarded:\n sub $0x28,%rsp\n .seh_stackalloc 0x28\n .seh_endprologue\n .seh_handler handler,@except\n call *%rcx\n nop\n add $0x28,%rsp\n ret\n.seh_endproc\n");
int main(void)
{
    static const unsigned char code[] = { 0x31, 0xc0, 0x48, 0x8b, 0x00, 0xc3 }; /* xor eax,eax; mov rax,[rax]; ret */
    unsigned char *p = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_EXECUTE_READWRITE); int r;
    memcpy(p, code, sizeof(code));
    r = guarded((int (*)(void))(void *)p);
    printf("答 dynamic_leaf_handler 来了=%ld 码=%lx 返回=%d\n", seen, (unsigned long)seen_code, r);
    return 0;
}
