/* SPDX-License-Identifier: MIT
 * 系统自带的登记项：程序开门常读的那几把键，每个值是什么种类、写着什么。每行一个答案：Sysreg/<键>/<值>\t<种类> <内容>。
 * 每台机器不一样的（版本、电脑名、编号、处理器）不写内容，只说和别处问来的一不一样。
 * 再是没人接的异常怎么收场：子进程的退出码、很快就结束没有。
 * 带参数 zone 时换三个时区，看时区那把键变成什么样（只在用完就扔的真 Windows 上跑）。
 * 库：-ladvapi32 -luser32 -lws2_32 -lshell32 */
#include <winsock2.h>
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

#define NT "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"
#define CV "SOFTWARE\\Microsoft\\Windows\\CurrentVersion"
#define CS "SYSTEM\\CurrentControlSet"
#define TCP CS "\\Services\\Tcpip\\Parameters"
#define ENV CS "\\Control\\Session Manager\\Environment"
#define CPU "HARDWARE\\DESCRIPTION\\System\\CentralProcessor"

/* 种类和内容；没有的答出错号 */
static void show(HKEY root, const char *path, const char *name, const char *how)
{
    static BYTE data[40000];
    static char text[40000];
    char want[1300] = "";
    WCHAR wname[200];
    DWORD type = 0, n = sizeof(data) - 4, j;
    HKEY k;
    LONG e = RegOpenKeyExA(root, path, 0, KEY_READ, &k);
    const char *of = root == HKEY_CURRENT_USER ? "HKCU\\" : "";
    MultiByteToWideChar(CP_ACP, 0, name, -1, wname, 200);
    *text = 0;
    if (!e) {
        e = RegQueryValueExW(k, wname, NULL, &type, data, &n);
        RegCloseKey(k);
    }
    if (e) { printf("Sysreg/%s%s/%s\te%ld\n", of, path, name, e); return; }
    data[n] = data[n + 1] = 0;
    if (type == REG_SZ || type == REG_EXPAND_SZ) WideCharToMultiByte(CP_UTF8, 0, (WCHAR *)data, -1, text, sizeof(text), NULL, NULL);
    else if (type == REG_DWORD) sprintf(text, "%lx", *(DWORD *)data);
    else for (j = 0; j < n && j < 24; j++) sprintf(text + j * 2, "%02x", data[j]);
    if (*how == '=') { /* 和给的一样不一样 */
        printf("Sysreg/%s%s/%s\t%lu %s (%s)\n", of, path, name, type, strcmp(text, how + 1) ? "不一样" : "一样",
               (type == REG_SZ && n == 2 * strlen(text) + 2) || type == REG_DWORD ? "长度对" : "长度不对");
    } else if (*how == '%') { /* 展开以后和环境变量一样不一样 */
        char open[1300];
        ExpandEnvironmentStringsA(text, open, sizeof(open));
        ExpandEnvironmentStringsA(how, want, sizeof(want));
        printf("Sysreg/%s%s/%s\t%lu %s\n", of, path, name, type, _stricmp(open, want) ? "不一样" : "一样");
    } else if (*how == 't') printf("Sysreg/%s%s/%s\t%lu %s\n", of, path, name, type, *text ? "有字" : "空的");
    else printf("Sysreg/%s%s/%s\t%lu %s (%lu)\n", of, path, name, type, text, n);
    fflush(stdout);
}

static void text(HKEY root, const char *path, const char *name, char *out, DWORD n)
{
    HKEY k;
    *out = 0;
    if (RegOpenKeyExA(root, path, 0, KEY_READ, &k)) return;
    RegQueryValueExA(k, name, NULL, NULL, (BYTE *)out, &n);
    RegCloseKey(k);
}

static LONG WINAPI mine(EXCEPTION_POINTERS *e) { ExitProcess(77); return 0; }

