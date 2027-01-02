/* SPDX-License-Identifier: MIT
 * 文档「RegEnumValue」：值没有保证的次序，可有的程序拿登记表 Fonts 里头一个以某个家族名开头的值当那款字体。
 * 真 Windows 上头一个总是常规体。这里印每个家族头一个值的名字，和整张表是不是大体按名字排。 */
#include <windows.h>
#include <stdio.h>
int main(void)
{
    static const WCHAR *const want[] = { L"Segoe UI", L"Arial", L"Times New Roman", L"Courier New", L"Tahoma", L"Verdana", L"Calibri", L"Consolas", L"Microsoft YaHei", L"Georgia", L"Trebuchet MS", L"Cambria", L"Comic Sans MS", L"Lucida Console", L"Microsoft Sans Serif" };
    HKEY k; DWORD i, n = 0, a, sorted = 0; int w; WCHAR name[300], last[300] = L"";
    printf("open %ld\n", RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", 0, KEY_READ, &k));
    for (n = 0; a = 300, !RegEnumValueW(k, n, name, &a, 0, 0, 0, 0); n++) { sorted += lstrcmpiW(last, name) <= 0; lstrcpyW(last, name); }
    printf("many %d in order %d\n", n > 100, sorted * 10 > n * 9);
    for (w = 0; w < sizeof want / sizeof *want; w++) {
        for (i = 0; i < n; i++) { a = 300; if (!RegEnumValueW(k, i, name, &a, 0, 0, 0, 0) && !_wcsnicmp(name, want[w], lstrlenW(want[w]))) break; }
        printf("%ls: [%ls]\n", want[w], i < n ? name : L""); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
