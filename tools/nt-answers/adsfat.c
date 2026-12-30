/* SPDX-License-Identifier: MIT
 * FAT32、exFAT 上写附加流、列流、抄一个带流的文件过去、建符号链接和联接，各答什么。
 * 要一块这样的盘：参数是它的根（T:\）；不给参数时用 diskpart 在工作文件夹里建一个虚拟盘（要提权，只在一次性的机器上这样跑）。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static DWORD n;
static const char *kind;
static DWORD done(BOOL ok) { return ok ? 0 : GetLastError(); }
static DWORD run(WCHAR *line)
{
    STARTUPINFOW info = { sizeof(info) }; PROCESS_INFORMATION process; DWORD code = 999;
    HANDLE quiet = CreateFileW(L"NUL", GENERIC_WRITE, 3, &(SECURITY_ATTRIBUTES){ sizeof(SECURITY_ATTRIBUTES), NULL, TRUE }, OPEN_EXISTING, 0, NULL);
    info.dwFlags = STARTF_USESTDHANDLES; info.hStdOutput = info.hStdError = quiet;
    if (CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &info, &process)) { WaitForSingleObject(process.hProcess, 120000); GetExitCodeProcess(process.hProcess, &code); CloseHandle(process.hProcess); CloseHandle(process.hThread); }
    CloseHandle(quiet);
    return code;
}
static DWORD try(const WCHAR *name, DWORD access, DWORD how)
{
    HANDLE h = CreateFileW(name, access, 7, NULL, how, 0, NULL);
    DWORD error = h == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    if (!error && access == GENERIC_WRITE) WriteFile(h, "text", 4, &n, NULL);
    if (!error) CloseHandle(h);
    return error;
}
static void streams(const char *what, const WCHAR *name)
{
    WIN32_FIND_STREAM_DATA found; HANDLE h = FindFirstStreamW(name, FindStreamInfoStandard, &found, 0);
    printf("Adsfat/%s_%s\t", kind, what);
    if (h == INVALID_HANDLE_VALUE) { printf("no(%lu)\n", GetLastError()); return; }
    do printf("%S=%lld ", found.cStreamName, found.StreamSize.QuadPart); while (FindNextStreamW(h, &found));
    puts(""); FindClose(h);
}
static void suite(const WCHAR *root)
{
    WCHAR here[MAX_PATH], line[] = L"cmd /c mklink /J junction dd"; DWORD flags = 0;
    GetCurrentDirectoryW(MAX_PATH, here);
    try(L"src", GENERIC_WRITE, CREATE_ALWAYS); try(L"src:s", GENERIC_WRITE, CREATE_ALWAYS);
    WCHAR from[600]; swprintf(from, 600, L"%s\\src", here);
    if (!SetCurrentDirectoryW(root)) { printf("Adsfat/%s\tno disk\n", kind); return; }
    GetVolumeInformationW(root, NULL, 0, NULL, NULL, &flags, NULL, 0);
    printf("Adsfat/%s_flags\tstreams=%d reparse=%d links=%d\n", kind, !!(flags & FILE_NAMED_STREAMS), !!(flags & FILE_SUPPORTS_REPARSE_POINTS), !!(flags & FILE_SUPPORTS_HARD_LINKS));
    try(L"ff", GENERIC_WRITE, CREATE_ALWAYS);
    printf("Adsfat/%s_open\tcreate=%lu always=%lu open=%lu default=%lu fresh=%lu", kind, try(L"ff:s", GENERIC_WRITE, CREATE_NEW), try(L"ff:s", GENERIC_WRITE, CREATE_ALWAYS), try(L"ff:s", GENERIC_READ, OPEN_EXISTING), try(L"ff::$DATA", GENERIC_READ, OPEN_EXISTING), try(L"new:s", GENERIC_WRITE, CREATE_NEW));
    printf(" left=%d delete=%lu attributes=%lu\n", GetFileAttributesW(L"new") != INVALID_FILE_ATTRIBUTES, done(DeleteFileW(L"ff:s")), done(GetFileAttributesW(L"ff:s") != INVALID_FILE_ATTRIBUTES));
    streams("list", L"ff");
    printf("Adsfat/%s_copy\t%lu\n", kind, done(CopyFileW(from, L"copied", FALSE))); streams("copied", L"copied");
    CreateDirectoryW(L"dd", NULL);
    printf("Adsfat/%s_links\tfile=%lu folder=%lu", kind, done(CreateSymbolicLinkW(L"lf", L"ff", 2)), done(CreateSymbolicLinkW(L"ld", L"dd", 3)));
    printf(" junction=%lu hard=%lu left=%d%d%d\n", run(line), done(CreateHardLinkW(L"hard", L"ff", NULL)), GetFileAttributesW(L"lf") != INVALID_FILE_ATTRIBUTES, GetFileAttributesW(L"ld") != INVALID_FILE_ATTRIBUTES, GetFileAttributesW(L"junction") != INVALID_FILE_ATTRIBUTES);
    DeleteFileW(L"ff"); DeleteFileW(L"copied"); DeleteFileW(L"new"); DeleteFileW(L"hard"); DeleteFileW(L"lf"); RemoveDirectoryW(L"ld"); RemoveDirectoryW(L"junction"); RemoveDirectoryW(L"dd");
    SetCurrentDirectoryW(here); DeleteFileW(L"src");
}
int main(int count, char **args)
{
    static const struct { const char *kind, *format; } disks[] = { { "fat32", "fat32" }, { "exfat", "exfat" } };
    char script[900], here[MAX_PATH];
    if (count > 1) { WCHAR root[MAX_PATH]; MultiByteToWideChar(CP_UTF8, 0, args[1], -1, root, MAX_PATH); kind = count > 2 ? args[2] : "disk"; suite(root); return 0; }
    GetCurrentDirectoryA(MAX_PATH, here);
    for (int i = 0; i < 2; i++) {
        for (int step = 0; step < 2; step++) {
            HANDLE h = CreateFileW(L"script.txt", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WCHAR line[] = L"diskpart /s script.txt";
            sprintf(script, step ? "select vdisk file=\"%s\\disk%d.vhd\"\r\ndetach vdisk\r\n"
                                 : "create vdisk file=\"%s\\disk%d.vhd\" maximum=200 type=expandable\r\nattach vdisk\r\ncreate partition primary\r\nformat fs=%s quick\r\nassign letter=T\r\n", here, i, disks[i].format);
            WriteFile(h, script, (DWORD)strlen(script), &n, NULL); CloseHandle(h);
            kind = disks[i].kind;
            DWORD code = run(line);
            if (step) break;
            printf("Adsfat/%s_made\t%lu\n", kind, code); Sleep(2000); suite(L"T:\\");
        }
        WCHAR name[20]; swprintf(name, 20, L"disk%d.vhd", i); DeleteFileW(name);
    }
    DeleteFileW(L"script.txt");
    return 0;
}
