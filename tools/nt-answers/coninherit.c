// 控制台的句柄交给子进程以后，照号码还用不用得了（system、_spawn、make、git 都靠这个把输出接过去）
// SPDX-License-Identifier: MIT
// gcc -O2 -static coninherit.c -o coninherit.exe
// 文档「Console Handles」「Handle Inheritance」「Creation of a Console」。自己另开一个系统自己的控制台，在里面开子进程，
// 子进程拿父进程的号码去问。结果写文件，父进程印出来。
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <io.h>
#include <fcntl.h>

static FILE *to;

static void ask(const char *what, HANDLE h) {
    DWORD m = 0, e, flags = 0, n = 0;
    CONSOLE_SCREEN_BUFFER_INFO b = {0};
    SetLastError(0);
    BOOL mode = GetConsoleMode(h, &m);
    e = GetLastError();
    BOOL look = GetConsoleScreenBufferInfo(h, &b);
    SetLastError(0);
    DWORD type = GetFileType(h);
    GetHandleInformation(h, &flags);
    BOOL wrote = look && WriteConsoleW(h, L"x", 1, &n, NULL);
    fprintf(to, " %s 模式%d/%lu 屏%d 写%d 类型%lu 标%lu;", what, mode, mode ? 0 : e, look, wrote, type, flags);
}

static HANDLE number(const char *s) { return (HANDLE)(INT_PTR)strtoll(s, NULL, 16); }

static int child(char **v) {
    if (!(to = fopen("ci-out.txt", "a"))) return 3;
    fprintf(to, "%s", v[2]);
    ask("入", number(v[3])), ask("出", number(v[4])), ask("另开", number(v[5])), ask("另一屏", number(v[6])), ask("不继承", number(v[7]));
    HANDLE s = GetStdHandle(STD_OUTPUT_HANDLE);
    ask("标准出", s);
    fprintf(to, " 有窗口%d\n", GetConsoleWindow() != NULL);
    fclose(to);
    return 0;
}

static char me[MAX_PATH];
static HANDLE in, out, more, other, kept;

static void run(const char *name, BOOL inherit, DWORD flags, BOOL told) {
    char line[600];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION p;
    if (told) si.dwFlags = STARTF_USESTDHANDLES, si.hStdInput = in, si.hStdOutput = more, si.hStdError = more;
    snprintf(line, sizeof line, "\"%s\" child %s %llx %llx %llx %llx %llx", me, name, (long long)(INT_PTR)in, (long long)(INT_PTR)out,
             (long long)(INT_PTR)more, (long long)(INT_PTR)other, (long long)(INT_PTR)kept);
    if (!CreateProcessA(NULL, line, NULL, NULL, inherit, flags, NULL, NULL, &si, &p)) return;
    WaitForSingleObject(p.hProcess, 20000);
    CloseHandle(p.hProcess), CloseHandle(p.hThread);
}

static void shell(const char *name, const char *line) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    int r = system(line);
    GetConsoleScreenBufferInfo(out, &b);
    to = fopen("ci-out.txt", "a");
    fprintf(to, "%s 答%d 光标%d,%d\n", name, r, b.dwCursorPosition.X, b.dwCursorPosition.Y);
    fclose(to);
}

static int one(void) {
    SECURITY_ATTRIBUTES yes = {sizeof yes, NULL, TRUE};
    CONSOLE_SCREEN_BUFFER_INFO b;
    COORD at = {5, 3};
    char line[700];
    /* 先垫一百个：号码小的，子进程自己开的句柄会碰巧撞上 */
    for (int i = 0; i < 100; i++) CreateEventW(NULL, TRUE, FALSE, NULL);
    DuplicateHandle(GetCurrentProcess(), GetStdHandle(STD_INPUT_HANDLE), GetCurrentProcess(), &in, 0, TRUE, DUPLICATE_SAME_ACCESS);
    DuplicateHandle(GetCurrentProcess(), GetStdHandle(STD_OUTPUT_HANDLE), GetCurrentProcess(), &out, 0, TRUE, DUPLICATE_SAME_ACCESS);
    more = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &yes, OPEN_EXISTING, 0, NULL);
    kept = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    other = CreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &yes, CONSOLE_TEXTMODE_BUFFER, NULL);
    run("继承", TRUE, 0, FALSE), run("不继承", FALSE, 0, FALSE), run("指定", TRUE, 0, TRUE), run("指定不继承", FALSE, 0, TRUE);
    run("脱离", TRUE, DETACHED_PROCESS, FALSE), run("无窗口", TRUE, CREATE_NO_WINDOW, FALSE), run("新开", TRUE, CREATE_NEW_CONSOLE, FALSE);
    /* 子进程写到另一屏的，父进程看得到 */
    GetConsoleScreenBufferInfo(other, &b);
    to = fopen("ci-out.txt", "a");
    fprintf(to, "另一屏的光标 %d,%d\n", b.dwCursorPosition.X, b.dwCursorPosition.Y);
    fclose(to);
    SetConsoleCursorPosition(out, at);
    shell("system echo", "echo hello");
    shell("system cls", "cls");
    snprintf(line, sizeof line, "\"%s\" child 经cmd %llx %llx %llx %llx %llx", me, (long long)(INT_PTR)in, (long long)(INT_PTR)out, (long long)(INT_PTR)more,
             (long long)(INT_PTR)other, (long long)(INT_PTR)kept);
    shell("system 自己", line);
    return 0;
}

static LSTATUS put(HKEY k, const WCHAR *name, const WCHAR *v) {
    return v ? RegSetValueExW(k, name, 0, REG_SZ, (const BYTE *)v, (DWORD)(wcslen(v) + 1) * 2) : RegDeleteValueW(k, name);
}

int main(int c, char **v) {
    GetModuleFileNameA(NULL, me, MAX_PATH);
    if (c > 7 && !strcmp(v[1], "child")) return child(v);
    if (c > 1 && !strcmp(v[1], "one")) return one();
    /* 新开的控制台默认交给 Windows Terminal；要问系统自己的，临时换回去，问完还原 */
    static const WCHAR *names[] = {L"DelegationConsole", L"DelegationTerminal"};
    WCHAR old[2][64];
    BOOL had[2];
    HKEY k = NULL;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Console\\%%Startup", 0, NULL, 0, KEY_READ | KEY_WRITE, NULL, &k, NULL);
    for (int i = 0; i < 2; i++) {
        DWORD n = sizeof old[i];
        had[i] = !RegQueryValueExW(k, names[i], NULL, NULL, (BYTE *)old[i], &n);
        put(k, names[i], L"{B23D10C0-E52E-411E-9D5B-C09FDF709C7D}");
    }
    char line[400];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION p;
    remove("ci-out.txt");
    snprintf(line, sizeof line, "\"%s\" one", me);
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_NEW_CONSOLE, NULL, NULL, &si, &p)) WaitForSingleObject(p.hProcess, 60000);
    for (int i = 0; i < 2; i++) put(k, names[i], had[i] ? old[i] : NULL);
    RegCloseKey(k);
    _setmode(1, _O_BINARY);
    FILE *f = fopen("ci-out.txt", "rb");
    char b[4096];
    size_t n;
    while (f && (n = fread(b, 1, sizeof b, f))) for (size_t i = 0; i < n; i++) if (b[i] != '\r') putchar(b[i]);
    puts("END");
    return 0;
}
