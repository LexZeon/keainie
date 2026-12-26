/* SPDX-License-Identifier: MIT
 * 哪些名字是设备：CON、CONIN$、CONOUT$、NUL、AUX、PRN、COM1、LPT1 这些，带扩展名的、带文件夹的、后面有点有空格有冒号的。
 * 三个问法：RtlIsDosDeviceName_U（从第几个字节起、多少字节）、换成的 NT 名字（RtlDosPathNameToNtPathName_U）、CreateFileW 建出来的是什么、
 * 文件夹里有没有多出一个文件。每行一个答案：Devnames/<名字>\t<前两个的> <种类或错误码> <有没有这个文件> */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef ULONG(NTAPI *IsDevice)(const WCHAR *);
typedef BOOLEAN(NTAPI *ToNt)(const WCHAR *, UNICODE_STRING *, WCHAR **, void *);

static WCHAR here[300];
static IsDevice is_device;
static ToNt to_nt;

static int listed(const WCHAR *last)
{
    WIN32_FIND_DATAW data;
    HANDLE h = FindFirstFileW(L"*", &data);
    int found = 0;
    do found |= !lstrcmpiW(data.cFileName, last); while (FindNextFileW(h, &data));
    FindClose(h);
    return found;
}

/* 不是英文的字写成 ^00b9 这样：控制台的字码两边不一样 */
static void say(const WCHAR *text)
{
    for (; *text; text++)
        if (*text < 127) putchar(*text); else printf("^%04x", *text);
}

static void ask(const WCHAR *shown, const WCHAR *name, int make)
{
    const WCHAR *last = wcsrchr(name, '\\') ? wcsrchr(name, '\\') + 1 : name;
    UNICODE_STRING nt = {0};
    WCHAR *in = NULL, whole[600];
    HANDLE h;
    ULONG device = is_device(name);
    /* 从这个文件夹写起的，不算文件夹有多长 */
    if (device && !wcsncmp(name, here, lstrlenW(here))) device -= lstrlenW(here) * 2 << 16;
    printf("Devnames/%ls\t%lx", shown, device);
    if (!to_nt(name, &nt, NULL, NULL)) printf(" none");
    else {
        /* 完整的名字里去掉这个文件夹 */
        in = wcsstr(nt.Buffer, here);
        if (in) printf(" HERE"); else printf(" ");
        say(in ? in + lstrlenW(here) : nt.Buffer);
    }
    if (make) {
        h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) printf(" err=%lu", GetLastError()); else { printf(" type=%lu", GetFileType(h)); CloseHandle(h); }
        printf(" file=%d", listed(last));
        /* 冒号后面是流的名字，建出来的是前面那个文件 */
        wsprintfW(whole, L"\\\\?\\%s\\%s", here, last);
        DeleteFileW(whole);
        if (wcschr(last, ':')) { *wcschr(whole + 7, ':') = 0; DeleteFileW(whole); }
    }
    printf("\n");
}

int main(void)
{
    static const WCHAR *devices[] = {L"CON", L"CONIN$", L"CONOUT$", L"NUL", L"AUX", L"PRN", L"COM1", L"COM9", L"LPT1", L"LPT9",
        L"COM0", L"LPT0", L"COM10", L"COM\u00b9", L"COM\u00b2", L"LPT\u00b3", L"CLOCK$", L"CONERR$", L"CON1", L"NULL"};
    /* %：设备的名字 */
    static const WCHAR *shapes[] = {L"%", L"%.txt", L"%.", L"%..", L"% ", L"% .txt", L"%:", L"%:x", L"%.:", L".\\%", L".\\%.txt", L"HERE\\%", L"HERE\\%.txt", L"HERE\\% ",
        L"HERE\\%:", L"C:%", L"./%", L"sub.%", L" %", L"\\\\?\\HERE\\%", L"\\\\.\\%", L"\\\\.\\%.txt", L"\\\\?\\%", L"nope\\%", L"..\\devnames_work\\%", L"\\\\server\\share\\%"};
    HMODULE ntdll = GetModuleHandleA("ntdll.dll");
    WCHAR name[700], shown[80];
    unsigned d, s;
    is_device = (IsDevice)(void *)GetProcAddress(ntdll, "RtlIsDosDeviceName_U");
    to_nt = (ToNt)(void *)GetProcAddress(ntdll, "RtlDosPathNameToNtPathName_U");
    setvbuf(stdout, NULL, _IONBF, 0);
    SetConsoleOutputCP(CP_UTF8);
    GetCurrentDirectoryW(300, here);
    lstrcatW(here, L"\\devnames_work");
    CreateDirectoryW(here, NULL);
    SetCurrentDirectoryW(here);
    for (d = 0; d < sizeof devices / sizeof *devices; d++) {
        for (s = 0; s < sizeof shapes / sizeof *shapes; s++) {
            const WCHAR *from = shapes[s];
            WCHAR *at = name;
            /* 平常的几个每种写法都问，别的只问光名字、带扩展名、带文件夹的 */
            if (d >= 10 && s != 0 && s != 1 && s != 9 && s != 11) continue;
            for (; *from; from++) {
                if (*from == '%') { lstrcpyW(at, devices[d]); at += lstrlenW(at); }
                else if (!wcsncmp(from, L"HERE", 4)) { lstrcpyW(at, here); at += lstrlenW(at); from += 3; }
                else *at++ = *from;
            }
            *at = 0;
            for (at = shown, from = shapes[s]; *from; from++)
                if (*from == '%') { lstrcpyW(at, devices[d]); at += lstrlenW(at); if (at[-1] > 126) { WCHAR c = at[-1]; at--; at += wsprintfW(at, L"^%04x", c); } } else *at++ = *from;
            *at = 0;
            /* 真的串口、打印口、网络上的不去开 */
            ask(shown, name, !(d >= 5 && d < 12 && (s == 20 || s == 21)) && s != 25);
        }
    }
    SetCurrentDirectoryW(L"..");
    printf("Devnames/clean\t%d\n", RemoveDirectoryW(here));
    return 0;
}
