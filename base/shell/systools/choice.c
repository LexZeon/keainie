/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「choice」。选项从 1 数，出错 255，Ctrl+C、Ctrl+Break 为 0。
 * 无声，不为无效键调用 Beep。 */
#include "common.h"

static BOOL sensitive, hidden;
static const WCHAR *choices = L"YN";
static HANDLE cancel;

static BOOL WINAPI control(DWORD event)
{
    if (event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT) return FALSE;
    SetEvent(cancel);
    return TRUE;
}

static int index_of(WCHAR c)
{
    for (int i = 0; choices[i]; i++)
        if (CompareStringOrdinal(choices+i, 1, &c, 1, !sensitive) == CSTR_EQUAL) return i+1;
    return 0;
}

/* 微软 ReadConsoleInputW、PeekNamedPipe、GetTickCount64。键盘只取按下事件。
 * 管道没字时不能直接 ReadFile 卡住 /t。无效键不重新计时。 */
static int read_choice(DWORD delay, int fallback)
{
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    DWORD mode, n;
    BOOL console = GetConsoleMode(in, &mode);
    BOOL pipe = !console && GetFileType(in) == FILE_TYPE_PIPE;
    ULONGLONG start = GetTickCount64();
    for (;;) {
        ULONGLONG elapsed = GetTickCount64() - start;
        if (elapsed >= delay && delay != INFINITE) return fallback;
        DWORD left = delay == INFINITE ? INFINITE : delay - (DWORD)elapsed;
        WCHAR c;
        if (console) {
            HANDLE events[] = {cancel, in};
            DWORD result = WaitForMultipleObjects(2, events, FALSE, left);
            if (result == WAIT_TIMEOUT) return fallback;
            if (result == WAIT_OBJECT_0) return 0;
            INPUT_RECORD record;
            if (result != WAIT_OBJECT_0+1 || !ReadConsoleInputW(in, &record, 1, &n) || !n) return 255;
            if (record.EventType != KEY_EVENT || !record.Event.KeyEvent.bKeyDown) continue;
            c = record.Event.KeyEvent.uChar.UnicodeChar;
        } else {
            if (WaitForSingleObject(cancel, 0) == WAIT_OBJECT_0) return 0;
            if (pipe) {
                if (!PeekNamedPipe(in, NULL, 0, NULL, &n, NULL)) return 255;
                if (!n) { WaitForSingleObject(cancel, left < 20 ? left : 20); continue; }
            }
            char b;
            if (!ReadFile(in, &b, 1, &n, NULL) || !n) return 255;
            if (!MultiByteToWideChar(CP_OEMCP, 0, &b, 1, &c, 1)) continue;
        }
        if (c == 3) return 0;
        int index = index_of(c);
        if (index) return index;
    }
}

int wmain(int argc, WCHAR **argv)
{
    DWORD delay = INFINITE;
    const WCHAR *message = NULL, *def = NULL;
    for (int i = 1; i < argc; i++) {
        const WCHAR *arg = argv[i];
        if (same(arg, L"/?")) return put(L"choice [/c YN] [/n] [/cs] [/t <0-9999> /d <Y|N>] [/m <...>]\r\n") ? 0 : 255;
        if (same(arg, L"/n")) hidden = TRUE;
        else if (same(arg, L"/cs")) sensitive = TRUE;
        else if (++i >= argc) return 255;
        else if (same(arg, L"/c")) choices = argv[i];
        else if (same(arg, L"/m")) message = argv[i];
        else if (same(arg, L"/d")) def = argv[i];
        else if (same(arg, L"/t")) {
            ULONGLONG seconds;
            if (!number(argv[i], 9999, &seconds)) return 255;
            delay = (DWORD)seconds * 1000;
        } else return 255;
    }
    if (!*choices || (!!def != (delay != INFINITE))) return 255;
    for (int i = 0; choices[i]; i++) {
        WCHAR c = choices[i];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
              (c >= '0' && c <= '9') || (c >= 128 && c <= 254)) ||
            index_of(c) != i+1 || i >= 254) return 255;
    }
    int fallback = def ? index_of(*def) : 0;
    if (def && (!fallback || def[1])) return 255;
    if (message && (!put(message) || !put(L" "))) return 255;
    if (!hidden) {
        if (!put(L"[")) return 255;
        for (int i = 0; choices[i]; i++) {
            WCHAR item[] = {choices[i], 0};
            if ((i && !put(L",")) || !put(item)) return 255;
        }
        if (!put(L"]?")) return 255;
    }
    int result = fallback;
    if (delay) {
        cancel = CreateEventW(NULL, TRUE, FALSE, NULL);
        if (!cancel || !SetConsoleCtrlHandler(control, TRUE)) return 255;
        result = read_choice(delay, fallback);
        SetConsoleCtrlHandler(control, FALSE);
    }
    if (result > 0 && result < 255) {
        WCHAR answer[] = {choices[result-1], '\r', '\n', 0};
        if (!put(answer)) return 255;
    }
    return result;
}
