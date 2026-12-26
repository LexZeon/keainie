/* SPDX-License-Identifier: MIT
 * 命名管道那个设备自己（\Device\NamedPipe）：几种写法打不打得开；照它的句柄写名字建管道、开另一头（文档「OBJECT_ATTRIBUTES」的
 * RootDirectory；MSYS2/Cygwin 的运行时这样建每一个管道）；整个名字直接写设备的；NUL 设备的另一种写法。
 * 编：x86_64-w64-mingw32-gcc -O2 -o piperoot.exe piperoot.c -lntdll ；真 Windows：bash tools/ask-windows/ask.sh tools/nt-answers/piperoot.c "-lntdll" "" */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
NTSTATUS NTAPI NtCreateNamedPipeFile(PHANDLE, ULONG, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, PLARGE_INTEGER);
static OBJECT_ATTRIBUTES oa; static UNICODE_STRING us;
static OBJECT_ATTRIBUTES *name(HANDLE root, const WCHAR *n) { RtlInitUnicodeString(&us, n); InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, root, 0); return &oa; }
static HANDLE op(const char *id, HANDLE root, const WCHAR *n, ULONG access, ULONG options) {
    HANDLE h = 0; IO_STATUS_BLOCK io; memset(&io, 0, sizeof io);
    NTSTATUS s = NtOpenFile(&h, access, name(root, n), &io, 3, options);
    printf("%s\t%08lx info=%llx\n", id, s, s ? 0ull : (ULONGLONG)io.Information); return s ? 0 : h;
}
static HANDLE mk(const char *id, HANDLE root, const WCHAR *n, ULONG disposition) {
    HANDLE h = 0; IO_STATUS_BLOCK io; LARGE_INTEGER t; t.QuadPart = -500000; memset(&io, 0, sizeof io);
    NTSTATUS s = NtCreateNamedPipeFile(&h, GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, name(root, n), &io, 3, disposition, FILE_SYNCHRONOUS_IO_NONALERT, 1, 0, 0, 1, 65536, 65536, &t);
    printf("%s\t%08lx info=%llx\n", id, s, s ? 0ull : (ULONGLONG)io.Information); return s ? 0 : h;
}
static void about(const char *id, HANDLE h) {
    BYTE b[600]; IO_STATUS_BLOCK io; ULONG n = 0, i; NTSTATUS s;
    memset(b, 0, sizeof b); s = NtQueryObject(h, 1, b, sizeof b, &n); UNICODE_STRING *u = (UNICODE_STRING *)b;
    printf("%s_object\t%08lx %.*ls\n", id, s, s ? 0 : u->Length / 2, u->Buffer);
    memset(b, 0, sizeof b); s = NtQueryInformationFile(h, &io, b, sizeof b, 9);
    printf("%s_name\t%08lx %.*ls\n", id, s, s ? 0 : (int)(*(ULONG *)b / 2), (WCHAR *)(b + 4));
    memset(b, 0, sizeof b); s = NtQueryVolumeInformationFile(h, &io, b, 8, (FS_INFORMATION_CLASS)4);
    printf("%s_device\t%08lx type=%lx more=%lx filetype=%lx\n", id, s, s ? 0 : *(ULONG *)b, s ? 0 : *(ULONG *)(b + 4), GetFileType(h));
    static const ULONG classes[] = {4, 5, 6, 8, 14, 16, 18, 23, 24, 35};
    for (i = 0; i < sizeof classes / sizeof *classes; i++) { memset(b, 0, sizeof b); io.Information = 0; s = NtQueryInformationFile(h, &io, b, sizeof b, classes[i]); printf("%s_class_%lu\t%08lx info=%llx\n", id, classes[i], s, s ? 0ull : (ULONGLONG)io.Information); }
}
int main(void) {
    static const ULONG look = FILE_READ_ATTRIBUTES | SYNCHRONIZE;
    HANDLE root = op("open_device_slash", 0, L"\\Device\\NamedPipe\\", look, 0), h, r, w; DWORD n; char b[8] = "";
    h = op("open_device", 0, L"\\Device\\NamedPipe", look, 0); if (h) { about("device", h); r = mk("under_the_device", h, L"KeainieUnderDevice", 2); if (r) CloseHandle(r); op("open_under_the_device", h, L"KeainieNone", look, 0); CloseHandle(h); }
    h = op("open_dos_slash", 0, L"\\??\\pipe\\", look, 0); if (h) { r = mk("under_dos", h, L"KeainieUnderDos", 2); if (r) CloseHandle(r); CloseHandle(h); }
    h = op("open_dos", 0, L"\\??\\pipe", look, 0); if (h) CloseHandle(h);
    h = op("open_lower", 0, L"\\device\\namedpipe\\", look, 0); if (h) CloseHandle(h);
    h = op("open_read", 0, L"\\Device\\NamedPipe\\", GENERIC_READ | SYNCHRONIZE, FILE_SYNCHRONOUS_IO_NONALERT); if (h) CloseHandle(h);
    op("open_x", 0, L"\\Device\\NamedPipeX", look, 0);
    if (!root) return 1;
    about("root", root);
    r = mk("under_root", root, L"KeainieRootA", 2); w = op("open_other", root, L"keainierootA", GENERIC_WRITE | look, 0);
    if (r && w) {
        printf("write\t%d", WriteFile(w, "abc", 3, &n, 0)); printf(" %lu\n", n); printf("read\t%d", ReadFile(r, b, 8, &n, 0)); printf(" %lu %.3s\n", n, b);
        about("server", r); about("client", w); op("named_from_server", r, L"", GENERIC_WRITE | look, 0); op("named_from_client", w, L"", GENERIC_WRITE | look, 0);
    }
    h = mk("free_server", root, L"KeainieRootE", 2); if (h) { w = op("free_from_server", h, L"", GENERIC_WRITE | look, 0); if (w) CloseHandle(w); CloseHandle(h); }
    op("open_again", 0, L"\\??\\pipe\\KeainieRootA", GENERIC_WRITE | look, 0);
    mk("under_root_again", root, L"KeainieRootA", 2);
    mk("under_root_slash", root, L"\\KeainieRootB", 2); 
    /* 没有名字的管道：照根建一个名字是空的，另一头照服务端的句柄、也用空名字开 */
    HANDLE a = mk("nameless", root, L"", 2);
    if (a) {
        about("nameless", a); mk("nameless_open_disposition", root, L"", 1);
        HANDLE c = op("nameless_other", a, L"", GENERIC_WRITE | look, 0), d = mk("nameless_second", root, L"", 2);
        if (c) { about("nameless_client", c); printf("nameless_write\t%d", WriteFile(c, "xyz", 3, &n, 0)); printf(" %lu\n", n); printf("nameless_read\t%d", ReadFile(a, b, 8, &n, 0)); printf(" %lu %.3s\n", n, b); }
        op("nameless_other_again", a, L"", GENERIC_WRITE | look, 0); if (c) op("nameless_from_client", c, L"", GENERIC_WRITE | look, 0);
        op("nameless_named", a, L"x", GENERIC_WRITE | look, 0); op("nameless_other_read", d, L"", GENERIC_READ | look, 0); op("nameless_other_of_second", d, L"", GENERIC_WRITE | look, 0);
        if (c) CloseHandle(c);
        CloseHandle(a); if (d) CloseHandle(d);
    }
    h = mk("under_root_inside", root, L"Keainie\\RootC", 2); if (h) { about("inside", h); CloseHandle(h); }
    op("open_root_empty", root, L"", look, 0); op("open_root_missing", root, L"KeainieNone", GENERIC_READ | look, 0); op("open_root_leading", root, L"\\KeainieRootA", GENERIC_READ | look, 0);
    h = mk("whole_device", 0, L"\\Device\\NamedPipe\\KeainieRootD", 2); if (h) { w = op("whole_device_other", 0, L"\\??\\pipe\\KeainieRootD", GENERIC_WRITE | look, 0); if (w) CloseHandle(w); CloseHandle(h); }
    h = op("null_device", 0, L"\\Device\\Null", GENERIC_READ | GENERIC_WRITE | look, 0); if (h) { about("null_device", h); CloseHandle(h); }
    h = op("null_device_slash", 0, L"\\Device\\Null\\", GENERIC_READ | look, 0); if (h) CloseHandle(h);
    h = op("null_dos", 0, L"\\??\\NUL", GENERIC_READ | look, 0); if (h) CloseHandle(h);
    return 0;
}