static int crash(const char *how)
{
    volatile int zero = 0, seven = 7;
    if (!strcmp(how, "read")) return *(volatile int *)0x10;
    if (!strcmp(how, "divide")) return seven / zero;
    if (!strcmp(how, "raise")) RaiseException(0xE0001234, 0, 0, NULL);
    if (!strcmp(how, "raise_final")) RaiseException(0xE0001234, EXCEPTION_NONCONTINUABLE, 0, NULL);
    if (!strcmp(how, "break")) DebugBreak();
    if (!strcmp(how, "illegal")) __asm__ volatile("ud2");
    if (!strcmp(how, "quiet")) { SetErrorMode(SEM_NOGPFAULTERRORBOX); return *(volatile int *)0x10; }
    if (!strcmp(how, "filter")) { SetUnhandledExceptionFilter(mine); return *(volatile int *)0x10; }
    return 5;
}

static void zones(void)
{
    static const char *const all[] = {"W. Europe Standard Time", "China Standard Time", "AUS Eastern Standard Time", "UTC"};
    static const char *const values[] = {"ActiveTimeBias", "Bias", "DaylightBias", "DaylightName", "DaylightStart",
        "DynamicDaylightTimeDisabled", "StandardBias", "StandardName", "StandardStart", "TimeZoneKeyName"};
    unsigned i, j;
    for (i = 0; i < 4; i++) {
        char line[200];
        sprintf(line, "tzutil /s \"%s\"", all[i]);
        printf("zone\t%s %d\n", all[i], system(line));
        for (j = 0; j < 10; j++) show(HKEY_LOCAL_MACHINE, CS "\\Control\\TimeZoneInformation", values[j], "c");
    }
}

int main(int argc, char **argv)
{
    static const char *const ways[] = {"none", "quiet", "filter", "read", "divide", "raise", "raise_final", "break", "illegal"};
    static const char *const shell[] = {"AppData", "Cache", "Cookies", "Desktop", "Favorites", "History", "Local AppData",
        "My Music", "My Pictures", "My Video", "NetHood", "Personal", "PrintHood", "Programs", "Recent", "SendTo",
        "Start Menu", "Startup", "Templates", "{374DE290-123F-4565-9164-39C4925E467B}"};
    static const int folder[] = {CSIDL_APPDATA, CSIDL_INTERNET_CACHE, CSIDL_COOKIES, CSIDL_DESKTOPDIRECTORY, CSIDL_FAVORITES,
        CSIDL_HISTORY, CSIDL_LOCAL_APPDATA, CSIDL_MYMUSIC, CSIDL_MYPICTURES, CSIDL_MYVIDEO, CSIDL_NETHOOD, CSIDL_PERSONAL,
        CSIDL_PRINTHOOD, CSIDL_PROGRAMS, CSIDL_RECENT, CSIDL_SENDTO, CSIDL_STARTMENU, CSIDL_STARTUP, CSIDL_TEMPLATES};
    static const char *const common[] = {"Common AppData", "Common Desktop", "Common Documents", "Common Programs",
        "Common Start Menu", "Common Startup", "Common Templates", "CommonMusic", "CommonPictures", "CommonVideo"};
    static const int everyone[] = {CSIDL_COMMON_APPDATA, CSIDL_COMMON_DESKTOPDIRECTORY, CSIDL_COMMON_DOCUMENTS,
        CSIDL_COMMON_PROGRAMS, CSIDL_COMMON_STARTMENU, CSIDL_COMMON_STARTUP, CSIDL_COMMON_TEMPLATES, CSIDL_COMMON_MUSIC,
        CSIDL_COMMON_PICTURES, CSIDL_COMMON_VIDEO};
    char self[MAX_PATH], line[MAX_PATH + 40], same[600] = "=", a[600], b[600];
    OSVERSIONINFOW version = {sizeof(version)};
    SYSTEM_INFO system_info;
    WSADATA data;
    DWORD n;
    HKEY k;
    unsigned i;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "zone")) { zones(); return 0; }
    if (argc > 1) return crash(argv[1]);
