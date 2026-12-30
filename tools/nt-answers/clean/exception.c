// SPDX-License-Identifier: MIT
// 据 q_exception.h 的 raise、raise_too_many。只接自己抛的可继续异常，原样记参数，不读未声明的槽。
#include <windows.h>
#include <stdio.h>

#define OWN_CODE 0xe0420126u
static DWORD owner;
static volatile DWORD count, seen, same, good;
static volatile ULONG_PTR last;

static LONG CALLBACK capture(EXCEPTION_POINTERS *p)
{
    const EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != OWN_CODE) return EXCEPTION_CONTINUE_SEARCH;
    count = r->NumberParameters;
    same = GetCurrentThreadId() == owner;
    good = count <= EXCEPTION_MAXIMUM_PARAMETERS;
    if (good) {
        for (DWORD i = 0; i < count; ++i) {
            last = r->ExceptionInformation[i];
            if (last != 100 + i) good = 0;
        }
    }
    ++seen;
    return EXCEPTION_CONTINUE_EXECUTION;
}

int main(void)
{
    ULONG_PTR data[16];
    DWORD sizes[] = {0, 15, 16};
    owner = GetCurrentThreadId();
    for (unsigned i = 0; i < 16; ++i) data[i] = 100 + i;
    void *registration = AddVectoredExceptionHandler(1, capture);
    if (!registration) return 2;
    int failed = 0;
    for (unsigned i = 0; i < 3; ++i) {
        last = seen = count = same = good = 0;
        RaiseException(OWN_CODE, 0, sizes[i], sizes[i] ? data : NULL);
        printf("raise %lu count=%lu last=%lu seen=%lu same=%lu kept=%lu back=%d\n",
               sizes[i], count, (DWORD)last, seen, same, good, GetCurrentThreadId() == owner);
        failed |= seen != 1 || !same || !good || GetCurrentThreadId() != owner;
    }
    return RemoveVectoredExceptionHandler(registration) ? failed : 2;
}
