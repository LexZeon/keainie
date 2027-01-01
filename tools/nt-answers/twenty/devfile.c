/* SPDX-License-Identifier: MIT
 * 把设备当文件用：NUL、管道、邮槽、控制台，同步和异步两种开法，问位置、大小、类别、各类信息，读写以后位置动不动。
 * 起因：Python 做的图形程序把输出接到 NUL，再问读写到哪了；答不出它就退出。文档「SetFilePointerEx」「GetFileSizeEx」「NtQueryInformationFile」。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static devfile.c -lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <errno.h>
#include <io.h>
#include <fcntl.h>
#include <sys/stat.h>

/* 值用指针给：参数从右往左求，直接写 v 会在调用以前就取了 */
static void value(const char *name, BOOL ok, const void *v, int size) { DWORD e = GetLastError(); LONGLONG n = 1; if (v) { n = 0; memcpy(&n, v, size); } if (ok) printf("  %s\t%lld\n", name, n); else printf("  %s\terror %lu\n", name, e); }
static void place(HANDLE h, const char *name) { LARGE_INTEGER z = {{0}}, p; SetLastError(0); p.QuadPart = -7; value(name, SetFilePointerEx(h, z, &p, FILE_CURRENT), &p, 8); }
static void facts(const char *what, HANDLE h)
{
    LARGE_INTEGER z, p; BY_HANDLE_FILE_INFORMATION info; DWORD low, high; FILETIME a, b, c; int k;
    printf("%s\n", what); if (h == INVALID_HANDLE_VALUE) { printf("  open error %lu\n", GetLastError()); return; }
    SetLastError(0); low = GetFileType(h); printf("  type\t%lu %lu\n", low, GetLastError());
    place(h, "where"); z.QuadPart = 100; SetLastError(0); p.QuadPart = -7; value("seek 100", SetFilePointerEx(h, z, &p, FILE_BEGIN), &p, 8); place(h, "then");
    z.QuadPart = 5; SetLastError(0); p.QuadPart = -7; value("seek +5", SetFilePointerEx(h, z, &p, FILE_CURRENT), &p, 8); SetLastError(0); p.QuadPart = -7; value("seek end", SetFilePointerEx(h, z, &p, FILE_END), &p, 8);
    z.QuadPart = -500; SetLastError(0); p.QuadPart = -7; value("seek -500", SetFilePointerEx(h, z, &p, FILE_BEGIN), &p, 8); place(h, "then");
    SetLastError(0); low = SetFilePointer(h, 7, NULL, FILE_BEGIN); printf("  old seek\t%ld %lu\n", (long)low, GetLastError());
    SetLastError(0); p.QuadPart = -7; value("size", GetFileSizeEx(h, &p), &p, 8); SetLastError(0); high = 9; low = GetFileSize(h, &high); printf("  old size\t%ld %ld %lu\n", (long)low, (long)high, GetLastError());
    memset(&info, 0, sizeof info); SetLastError(0); value("by handle", GetFileInformationByHandle(h, &info), &info.dwFileAttributes, 4); SetLastError(0); value("times", GetFileTime(h, &a, &b, &c), NULL, 0);
    SetLastError(0); value("set end", SetEndOfFile(h), NULL, 0); SetLastError(0); value("flush", FlushFileBuffers(h), NULL, 0); SetLastError(0); value("lock", LockFile(h, 0, 0, 1, 0), NULL, 0); SetLastError(0); value("unlock", UnlockFile(h, 0, 0, 1, 0), NULL, 0);
    for (k = 0; k < 3; k++) { static const FILE_INFO_BY_HANDLE_CLASS which[3] = {FileStandardInfo, FileBasicInfo, FileNameInfo}; char room[600]; SetLastError(0); low = GetFileInformationByHandleEx(h, which[k], room, sizeof room); printf("  info %d\t%lu %lu\n", which[k], low, GetLastError()); }
}
static void moved(const char *what, HANDLE h, HANDLE other)
{
    char buf[8] = "abcdefg"; DWORD n = 99; LARGE_INTEGER z = {{0}}; printf("%s\n", what); SetFilePointerEx(h, z, NULL, FILE_BEGIN); SetLastError(0); value("write", WriteFile(h, buf, 5, &n, NULL), &n, 4); place(h, "after write");
    if (other) { n = 99; SetLastError(0); value("read there", ReadFile(other, buf, 3, &n, NULL), &n, 4); place(other, "there after"); } else { n = 99; SetLastError(0); value("read", ReadFile(h, buf, 3, &n, NULL), &n, 4); place(h, "after read"); z.QuadPart = 40; SetFilePointerEx(h, z, NULL, FILE_BEGIN); n = 99; WriteFile(h, buf, 4, &n, NULL); place(h, "40 and write"); }
}
static void classes(const char *what, HANDLE h)
{
    static const int which[] = {4, 5, 6, 7, 8, 9, 14, 16, 17, 18, 22, 28, 34, 35, 41, 43, 48, 51, 52, 54, 59, 68}; unsigned i; printf("%s\n", what); if (h == INVALID_HANDLE_VALUE) { printf("  open error %lu\n", GetLastError()); return; }
    for (i = 0; i < sizeof which / sizeof *which; i++) { BYTE room[700] __attribute__((aligned(16))); IO_STATUS_BLOCK io; ULONG size = 600; LONG s; unsigned k;
        static const struct { int c; ULONG n; } exact[] = {{4, 40}, {5, 24}, {6, 8}, {7, 4}, {8, 4}, {14, 8}, {16, 4}, {17, 4}, {34, 56}, {35, 8}, {41, 4}, {43, 4}, {51, 1}, {54, 12}, {59, 24}, {68, 72}};
        for (k = 0; k < sizeof exact / sizeof *exact; k++) if (exact[k].c == which[i]) size = exact[k].n;
        memset(room, 0xcc, sizeof room); io.Information = 77; io.Status = 0x55; s = NtQueryInformationFile(h, &io, room, size, which[i]); printf("  %d\t%08lx %08lx %ld", which[i], s, (ULONG)io.Status, (long)io.Information);
        if (s >= 0 && size <= 8 && which[i] != 6) { printf("  "); for (k = 0; k < size; k++) printf("%02x", room[k]); } printf("\n"); }
}
static void num(const char *name, LONGLONG v) { int e = errno; printf("  %s\t%lld %d\n", name, v, e); errno = 0; }
static void stat_of(const char *name, int fd) { struct _stat64 st; int r; memset(&st, 0, sizeof st); r = _fstat64(fd, &st); printf("  %s\t%d %x %lld\n", name, r, st.st_mode, st.st_size); errno = 0; }
static void crt(void)
{
    int fd = _open("NUL", _O_RDWR | _O_BINARY), p[2]; FILE *f; char b[8]; printf("crt\n"); errno = 0; num("open", fd >= 0); num("tell", _lseeki64(fd, 0, SEEK_CUR)); num("seek end", _lseeki64(fd, 0, SEEK_END)); num("seek 9", _lseeki64(fd, 9, SEEK_SET)); num("tell", _telli64(fd));
    stat_of("stat", fd); num("length", _filelengthi64(fd)); num("tty", _isatty(fd) != 0); num("write", _write(fd, "abc", 3)); num("tell", _telli64(fd)); num("read", _read(fd, b, 3)); num("eof", _eof(fd)); num("commit", _commit(fd)); num("chsize", _chsize_s(fd, 10)); _close(fd); errno = 0;
    f = fopen("NUL", "a+t"); num("append", f != NULL); num("ftell", ftell(f)); num("put", fputs("hello", f) >= 0); num("flush", fflush(f)); num("ftell", ftell(f)); num("rewind", fseek(f, 0, SEEK_SET)); num("get", fgetc(f)); num("ftell", ftell(f)); fclose(f); errno = 0;
    _pipe(p, 512, _O_BINARY); num("pipe tell", _lseeki64(p[0], 0, SEEK_CUR)); num("pipe seek end", _lseeki64(p[1], 0, SEEK_END)); stat_of("pipe stat", p[1]); _write(p[1], "abcd", 4); stat_of("pipe stat 4", p[0]); num("pipe length", _filelengthi64(p[0])); num("pipe eof", _eof(p[0]));
}
static void volume(const char *what, HANDLE h)
{
    WCHAR label[64] = L"-", kind[64] = L"-"; DWORD serial = 7, most = 7, flags = 7; BY_HANDLE_FILE_INFORMATION f; BOOL ok; BYTE room[96] __attribute__((aligned(8))); IO_STATUS_BLOCK io; LONG s; static const ULONG sizes[] = {1, 96, 3, 24, 7, 32}; unsigned i, k;
    SetLastError(0); ok = GetVolumeInformationByHandleW(h, label, 64, &serial, &most, &flags, kind, 64); printf("%s\n  volume\t%d %lu\n", what, ok, ok ? 0 : GetLastError()); printf("  says\t[%ls] [%ls] %lx %lu %lx\n", label, kind, serial, most, flags);
    for (i = 0; i < 6; i += 2) { memset(room, 0, sizeof room); io.Information = 77; s = NtQueryVolumeInformationFile(h, &io, room, sizes[i + 1], sizes[i]); printf("  class %lu\t%08lx %ld ", sizes[i], s, (long)io.Information); for (k = 0; k < (s ? 0 : (unsigned)io.Information); k++) printf("%02x", room[k]); printf("\n"); }
    memset(&f, 0, sizeof f); ok = GetFileInformationByHandle(h, &f); printf("  by handle\t%d attr %lx size %lu %lu links %lu serial %lx index %d\n", ok, f.dwFileAttributes, f.nFileSizeHigh, f.nFileSizeLow, f.nNumberOfLinks, f.dwVolumeSerialNumber, (f.nFileIndexHigh | f.nFileIndexLow) != 0);
}
static void conflush(void)
{
    HANDLE in, out; INPUT_RECORD r[2]; DWORD n = 0; BOOL ok; AllocConsole(); in = CreateFileA("CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL); out = CreateFileA("CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    FlushConsoleInputBuffer(in); memset(r, 0, sizeof r); r[0].EventType = r[1].EventType = KEY_EVENT; r[0].Event.KeyEvent.bKeyDown = 1; r[0].Event.KeyEvent.uChar.UnicodeChar = r[1].Event.KeyEvent.uChar.UnicodeChar = 'a'; WriteConsoleInputW(in, r, 2, &n); printf("conflush\n  put\t%lu\n", n); GetNumberOfConsoleInputEvents(in, &n); printf("  waiting\t%lu\n", n);
    SetLastError(0); ok = FlushFileBuffers(in); printf("  flush in\t%d %lu\n", ok, GetLastError()); GetNumberOfConsoleInputEvents(in, &n); printf("  waiting\t%lu\n", n); SetLastError(0); ok = FlushFileBuffers(out); printf("  flush out\t%d %lu\n", ok, GetLastError());
    in = CreateFileA("CONIN$", GENERIC_READ, 3, NULL, OPEN_EXISTING, 0, NULL); SetLastError(0); ok = FlushFileBuffers(in); printf("  flush read only\t%d %lu\n", ok, GetLastError());
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "null"; HANDLE r, w, s, c; DWORD rw = GENERIC_READ | GENERIC_WRITE; setvbuf(stdout, NULL, _IONBF, 0);
#define OPEN(name, access, flags) CreateFileA(name, access, 3, NULL, OPEN_EXISTING, flags, NULL)
    if (!strcmp(p, "null")) { facts("sync", OPEN("NUL", rw, 0)); facts("read only", OPEN("NUL", GENERIC_READ, 0)); facts("write only", OPEN("NUL", GENERIC_WRITE, 0)); facts("no access", OPEN("NUL", 0, 0)); facts("overlapped", OPEN("NUL", rw, FILE_FLAG_OVERLAPPED)); facts("\\\\.\\NUL", OPEN("\\\\.\\NUL", rw, 0)); moved("move", OPEN("NUL", rw, 0), NULL); }
    else if (!strcmp(p, "pipe")) { CreatePipe(&r, &w, NULL, 0); facts("read end", r); facts("write end", w); moved("move", w, r); }
    else if (!strcmp(p, "named")) { s = CreateNamedPipeA("\\\\.\\pipe\\keainie-devfile", PIPE_ACCESS_DUPLEX, 0, 2, 100, 100, 0, NULL); c = OPEN("\\\\.\\pipe\\keainie-devfile", rw, 0); facts("server", s); facts("client", c); moved("move", c, s); CreateNamedPipeA("\\\\.\\pipe\\keainie-devfile", PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 2, 100, 100, 0, NULL); facts("overlapped", OPEN("\\\\.\\pipe\\keainie-devfile", rw, FILE_FLAG_OVERLAPPED)); }
    else if (!strcmp(p, "slot")) { s = CreateMailslotA("\\\\.\\mailslot\\keainie-devfile", 0, 0, NULL); c = OPEN("\\\\.\\mailslot\\keainie-devfile", GENERIC_WRITE, 0); facts("server", s); facts("client", c); classes("slot", CreateMailslotA("\\\\.\\mailslot\\keainie-devfile2", 0, 0, NULL)); }
    else if (!strcmp(p, "con")) { AllocConsole(); facts("in", OPEN("CONIN$", rw, 0)); facts("out", OPEN("CONOUT$", rw, 0)); }
    else if (!strcmp(p, "classes")) { CreatePipe(&r, &w, NULL, 0); classes("null", OPEN("NUL", rw, 0)); classes("null overlapped", OPEN("NUL", rw, FILE_FLAG_OVERLAPPED)); classes("pipe", r); s = CreateNamedPipeA("\\\\.\\pipe\\keainie-devfile2", PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 2, 100, 100, 0, NULL); classes("pipe overlapped", s); }
    else if (!strcmp(p, "crt")) crt();
    else if (!strcmp(p, "volume")) { CreatePipe(&r, &w, NULL, 0); volume("pipe", r); s = CreateNamedPipeA("\\\\.\\pipe\\keainie-devfile3", PIPE_ACCESS_DUPLEX, 0, 2, 100, 100, 0, NULL); volume("named", s); volume("null", OPEN("NUL", rw, 0)); volume("console", OPEN("CONIN$", rw, 0)); }
    else if (!strcmp(p, "conflush")) conflush();
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
