/* 别人交来的标准输出能做什么：cmd 的 >、>>、管道，和自己用 CreatePipe、CreateFile 开的（文档「GetFileInformationByHandleEx」「CreatePipe」） */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
static char out[4000];
static void tell(const char *who, HANDLE h)
{
    BYTE info[64]; PUBLIC_OBJECT_BASIC_INFORMATION b; BY_HANDLE_FILE_INFORMATION all; DWORD t, e0, e1, e2; BOOL x, y, z; NTSTATUS s;
    t = GetFileType(h);
    SetLastError(0); x = GetFileInformationByHandleEx(h, FileBasicInfo, info, 40); e0 = x ? 0 : GetLastError();
    SetLastError(0); y = GetFileInformationByHandleEx(h, FileStandardInfo, info, 24); e1 = y ? 0 : GetLastError();
    SetLastError(0); z = GetFileInformationByHandle(h, &all); e2 = z ? 0 : GetLastError();
    memset(&b, 0, sizeof b); s = NtQueryObject(h, ObjectBasicInformation, &b, sizeof b, 0);
    sprintf(out + strlen(out), "%s type=%lu access=%lx basic=%d/%lu standard=%d/%lu all=%d/%lu s=%lx\r\n", who, t, b.GrantedAccess, x, e0, y, e1, z, e2, s);
}
static void child(const char *me, const char *who, const char *tail)
{
    char line[1500], path[] = "stdaccess.tmp"; STARTUPINFOA si; PROCESS_INFORMATION pi; HANDLE f; DWORD got = 0; char text[600];
    SetEnvironmentVariableA("WHO", who); DeleteFileA("stdaccess.txt");
    sprintf(line, "cmd.exe /c \"\"%s\" child %s\"", me, tail); memset(&si, 0, sizeof si); si.cb = sizeof si;
    if (!CreateProcessA(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi)) { sprintf(out + strlen(out), "%s no %lu\r\n", who, GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    f = CreateFileA("stdaccess.txt", GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); ReadFile(f, text, 599, &got, 0); text[got] = 0; strcat(out, text); CloseHandle(f);
    DeleteFileA("stdaccess.txt"); DeleteFileA(path);
}
int main(int n, char **v)
{
    DWORD w; HANDLE f, r, p; char me[600], temp[300];
    if (n > 1 && !strcmp(v[1], "child")) {
        char who[100] = ""; GetEnvironmentVariableA("WHO", who, 90); tell(who, GetStdHandle(STD_OUTPUT_HANDLE));
        f = CreateFileA("stdaccess.txt", GENERIC_WRITE, 7, 0, CREATE_ALWAYS, 0, 0); WriteFile(f, out, strlen(out), &w, 0); CloseHandle(f); return 0;
    }
    GetModuleFileNameA(0, me, 600); GetTempPathA(300, temp); SetCurrentDirectoryA(temp);
    f = CreateFileA("stdaccess.tmp", GENERIC_WRITE, 7, 0, CREATE_ALWAYS, 0, 0); tell("write", f); CloseHandle(f);
    f = CreateFileA("stdaccess.tmp", GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); tell("read", f); CloseHandle(f);
    f = CreateFileA("stdaccess.tmp", FILE_APPEND_DATA, 7, 0, OPEN_EXISTING, 0, 0); tell("append", f); CloseHandle(f);
    f = CreateFileA("stdaccess.tmp", 0, 7, 0, OPEN_EXISTING, 0, 0); tell("nothing", f); CloseHandle(f);
    DeleteFileA("stdaccess.tmp");
    CreatePipe(&r, &p, 0, 0); tell("pipe-read", r); tell("pipe-write", p); CloseHandle(r); CloseHandle(p);
    f = CreateFileA("NUL", GENERIC_WRITE, 7, 0, OPEN_EXISTING, 0, 0); tell("nul", f); CloseHandle(f);
    child(me, "cmd-file", "> stdaccess.tmp"); child(me, "cmd-append", ">> stdaccess.tmp"); child(me, "cmd-nul", "> nul"); child(me, "cmd-pipe", "| more > nul");
    f = GetStdHandle(STD_OUTPUT_HANDLE); fwrite(out, 1, strlen(out), stdout); fflush(stdout); return 0;
}
