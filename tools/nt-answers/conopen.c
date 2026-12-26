/* SPDX-License-Identifier: MIT
 * 照名字开控制台：CreateFile 的 CONIN$、CONOUT$、CON（文档「Console Handles」「CreateFileW」的 Consoles 一段、「Naming Files, Paths, and Namespaces」）。
 * 标准句柄换成了管道的程序要和人说话就这样开；PowerShell 7 一开头就开 CONOUT$。
 *
 * 用法：conopen.exe。自己再开两个：一个带自己的新控制台（藏着的），一个不带控制台（DETACHED_PROCESS），都把答案写进同一个管道。
 * 每行「题号<TAB>答案」。会改状态的调用、GetLastError 都先存变量再打印（手册「出题前五条」）。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static const char *phase;
/* 上一次出错的 NTSTATUS（Win32 的错误码把几种并成一种）；ntdll 导出的，文档里没有这一页，只用来看 */
static LONG (WINAPI *last_status)(void);

/* 开一个，说是哪一端、多大权限 */
static void open_one(const char *id, const WCHAR *name, DWORD access, DWORD share, DWORD how, DWORD flags)
{
    HANDLE h; DWORD err, mode = 0, events = 0, type, n = 0; BOOL is_console, is_input, info, wrote; CONSOLE_SCREEN_BUFFER_INFO sb;
    SetLastError(0xdead);
    h = CreateFileW(name, access, share, NULL, how, flags, NULL);
    err = GetLastError();
    if (h == INVALID_HANDLE_VALUE) {
        LONG status = last_status();
        printf("ConOpen/%s/%s\tfail err=%lu status=%lx\n", phase, id, err, status);
        return;
    }
    type = GetFileType(h);
    is_console = GetConsoleMode(h, &mode);
    is_input = GetNumberOfConsoleInputEvents(h, &events);
    info = GetConsoleScreenBufferInfo(h, &sb);
    wrote = WriteFile(h, "", 0, &n, NULL);
    printf("ConOpen/%s/%s\tok err=%lu type=%lu mode=%d input=%d buffer=%d write=%d\n", phase, id, err, type, is_console, is_input, info, wrote);
    CloseHandle(h);
}

static void attributes(const char *id, const WCHAR *name)
{
    DWORD got, err;
    SetLastError(0xdead);
    got = GetFileAttributesW(name);
    err = GetLastError();
    printf("ConOpen/%s/%s\t%lx err=%lu\n", phase, id, got, got == INVALID_FILE_ATTRIBUTES ? err : 0);
}

