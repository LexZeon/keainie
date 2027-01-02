/* SPDX-License-Identifier: MIT
 * console calls on handles that are not a console, in a program that has one */
#include <stdio.h>
#include <string.h>
#include <io.h>
#include <windows.h>
static void ask(FILE *to, const char *name, HANDLE h)
{
    DWORD mode = 0, n = 0; CONSOLE_SCREEN_BUFFER_INFO info; INPUT_RECORD r; WCHAR text[8]; CONSOLE_CURSOR_INFO c; COORD at = { 0, 0 };
#define SAY(what, call) do { BOOL ok; SetLastError(0); ok = (call) != 0; fprintf(to, "%s %s: %d error %lu\n", name, what, ok, ok ? 0 : GetLastError()); } while (0)
    fprintf(to, "%s type %lu\n", name, GetFileType(h));
    SAY("GetConsoleMode", GetConsoleMode(h, &mode)); SAY("SetConsoleMode", SetConsoleMode(h, 3));
    SAY("WriteConsoleW", WriteConsoleW(h, L"", 0, &n, 0)); SAY("WriteConsoleA", WriteConsoleA(h, "", 0, &n, 0));
    SAY("GetConsoleScreenBufferInfo", GetConsoleScreenBufferInfo(h, &info)); SAY("GetConsoleCursorInfo", GetConsoleCursorInfo(h, &c));
    SAY("SetConsoleCursorPosition", SetConsoleCursorPosition(h, at)); SAY("SetConsoleTextAttribute", SetConsoleTextAttribute(h, 7));
    SAY("FillConsoleOutputCharacterW", FillConsoleOutputCharacterW(h, ' ', 0, at, &n)); SAY("GetNumberOfConsoleInputEvents", GetNumberOfConsoleInputEvents(h, &n));
    SAY("PeekConsoleInputW", PeekConsoleInputW(h, &r, 1, &n)); SAY("FlushConsoleInputBuffer", FlushConsoleInputBuffer(h));
    SAY("SetConsoleActiveScreenBuffer", SetConsoleActiveScreenBuffer(h)); SAY("GetLargestConsoleWindowSize", GetLargestConsoleWindowSize(h).X); SAY("ReadConsoleOutputCharacterW", ReadConsoleOutputCharacterW(h, text, 1, at, &n));
}
/* what a child finds in its standard output: it must not turn into the console */
static int kid(int argc, char **argv)
{
    WCHAR self[MAX_PATH], folder[MAX_PATH], result[MAX_PATH], line[900]; int i; SECURITY_ATTRIBUTES inherit = { sizeof(inherit), 0, TRUE };
    if (argc > 2)
    {
        HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE); DWORD mode, n; FILE *f = fopen(argv[2], "w"); BOOL ok = GetConsoleMode(h, &mode);
        fprintf(f, "type %lu, console mode %d, ", GetFileType(h), ok); SetLastError(0); ok = WriteConsoleW(h, L"", 0, &n, 0); fprintf(f, "console write %d error %lu, ", ok, ok ? 0 : GetLastError());
        ok = WriteFile(h, "x", 1, &n, 0); fprintf(f, "file write %d\n", ok); fclose(f); return 0;
    }
    FreeConsole(); AllocConsole(); GetModuleFileNameW(0, self, MAX_PATH); GetTempPathW(MAX_PATH, folder);
    for (i = 0; i < 5; i++)
    {
        static const char *const names[] = { "console", "nul", "nul for both", "pipe", "file" }; STARTUPINFOW si = { sizeof(si) }; PROCESS_INFORMATION pi; HANDLE h = 0, other = 0; FILE *f; char text[300] = "nothing\n"; WCHAR extra[MAX_PATH];
        wsprintfW(result, L"%snulkid%d.txt", folder, i); wsprintfW(extra, L"%snulkid.bin", folder); DeleteFileW(result);
        if (i == 0) h = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, &inherit, OPEN_EXISTING, 0, 0);
        if (i == 1) h = CreateFileW(L"nul", GENERIC_WRITE, 3, &inherit, OPEN_EXISTING, 0, 0);
        if (i == 2) h = CreateFileW(L"nul", GENERIC_READ | GENERIC_WRITE, 3, &inherit, OPEN_EXISTING, 0, 0);
        if (i == 3) CreatePipe(&other, &h, &inherit, 0);
        if (i == 4) h = CreateFileW(extra, GENERIC_WRITE, 3, &inherit, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
        si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = GetStdHandle(STD_INPUT_HANDLE); si.hStdOutput = h; si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        wsprintfW(line, L"\"%s\" kid %s", self, result);
        if (CreateProcessW(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) WaitForSingleObject(pi.hProcess, 15000);
        if ((f = _wfopen(result, L"r"))) { fgets(text, sizeof text, f); fclose(f); }
        printf("%s: %s", names[i], text); CloseHandle(h); if (other) CloseHandle(other); DeleteFileW(result); DeleteFileW(extra);
    }
    fflush(stdout); return 0;
}
int main(int argc, char **argv)
{
    WCHAR path[MAX_PATH], *name = path; HANDLE nul, rw, file, r, w, event, con, in; FILE *to = stdout; DWORD n;
    if (argc > 1 && !strcmp(argv[1], "kid")) return kid(argc, argv);
    FreeConsole(); printf("console %d\n", AllocConsole());
    SetStdHandle(STD_OUTPUT_HANDLE, (HANDLE)_get_osfhandle(1));
    nul = CreateFileW(L"nul", GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); rw = CreateFileW(L"nul", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0);
    GetTempPathW(MAX_PATH, path); lstrcatW(path, L"nulcon.tmp"); file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 3, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0);
    CreatePipe(&r, &w, 0, 0); event = CreateEventW(0, 0, 0, 0);
    con = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0);
    ask(to, "nul", nul); ask(to, "nul both", rw); ask(to, "file", file); ask(to, "pipe", w); ask(to, "event", event); ask(to, "no handle", 0); ask(to, "invalid", INVALID_HANDLE_VALUE);
    ask(to, "output", con); ask(to, "input", in);
    fflush(to); SetLastError(0); printf("write nul %d", WriteFile(nul, "abc", 3, &n, 0)); printf(" %lu\n", n);
    return 0;
}
