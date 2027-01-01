/* 系统自带的程序放在哪：程序常写死全路径。只印在不在、多少位、能不能改 */
#include <windows.h>
#include <stdio.h>
static const WCHAR *const it[] = {
 L"C:\\Windows\\explorer.exe", L"C:\\Windows\\notepad.exe", L"C:\\Windows\\regedit.exe", L"C:\\Windows\\hh.exe", L"C:\\Windows\\write.exe", L"C:\\Windows\\winhlp32.exe", L"C:\\Windows\\splwow64.exe", L"C:\\Windows\\bfsvc.exe", L"C:\\Windows\\HelpPane.exe",
 L"C:\\Windows\\System32\\explorer.exe", L"C:\\Windows\\System32\\notepad.exe", L"C:\\Windows\\System32\\regedit.exe", L"C:\\Windows\\System32\\regedt32.exe", L"C:\\Windows\\System32\\hh.exe", L"C:\\Windows\\System32\\write.exe", L"C:\\Windows\\System32\\wordpad.exe", L"C:\\Windows\\System32\\iexplore.exe", L"C:\\Windows\\System32\\wmplayer.exe", L"C:\\Windows\\System32\\wmic.exe", L"C:\\Windows\\System32\\powershell.exe", L"C:\\Windows\\System32\\mofcomp.exe", L"C:\\Windows\\System32\\wbemprox.dll", L"C:\\Windows\\System32\\oledb32.dll", L"C:\\Windows\\System32\\msado15.dll", L"C:\\Windows\\System32\\sapi.dll", L"C:\\Windows\\System32\\winhlp32.exe", L"C:\\Windows\\System32\\progman.exe", L"C:\\Windows\\System32\\winver.exe", L"C:\\Windows\\System32\\control.exe", L"C:\\Windows\\System32\\taskmgr.exe", L"C:\\Windows\\System32\\mspaint.exe", L"C:\\Windows\\System32\\calc.exe", L"C:\\Windows\\System32\\cscript.exe", L"C:\\Windows\\System32\\curl.exe", L"C:\\Windows\\System32\\tar.exe",
 L"C:\\Windows\\SysWOW64\\explorer.exe", L"C:\\Windows\\SysWOW64\\notepad.exe", L"C:\\Windows\\SysWOW64\\regedit.exe",
 L"C:\\Windows\\System32\\wbem\\wmic.exe", L"C:\\Windows\\System32\\wbem\\mofcomp.exe", L"C:\\Windows\\System32\\wbem\\wbemprox.dll", L"C:\\Windows\\System32\\wbem\\wbemdisp.dll", L"C:\\Windows\\System32\\wbem\\wbemdisp.tlb", L"C:\\Windows\\System32\\wbem\\wmiutils.dll", L"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", L"C:\\Windows\\System32\\Speech\\Common\\sapi.dll",
 L"C:\\Program Files\\Internet Explorer\\iexplore.exe", L"C:\\Program Files (x86)\\Internet Explorer\\iexplore.exe", L"C:\\Program Files\\Windows Media Player\\wmplayer.exe", L"C:\\Program Files (x86)\\Windows Media Player\\wmplayer.exe", L"C:\\Program Files\\Windows NT\\Accessories\\wordpad.exe", L"C:\\Program Files (x86)\\Windows NT\\Accessories\\wordpad.exe",
 L"C:\\Program Files\\Common Files\\System\\ado\\msado15.dll", L"C:\\Program Files\\Common Files\\System\\ado\\msado28.tlb", L"C:\\Program Files (x86)\\Common Files\\System\\ado\\msado15.dll", L"C:\\Program Files\\Common Files\\System\\Ole DB\\oledb32.dll", L"C:\\Program Files\\Common Files\\System\\Ole DB\\msdaps.dll", L"C:\\Program Files\\Common Files\\System\\Ole DB\\msdasql.dll", L"C:\\Program Files\\Common Files\\System\\Ole DB\\sqloledb.dll", L"C:\\Program Files\\Common Files\\System\\msadc\\msadce.dll",
 L"C:\\Windows\\win.ini", L"C:\\Windows\\system.ini", L"C:\\Windows\\System32\\drivers\\etc\\hosts", L"C:\\Windows\\System32\\drivers\\etc\\services", L"C:\\Windows\\System32\\drivers\\etc\\protocol", L"C:\\Windows\\System32\\drivers\\etc\\networks", L"C:\\Windows\\System32\\drivers\\etc\\lmhosts.sam", L"C:\\Windows\\System32\\license.rtf", L"C:\\Windows\\System32\\config", L"C:\\Windows\\Media\\ding.wav", L"C:\\Windows\\Media\\chimes.wav", L"C:\\Windows\\Media\\notify.wav", L"C:\\Windows\\Media\\tada.wav", L"C:\\Windows\\Cursors\\aero_arrow.cur", L"C:\\Windows\\Web\\Wallpaper\\Windows\\img0.jpg"};
int main(void) {
    unsigned i; DWORD t; HANDLE h; WCHAR name[300], *part; static const WCHAR *const s[] = {L"explorer.exe", L"notepad.exe", L"regedit.exe", L"hh.exe", L"wmic.exe", L"powershell.exe", L"iexplore.exe", L"wordpad.exe", L"write.exe", L"wmplayer.exe", L"mspaint.exe", L"control.exe"}; WCHAR v[300]; DWORD n;
    for (i = 0; i < sizeof(it) / sizeof(*it); i++) {
        DWORD a = GetFileAttributesW(it[i]), e = GetLastError(); int w;
        if (a == ~0u) { printf("%ls: none %lu\n", it[i], e); continue; }
        printf("%ls: dir %d", it[i], !!(a & 16));
        if (!(a & 16)) {
            if (wcsstr(it[i], L".exe") && GetBinaryTypeW(it[i], &t)) printf(" bits %lu", t);
            h = CreateFileW(it[i], GENERIC_WRITE, 7, 0, OPEN_EXISTING, 0, 0); w = h != INVALID_HANDLE_VALUE; e = GetLastError(); if (w) CloseHandle(h); printf(" write %s", w ? "ok" : e == 5 ? "denied" : "other");
            h = CreateFileW(it[i], DELETE, 7, 0, OPEN_EXISTING, 0, 0); w = h != INVALID_HANDLE_VALUE; e = GetLastError(); if (w) CloseHandle(h); printf(" delete %s", w ? "ok" : e == 5 ? "denied" : "other");
        }
        printf("\n");
    }
    for (i = 0; i < sizeof(s) / sizeof(*s); i++) {
        WCHAR key[200]; HKEY k; n = SearchPathW(0, s[i], 0, 300, name, &part);
        printf("search %ls: %ls\n", s[i], n ? name : L"-");
        wsprintfW(key, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\%s", s[i]); n = sizeof(v); v[0] = 0;
        if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_READ, &k)) { LONG r = RegQueryValueExW(k, 0, 0, &t, (BYTE *)v, &n); printf("  app path %ld type %lu %ls\n", r, r ? 0 : t, r ? L"-" : v); RegCloseKey(k); } else printf("  app path none\n");
    }
    return 0;
}
