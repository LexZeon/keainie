/* SPDX-License-Identifier: MIT
 * 装软件的程序怎么认 .NET 装没装、到哪里找它的小工具：登记项（文档「How to determine which .NET Framework versions are installed」），
 * C:\Windows\Microsoft.NET 下面两个文件夹里有没有那几个文件，系统自带的 csc.exe 编不编得出来。每行一个答案：Dotnet/<问什么>\t<答案>。
 * 装的是哪一版跟着 Windows 走（真 Windows Server 2025 带 4.8.1，我们报的 Windows 10 带 4.8），所以 4.x 那几把只问「够不够 4.8」。
 * 3.5 那一套真 Windows 上要另外打开，答题的那台开着。
 * 库：-ladvapi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define NDP "SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\"
#define NET "SOFTWARE\\Microsoft\\.NETFramework"

static const char *folder(void) { return sizeof(void *) == 8 ? "Framework64" : "Framework"; }

/* 种类和内容；路径里自己这种位数的文件夹写成 <夹> */
static void show(const char *path, const char *name)
{
    char data[2000] = "", text[2100];
    DWORD type = 0, n = sizeof(data) - 1;
    HKEY k;
    LONG e = RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k);
    const char *shown = strncmp(path, NDP, strlen(NDP)) ? path + strlen("SOFTWARE\\Microsoft\\") : path + strlen(NDP);
    if (!e) {
        e = RegQueryValueExA(k, name, NULL, &type, (BYTE *)data, &n);
        RegCloseKey(k);
    }
    if (e) { printf("Dotnet/%s/%s\te%ld\n", shown, name, e); return; }
    if (type == REG_DWORD) {
        DWORD v = *(DWORD *)data;
        if (!strcmp(name, "Release")) sprintf(text, v >= 528040 ? "够 4.8" : "不够 %lu", v);
        else sprintf(text, "%lu", v);
    } else if (!strcmp(name, "Version") && !strncmp(data, "4.8.", 4)) {
        int a, b, c, used = 0;
        sprintf(text, "4.8.<%s，%d 位>", sscanf(data, "%d.%d.%d%n", &a, &b, &c, &used) == 3 && !data[used] ? "数" : "不是数", (int)strlen(data + 4));
    } else {
        char *at = strstr(data, folder());
        if (at && at[strlen(folder())] == '\\') {
            *at = 0;
            sprintf(text, "%s<夹>%s", data, at + strlen(folder()));
        } else strcpy(text, data);
    }
    printf("Dotnet/%s/%s\t%lu %s\n", shown, name, type, text);
    fflush(stdout);
}

static void there(const char *bits, const char *file)
{
    char path[MAX_PATH], again[MAX_PATH] = "";
    WIN32_FIND_DATAA f;
    HANDLE h;
    DWORD a;
    sprintf(path, "C:\\Windows\\Microsoft.NET\\%s\\%s", bits, file);
    a = GetFileAttributesA(path);
    h = FindFirstFileA(path, &f);
    if (h != INVALID_HANDLE_VALUE) { strcpy(again, _stricmp(f.cFileName, strrchr(path, '\\') + 1) ? "，列出来的名字不一样" : "，列得出来"); FindClose(h); }
    printf("Dotnet/file/%s/%s\t%s%s\n", bits, file, a == INVALID_FILE_ATTRIBUTES ? "没有" : a & FILE_ATTRIBUTE_DIRECTORY ? "文件夹" : "文件", again);
}

