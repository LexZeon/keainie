// SPDX-License-Identifier: MIT
/* 双击一个少了 dll 的程序会怎样：把自己抄一份，导入表里的 VERSION.dll 改成没有的名字，再开它，看退出号、屏幕上有没有话。微软的句子不印，只看提没提到那个文件。
   x86_64-w64-mingw32-gcc -O1 nodll.c -lversion -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static BOOL CALLBACK kid(HWND w, LPARAM l) { char c[64], t[300]; GetClassNameA(w, c, 64); if (!GetWindowTextA(w, t, 300)) SendMessageTimeoutA(w, WM_GETTEXT, 300, (LPARAM)t, SMTO_ABORTIFHUNG, 1000, 0); if (strcmp(c, "Button")) printf("    [%s] names the file %d\n", c, strstr(t, "nosuch1.dll") != 0); else printf("    [%s] %s\n", c, t); return 1; }
static int seen; static BOOL CALLBACK top(HWND w, LPARAM l) { char c[64], t[300] = ""; GetClassNameA(w, c, 64); GetWindowTextA(w, t, 300); if (IsWindowVisible(w) && (strstr(t, "nodll-") || strstr(t, "Error"))) { seen++; printf("  window [%s] %s\n", c, t); EnumChildWindows(w, kid, 0); PostMessageA(w, WM_COMMAND, IDOK, 0); PostMessageA(w, WM_CLOSE, 0, 0); } return 1; }
int main(int c, char **v) {
    if (c > 5) { DWORD h; GetFileVersionInfoSizeA("x", &h); }
    char me[MAX_PATH], to[MAX_PATH], t[MAX_PATH]; GetModuleFileNameA(0, me, MAX_PATH); GetTempPathA(MAX_PATH, t); snprintf(to, MAX_PATH, "%snodll-test.exe", t);
    FILE *f = fopen(me, "rb"); fseek(f, 0, SEEK_END); long n = ftell(f); rewind(f); char *b = malloc(n); fread(b, 1, n, f); fclose(f); int k = 0; for (long i = 0; i + 11 < n; i++) if (!_strnicmp(b + i, "version.dll", 12)) memcpy(b + i, "nosuch1.dll", 11), k++;
    f = fopen(to, "wb"); fwrite(b, 1, n, f); fclose(f); printf("changed %d\n", k);
    for (int m = 0; m < 2; m++) { SetErrorMode(m ? SEM_FAILCRITICALERRORS : 0); STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; BOOL ok = CreateProcessA(to, 0, 0, 0, 0, 0, 0, 0, &si, &pi); printf("error mode %d: CreateProcess %d error %lu\n", m, ok, ok ? 0 : GetLastError()); if (!ok) continue;
        seen = 0; DWORD w = 0, x = 0; for (int i = 0; i < 50 && (w = WaitForSingleObject(pi.hProcess, 200)) == WAIT_TIMEOUT; i++) if (!seen) EnumWindows(top, 0); EnumWindows(top, 0); GetExitCodeProcess(pi.hProcess, &x); printf("  wait %lu exit %08lx windows %d\n", w, x, seen); TerminateProcess(pi.hProcess, 1); }
    const char *d[] = { "msvbvm60.dll", "msvcrt.dll", "mfc42.dll", "mfc42u.dll", "msvcp60.dll", "atl.dll", "comctl32.dll", "comdlg32.ocx", "mscomctl.ocx", "richtx32.ocx", "vb6chs.dll", "msvcp140.dll", "vcruntime140.dll", "mfc140u.dll", "msvcr100.dll", "msvcr71.dll", "scrrun.dll", "msxml3.dll", "msxml6.dll", "oleaut32.dll", "olepro32.dll", "asycfilt.dll", "stdole2.tlb", "msjet40.dll", "dao360.dll", "msado15.dll" }; char w[MAX_PATH]; GetWindowsDirectoryA(w, MAX_PATH);
    for (int i = 0; i < sizeof d / sizeof *d; i++) { char p[MAX_PATH]; snprintf(p, MAX_PATH, "%s\\SysWOW64\\%s", w, d[i]); int a = GetFileAttributesA(p) != INVALID_FILE_ATTRIBUTES; snprintf(p, MAX_PATH, "%s\\System32\\%s", w, d[i]); printf("%-18s SysWOW64 %d System32 %d\n", d[i], a, GetFileAttributesA(p) != INVALID_FILE_ATTRIBUTES); }
    DeleteFileA(to); return 0;
}
