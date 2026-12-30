// SPDX-License-Identifier: MIT
// 微软 FindFirstFileExW、FindNextFileW、FindClose、QueryPerformanceCounter。
// 在新建的工作目录跑。每组都核对全名、重复和漏项。计时不含建文件和清理。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

enum { COUNT = 4096, ROUNDS = 7 };
enum query { EXACT, EXT, PREFIX, DOTLESS, MIDDLE, QUESTIONS, ALL, QUERIES };
static const char *labels[] = {"exact", "ext", "prefix", "dotless", "middle", "questions", "all"};
static const wchar_t *patterns[] = {
    L"00257-Report.\u6587\u6863.Final.Txt", L"*.txt", L"000*", L"*.", L"*port*final*.txt",
    L"?????" L"-Report.\u6587\u6863.Final.Txt", L"*"
};

static void filename(wchar_t *name, int i) {
    const wchar_t *suffix = i % 16 == 0 ? L"" : i % 16 == 1 ? L".\u6587\u6863.Final.Txt" : L".\u6587\u6863.Final.bin";
    swprintf(name, 80, L"%05d-Report%ls", i, suffix);
}

static int wanted(int q, int i) {
    switch (q) {
    case EXACT: return i == 257;
    case PREFIX: return i < 100;
    case DOTLESS: return i % 16 == 0;
    case ALL: return 1;
    default: return i % 16 == 1;
    }
}

static int scan(int q, int round, LONGLONG freq) {
    unsigned char seen[COUNT] = {0};
    int count = 0, ok = 1;
    LARGE_INTEGER start, end;
    WIN32_FIND_DATAW data;
    QueryPerformanceCounter(&start);
    HANDLE h = FindFirstFileExW(patterns[q], FindExInfoBasic, &data, FindExSearchNameMatch,
                               NULL, FIND_FIRST_EX_LARGE_FETCH);
    if (h == INVALID_HANDLE_VALUE) return 0;
    do {
        const wchar_t *s = data.cFileName;
        if (!wcscmp(s, L".") || !wcscmp(s, L"..")) continue;
        unsigned long i = wcstoul(s, NULL, 10);
        if (i >= COUNT || seen[i]) { ok = 0; break; }
        wchar_t expected[80];
        filename(expected, i);
        if (wcscmp(expected, s)) { ok = 0; break; }
        seen[i] = 1;
        count++;
    } while (FindNextFileW(h, &data));
    if (GetLastError() != ERROR_NO_MORE_FILES) ok = 0;
    if (!FindClose(h)) ok = 0;
    QueryPerformanceCounter(&end);
    for (int i = 0; i < COUNT; i++)
        if (seen[i] != wanted(q, i)) ok = 0;
    if (ok && round)
        printf("%d\t%s\t%d\t%.2f\n", round, labels[q], count, 1e6 * (end.QuadPart - start.QuadPart) / freq);
    return ok;
}

int main(void) {
    LARGE_INTEGER freq;
    int made = 0, ok = 1;
    wchar_t name[80];
    if (!QueryPerformanceFrequency(&freq) || !CreateDirectoryW(L"find-work", NULL) ||
        !SetCurrentDirectoryW(L"find-work")) return 1;
    while (made < COUNT) {
        filename(name, made);
        HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
        if (h == INVALID_HANDLE_VALUE) { ok = 0; break; }
        made++;
        if (!CloseHandle(h)) { ok = 0; break; }
    }
    for (int round = 0; ok && round <= ROUNDS; round++)
        for (int q = 0; ok && q < QUERIES; q++) {
            ok = scan(q, round, freq.QuadPart);
            if (!ok) fprintf(stderr, "FAIL %d %s\n", round, labels[q]);
        }
    while (made) {
        filename(name, --made);
        if (!DeleteFileW(name)) ok = 0;
    }
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"find-work")) ok = 0;
    if (ok) puts("END");
    return !ok;
}
