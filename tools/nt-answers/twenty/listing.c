// SPDX-License-Identifier: LGPL-2.1-or-later
// dir 打出来的样子：有几个文件、几个夹、宽排、只要名字、看子夹、排次序、找不到。卷名卷号、剩多少空间每台不同，不比
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <ctype.h>
static char dir[MAX_PATH];
static void stamp(const char *name, int day, int hour, BOOL folder)
{
    SYSTEMTIME t = {2024, 3, 0, day, hour, 5, 9, 0}; FILETIME f, u; SystemTimeToFileTime(&t, &f); LocalFileTimeToFileTime(&f, &u);
    HANDLE h = CreateFileA(name, FILE_WRITE_ATTRIBUTES, 7, 0, OPEN_EXISTING, folder ? FILE_FLAG_BACKUP_SEMANTICS : 0, 0); SetFileTime(h, &u, &u, &u); CloseHandle(h);
}
static void put(const char *name, int size, int day, int hour)
{
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0); SetFilePointer(h, size, 0, 0); SetEndOfFile(h); CloseHandle(h); stamp(name, day, hour, FALSE);
}
static void show(char *all)
{
    for (char *l = all, *e; *l; l = e)
    {
        e = strchr(l, '\n'); e = e ? e + 1 : l + strlen(l); int n = e - l; char line[2000]; if (n > 1999) n = 1999; memcpy(line, l, n); line[n] = 0; char *d;
        if (strstr(line, "olume ")) { printf("volume%s\n", line[0] == ' ' ? " after a blank" : ""); continue; }
        if ((d = strstr(line, " bytes free"))) { char *b = d; while (b > line && (isdigit(b[-1]) || b[-1] == ',')) b--; int right = d - line; while (b > line && b[-1] == ' ') b--; printf("[%.*s] up to %d%s", (int)(b - line), line, right, d); continue; }
        // 临时夹自己的时间每次不同
        for (int i = 0; line[i] && line[i + 1]; i++) if (!strncmp(line + i, "/20", 3) && i >= 5 && strncmp(line + i, "/2024", 5)) { memcpy(line + i - 5, "<when>              ", 20); break; }
        for (int i = 0; line[i]; i++)
        {
            unsigned char c = line[i]; int k = strlen(dir);
            if (!strncasecmp(line + i, dir, k)) { printf("<here>"); i += k - 1; continue; }
            if (c == '\r') printf("\\r"); else if (c == '\n') printf("\\n\n"); else if (c == '\t') printf("\\t"); else if (c < 32 || c > 126) printf("<%02x>", c); else putchar(c);
        }
        if (line[n - 1] != '\n') printf("\n");
    }
}
static void run(const char *args)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), 0, TRUE}; HANDLE or, ow; CreatePipe(&or, &ow, &sa, 1 << 16); STARTUPINFOA si = {sizeof(si)}; PROCESS_INFORMATION pi = {0}; char line[600]; snprintf(line, sizeof(line), "cmd.exe /d /c %s", args);
    si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = ow; si.hStdError = ow; printf("-- %s\n", args); if (!CreateProcessA(0, line, 0, 0, TRUE, CREATE_NO_WINDOW, 0, dir, &si, &pi)) return; CloseHandle(ow);
    static char all[1 << 17]; DWORD n = 0, k; while (n < sizeof(all) - 1 && ReadFile(or, all + n, sizeof(all) - 1 - n, &k, 0) && k) n += k; all[n] = 0; show(all); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &k); printf("code %lu\n", k); CloseHandle(or); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); char t[MAX_PATH]; GetTempPathA(MAX_PATH, t); GetLongPathNameA(t, t, MAX_PATH); snprintf(dir, sizeof(dir), "%slisting%lu", t, GetCurrentProcessId()); CreateDirectoryA(dir, 0); SetCurrentDirectoryA(dir); SetEnvironmentVariableA("DIRCMD", 0);
    CreateDirectoryA("one", 0); CreateDirectoryA("two files", 0); CreateDirectoryA("one\\deep", 0); CreateDirectoryA("empty", 0); put("a.txt", 5, 2, 1); put("B.TXT", 1234567, 3, 13); put("long name here.doc", 0, 1, 0); put("noext", 70000, 4, 12); put(".dot", 1, 5, 23); put("one\\x.txt", 12, 6, 9); put("one\\deep\\y.txt", 1000, 7, 10); put("two files\\z.c", 3, 8, 11); put("hide.txt", 9, 9, 9); SetFileAttributesA("hide.txt", FILE_ATTRIBUTE_HIDDEN); put("ro.txt", 8, 10, 9); SetFileAttributesA("ro.txt", FILE_ATTRIBUTE_READONLY);
    stamp("one\\deep", 1, 1, TRUE); stamp("one", 11, 1, TRUE); stamp("two files", 12, 2, TRUE); stamp("empty", 13, 3, TRUE); stamp(dir, 14, 4, TRUE);
    const char *what = argc > 1 ? argv[1] : "plain";
    static const char *const plain[] = {"dir", "dir a.txt", "dir *.txt", "dir one", "dir empty", "dir nothing", "dir *.zzz", "dir nowhere\\x", "dir a.txt ro.txt", "dir one empty", "dir \"two files\"", "dir .", "dir one\\", "dir one\\*", "dir a.txt nothing", "dir noext", "dir *."};
    static const char *const ways[] = {"dir /b", "dir /b one", "dir /b nothing", "dir /b empty", "dir /s", "dir /s /b", "dir /s *.txt", "dir /s /b *.txt", "dir /s *.zzz", "dir /a", "dir /ah", "dir /ad", "dir /a-d", "dir /ar", "dir /a:h /b", "dir /a-d-h /b", "dir /ad /b /s", "dir /l", "dir /n", "dir /-n", "dir /-c", "dir /c a.txt", "dir /4 a.txt", "dir /tc a.txt", "dir /tw a.txt", "dir /ta a.txt", "dir /q a.txt /zz", "dir /zz"};
    static const char *const order[] = {"dir /on /b", "dir /o-n /b", "dir /os /b", "dir /o-s /b", "dir /oe /b", "dir /o-e /b", "dir /od /b", "dir /o-d /b", "dir /og /b", "dir /o-g /b", "dir /ogn /b", "dir /og-s /b", "dir /o /b", "dir /oen /b", "dir /w", "dir /w one", "dir /d", "dir /w /b", "dir /w a.txt", "dir /w /s"};
    const char *const *c = !strcmp(what, "ways") ? ways : !strcmp(what, "order") ? order : plain; int n = c == ways ? 28 : c == order ? 20 : 17; for (int i = 0; i < n; i++) run(c[i]);
    SetCurrentDirectoryA(t); printf("end\n"); char line[600]; snprintf(line, sizeof(line), "cmd.exe /d /c attrib -r -h \"%s\\*.*\" & rd /s /q \"%s\"", dir, dir); STARTUPINFOA si = {sizeof(si)}; PROCESS_INFORMATION pi; if (CreateProcessA(0, line, 0, 0, FALSE, CREATE_NO_WINDOW, 0, t, &si, &pi)) WaitForSingleObject(pi.hProcess, 5000); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
