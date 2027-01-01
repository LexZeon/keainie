// SPDX-License-Identifier: LGPL-2.1-or-later
// 批处理里的 echo off 管到哪：回到手打的那一层要不要恢复。命令从管道喂，提示符写成固定的字
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <strings.h>
#include <string.h>
#include <stdlib.h>
static char dir[MAX_PATH];
static void put(const char *name, const char *text) { char p[MAX_PATH * 2]; snprintf(p, sizeof(p), "%s\\%s", dir, name); FILE *f = fopen(p, "wb"); fputs(text, f); fclose(f); }
// 每次都不一样的不打：开头的版本和版权两行、临时夹的名字、卷的名字和号
static void show(char *all)
{
    char last = '\n'; if (!*all) printf("\n");
    for (char *l = all, *e; *l; l = e)
    {
        e = strchr(l, '\n'); e = e ? e + 1 : l + strlen(l); int n = e - l; char *d;
        if (!strncmp(l, "Microsoft Windows ", 18) || !strncmp(l, "(c) ", 4) || !strncmp(l, " Volume ", 8) || !strncmp(l, "Volume ", 7)) continue;
        for (int i = 0; i < n; i++)
        {
            unsigned char c = l[i]; int k = strlen(dir);
            if (!strncasecmp(l + i, dir, k)) { printf("<here>"); i += k - 1; continue; }
            if (c == '\r') printf("\\r"); else if (c == '\n') printf("\\n\n"); else if (c < 32 || c > 126) printf("<%02x>", c); else putchar(c);
        }
        last = l[n - 1];
    }
    if (last != '\n') printf("\n");
}
static int quiet; // 标准错误扔掉
static void run(const char *args, const char *typed)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), 0, TRUE}; HANDLE ir, iw, or, ow; CreatePipe(&ir, &iw, &sa, 1 << 16); CreatePipe(&or, &ow, &sa, 1 << 16); SetHandleInformation(iw, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(or, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si = {sizeof(si)}; PROCESS_INFORMATION pi = {0}; char line[600]; snprintf(line, sizeof(line), "cmd.exe %s", args); si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = ir; si.hStdOutput = ow; si.hStdError = quiet ? 0 : ow; if (quiet) si.hStdError = CreateFileA("NUL", GENERIC_WRITE, 3, &sa, OPEN_EXISTING, 0, 0);
    printf("-- cmd %s  < ", args); for (const char *c = typed; *c; c++) if (*c == '\r') ; else if (*c == '\n') printf(" | "); else putchar(*c); printf("\n");
    DWORD k; WriteFile(iw, typed, strlen(typed), &k, 0); CloseHandle(iw);
    if (!CreateProcessA(0, line, 0, 0, TRUE, CREATE_NO_WINDOW, 0, dir, &si, &pi)) { printf("no start %lu\n", GetLastError()); return; }
    CloseHandle(ir); CloseHandle(ow); static char all[1 << 16]; DWORD n = 0; while (n < sizeof(all) - 1 && ReadFile(or, all + n, sizeof(all) - 1 - n, &k, 0) && k) n += k;
    all[n] = 0; show(all);
    WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &k); printf("code %lu\n", k); CloseHandle(or); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); char t[MAX_PATH]; GetTempPathA(MAX_PATH, t); snprintf(dir, sizeof(dir), "%sechoing%lu", t, GetCurrentProcessId()); CreateDirectoryA(dir, 0); SetEnvironmentVariableA("PROMPT", "#$G"); SetEnvironmentVariableA("DIRCMD", 0);
    put("off.cmd", "@echo off\r\necho in off\r\n"); put("on.cmd", "@echo on\r\necho in on\r\n"); put("outer.cmd", "call off.cmd\r\necho after\r\n"); put("outer2.cmd", "@echo off\r\ncall on.cmd\r\necho after\r\n"); put("chain.cmd", "@off.cmd\r\necho never\r\n");
    put("leave.cmd", "@echo off\r\nexit /b 3\r\n"); put("eof.cmd", "@echo off\r\ngoto :eof\r\n"); put("sub.cmd", "@echo on\r\ncall :s\r\necho back\r\ngoto :eof\r\n:s\r\n@echo off\r\necho in s\r\n"); put("say.cmd", "@echo\r\n"); put("bare.cmd", "echo plain\r\n"); put("quits.cmd", "@echo off\r\nexit 5\r\n");
    put("nested.cmd", "@echo off\r\ncmd /d /k on.cmd < nul\r\necho.\r\necho\r\n"); put("bad.cmd", "@echo off\r\nno_such_thing_here 2>nul\r\ngoto nowhere 2>nul\r\n"); put("local.cmd", "@setlocal\r\n@echo off\r\n@prompt Q$G\r\n@endlocal\r\n");
    const char *what = argc > 1 ? argv[1] : "typed";
    if (!strcmp(what, "typed")) { static const char *const c[] = {"off.cmd\r\necho x\r\n", "on.cmd\r\necho x\r\n", "echo off\r\non.cmd\r\necho\r\necho on\r\necho x\r\n", "echo off\r\noff.cmd\r\necho\r\n", "outer.cmd\r\necho\r\n", "outer2.cmd\r\necho\r\n", "chain.cmd\r\necho\r\n", "leave.cmd\r\necho %errorlevel%\r\n", "eof.cmd\r\necho\r\n", "sub.cmd\r\necho\r\n", "say.cmd\r\n", "echo off\r\nsay.cmd\r\nbare.cmd\r\n", "bare.cmd\r\n"}; for (int i = 0; i < 13; i++) run("/d", c[i]); }
    if (!strcmp(what, "mixed")) { static const char *const c[] = {"call off.cmd\r\necho x\r\n", "off.cmd & echo tail\r\necho x\r\n", "(off.cmd)\r\necho x\r\n", "for %i in (1 2) do off.cmd\r\necho x\r\n", "if 1==1 off.cmd\r\necho x\r\n", "off.cmd | sort\r\necho x\r\n", "cmd /d /c off.cmd\r\necho x\r\n", "off.cmd > out.txt\r\necho x\r\ntype out.txt\r\n", "@off.cmd\r\necho x\r\n", "bad.cmd\r\necho x\r\n", "local.cmd\r\necho x\r\n", "nested.cmd\r\necho x\r\n", "call outer.cmd & echo\r\necho x\r\n", "quits.cmd\r\necho x\r\n"}; for (int i = 0; i < 14; i++) run("/d", c[i]); }
    if (!strcmp(what, "begin")) { static const char *const a[] = {"/d /k off.cmd", "/d /k on.cmd", "/d /k echo off", "/d /k \"off.cmd & echo tail\"", "/d /k call off.cmd", "/d /q", "/d /q /k on.cmd", "/d /q /k off.cmd", "/d /q /k bare.cmd", "/d /k outer.cmd", "/d /k outer2.cmd", "/d /k leave.cmd", "/d /k quits.cmd", "/d /k", "/d /k \"echo off&off.cmd\"", "/d /k bad.cmd"}; for (int i = 0; i < 16; i++) run(a[i], "echo\r\necho x\r\n"); }
    if (!strcmp(what, "once")) { static const char *const a[] = {"/d /c off.cmd", "/d /c on.cmd", "/d /c bare.cmd", "/d /q /c bare.cmd", "/d /c outer.cmd", "/d /c outer2.cmd", "/d /c \"off.cmd & echo\"", "/d /c \"bare.cmd & bare.cmd\"", "/d /c leave.cmd", "/d /c sub.cmd", "/d /c nested.cmd", "/d /c say.cmd", "/d /q /c say.cmd", "/d /c \"echo off & say.cmd & echo\""}; for (int i = 0; i < 14; i++) run(a[i], ""); }
    if (!strcmp(what, "shown"))
    {
        static const char *const c[] = {"ver>nul", "rem hi  there", "rem", "if exist nothing echo a", "if not 1==2 (echo a) else echo b", "if /i A==a echo yes", "if 1 lss 2 (echo less) else (echo more)", "if errorlevel 1 (echo bad)", "if defined PROMPT echo has", "for %%a in (1 2) do echo %%a", "for %%a in (1 2) do @echo %%a", "for /l %%a in (1,1,2) do (echo %%a & echo.)", "for /f \"tokens=1,2 delims=,\" %%a in (\"x,y\") do echo %%b %%a",
            "(echo a & echo b)", "(echo a\r\necho b)", "echo a | sort", "echo a && echo b", "echo a || echo b", "echo a&echo b", "echo a>nul", "echo a 1>&2", "echo a 2>nul >nul", ">nul echo a", "set zz=1", "set  zz = 1", "echo %zz%", "call :s 1 2", "   echo  a   b  ", "echo.", "echo:a", "echo", "cd", "cd .", "cd \\", "@echo quiet", "@(echo a & echo b)", "(@echo a & echo b)", "echo a^&b", "echo \"a&b\"", "echo a ^\r\nb", "title t", "setlocal", "color", "if 1==1 if 2==2 echo both", "if 1==2 (echo a) else if 1==1 (echo c) else echo d", "cmd /d /c exit 3", "  ", ":label here", "::x", "echo a,b;c=d", "dir nothing_here 2>nul", "(echo a) > nul", "pushd .", "shift", "type nul", "exit /b"};
        for (int i = 0; i < (int)(sizeof(c) / sizeof(*c)); i++) { char b[700]; snprintf(b, sizeof(b), "%s\r\n@goto :eof\r\n:s\r\n@goto :eof\r\n", c[i]); put("say.cmd", b); printf("[%s] ", c[i]); run("/d /c say.cmd", ""); }
    }
    if (!strcmp(what, "lines"))
    {
        static const char *const c[] = {"(\r\necho a\r\n)", "(\r\necho a\r\necho b\r\necho c\r\n)", "(\r\necho a & echo b\r\necho c\r\n)", "if 1==1 (\r\necho a\r\n)", "if 1==1 (\r\necho a\r\necho b\r\n)", "if 1==2 (\r\necho a\r\n) else (\r\necho b\r\necho c\r\n)", "if 1==1 (\r\nif 2==2 (\r\necho a\r\necho b\r\n)\r\necho c\r\n)", "for %%a in (1 2) do (\r\necho %%a\r\necho b\r\n)", "for %%a in (1 2) do (\r\necho %%a\r\n)", "(\r\n@echo a\r\necho b\r\n)", "(\r\necho a\r\n@echo b\r\n)", "(\r\nset x=1\r\n\r\nset y=2\r\n)", "(\r\nrem note\r\necho a\r\n) >nul",
            "for %%a in (1,2;3 4) do rem %%a", "for /d %%a in (*) do rem %%a", "for /r . %%a in (*.zzz) do rem %%a", "for /f %%a in (\"x\") do rem %%a", "for /f \"usebackq skip=1 eol=; delims=\" %%a in (\"say.cmd\") do rem", "for /f \"tokens=1* delims==\" %%a in ('echo 1^=2') do rem %%a %%b", "if exist say.cmd (rem) else rem x", "if not exist say.cmd rem", "if not defined zz rem", "if \"a b\"==\"a b\" rem", "if /i not A==b rem", "echo a>>out.txt", "sort<say.cmd>nul", "echo a>\"out.txt\"", "call off.cmd", "call say2.cmd a b", "a=b", "rem ^& x", "echo a & rem b & echo c", "if 1==1 (rem a) & rem b", "cd .&cd .", "rem a|rem b"};
        for (int i = 0; i < (int)(sizeof(c) / sizeof(*c)); i++) { char b[700]; snprintf(b, sizeof(b), "%s\r\n", c[i]); put("say.cmd", b); printf("[%s] ", c[i]); run("/d /c say.cmd 2>nul", ""); }
    }
    if (!strcmp(what, "loops"))
    {
        // for /F 一回也没转是失败，可 errorlevel 不动；重定向中间不留空格；写错了的行
        static const char *const c[] = {"for /f %%a in (\"\") do echo ran", "for /f %%a in (\"\") do echo ran\r\necho [%errorlevel%]", "(for /f %%a in (\"\") do echo ran) || echo none", "(for /f \"eol=x\" %%a in (\"xy\") do echo ran) || echo none", "(for /f \"skip=9\" %%a in (say.cmd) do echo ran) || echo none", "(for /f %%a in ('rem') do echo ran) || echo none [%errorlevel%]", "(for /f %%a in (\"b\") do verify bad 2>nul) || echo bad", "(for /f %%a in (\"b\") do echo ran) || echo bad", "(for %%a in () do echo ran) || echo none", "(for /l %%a in (2,1,1) do echo ran) || echo none", "(for /f %%a in (nofile) do echo ran) || echo none", "verify bad 2>nul\r\nfor /f %%a in (\"b\") do rem\r\necho [%errorlevel%]",
            "echo a>x1.txt>x2.txt\r\ntype x1.txt\r\ntype x2.txt", "echo a>x3.txt2>x4.txt\r\ndir /b x3*\r\ndir /b x4*", "echo a>\"x 5.txt\"\r\ntype \"x 5.txt\"", "echo a>\"x>6.txt\" 2>nul\r\necho [%errorlevel%]", "(echo b>\"x 7.txt\")|sort\r\ntype \"x 7.txt\"", "sort<say.cmd>x8.txt\r\ntype x8.txt", "echo a 2>&1>x9.txt\r\ntype x9.txt", ">xa.txt echo a\r\ntype xa.txt", ">xb.txt<nul echo a\r\ntype xb.txt", "echo a>xc.txt&echo b>>xc.txt\r\ntype xc.txt", "echo a1>xd.txt\r\ntype xd.txt", "echo a 1>xe.txt\r\ntype xe.txt",
            "if", "if 1==1", "for", "for %%a", "for %%a in", ")", ") x\r\necho after", "& echo a", "&& echo a", "| sort", "echo a |", "echo a &&", "echo a >", "echo a\r\nif 1==\r\necho after", "(echo a", "(rem a)\r\necho b\r\n)", "(rem)\r\n)", "(echo a) b", "()", "(\r\n)", "if 1==1 (", "@if", "@echo off\r\nif\r\necho after", "else", "if 1==1 else", "for /z %%a in (1) do echo a", "(echo a) else echo b"};
        for (int i = 0; i < (int)(sizeof(c) / sizeof(*c)); i++) { char b[700]; snprintf(b, sizeof(b), "%s\r\n", c[i]); put("say.cmd", b); printf("[%s] ", c[i]); run("/d /c say.cmd 2>nul", ""); }
    }
    if (!strcmp(what, "broken"))
    {
        // 写错了的行停下哪几层、留下什么号；给 /c 的、手打的又怎样。报错的话不比，只留标准输出
        put("bad1.cmd", "@echo off\r\necho one\r\ncall bad2.cmd\r\necho two %errorlevel%\r\n"); put("bad2.cmd", "echo three\r\nif\r\necho four\r\n"); put("bad3.cmd", "@echo off\r\ncmd /d /c exit 7\r\ncall :halt\r\necho two\r\ngoto :eof\r\n:halt\r\ncall :stop 2>nul\r\n:stop\r\n()\r\n"); put("bad4.cmd", "@echo off\r\ngoto past\r\nif\r\n:past\r\necho fine\r\n"); put("bad5.cmd", "@echo off\r\nsetlocal\r\nset qq=1\r\npushd \\\r\n)(\r\nif\r\n");
        static const char *const c[] = {"bad1.cmd\r\necho x%errorlevel%\r\n", "call bad1.cmd\r\necho x%errorlevel%\r\n", "call bad1.cmd & echo tail\r\n", "bad1.cmd || echo fail\r\n", "for %a in (1 2) do @call bad2.cmd\r\n", "for %a in (1 2) do @bad2.cmd\r\n", "bad3.cmd\r\necho x%errorlevel%\r\n", "bad4.cmd\r\necho x%errorlevel%\r\n", "bad5.cmd\r\necho [%qq%] x%errorlevel%\r\n", "cmd /d /c exit 7\r\nbad2.cmd\r\necho x%errorlevel%\r\n", "cmd /d /c exit 7\r\nif\r\necho x%errorlevel%\r\n", "if\r\n", "(echo a) b\r\necho c\r\n", "echo a |\r\necho c\r\n", "& echo a\r\n", "echo a >\r\n"};
        for (int i = 0; i < (int)(sizeof(c) / sizeof(*c)); i++) { quiet = 1; run("/d", c[i]); quiet = 0; }
        static const char *const a[] = {"/d /c bad1.cmd", "/d /c call bad1.cmd", "/d /c bad3.cmd", "/d /c if", "/d /c \"echo a &&\"", "/d /c \"(echo a\"", "/d /c \"echo a & )\"", "/d /c \"echo a & if\"", "/d /c \"bad2.cmd & echo tail\"", "/d /c \"bad2.cmd || echo fail\"", "/d /c \"call bad2.cmd || echo fail\"", "/d /k bad1.cmd", "/d /k if"};
        for (int i = 0; i < (int)(sizeof(a) / sizeof(*a)); i++) { quiet = 1; run(a[i], ""); quiet = 0; }
    }
    if (!strcmp(what, "fed"))
    {
        static const char *const c[] = {"\r\n\r\necho x\r\n", "   \r\necho x\r\n", "  echo x\r\n", "echo x  \r\n", "(\r\necho a\r\necho b\r\n)\r\n", "if 1==1 (\r\necho a\r\n) else (\r\necho b\r\n)\r\n", "echo a ^\r\nb\r\n", "echo off\r\n(\r\necho a\r\n)\r\n", "set /p v=say\r\nhello\r\necho %v%\r\n", "pause\r\nx\r\necho y\r\n", "rem a\r\n:b\r\necho x\r\n", "@echo x\r\n", "echo x", "exit 4\r\necho never\r\n", "exit /b 4\r\n", "goto x\r\necho y\r\n", "echo a\necho b\n", "no_such_thing 2>nul\r\necho %errorlevel%\r\n", "for %a in (1 2) do echo %a\r\n", "for %a in (1 2) do @echo %a\r\n", "off.cmd\r\n\r\n\r\necho x\r\n", "echo a & echo b\r\n", "cls\r\necho x\r\n", "prompt Z$G\r\necho x\r\n", "ver>nul\r\n", "(echo a\r\n"};
        for (int i = 0; i < (int)(sizeof(c) / sizeof(*c)); i++) run("/d", c[i]);
        for (int i = 0; i < 9; i++) run("/d /q", c[i]);
    }
    char p[MAX_PATH * 2]; static const char *const all[] = {"off.cmd", "on.cmd", "outer.cmd", "outer2.cmd", "chain.cmd", "leave.cmd", "eof.cmd", "sub.cmd", "say.cmd", "bare.cmd", "quits.cmd", "nested.cmd", "bad.cmd", "local.cmd", "out.txt"}; for (int i = 0; i < 15; i++) { snprintf(p, sizeof(p), "%s\\%s", dir, all[i]); DeleteFileA(p); } RemoveDirectoryA(dir);
    printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