#define M(path, name, how) show(HKEY_LOCAL_MACHINE, path, name, how)
#define U(path, name, how) show(HKEY_CURRENT_USER, path, name, how)
    /* 版本：照程序自己问来的 */
    ((LONG (WINAPI *)(OSVERSIONINFOW *))GetProcAddress(GetModuleHandleA("ntdll"), "RtlGetVersion"))(&version);
    sprintf(same + 1, "%lu", version.dwBuildNumber);
    M(NT, "CurrentBuild", same);
    M(NT, "CurrentBuildNumber", same);
    sprintf(same + 1, "%lx", version.dwMajorVersion);
    M(NT, "CurrentMajorVersionNumber", same);
    sprintf(same + 1, "%lx", version.dwMinorVersion);
    M(NT, "CurrentMinorVersionNumber", same);
    {
        static const char *const c[] = {"SystemRoot", "PathName", "CurrentVersion", "CurrentType", "ReleaseId", "SoftwareType"};
        static const char *const t[] = {"UBR", "DisplayVersion", "ProductName", "EditionID", "InstallationType"};
        for (i = 0; i < 6; i++) M(NT, c[i], "c");
        for (i = 0; i < 5; i++) M(NT, t[i], "t");
    }
    M(CS "\\Control\\ProductOptions", "ProductType", "t");
    M(NT "\\AeDebug", "Debugger", "c");
    M(NT "\\AeDebug", "Auto", "c");
    M(NT "\\AeDebug", "UserDebuggerHotKey", "c");
    {
        static const char *const c[] = {"ProgramFilesDir", "CommonFilesDir", "ProgramFilesDir (x86)", "CommonFilesDir (x86)",
            "CommonW6432Dir", "ProgramW6432Dir", "ProgramFilesPath", "DevicePath", "MediaPathUnexpanded"};
        for (i = 0; i < 9; i++) M(CV, c[i], "c");
    }
    /* 用户的、大家的文件夹：和 SHGetFolderPath 答的一样 */
    for (i = 0; i < 19; i++) {
        SHGetFolderPathA(NULL, folder[i], NULL, SHGFP_TYPE_CURRENT, same + 1);
        U(CV "\\Explorer\\Shell Folders", shell[i], same);
    }
    for (i = 0; i < 20; i++) U(CV "\\Explorer\\User Shell Folders", shell[i], "c");
    U(CV "\\Explorer\\Shell Folders", "!Do not use this registry key", "c");
    for (i = 0; i < 10; i++) {
        SHGetFolderPathA(NULL, everyone[i], NULL, SHGFP_TYPE_CURRENT, same + 1);
        M(CV "\\Explorer\\Shell Folders", common[i], same);
        M(CV "\\Explorer\\User Shell Folders", common[i], "c");
    }
    /* 电脑名 */
    n = 500;
    GetComputerNameA(same + 1, &n);
    M(CS "\\Control\\ComputerName\\ComputerName", "ComputerName", same);
    M(CS "\\Control\\ComputerName\\ActiveComputerName", "ComputerName", same);
    WSAStartup(0x202, &data);
    printf("Sysreg/gethostname\t%d\n", gethostname(same + 1, 500));
    M(TCP, "Hostname", same);
    M(TCP, "NV Hostname", same);
    M(TCP, "DataBasePath", "c");
    M(TCP, "Domain", "c");
    M(TCP, "ForwardBroadcasts", "c");
    M(TCP, "ICSDomain", "c");
    M(TCP, "IPEnableRouter", "c");
    M(TCP, "NameServer", "c");
    M(TCP, "SyncDomainWithMembership", "c");
    {
        static const char *const c[] = {"ComponentizedBuild", "CSDReleaseType", "CSDVersion", "Directory", "ErrorMode",
            "NoInteractiveServices", "ShellErrorMode", "SystemDirectory"};
        for (i = 0; i < 8; i++) M(CS "\\Control\\Windows", c[i], "c");
    }
    M(CS "\\Control\\FileSystem", "LongPathsEnabled", "c");
    M(CS "\\Control\\Session Manager", "CriticalSectionTimeout", "c");
    M(CS "\\Control\\Session Manager", "GlobalFlag", "c");
    M(CS "\\Control\\Session Manager", "ProtectionMode", "c");
    M(ENV, "ComSpec", "c");
    M(ENV, "DriverData", "c");
    M(ENV, "OS", "c");
    M(ENV, "PATHEXT", "c");
    M(ENV, "PROCESSOR_ARCHITECTURE", "c");
    M(ENV, "TEMP", "c");
    M(ENV, "TMP", "c");
    M(ENV, "USERNAME", "c");
    M(ENV, "windir", "c");
    M(ENV, "NUMBER_OF_PROCESSORS", "%NUMBER_OF_PROCESSORS%");
    M(ENV, "PROCESSOR_IDENTIFIER", "%PROCESSOR_IDENTIFIER%");
    M(ENV, "PROCESSOR_LEVEL", "%PROCESSOR_LEVEL%");
    M(ENV, "PROCESSOR_REVISION", "%PROCESSOR_REVISION%");
    M(ENV, "Path", "t");
    M(ENV, "PSModulePath", "t");
    U("Environment", "TEMP", "c");
    U("Environment", "TMP", "c");
    {
        static const char *const c[] = {"APPDATA", "HOMEDRIVE", "HOMEPATH", "LOCALAPPDATA", "USERDOMAIN",
            "USERDOMAIN_ROAMINGPROFILE", "USERNAME", "USERPROFILE"};
        for (i = 0; i < 8; i++) {
            /* 答题的机器上没有 USERDOMAIN_ROAMINGPROFILE 这个环境变量时照 USERDOMAIN 比 */
            sprintf(a, "%%%s%%", i == 5 ? "USERDOMAIN" : c[i]);
            U("Volatile Environment", c[i], a);
        }
        strcpy(same, "=\\\\");
        n = 500;
        GetComputerNameA(same + 3, &n);
        U("Volatile Environment", "LOGONSERVER", same);
    }
    M("SOFTWARE\\Microsoft\\Cryptography", "MachineGuid", "t");
    text(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Cryptography", "MachineGuid", a, sizeof(a));
    for (i = 0; a[i]; i++) if (a[i] >= '0' && a[i] <= '9') a[i] = 'h'; else if (a[i] >= 'a' && a[i] <= 'f') a[i] = 'h';
    printf("Sysreg/guid_shape\t%s\n", a);
    M("HARDWARE\\DESCRIPTION\\System", "Identifier", "c");
    M("HARDWARE\\DESCRIPTION\\System\\BIOS", "BIOSVendor", "t");
    M("HARDWARE\\DESCRIPTION\\System\\BIOS", "BIOSVersion", "t");
    M("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemManufacturer", "t");
    M("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemProductName", "t");
    M("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemVersion", "t");
    M(CPU "\\0", "Component Information", "c");
    M(CPU "\\0", "ProcessorNameString", "t");
    M(CPU "\\0", "~MHz", "t");
    text(HKEY_LOCAL_MACHINE, CPU "\\0", "Identifier", a, sizeof(a));
    text(HKEY_LOCAL_MACHINE, CPU "\\0", "VendorIdentifier", b, sizeof(b));
    strcat(strcat(a, ", "), b);
    ExpandEnvironmentStringsA("%PROCESSOR_IDENTIFIER%", b, sizeof(b));
    printf("Sysreg/cpu_identifier\t%s\n", strcmp(a, b) ? "不一样" : "一样");
    GetSystemInfo(&system_info);
    n = 0;
    if (!RegOpenKeyExA(HKEY_LOCAL_MACHINE, CPU, 0, KEY_READ, &k)) RegQueryInfoKeyA(k, NULL, NULL, NULL, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
    printf("Sysreg/cpu_count\t%s\n", n == system_info.dwNumberOfProcessors ? "一样" : "不一样");

    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (i = 0; i < sizeof(ways) / sizeof(*ways); i++) {
        STARTUPINFOA si = {sizeof(si)};
        PROCESS_INFORMATION pi;
        DWORD code = 0, start = GetTickCount(), waited;
        sprintf(line, "\"%s\" %s", self, ways[i]);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) continue;
        waited = WaitForSingleObject(pi.hProcess, 20000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("Sysreg/crash_%s\t%lx %lx %s\n", ways[i], waited, code, GetTickCount() - start < 8000 ? "8 秒以内" : "很久");
        if (waited) TerminateProcess(pi.hProcess, 1);
    }
    return 0;
}
