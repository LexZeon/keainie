/* SPDX-License-Identifier: MIT
 * 文档「_tempnam, _wtempnam」「GetTempFileNameW」：前者整个前缀都留、接序号、不建文件；后者只留三个字符。
 * PyInstaller 打包的程序靠它建带进程号的临时文件夹，建完再核对名字。
 * 两份 C 运行库各问一遍；不印路径，只印落在哪一处：T 是 TMP 指的，D 是传进去的，N 是没给，其余原样。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

typedef wchar_t *(__cdecl *temp_fn)(const wchar_t *, const wchar_t *);
typedef int (__cdecl *put_fn)(const wchar_t *);
typedef int (__cdecl *pid_fn)(void);
typedef void (__cdecl *free_fn)(void *);
static wchar_t tmp[MAX_PATH], other[MAX_PATH];

static const wchar_t *leaf(const wchar_t *s)
{
    const wchar_t *p = wcsrchr(s, L'\\');
    return p ? p + 1 : s;
}

static const char *place(const wchar_t *s)
{
    static char text[MAX_PATH * 3];
    if (!s) return "N";
    size_t n = leaf(s) - s;
    if (n == wcslen(tmp) + 1 && !_wcsnicmp(s, tmp, n - 1)) return "T";
    if (n == wcslen(other) + 1 && !_wcsnicmp(s, other, n - 1)) return "D";
    snprintf(text, sizeof(text), "%.*ls", (int)n, s);
    return text;
}

static int digits(const wchar_t *s) { return *s && !s[wcsspn(s, L"0123456789")]; }

int main(void)
{
    static const char *const crts[] = {"msvcrt", "ucrtbase"};
    wchar_t base[MAX_PATH], pre[32], file[MAX_PATH], put[MAX_PATH + 8], bad[MAX_PATH], big[400];
    DWORD n = GetTempPathW(MAX_PATH, base);
    if (!n || n >= MAX_PATH - 40) return 1;
    swprintf(tmp, MAX_PATH, L"%lskeainie-t%lu", base, GetCurrentProcessId());
    swprintf(other, MAX_PATH, L"%lskeainie-d%lu", base, GetCurrentProcessId());
    swprintf(bad, MAX_PATH, L"%lskeainie-none%lu", base, GetCurrentProcessId());
    CreateDirectoryW(tmp, NULL);
    CreateDirectoryW(other, NULL);
    for (int c = 0; c < 2; ++c) {
        const char *who = crts[c];
        HMODULE m = LoadLibraryA(who);
        temp_fn temp = (temp_fn)(void *)GetProcAddress(m, "_wtempnam");
        put_fn putenv_ = (put_fn)(void *)GetProcAddress(m, "_wputenv");
        pid_fn pid = (pid_fn)(void *)GetProcAddress(m, "_getpid");
        free_fn release = (free_fn)(void *)GetProcAddress(m, "free");
        if (!temp || !putenv_ || !pid || !release) return 1;
        swprintf(pre, 32, L"_MEI%08x", (unsigned)pid());
        printf("答 %s/pid\t%d\n", who, (DWORD)pid() == GetCurrentProcessId());
        swprintf(put, MAX_PATH + 8, L"TMP=%ls", tmp);
        putenv_(put);
        wchar_t *a = temp(other, pre), *b = temp(other, pre);
        int full = a && !wcsncmp(leaf(a), pre, 12);
        printf("答 %s/full\t%d %s\n", who, full, place(a));
        printf("答 %s/number\t%d\n", who, full && digits(leaf(a) + 12));
        printf("答 %s/step\t%ld\n", who, full && b ? wcstol(leaf(b) + 12, NULL, 10) - wcstol(leaf(a) + 12, NULL, 10) : -1L);
        printf("答 %s/absent\t%d\n", who, a && GetFileAttributesW(a) == INVALID_FILE_ATTRIBUTES);
        /* 下一个名字已经有人占着：跳过去 */
        if (full && b) {
            wchar_t taken[MAX_PATH];
            swprintf(taken, MAX_PATH, L"%ls\\%ls%ld", tmp, pre, wcstol(leaf(b) + 12, NULL, 10) + 1);
            CreateDirectoryW(taken, NULL);
            wchar_t *d = temp(other, pre);
            printf("答 %s/taken\t%ld\n", who, d ? wcstol(leaf(d) + 12, NULL, 10) - wcstol(leaf(b) + 12, NULL, 10) : -1L);
            release(d);
            RemoveDirectoryW(taken);
        }
        release(a);
        release(b);
        a = temp(other, NULL);
        printf("答 %s/noprefix\t%s %d\n", who, place(a), a && digits(leaf(a)));
        release(a);
        wmemset(big, L'p', 399);
        big[399] = 0;
        a = temp(other, big);
        printf("答 %s/longprefix\t%s %d\n", who, place(a), a ? (int)wcslen(leaf(a)) >= 399 : -1);
        release(a);
        a = temp(other, L"x\\y");
        printf("答 %s/slashprefix\t%d\n", who, a != NULL);
        release(a);
        for (int t = 0; t < 3; ++t) {
            /* TMP：没有、指着不存在的、是空的 */
            swprintf(put, MAX_PATH + 8, L"TMP=%ls", t == 1 ? bad : L"");
            if (t == 2) { swprintf(put, MAX_PATH + 8, L"TMP=%ls\\", tmp); }
            putenv_(put);
            static const char *const name[] = {"unset", "missing", "slash"};
            const wchar_t *dirs[] = {other, bad, NULL, L""};
            for (int d = 0; d < 4; ++d) {
                a = temp(dirs[d], L"q");
                printf("答 %s/%s/%d\t%s\n", who, name[t], d, place(a));
                release(a);
            }
        }
    }
    printf("答 GetTempFileName/three\t%d\n", GetTempFileNameW(tmp, L"abcdef", 1, file) && !wcscmp(leaf(file), L"abc1.tmp"));
    RemoveDirectoryW(tmp);
    RemoveDirectoryW(other);
    puts("END");
    return 0;
}
