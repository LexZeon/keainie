// SPDX-License-Identifier: MIT
// 据 CreateFileW、File Streams。五种传入属性各试七种原属性，再问五项流行为。
// 原属性取 0 时用普通文件，不能给 SetFileAttributesW 传空掩码。
#include "edges.h"

static int cases(void)
{
    const DWORD given[] = {0, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, 6};
    for (unsigned i = 0; i < 5; i++) {
        printf("Overwrite/%lx", given[i]);
        for (DWORD a = 0; a <= 6; ++a) {
            if (!put(L"doc", CREATE_NEW) || !SetFileAttributesW(L"doc", a ? a : FILE_ATTRIBUTE_NORMAL))
                return 1;
            DWORD e = attempt(L"doc", CREATE_ALWAYS, given[i]);
            long len = size(L"doc");
            DWORD after = GetFileAttributesW(L"doc");
            printf(" %lx=%lu,%ld,%lx", a, e, len, after);
            if (!SetFileAttributesW(L"doc", FILE_ATTRIBUTE_NORMAL) || !DeleteFileW(L"doc")) return 1;
        }
        puts("");
    }
    streams();
    return 0;
}

int main(void) { return isolated(cases); }
