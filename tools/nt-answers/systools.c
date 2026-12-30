/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands 和 GetExitCodeProcess。公开命令页没有列全的状态。
 * 在真 Windows 的空目录运行，只起系统目录里的程序，所有样本在新建的相对目录里。
 * 只报退出值、标准输出长度和已知样本的摘要种类，不收路径、账户、网卡。 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <string.h>

static int ask(const char *key, const WCHAR *exe, const WCHAR *args)
{
    WCHAR path[MAX_PATH], line[1024];
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    DWORD code = 0, n = 0;
    char text[4097] = {0};
    DWORD dir = GetSystemDirectoryW(path, MAX_PATH);
    if (!dir || dir + wcslen(exe) + 6 > MAX_PATH) return 1;
    wcscat(path, L"\\");
    wcscat(path, exe);
    wcscat(path, L".exe");
    if (swprintf(line, 1024, L"\"%ls\" %ls", path, args) < 0) return 1;
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = CreateFileW(L"src\\abc", GENERIC_READ, FILE_SHARE_READ, &sa, OPEN_EXISTING, 0, NULL);
    si.hStdOutput = CreateFileW(L"answer", GENERIC_WRITE | GENERIC_READ, FILE_SHARE_READ, &sa, CREATE_ALWAYS, 0, NULL);
    si.hStdError = CreateFileW(L"NUL", GENERIC_WRITE, FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, NULL);
    if (si.hStdInput == INVALID_HANDLE_VALUE || si.hStdOutput == INVALID_HANDLE_VALUE ||
        si.hStdError == INVALID_HANDLE_VALUE) return 1;
    int failed = 0;
    if (!CreateProcessW(path, line, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
        printf("%s\tcreate=%lu\n", key, GetLastError());
    } else {
        CloseHandle(pi.hThread);
        if (WaitForSingleObject(pi.hProcess, 15000) != WAIT_OBJECT_0 ||
            !GetExitCodeProcess(pi.hProcess, &code)) {
            printf("%s\twait\n", key);
            failed = 1;
        } else {
            DWORD length = GetFileSize(si.hStdOutput, NULL);
            SetFilePointer(si.hStdOutput, 0, NULL, FILE_BEGIN);
            if (!ReadFile(si.hStdOutput, text, sizeof(text)-1, &n, NULL)) failed = 1;
            printf("%s\t%08lx\t%lu", key, code, length);
            if (!strcmp(key,"cert-default"))
                printf("\tsha1=%d sha256=%d", !!strstr(text, "a9993e364706816a"), !!strstr(text, "ba7816bf8f01cfea"));
            printf("\n");
        }
        CloseHandle(pi.hProcess);
    }
    CloseHandle(si.hStdInput);
    CloseHandle(si.hStdOutput);
    CloseHandle(si.hStdError);
    return failed;
}

int main(void)
{
    WCHAR dir[64];
    swprintf(dir, 64, L"systools-%lu", GetCurrentProcessId());
    if (!CreateDirectoryW(dir, NULL) || !SetCurrentDirectoryW(dir) ||
        !CreateDirectoryW(L"src", NULL) || !CreateDirectoryW(L"dst", NULL)) return 1;
    FILE *f = fopen("src\\abc", "wb");
    if (!f || fwrite("abc", 1, 3, f) != 3 || fclose(f)) return 1;
#define ASK(key, exe, args) if (ask(key, L##exe, L##args)) return 1
    ASK("where-switch", "where", "/bad cmd");
    ASK("where-mixed", "where", "/q cmd.exe missing240.none");
    ASK("where-literal", "where", "/q src\\abc");
    ASK("find-missing", "findstr", "abc missing240.none");
    ASK("find-short", "findstr", "/x /n abc src\\abc");
    ASK("find-invalid", "findstr", "/bad");
    ASK("robocopy-list", "robocopy", "src dst /l /r:0 /w:0");
    ASK("robocopy-missing", "robocopy", "missing240 dst /r:0 /w:0");
    ASK("xcopy-none", "xcopy", "src\\*.absent dst /y");
    ASK("xcopy-list", "xcopy", "src\\* dst /l /y");
    ASK("timeout-redir", "timeout", "/t 0 /nobreak");
    ASK("choice-redir", "choice", "/c AB /t 1 /d B");
    ASK("cert-default", "certutil", "-hashfile src\\abc");
    ASK("cert-missing", "certutil", "-hashfile missing240.none SHA256");
    ASK("cert-existing", "certutil", "-encode src\\abc answer-existing");
    ASK("cert-existing-again", "certutil", "-encode src\\abc answer-existing");
    ASK("fsutil-existing", "fsutil", "file createnew answer-existing 1");
    ASK("icacls-missing", "icacls", "missing240.none");
    ASK("service-missing", "sc", "query KeainieQuestion240Missing");
    ASK("task-missing", "schtasks", "/query /tn KeainieQuestion240Missing");
    ASK("systeminfo-bad", "systeminfo", "/fo list /nh");
    DeleteFileW(L"answer");
    DeleteFileW(L"answer-existing");
    DeleteFileW(L"src\\abc");
    RemoveDirectoryW(L"src");
    RemoveDirectoryW(L"dst");
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(dir)) return 1;
    return 0;
}
