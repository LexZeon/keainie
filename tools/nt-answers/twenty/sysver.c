/* SPDX-License-Identifier: MIT
 * 系统库自报的文件版本：插件、更新程序、老安装程序拿它判断「这台是哪一版 Windows」。
 * 逐个库问过（六百多个），绝大多数主次版本是 10.0、编译号和 ntdll 的一样；这里收各类里有代表的。库：-lversion */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static const char *names[] = {"kernel32.dll", "kernelbase.dll", "user32.dll", "gdi32.dll", "advapi32.dll", "shell32.dll", "shlwapi.dll", "ole32.dll", "oleaut32.dll", "version.dll", "winmm.dll", "ws2_32.dll",
    "d3d9.dll", "d3d11.dll", "dxgi.dll", "dwrite.dll", "d2d1.dll", "setupapi.dll", "winhttp.dll", "wininet.dll", "urlmon.dll", "crypt32.dll", "dbghelp.dll", "dsound.dll", "uxtheme.dll", "dwmapi.dll",
    "comctl32.dll", "comdlg32.dll", "msvcrt.dll", "ucrtbase.dll", "mshtml.dll", "ieframe.dll", "msi.dll", "riched20.dll", "quartz.dll", "cmd.exe", "notepad.exe", "regedit.exe", "control.exe", "msiexec.exe"};
static BYTE b[65536];
static VS_FIXEDFILEINFO *about(const char *name) {
    char path[MAX_PATH]; VS_FIXEDFILEINFO *f; UINT n;
    GetSystemDirectoryA(path, sizeof path); strcat(path, "\\"); strcat(path, name);
    if (!GetFileVersionInfoA(path, 0, sizeof b, b)) { GetWindowsDirectoryA(path, sizeof path); strcat(path, "\\"); strcat(path, name); if (!GetFileVersionInfoA(path, 0, sizeof b, b)) return NULL; }
    return VerQueryValueA(b, "\\", (void **)&f, &n) ? f : NULL;
}
int main(void) {
    VS_FIXEDFILEINFO *f = about("ntdll.dll"); DWORD build = HIWORD(f->dwFileVersionLS);
    printf("ntdll.dll %u.%u 签名 %08lx 结构 %08lx 系统 %08lx 类型 %lu\n", HIWORD(f->dwFileVersionMS), LOWORD(f->dwFileVersionMS), f->dwSignature, f->dwStrucVersion, f->dwFileOS, f->dwFileType);
    for (int i = 0; i < sizeof names / sizeof *names; i++) {
        if (!(f = about(names[i]))) { printf("%s 没有\n", names[i]); continue; }
        printf("%s %u.%u 编译号一样%d 产品 %u.%u 类型 %lu\n", names[i], HIWORD(f->dwFileVersionMS), LOWORD(f->dwFileVersionMS), HIWORD(f->dwFileVersionLS) == build, HIWORD(f->dwProductVersionMS), LOWORD(f->dwProductVersionMS), f->dwFileType);
    }
    return 0;
}