static int run(char *line, char *out, DWORD n)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    STARTUPINFOA si = {sizeof(si)};
    PROCESS_INFORMATION pi;
    HANDLE r, w;
    DWORD got, at = 0, code = 0;
    CreatePipe(&r, &w, &sa, 0);
    SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = si.hStdError = w;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { CloseHandle(w); CloseHandle(r); sprintf(out, "e%lu", GetLastError()); return -1; }
    CloseHandle(w);
    while (at < n - 1 && ReadFile(r, out + at, n - 1 - at, &got, NULL) && got) at += got;
    while (at && (out[at - 1] == '\n' || out[at - 1] == '\r')) at--;
    out[at] = 0;
    WaitForSingleObject(pi.hProcess, 30000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(r);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

int main(void)
{
    static const char *const four[] = {NDP "v4\\Full", NDP "v4\\Client", NDP "v4\\Full\\1033"};
    static const char *const values[] = {"Install", "Release", "Version", "InstallPath", "Servicing", "TargetVersion", "CBS", "SP"};
    static const char *const old[] = {NDP "v2.0.50727", NDP "v3.0", NDP "v3.0\\Setup", NDP "v3.5", NDP "v3.5\\1033", NDP "v4.0\\Client", NDP "v1.1.4322"};
    static const char *const olds[] = {"Install", "InstallSuccess", "SP", "Version", "InstallPath", "Increment"};
    static const char *const skus[] = {"v4.0", "v4.0,Profile=Client", "v4.5", "v4.6.1", "v4.7.2", "v4.8", "v5.0"};
    static const char *const files[] = {"v4.0.30319", "v4.0.30319\\mscorlib.dll", "v4.0.30319\\System.dll", "v4.0.30319\\System.Core.dll",
        "v4.0.30319\\System.Windows.Forms.dll", "v4.0.30319\\System.Xml.dll", "v4.0.30319\\Microsoft.CSharp.dll", "v4.0.30319\\csc.exe",
        "v4.0.30319\\InstallUtil.exe", "v4.0.30319\\MSBuild.exe", "v4.0.30319\\ngen.exe", "v4.0.30319\\Config\\machine.config",
        "v4.0.30319\\WPF\\PresentationFramework.dll", "v4.0.30319\\WPF\\WindowsBase.dll", "v4.0.30319\\nothing.dll", "v3.5", "v2.0.50727\\mscorlib.dll",
        "v2.0.50727\\csc.exe", "v5.0"};
    char line[600], out[4000], path[300];
    unsigned i, j;
    FILE *f;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (i = 0; i < 3; i++) for (j = 0; j < 8; j++) show(four[i], values[j]);
    for (i = 0; i < 7; i++) for (j = 0; j < 6; j++) show(old[i], olds[j]);
    show(NDP "v4.0", "");
    show(NDP "v3.0\\Setup\\Windows Communication Foundation", "InstallSuccess");
    show(NDP "v3.0\\Setup\\Windows Presentation Foundation", "InstallSuccess");
    show(NET, "InstallRoot");
    show(NET, "Enable64Bit");
    show(NET "\\policy\\v4.0", "30319");
    show(NET "\\policy\\v2.0", "50727");
    show(NET "\\policy\\Upgrades", "4.0.30319");
    for (i = 0; i < 7; i++) {
        HKEY k;
        sprintf(path, NET "\\v4.0.30319\\SKUs\\.NETFramework,Version=%s", skus[i]);
        printf("Dotnet/sku/%s\te%ld\n", skus[i], RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k));
    }
    for (i = 0; i < 2; i++) for (j = 0; j < sizeof(files) / sizeof(*files); j++) there(i ? "Framework64" : "Framework", files[j]);
    /* 系统自带的编译器：编一个、引用系统文件夹里的程序集，跑一遍 */
    f = fopen("dotnet_one.cs", "w");
    fputs("public class P { static int Main(string[] a) { System.Console.WriteLine(\"hello \" + a.Length + \" \" + System.Environment.Version); return 7; } }\n", f);
    fclose(f);
    for (i = 0; i < 2; i++) {
        const char *bits = i ? "Framework64" : "Framework";
        DeleteFileA("dotnet_one.exe");
        sprintf(line, "C:\\Windows\\Microsoft.NET\\%s\\v4.0.30319\\csc.exe /nologo /out:dotnet_one.exe /r:C:\\Windows\\Microsoft.NET\\%s\\v4.0.30319\\System.Windows.Forms.dll dotnet_one.cs", bits, bits);
        j = run(line, out, sizeof(out));
        printf("Dotnet/csc/%s\t%d %s\n", bits, (int)j, out);
        strcpy(line, "dotnet_one.exe a \"b c\"");
        j = run(line, out, sizeof(out));
        printf("Dotnet/run/%s\t%d %s\n", bits, (int)j, out);
    }
    return 0;
}
