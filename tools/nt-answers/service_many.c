// SPDX-License-Identifier: LGPL-2.1-or-later
// 头一回找服务管理器就是好几条线程、好几个进程一起（Steam 开门时两条线程同时开）：每条线程拿自己的句柄开一个没有的服务，都该答 1060。
// 句柄是一条连接上给的，用的时候可能走另一条；几条连接不算同一伙的话，服务那头不认，答 6
#include <windows.h>
#include <stdio.h>

#define THREADS 8
#define CHILDREN 4

static HANDLE go;
static LONG answers[THREADS];

static DWORD WINAPI ask(void *arg)
{
    LONG *answer = arg;
    WaitForSingleObject(go, INFINITE);
    SC_HANDLE manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_CONNECT);
    if (!manager) { *answer = -(LONG)GetLastError(); return 0; }
    SC_HANDLE service = OpenServiceW(manager, L"KeainieNone", SERVICE_QUERY_STATUS);
    *answer = service ? 0 : GetLastError();
    // 用完关得掉，也算一问
    if (!CloseServiceHandle(manager)) *answer = 100000 + GetLastError();
    return 0;
}

static int threads(void)
{
    HANDLE all[THREADS];
    int right = 0;
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < THREADS; i++) all[i] = CreateThread(NULL, 0, ask, &answers[i], 0, NULL);
    SetEvent(go);
    WaitForMultipleObjects(THREADS, all, TRUE, 60000);
    for (int i = 0; i < THREADS; i++) {
        right += answers[i] == ERROR_SERVICE_DOES_NOT_EXIST;
        if (answers[i] != ERROR_SERVICE_DOES_NOT_EXIST) fprintf(stderr, "第 %d 条线程：%ld\n", i, (long)answers[i]);
    }
    return right;
}

int main(int argc, char **argv)
{
    WCHAR me[MAX_PATH], line[MAX_PATH + 16];
    PROCESS_INFORMATION child[CHILDREN];
    STARTUPINFOW how = {sizeof(how)};
    if (argc > 1) return threads();
    GetModuleFileNameW(NULL, me, MAX_PATH);
    for (int i = 0; i < CHILDREN; i++) {
        swprintf(line, MAX_PATH + 16, L"\"%ls\" ask", me);
        CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &how, &child[i]);
    }
    for (int i = 0; i < CHILDREN; i++) {
        DWORD right = 99;
        WaitForSingleObject(child[i].hProcess, 60000);
        GetExitCodeProcess(child[i].hProcess, &right);
        printf("Service/together_%d\t%lu\n", i, right);
    }
    printf("Service/together_after\t%d\n", threads());
    return 0;
}
