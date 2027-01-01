/* SPDX-License-Identifier: MIT */
/* 把现场记进一块还没人写过的数据里（RtlCaptureContext）：记浮点那段一次写 512 个字节，落在两页中间时后一页才补 */
#include <windows.h>
#include <stdio.h>

#define PAGE 4096
#define TIMES 64
static __attribute__((aligned(PAGE))) BYTE fresh[TIMES * 3 * PAGE];
static BYTE *volatile where = fresh;

int main(int argc, char **argv)
{
    void (WINAPI *capture)(CONTEXT *) = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "RtlCaptureContext");
    int good = 0, flags = 0;
    for (int i = 0; i < TIMES; i++) {
        /* 每回一页没碰过的，开头挪 16 个字节，整段都轮到在页边上 */
        CONTEXT *context = (CONTEXT *)(where + (i * 3 + 1) * PAGE - sizeof(CONTEXT) + 16 * i);
        capture(context);
#ifdef _WIN64
        good += context->Rip != 0 && context->Rsp != 0;
#else
        good += context->Eip != 0 && context->Esp != 0;
#endif
        flags += context->ContextFlags != 0;
    }
    printf("captured %d of %d, flags %d\n", good, TIMES, flags);
    return 0;
}
