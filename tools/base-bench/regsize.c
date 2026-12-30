// SPDX-License-Identifier: MIT
// 微软 RegQueryValueExW、QueryPerformanceCounter，q_regenum.h 的 NtEnumerateValueKey/full_header_only。
// 空测试家、单个易失键。只问大小、列举只给开头，另量完整读取作对照。
#include <windows.h>
#include <stdio.h>
#include <string.h>

NTSYSAPI LONG NTAPI NtEnumerateValueKey(HANDLE, ULONG, ULONG, void *, ULONG, ULONG *);

enum { ROUNDS = 7, LIMIT = 256 * 1024 };
enum work { SIZE_ONLY, HEADER, READ_ALL };
static const char *labels[] = {"size", "header", "read"};
static BYTE input[LIMIT], output[LIMIT];
static LARGE_INTEGER freq;

static int check(HKEY key, DWORD size, enum work task) {
    if (task == HEADER) {
        ULONG fields[5] __attribute__((aligned(8))), need = 0;
        LONG status = NtEnumerateValueKey(key, 0, 1, fields, sizeof fields, &need);
        // probe.c 的 full_name_of_3，三个字符的数据从第 32 字节起。
        return (ULONG)status == 0x80000005 && need == 32 + size && fields[0] == 0
            && fields[1] == REG_BINARY && fields[2] == 32 && fields[3] == size && fields[4] == 6;
    }
    DWORD kind = 0, bytes = task == SIZE_ONLY ? 0 : size;
    BYTE *data = task == SIZE_ONLY ? NULL : output;
    return !RegQueryValueExW(key, L"abc", NULL, &kind, data, &bytes)
        && kind == REG_BINARY && bytes == size;
}

static int compare(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static int measure(HKEY key, DWORD size, enum work task) {
    double samples[ROUNDS];
    int reads = size == LIMIT ? 256 : 4096;
    for (int round = 0; round <= ROUNDS; round++) {
        LARGE_INTEGER start, end;
        memset(output, 0, size);
        QueryPerformanceCounter(&start);
        for (int i = 0; i < reads; i++) {
            if (!check(key, size, task)) {
                fprintf(stderr, "FAIL %lu %s round=%d i=%d\n", size, labels[task], round, i);
                return 0;
            }
        }
        QueryPerformanceCounter(&end);
        if (task == READ_ALL && memcmp(input, output, size)) return 0;
        if (round) samples[round - 1] = 1e9 * (end.QuadPart - start.QuadPart) / freq.QuadPart / reads;
    }
    qsort(samples, ROUNDS, sizeof(double), compare);
    printf("%lu\t%s\t%.1f\n", size, labels[task], samples[ROUNDS / 2]);
    return 1;
}

int main(void) {
    HKEY key;
    DWORD made, sizes[] = {4, 4096, LIMIT};
    if (!QueryPerformanceFrequency(&freq)
        || RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieRegSize", 0, NULL, REG_OPTION_VOLATILE,
                           KEY_READ | KEY_WRITE, NULL, &key, &made) || made != REG_CREATED_NEW_KEY) return 1;
    for (DWORD i = 0; i < LIMIT; i++) input[i] = (BYTE)(i * 17 + 1);
    for (unsigned s = 0; s < sizeof sizes / sizeof sizes[0]; s++) {
        DWORD size = sizes[s];
        if (RegSetValueExW(key, L"abc", 0, REG_BINARY, input, size)) return 1;
        for (enum work task = SIZE_ONLY; task <= READ_ALL; task++) {
            if (!measure(key, size, task)) return 1;
        }
    }
    if (RegCloseKey(key)) return 1;
    puts("END");
    return 0;
}
