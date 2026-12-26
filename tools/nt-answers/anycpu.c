/* SPDX-License-Identifier: MIT
 * 各种 .NET 映像在 64 位 Windows 上怎么开、怎么装：文件头写的位数和进程的位数不一定一样（ECMA-335 II.25.3.3 的 Flags、
 * 文档「/platform (C# Compiler Options)」）。四种编法现编，编译器用系统自带的那个。每行一个答案：Anycpu/<问什么>\t<答案>：
 * image_*  映像节的信息：机器、文件特征、dll 特征、有没有代码、第 0x33 字节那几位、第 0x34 字节；映射的答案和映射出来的头
 * start_*  开出来的进程是几位的；run_* 程序自己说的
 * image_bent_* 把编出来的改几个字节：不说自己只有中间代码的（带机器码的那种，C++/CLI）、头的长度写得不对的
 * load_*   LoadLibraryEx 装不装得上、装上以后的头（0 照常装，1 不接导入，2 当数据，3 当资源）
 * 底座少两行：64 位的进程用 LoadLibrary 装写着只要 32 位的 dll，真 Windows 答 193，借来的装载器装得上（load_dll_x86 的 0 和 1）。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef LONG (NTAPI *query_t)(HANDLE, int, void *, ULONG, ULONG *);
typedef LONG (NTAPI *create_t)(HANDLE *, ULONG, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
typedef LONG (NTAPI *map_t)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, void *, SIZE_T *, int, ULONG, ULONG);

static FARPROC nt(const char *name) { return GetProcAddress(GetModuleHandleA("ntdll.dll"), name); }

/* 同时开几个编译器，都编完了才回来 */
static void compile(char lines[][1000], int n)
{
    HANDLE all[8];
    int i;
    for (i = 0; i < n; i++) {
        STARTUPINFOA si = {sizeof(si)};
        PROCESS_INFORMATION pi = {0};
        if (!CreateProcessA(NULL, lines[i], NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) printf("Anycpu/csc/%d\te%lu\n", i, GetLastError());
        CloseHandle(pi.hThread);
        all[i] = pi.hProcess;
    }
    for (i = 0; i < n; i++) {
        DWORD code = 0;
        WaitForSingleObject(all[i], 60000);
        GetExitCodeProcess(all[i], &code);
        printf("Anycpu/csc/%d\t%lu\n", i, code);
        CloseHandle(all[i]);
    }
}

static int run(const char *line, char *out, DWORD n)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    STARTUPINFOA si = {sizeof(si)};
    PROCESS_INFORMATION pi;
    HANDLE r, w;
    DWORD got, at = 0, code = 0;
    char copy[1200];
    CreatePipe(&r, &w, &sa, 0);
    SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = si.hStdError = w;
    strcpy(copy, line);
    if (!CreateProcessA(NULL, copy, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { CloseHandle(w); CloseHandle(r); sprintf(out, "e%lu", GetLastError()); return -1; }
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

static int magic(const BYTE *base) { return *(const WORD *)(base + *(const DWORD *)(base + 0x3c) + 24); }

static void image(const char *who, const char *file)
{
    query_t query = (query_t)nt("NtQuerySection");
    create_t create = (create_t)nt("NtCreateSection");
    map_t map = (map_t)nt("NtMapViewOfSection");
    BYTE b[0x40] = {0};
    ULONG got;
    HANDLE s = 0, f = CreateFileA(file, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    void *view = NULL;
    SIZE_T size = 0;
    LONG e = create(&s, SECTION_ALL_ACCESS, NULL, NULL, PAGE_EXECUTE_READ, SEC_IMAGE, f);
    /* 32 位程序看到的结构短一截：每个指针 4 个字节 */
    int wide = sizeof(void *) == 8, at = wide ? 0x2c : 0x1c;
    if (!e) e = query(s, 1, b, wide ? 0x40 : 0x30, &got);
    printf("Anycpu/image_%s\t%08lx 机器 %x 特征 %x dll特征 %x 有代码 %u 标志 %02x %lx", who, e, *(WORD *)(b + at + 4), *(WORD *)(b + at), *(WORD *)(b + at + 2),
           b[at + 6], b[at + 7], *(ULONG *)(b + at + 8));
    e = map(s, GetCurrentProcess(), &view, 0, 0, NULL, &size, 1, 0, PAGE_READONLY);
    /* 32 位进程里能挪的映像答不答「没放回原处」看运气，只说是不是给别的处理器的 */
    printf(" 映射 %s", e == 0x4000000e ? "别的处理器" : e >= 0 ? "行" : "不行");
    if (e >= 0) printf(" 头 %x", magic(view));
    printf("\n");
    CloseHandle(s);
    CloseHandle(f);
}

/* 把 `from` 的 CLR 头第 at 字节那四个字节改成 value，另存一份 */
static void bend(const char *from, const char *to, int at, DWORD value)
{
    static BYTE b[65536];
    FILE *f = fopen(from, "rb");
    size_t n = fread(b, 1, sizeof(b), f);
    BYTE *nt = b + *(DWORD *)(b + 0x3c), *dirs = nt + 24 + (*(WORD *)(nt + 24) == 0x20b ? 112 : 96), *s = nt + 24 + *(WORD *)(nt + 20);
    DWORD rva = *(DWORD *)(dirs + 14 * 8), i;
    fclose(f);
    for (i = 0; i < *(WORD *)(nt + 6); i++, s += 40)
        if (rva >= *(DWORD *)(s + 12) && rva < *(DWORD *)(s + 12) + *(DWORD *)(s + 16)) *(DWORD *)(b + rva - *(DWORD *)(s + 12) + *(DWORD *)(s + 20) + at) = value;
    f = fopen(to, "wb");
    fwrite(b, 1, n, f);
    fclose(f);
}

static void start(const char *who, const char *file)
{
    STARTUPINFOA si = {sizeof(si)};
    PROCESS_INFORMATION pi;
    BOOL wow = 9;
    USHORT process = 0xffff, native = 0;
    BOOL (WINAPI *two)(HANDLE, USHORT *, USHORT *) = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "IsWow64Process2");
    char copy[600];
    strcpy(copy, file);
    if (!CreateProcessA(NULL, copy, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) { printf("Anycpu/start_%s\te%lu\n", who, GetLastError()); return; }
    IsWow64Process(pi.hProcess, &wow);
    if (two) two(pi.hProcess, &process, &native);
    printf("Anycpu/start_%s\twow %d 机器 %x\n", who, wow, process);
    TerminateProcess(pi.hProcess, 0);
    WaitForSingleObject(pi.hProcess, 30000);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void load(const char *who, const char *file)
{
    static const DWORD how[] = {0, DONT_RESOLVE_DLL_REFERENCES, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE};
    int i;
    for (i = 0; i < 4; i++) {
        HMODULE m = LoadLibraryExA(file, NULL, how[i]);
        DWORD e = GetLastError();
        if (!m) { printf("Anycpu/load_%s/%d\te%lu\n", who, i, e); continue; }
        printf("Anycpu/load_%s/%d\t装上 头 %x\n", who, i, magic((BYTE *)((ULONG_PTR)m & ~(ULONG_PTR)3)));
        FreeLibrary(m);
    }
}

static const char source[] =
    "using System; using System.Runtime.InteropServices;\n"
    "public class P {\n"
    "  [DllImport(\"kernel32\")] static extern IntPtr VirtualAlloc(IntPtr at, UIntPtr size, int kind, int protect);\n"
    "  [DllImport(\"kernel32\")] static extern void GetSystemInfo(byte[] info);\n"
    "  static string High(long at) { return at == 0 ? \"没有\" : at < 0x100000000 ? \"4 GB 以下\" : \"4 GB 以上\"; }\n"
    "  static int Main() {\n"
    "    var info = new byte[64]; GetSystemInfo(info);\n"
    "    long top = IntPtr.Size == 8 ? BitConverter.ToInt64(info, 16) : BitConverter.ToUInt32(info, 12);\n"
    "    Console.OutputEncoding = new System.Text.UTF8Encoding(false);\n"
    "    Console.Write(\"bits=\" + IntPtr.Size * 8 + \" os64=\" + Environment.Is64BitOperatingSystem + \" p64=\" + Environment.Is64BitProcess + \" v=\" + Environment.Version\n"
    "      + \" 最高 \" + top.ToString(\"x\") + \" 从高处分 \" + High(VirtualAlloc(IntPtr.Zero, (UIntPtr)65536, 0x103000, 4).ToInt64() & (IntPtr.Size == 8 ? -1L : 0xffffffffL)));\n"
    "    return 7; } }\n";

int main(void)
{
    static const char *const kinds[] = {"anycpu", "x86", "x64", "anycpu32bitpreferred"};
    static const char csc[] = "C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe /nologo /codepage:65001";
    static char lines[7][1000];
    char out[4000], file[300], who[60], dir[260];
    DWORD type;
    int i, code;
    FILE *f;
    setvbuf(stdout, NULL, _IONBF, 0);
    GetCurrentDirectoryA(sizeof(dir), dir);
    f = fopen("anycpu_one.cs", "wb");
    fputs(source, f);
    fclose(f);
    /* 首选 32 位的不能编成 dll */
    for (i = 0; i < 4; i++) sprintf(lines[i], "%s /platform:%s /out:%s\\anycpu_%s.exe anycpu_one.cs", csc, kinds[i], dir, kinds[i]);
    for (i = 0; i < 3; i++) sprintf(lines[4 + i], "%s /target:library /platform:%s /out:%s\\anycpu_%s.dll anycpu_one.cs", csc, kinds[i], dir, kinds[i]);
    compile(lines, 7);
    for (i = 0; i < 4; i++) {
        sprintf(file, "%s\\anycpu_%s.exe", dir, kinds[i]);
        sprintf(who, "exe_%s", kinds[i]);
        image(who, file);
        if (GetBinaryTypeA(file, &type)) printf("Anycpu/type_%s\t%lu\n", who, type);
        else printf("Anycpu/type_%s\te%lu\n", who, GetLastError());
        start(who, file);
        code = run(file, out, sizeof(out));
        printf("Anycpu/run_%s\t%d %s\n", who, code, out);
        if (i == 3) break;
        sprintf(file, "%s\\anycpu_%s.dll", dir, kinds[i]);
        sprintf(who, "dll_%s", kinds[i]);
        image(who, file);
        load(who, file);
    }
    for (i = 0; i < 3; i += 2) { /* 不挑处理器的、x64 的 */
        static const struct { const char *who; int at; DWORD value; } bent[] = {{"mixed", 16, 0}, {"mixed_32", 16, 2}, {"short", 0, 71}, {"long", 0, 100}, {"zero", 0, 0}, {"signed", 16, 9}};
        int k;
        for (k = 0; k < 6; k++) {
            sprintf(who, "bent_%s_%s", kinds[i], bent[k].who);
            sprintf(out, "%s\\anycpu_%s.exe", dir, kinds[i]);
            sprintf(file, "%s\\anycpu_%s.exe", dir, who);
            bend(out, file, bent[k].at, bent[k].value);
            image(who, file);
        }
    }
    return 0;
}
