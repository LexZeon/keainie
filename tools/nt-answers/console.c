/* SPDX-License-Identifier: MIT
 * 控制台（里程碑 M1：命令行工具在终端里用）：程序在控制台里时，标准句柄是控制台的输入端、输出端，
 * 能问模式、能用 WriteConsoleW 写 UTF-16。文档「GetConsoleMode」「SetConsoleMode」「GetNumberOfConsoleInputEvents」
 * 「WriteConsoleW」「ReadConsoleW」「GetConsoleScreenBufferInfo」「GetFileType」「AllocConsole」。
 *
 * 用法：console.exe <答案文件> [--alloc]
 *   --alloc：先 FreeConsole 再 AllocConsole，开 CONIN$、CONOUT$，问一个全新的控制台（真 Windows 上跑：运行器的标准句柄是管道，
 *   AllocConsole 不换重定向过的标准句柄）。
 *   不带：用现成的标准句柄（底座在伪终端里跑：Mac 的终端就是控制台）。
 * 答案写进文件（AllocConsole 以后标准输出换成了新控制台）。每行「题号<TAB>答案」，最后一行 END<TAB>ok。
 * 会改状态的调用、GetLastError 都先存变量再打印（手册「出题前五条」）。不打句柄、窗口大小这些跟着机器走的值。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static FILE *out;

static void ok_err(const char *id, BOOL ok, DWORD err)
{
    if (ok)
        fprintf(out, "%s\tok\n", id);
    else
        fprintf(out, "%s\tfail err=%lu\n", id, err);
}

int main(int argc, char **argv)
{
    if (argc < 2)
        return 2;
    out = fopen(argv[1], "w");
    if (!out)
        return 3;
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    HANDLE con = GetStdHandle(STD_OUTPUT_HANDLE);
    if (argc > 2 && !strcmp(argv[2], "--alloc")) {
        FreeConsole();
        BOOL got = AllocConsole();
        DWORD err = GetLastError();
        if (!got) {
            fprintf(out, "Console/alloc\tfail err=%lu\n", err);
            fclose(out);
            return 4;
        }
        /* 标准句柄是重定向过的（运行器的是管道）时 AllocConsole 不换它们：自己开新控制台的两端（文档「Console Handles」） */
        in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
        con = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    }
    DWORD mode = 0, count = 0, n = 0, err;
    BOOL ok;

    /* 标准输入、输出是不是字符设备（FILE_TYPE_CHAR 是 2） */
    DWORD type_in = GetFileType(in), type_out = GetFileType(con);
    fprintf(out, "Console/file_type_input\t%lu\n", type_in);
    fprintf(out, "Console/file_type_output\t%lu\n", type_out);

    /* 新控制台的默认模式 */
    mode = 0xdead;
    ok = GetConsoleMode(in, &mode);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/mode_input_default\tok mode=0x%lx\n", mode);
    else
        fprintf(out, "Console/mode_input_default\tfail err=%lu\n", err);
    mode = 0xdead;
    ok = GetConsoleMode(con, &mode);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/mode_output_default\tok mode=0x%lx\n", mode);
    else
        fprintf(out, "Console/mode_output_default\tfail err=%lu\n", err);

    /* 输入端有几个事件（刚开的控制台没人按键：0）；输出端问这个不行，Python 就靠这个分输入、输出 */
    count = 0xdead;
    ok = GetNumberOfConsoleInputEvents(in, &count);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/input_events_on_input\tok count=%lu\n", count);
    else
        fprintf(out, "Console/input_events_on_input\tfail err=%lu\n", err);
    count = 0xdead;
    ok = GetNumberOfConsoleInputEvents(con, &count);
    err = GetLastError();
    ok_err("Console/input_events_on_output", ok, err);

    /* 设模式：输出端开 VT（0x4），读回来；设回原来的 */
    DWORD out_mode = 0;
    GetConsoleMode(con, &out_mode);
    ok = SetConsoleMode(con, out_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
    err = GetLastError();
    ok_err("Console/set_output_vt", ok, err);
    mode = 0xdead;
    GetConsoleMode(con, &mode);
    fprintf(out, "Console/set_output_vt_read_back\tmode=0x%lx\n", mode);
    SetConsoleMode(con, out_mode);
    /* 输出端给输出端没有的位 */
    ok = SetConsoleMode(con, 0x100);
    err = GetLastError();
    ok_err("Console/set_output_unknown_bit", ok, err);
    mode = 0xdead;
    GetConsoleMode(con, &mode);
    fprintf(out, "Console/set_output_unknown_bit_read_back\tmode=0x%lx\n", mode);
    SetConsoleMode(con, out_mode);
    /* 输入端：只要行输入（不回显）、回显不带行输入、没有的位 */
    DWORD in_mode = 0;
    GetConsoleMode(in, &in_mode);
    ok = SetConsoleMode(in, ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
    err = GetLastError();
    ok_err("Console/set_input_line_no_echo", ok, err);
    mode = 0xdead;
    GetConsoleMode(in, &mode);
    fprintf(out, "Console/set_input_line_no_echo_read_back\tmode=0x%lx\n", mode);
    SetConsoleMode(in, in_mode);
    ok = SetConsoleMode(in, ENABLE_ECHO_INPUT);
    err = GetLastError();
    ok_err("Console/set_input_echo_without_line", ok, err);
    SetConsoleMode(in, in_mode);
    ok = SetConsoleMode(in, 0x10000);
    err = GetLastError();
    ok_err("Console/set_input_unknown_bit", ok, err);
    SetConsoleMode(in, in_mode);

    /* WriteConsoleW：输出端写中文；写 0 个字；写到输入端 */
    n = 0xdead;
    ok = WriteConsoleW(con, L"\x4e2d\x6587\r\n", 4, &n, NULL);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/write_w_output\tok n=%lu\n", n);
    else
        fprintf(out, "Console/write_w_output\tfail err=%lu\n", err);
    n = 0xdead;
    ok = WriteConsoleW(con, L"", 0, &n, NULL);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/write_w_zero\tok n=%lu\n", n);
    else
        fprintf(out, "Console/write_w_zero\tfail err=%lu\n", err);
    n = 0xdead;
    ok = WriteConsoleW(in, L"x", 1, &n, NULL);
    err = GetLastError();
    ok_err("Console/write_w_input", ok, err);
    /* WriteFile 写到输出端 */
    n = 0xdead;
    ok = WriteFile(con, "ab\r\n", 4, &n, NULL);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/write_file_output\tok n=%lu\n", n);
    else
        fprintf(out, "Console/write_file_output\tfail err=%lu\n", err);

    /* 读输出端 */
    WCHAR buffer[8];
    n = 0xdead;
    ok = ReadConsoleW(con, buffer, 8, &n, NULL);
    err = GetLastError();
    ok_err("Console/read_w_output", ok, err);

    /* 屏幕缓冲区：输出端成功（大小跟着机器走，只看宽高都不是 0、光标在缓冲区里）；输入端不行 */
    CONSOLE_SCREEN_BUFFER_INFO info;
    memset(&info, 0, sizeof(info));
    ok = GetConsoleScreenBufferInfo(con, &info);
    err = GetLastError();
    if (ok)
        fprintf(out, "Console/screen_info_output\tok size=%d cursor_inside=%d window_inside=%d\n",
                info.dwSize.X > 0 && info.dwSize.Y > 0,
                info.dwCursorPosition.X < info.dwSize.X && info.dwCursorPosition.Y < info.dwSize.Y,
                info.srWindow.Right < info.dwSize.X && info.srWindow.Bottom < info.dwSize.Y
                    && info.srWindow.Left <= info.srWindow.Right && info.srWindow.Top <= info.srWindow.Bottom);
    else
        fprintf(out, "Console/screen_info_output\tfail err=%lu\n", err);
    ok = GetConsoleScreenBufferInfo(in, &info);
    err = GetLastError();
    ok_err("Console/screen_info_input", ok, err);

    /* 不是控制台的句柄：磁盘文件、管道 */
    char path[MAX_PATH];
    GetTempPathA(MAX_PATH, path);
    strcat(path, "keainie-console-q.tmp");
    HANDLE file = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS,
                              FILE_FLAG_DELETE_ON_CLOSE, NULL);
    ok = GetConsoleMode(file, &mode);
    err = GetLastError();
    ok_err("Console/mode_disk_file", ok, err);
    n = 0xdead;
    ok = WriteConsoleW(file, L"x", 1, &n, NULL);
    err = GetLastError();
    ok_err("Console/write_w_disk_file", ok, err);
    ok = GetNumberOfConsoleInputEvents(file, &count);
    err = GetLastError();
    ok_err("Console/input_events_disk_file", ok, err);
    /* 文件的最终路径（Python、.NET 启动时问自己在哪）：DOS 写法以 \\?\ 开头、盘符、冒号，结尾是文件名；
     * 给的地方不够答要多大（含结尾的 0）；不认得的标志答 87 */
    WCHAR full[MAX_PATH + 8];
    SetLastError(0);
    DWORD got = GetFinalPathNameByHandleW(file, full, MAX_PATH + 8, 0);
    err = GetLastError();
    size_t name_len = wcslen(L"keainie-console-q.tmp");
    BOOL dos_shape = got > 7 && got < MAX_PATH + 8 && !wcsncmp(full, L"\\\\?\\", 4) && full[5] == L':' && full[6] == L'\\'
                     && got >= name_len && !_wcsicmp(full + got - name_len, L"keainie-console-q.tmp");
    fprintf(out, "Console/final_path_dos\t%s shape=%d\n", got ? "ok" : "fail", dos_shape);
    if (!got)
        fprintf(out, "Console/final_path_dos_err\t%lu\n", err);
    SetLastError(0);
    DWORD need = GetFinalPathNameByHandleW(file, full, 4, 0);
    err = GetLastError();
    fprintf(out, "Console/final_path_short\tneed_is_len_plus_1=%d err=%lu\n", need == got + 1, err);
    SetLastError(0);
    DWORD bad = GetFinalPathNameByHandleW(file, full, MAX_PATH + 8, 0x100);
    err = GetLastError();
    fprintf(out, "Console/final_path_bad_flag\t%lu err=%lu\n", bad, err);
    CloseHandle(file);
    HANDLE r, w;
    CreatePipe(&r, &w, NULL, 0);
    ok = GetConsoleMode(w, &mode);
    err = GetLastError();
    ok_err("Console/mode_pipe", ok, err);
    CloseHandle(r);
    CloseHandle(w);

    fprintf(out, "END\tok\n");
    fclose(out);
    return 0;
}
