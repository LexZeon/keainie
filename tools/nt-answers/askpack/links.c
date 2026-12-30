// SPDX-License-Identifier: MIT
// 按 FILE_LINK_INFORMATION、FILE_RENAME_INFORMATION。两题的源权限不同，不能只按
// 类号去重。第 65、72 类用 DELETE，第 11、72 类只要同步；旧卷 q_hardlink2.h 已有同步源共享 7 的两种第 72 类。
#define main with_delete
#include "../openlink.c"
#undef main
#define main sync_only
#define Target SyncTarget
#define put sync_put
#define read_one sync_read
#define ask sync_ask
#include "../linkshare.c"
#undef ask
#undef read_one
#undef put
#undef Target
#undef main

int main(void)
{
    int first = with_delete();
    // 第 11 类旧卷没读旧句柄，保留共享 7。源和目标都用新建目录。
    if (!CreateDirectoryW(L"ask-sync", NULL) || !SetCurrentDirectoryW(L"ask-sync")) return 4;
    WCHAR x[MAX_PATH], y[MAX_PATH];
    DWORD n = GetFullPathNameW(L"x", MAX_PATH, x, NULL);
    DWORD m = GetFullPathNameW(L"y", MAX_PATH, y, NULL);
    int second = !n || n >= MAX_PATH || !m || m >= MAX_PATH ||
                 !sync_ask(x, y, 11, 1, 7) || !sync_ask(x, y, 11, 1, 3) ||
                 !sync_ask(x, y, 72, 1, 3) || !sync_ask(x, y, 72, 3, 3);
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"ask-sync")) return 8;
    return first | (second << 2);
}
