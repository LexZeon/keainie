/* SPDX-License-Identifier: MIT
 * 一个进程把窗口开到开不出来为止：能开多少扇、错误码是几，别的进程还开不开得了，关一扇以后又开得了几扇
 * （文档「User Objects」：每个进程一个上限，默认 10000） */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND all[70000];

static HWND make(void) { return CreateWindowExA(0, "full", "", WS_POPUP, 0, 0, 10, 10, HWND_MESSAGE, 0, 0, 0); }

static void say(const char *what)
{
    HWND w;
    SetLastError(0);
    w = make();
    printf("%s made %d error %lu\n", what, w != 0, GetLastError());
}

int main(int argc, char **argv)
{
    WNDCLASSA c = { .lpfnWndProc = DefWindowProcA, .lpszClassName = "full" };
    char line[600];
    STARTUPINFOA si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    int n = 0;
    DWORD code = 0;

    RegisterClassA(&c);
    if (argc > 1) {
        say("FULL/other");
        return 0;
    }
    SetLastError(0);
    while (n < 70000 && (all[n] = make())) n++;
    code = GetLastError();
    /* 系统替程序开的也占数，不说准数 */
    printf("FULL/most over9000 %d under10001 %d error %lu\n", n > 9000, n < 10001, code);
    fprintf(stderr, "n %d\n", n);
    say("FULL/again");
    fflush(stdout);
    GetModuleFileNameA(0, line + 1, 500);
    line[0] = '"';
    strcat(line, "\" other");
    if (CreateProcessA(0, line, 0, 0, 1, 0, 0, 0, &si, &pi)) WaitForSingleObject(pi.hProcess, 20000);
    printf("FULL/seen first %d last %d\n", IsWindow(all[0]), IsWindow(all[n - 1]));
    DestroyWindow(all[5]);
    say("FULL/one gone");
    say("FULL/and one more");
    return 0;
}
