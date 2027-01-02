// 批处理里行首的 @ 管到哪（整行打出来的样子）
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
int main(int argc, char **argv)
{
    static const char *const lines[] = {
        "@rem a", "@rem a & rem b", "@rem a | rem b", "@(rem a) & rem b", "rem a & @rem b", "(@rem a) & rem b", "@rem a && rem b", "@rem a || rem b",
        "@echo a & echo b", "@echo a| findstr a", "echo a & echo b", "echo a| findstr a", "echo a&& echo b", "echo a|| echo b",
        "@if 1==1 rem a", "if 1==1 @rem a", "@if 1==2 (rem a) else rem b", "if 1==2 (rem a) else @rem b", "if 1==1 (echo c) else (echo d)",
        "@for %%i in (1 2) do rem %%i", "@for %%i in (1 2) do @rem %%i", "for %%i in (1 2) do @rem %%i", "for %%i in (1 2) do rem %%i", "@for %%i in (1 2) do rem %%i & rem z",
        "for %%i in (1 2) do @rem %%i & rem z", "for %%i in (1 2) do @(rem %%i & rem z)", "for %%i in (1 2) do (rem %%i\r\n rem z)", "@(rem a\r\nrem b)", "(rem a\r\n@rem b)", "(@rem a\r\nrem b)",
        "@@rem a", "@ rem a", " @rem a", "@", "@ ", "@&rem a", "(@echo p)&echo q", "@call rem a", "call @rem a", "@set x=1& echo x", "@goto next\r\n:next", "@rem a > nul & rem b", "> nul @rem a", "@> nul rem a" };
    char dir[MAX_PATH], path[MAX_PATH], out[MAX_PATH], line[2000]; GetTempPathA(MAX_PATH, dir);
    snprintf(path, MAX_PATH, "%s\\at%lu.bat", dir, GetCurrentProcessId()); snprintf(out, MAX_PATH, "%s\\at%lu.txt", dir, GetCurrentProcessId());
    setvbuf(stdout, NULL, _IONBF, 0);
    for (int i = 0; i < (int)(sizeof(lines) / sizeof(*lines)); i++) {
        FILE *f = fopen(path, "wb"); fprintf(f, "@prompt $G\r\n%s\r\n", lines[i]); fclose(f);
        snprintf(line, 2000, "cmd.exe /d /c \"%s\" > \"%s\" 2>&1", path, out); SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE };
        HANDLE h = CreateFileA(out, GENERIC_WRITE, 7, &sa, CREATE_ALWAYS, 0, NULL); STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
        si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = h; snprintf(line, 2000, "cmd.exe /d /c \"%s\"", path);
        if (CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { if (WaitForSingleObject(pi.hProcess, 8000)) TerminateProcess(pi.hProcess, 9); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
        CloseHandle(h); printf("AT/%02d ", i); for (const char *p = lines[i]; *p; p++) if (*p == '\r') printf("\\r"); else if (*p == '\n') printf("\\n"); else putchar(*p);
        printf(" => "); f = fopen(out, "rb"); int c; while ((c = fgetc(f)) != EOF) if (c == '\r') printf("\\r"); else if (c == '\n') printf("\\n"); else if (c < 32 || c > 126) printf("\\x%02x", c); else putchar(c);
        fclose(f); printf("\n");
    }
    DeleteFileA(path); DeleteFileA(out); return 0;
}