static void names(void)
{
    const DWORD rw = GENERIC_READ | GENERIC_WRITE, both = FILE_SHARE_READ | FILE_SHARE_WRITE;
    open_one("conout", L"CONOUT$", rw, both, OPEN_EXISTING, 0);
    open_one("conin", L"CONIN$", rw, both, OPEN_EXISTING, 0);
    open_one("conout_lower", L"conout$", rw, both, OPEN_EXISTING, 0);
    open_one("conin_mixed", L"ConIn$", rw, both, OPEN_EXISTING, 0);
    open_one("conout_read", L"CONOUT$", GENERIC_READ, both, OPEN_EXISTING, 0);
    open_one("conout_write", L"CONOUT$", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("conout_write_share_write", L"CONOUT$", GENERIC_WRITE, FILE_SHARE_WRITE, OPEN_EXISTING, 0);
    open_one("conout_no_access", L"CONOUT$", 0, both, OPEN_EXISTING, 0);
    open_one("conout_no_share", L"CONOUT$", rw, 0, OPEN_EXISTING, 0);
    open_one("conout_no_share_again", L"CONOUT$", rw, 0, OPEN_EXISTING, 0);
    open_one("conin_read", L"CONIN$", GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING, 0);
    open_one("conin_write", L"CONIN$", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("conout_create_new", L"CONOUT$", rw, both, CREATE_NEW, 0);
    open_one("conout_create_always", L"CONOUT$", rw, both, CREATE_ALWAYS, 0);
    open_one("conout_open_always", L"CONOUT$", rw, both, OPEN_ALWAYS, 0);
    open_one("conout_truncate", L"CONOUT$", rw, both, TRUNCATE_EXISTING, 0);
    open_one("conout_overlapped", L"CONOUT$", rw, both, OPEN_EXISTING, FILE_FLAG_OVERLAPPED);
    open_one("conout_backup", L"CONOUT$", rw, both, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
    open_one("con_read", L"CON", GENERIC_READ, both, OPEN_EXISTING, 0);
    open_one("con_write", L"CON", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("con_both", L"CON", rw, both, OPEN_EXISTING, 0);
    open_one("con_none", L"CON", 0, both, OPEN_EXISTING, 0);
    open_one("con_lower_write", L"con", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("con_colon", L"CON:", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("conout_colon", L"CONOUT$:", rw, both, OPEN_EXISTING, 0);
    open_one("conout_space", L"CONOUT$ ", rw, both, OPEN_EXISTING, 0);
    open_one("conout_dot", L"CONOUT$.", rw, both, OPEN_EXISTING, 0);
    open_one("device_conout", L"\\\\.\\CONOUT$", rw, both, OPEN_EXISTING, 0);
    open_one("device_conin", L"\\\\.\\CONIN$", rw, both, OPEN_EXISTING, 0);
    open_one("device_con_write", L"\\\\.\\CON", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("device_con_read", L"\\\\.\\CON", GENERIC_READ, both, OPEN_EXISTING, 0);
    open_one("question_conout", L"\\\\?\\CONOUT$", rw, both, OPEN_EXISTING, 0);
    open_one("dot_conout", L".\\CONOUT$", rw, both, OPEN_EXISTING, 0);
    open_one("folder_conout", L"C:\\Windows\\CONOUT$", rw, both, OPEN_EXISTING, 0);
    open_one("folder_con_write", L"C:\\Windows\\CON", GENERIC_WRITE, both, OPEN_EXISTING, 0);
    open_one("conout_below", L"CONOUT$\\a", rw, both, OPEN_EXISTING, 0);
    attributes("attributes_conout", L"CONOUT$");
    attributes("attributes_conin", L"CONIN$");
    attributes("attributes_con", L"CON");
}

/* 两个句柄说的是不是同一个控制台 */
static void shared(void)
{
    HANDLE a = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE b = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE w = CreateFileW(L"CONOUT$", GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE r = CreateFileW(L"CONOUT$", GENERIC_READ, 3, NULL, OPEN_EXISTING, 0, NULL);
    DWORD was = 0, now = 0, n = 0, err; BOOL ok;
    GetConsoleMode(a, &was);
    ok = SetConsoleMode(a, was ^ ENABLE_WRAP_AT_EOL_OUTPUT);
    GetConsoleMode(b, &now);
    printf("ConOpen/%s/mode_is_shared\t%d %d\n", phase, ok, now == (was ^ ENABLE_WRAP_AT_EOL_OUTPUT));
    SetConsoleMode(a, was);
    /* 权限不够的 */
    ok = GetConsoleMode(w, &now); err = GetLastError();
    printf("ConOpen/%s/mode_of_write_only\t%d err=%lu\n", phase, ok, ok ? 0 : err);
    ok = SetConsoleMode(r, was); err = GetLastError();
    printf("ConOpen/%s/set_mode_of_read_only\t%d err=%lu\n", phase, ok, ok ? 0 : err);
    ok = WriteConsoleW(r, L"x", 1, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_of_read_only\t%d err=%lu\n", phase, ok, ok ? 0 : err);
    n = 0xdead; ok = WriteFile(b, "abc", 3, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_file\t%d n=%lu err=%lu\n", phase, ok, n, ok ? 0 : err);
    n = 0xdead; ok = WriteConsoleA(w, "abc", 3, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_console_a\t%d n=%lu err=%lu\n", phase, ok, n, ok ? 0 : err);
    CloseHandle(a); CloseHandle(b); CloseHandle(w); CloseHandle(r);
}

/* 字的颜色（文档「SetConsoleTextAttribute」）：设了读得回来，另一个句柄也是；没有的位、权限不够的 */
static void colours(void)
{
    static const WORD some[] = {0x4a, 0x07, 0x100, 0xc007, 0xffff};
    HANDLE a = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE b = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE r = CreateFileW(L"CONOUT$", GENERIC_READ, 3, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    CONSOLE_SCREEN_BUFFER_INFO sb; DWORD err; BOOL ok; unsigned i;
    GetConsoleScreenBufferInfo(a, &sb);
    printf("ConOpen/%s/colour_at_first\t%x\n", phase, sb.wAttributes);
    for (i = 0; i < sizeof(some) / sizeof(some[0]); i++) {
        ok = SetConsoleTextAttribute(a, some[i]); err = GetLastError();
        sb.wAttributes = 0xdead;
        GetConsoleScreenBufferInfo(b, &sb);
        printf("ConOpen/%s/colour_%x\t%d err=%lu now=%x\n", phase, some[i], ok, ok ? 0 : err, sb.wAttributes);
    }
    ok = SetConsoleTextAttribute(r, 7); err = GetLastError();
    printf("ConOpen/%s/colour_of_read_only\t%d err=%lu\n", phase, ok, ok ? 0 : err);
    ok = SetConsoleTextAttribute(in, 7); err = GetLastError();
    printf("ConOpen/%s/colour_of_input\t%d err=%lu\n", phase, ok, ok ? 0 : err);
    CloseHandle(a); CloseHandle(b); CloseHandle(r); CloseHandle(in);
}

/* 直接 NtCreateFile：每种 disposition 答的 Information（文档「NtCreateFile」）；往输入端写字答什么 */
static void natively(void)
{
    typedef NTSTATUS (NTAPI *create_t)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG, ULONG,
                                       ULONG, void *, ULONG);
    create_t create = (create_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtCreateFile");
    static WCHAR text[] = L"\\??\\CONOUT$";
    ULONG how; HANDLE in; DWORD n, err; BOOL ok;
    for (how = FILE_SUPERSEDE; how <= FILE_OVERWRITE_IF; how++) {
        UNICODE_STRING name = {sizeof(text) - 2, sizeof(text), text};
        OBJECT_ATTRIBUTES at; IO_STATUS_BLOCK io; HANDLE h = NULL; NTSTATUS status;
        InitializeObjectAttributes(&at, &name, OBJ_CASE_INSENSITIVE, NULL, NULL);
        memset(&io, 0x55, sizeof(io));
        status = create(&h, GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, &at, &io, NULL, 0, 3, how, FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
        printf("ConOpen/%s/native_%lu\t%lx information=%ld\n", phase, how, (long)status, status ? -1 : (long)io.Information);
        if (!status) CloseHandle(h);
    }
    in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    n = 0xdead; ok = WriteFile(in, "abc", 3, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_file_to_input\t%d n=%lu err=%lu\n", phase, ok, n, ok ? 0 : err);
    n = 0xdead; ok = WriteFile(in, "", 0, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_nothing_to_input\t%d n=%lu err=%lu\n", phase, ok, n, ok ? 0 : err);
    n = 0xdead; ok = WriteConsoleA(in, "abc", 3, &n, NULL); err = GetLastError();
    printf("ConOpen/%s/write_console_a_to_input\t%d n=%lu err=%lu\n", phase, ok, n, ok ? 0 : err);
    CloseHandle(in);
}

static int child(const char *what, DWORD flags)
{
    char path[MAX_PATH], line[MAX_PATH + 40];
    STARTUPINFOA si; PROCESS_INFORMATION pi; DWORD code = 99;
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" %s", path, what);
    si.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_HIDE;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    fflush(stdout);
    SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, flags, NULL, NULL, &si, &pi)) {
        printf("ConOpen/%s/start\tfail err=%lu\n", what, GetLastError());
        return 1;
    }
    WaitForSingleObject(pi.hProcess, 30000);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("ConOpen/%s/exit\t%lu\n", what, code);
    CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    return 0;
}

int main(int argc, char **argv)
{
    last_status = (LONG (WINAPI *)(void))(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlGetLastNtStatus");
    if (argc < 2) {
        child("new", CREATE_NEW_CONSOLE);
        child("no_window", CREATE_NO_WINDOW);
        child("none", DETACHED_PROCESS);
        printf("END\tok\n");
        return 0;
    }
    phase = argv[1];
    if (!strcmp(phase, "no_window")) {   /* 看不见的控制台和看得见的一样开 */
        open_one("conout", L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, OPEN_EXISTING, 0);
        open_one("conin", L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, OPEN_EXISTING, 0);
        return 7;
    }
    names();
    if (!strcmp(phase, "new")) {
        shared();
        natively();
        colours();
        FreeConsole();
        open_one("conout_after_free", L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, OPEN_EXISTING, 0);
        open_one("conin_after_free", L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, OPEN_EXISTING, 0);
        open_one("con_after_free", L"CON", GENERIC_WRITE, 3, OPEN_EXISTING, 0);
    }
    return 7;
}
