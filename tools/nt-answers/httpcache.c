/* SPDX-License-Identifier: MIT
 * 文档「HttpCreateRequestQueue」「HttpAddFragmentToCache」「HttpReadFragmentFromCache」
 * 「HttpFlushResponseCache」。等答案：没有登记地址时可不可以存，重名、短缓冲、范围和另一个队列的结果。
 * 只建自己的两个队列，不注册网址、不开监听。链接 httpapi。 */
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <windows.h>
#include <http.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static void read_part(HANDLE q, const WCHAR *url, const char *name, HTTP_BYTE_RANGE *part, ULONG size)
{
    char buffer[16] = {0};
    ULONG count = 0xcccccccc, r;
    r = HttpReadFragmentFromCache(q, url, part, buffer, size, &count, NULL);
    printf("%s %lu count %lu whole %d part %d\n", name, r, count, !memcmp(buffer, "abcdef", 6), !memcmp(buffer, "bcd", 3));
}

int main(void)
{
    HTTPAPI_VERSION version = HTTPAPI_VERSION_2;
    HANDLE a = NULL, b = NULL;
    HTTP_DATA_CHUNK chunk = {0};
    HTTP_CACHE_POLICY policy = {HttpCachePolicyTimeToLive, 30};
    HTTP_BYTE_RANGE part = {0};
    WCHAR url[96];
    char text[] = "abcdef";
    ULONG r = HttpInitialize(version, HTTP_INITIALIZE_SERVER, NULL);
    printf("init %lu\n", r);
    if (r) return 1;
    r = HttpCreateRequestQueue(version, NULL, NULL, 0, &a);
    if (!r) r = HttpCreateRequestQueue(version, NULL, NULL, 0, &b);
    printf("queues %lu\n", r);
    if (!r) {
        swprintf(url, 96, L"http://localhost/kn-%lu-%lu/item", GetCurrentProcessId(), GetTickCount());
        chunk.DataChunkType = HttpDataChunkFromMemory;
        chunk.FromMemory.pBuffer = text;
        chunk.FromMemory.BufferLength = sizeof(text) - 1;
        part.StartingOffset.QuadPart = 1;
        part.Length.QuadPart = 3;
        read_part(a, url, "missing", NULL, 16);
        r = HttpAddFragmentToCache(a, url, &chunk, &policy, NULL);
        printf("add %lu\n", r);
        if (!r) {
            printf("again %lu\n", HttpAddFragmentToCache(a, url, &chunk, &policy, NULL));
            read_part(a, url, "short", NULL, 2);
            read_part(a, url, "read", NULL, 16);
            read_part(a, url, "slice", &part, 16);
            read_part(b, url, "second", NULL, 16);
            printf("flush %lu\n", HttpFlushResponseCache(a, url, 0, NULL));
            read_part(a, url, "after", NULL, 16);
        }
    }
    if (b) HttpCloseRequestQueue(b);
    if (a) HttpCloseRequestQueue(a);
    HttpTerminate(HTTP_INITIALIZE_SERVER, NULL);
    return 0;
}
