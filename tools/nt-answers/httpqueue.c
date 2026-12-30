/* SPDX-License-Identifier: MIT
 * 微软「HttpCreateRequestQueue」「HttpQueryRequestQueueProperty」「HttpCloseRequestQueue」。
 * 等答案：httpd.c 的 named 只在一个进程里问。子进程能读到父进程改的队列长度吗，关掉后原句柄怎样？
 * 只用本次的队列，不登记 URL。链接 httpapi。 */
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <windows.h>
#include <http.h>
#include <stdio.h>
#include <wchar.h>

#ifndef HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING
#define HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING 1
#endif

static void length(HANDLE queue, const char *where)
{
    ULONG value = 0, used = 0;
    ULONG r = HttpQueryRequestQueueProperty(queue, HttpServerQueueLengthProperty,
                                           &value, sizeof(value), 0, &used, NULL);
    printf("%s query %lu size %lu value %lu\n", where, r, used, value);
}

int main(void)
{
    HTTPAPI_VERSION version = HTTPAPI_VERSION_2;
    HANDLE queue = NULL;
    WCHAR name[96], exe[MAX_PATH];
    STARTUPINFOW start = {0};
    PROCESS_INFORMATION process;
    ULONG value = 321, r;
    DWORD n = GetEnvironmentVariableW(L"KN_TEST_HTTP_QUEUE_CHILD", name, 96), code;
    int child = n != 0;
    if (n >= 96) return 1;
    if (!child) swprintf(name, 96, L"kn-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    r = HttpInitialize(version, HTTP_INITIALIZE_SERVER, NULL);
    if (r) { printf("init %lu\n", r); return 1; }
    r = HttpCreateRequestQueue(version, name, NULL, child ? HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING : 0, &queue);
    printf("%s open %lu\n", child ? "child" : "parent", r);
    if (!r) {
        if (child) length(queue, "child");
        else {
            printf("set %lu\n", HttpSetRequestQueueProperty(queue, HttpServerQueueLengthProperty,
                                                         &value, sizeof(value), 0, NULL));
            length(queue, "before");
            fflush(stdout);
            start.cb = sizeof(start);
            n = GetModuleFileNameW(NULL, exe, MAX_PATH);
            if (n && n < MAX_PATH && SetEnvironmentVariableW(L"KN_TEST_HTTP_QUEUE_CHILD", name) &&
                CreateProcessW(exe, NULL, NULL, NULL, FALSE, 0, NULL, NULL, &start, &process)) {
                if (WaitForSingleObject(process.hProcess, 10000) == WAIT_OBJECT_0 &&
                    GetExitCodeProcess(process.hProcess, &code)) printf("child exit %lu\n", code);
                else puts("child wait failed");
                CloseHandle(process.hThread);
                CloseHandle(process.hProcess);
            } else printf("start %lu\n", GetLastError());
            length(queue, "after");
        }
        printf("%s close %lu\n", child ? "child" : "parent", HttpCloseRequestQueue(queue));
    }
    HttpTerminate(HTTP_INITIALIZE_SERVER, NULL);
    return 0;
}
