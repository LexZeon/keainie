/* SPDX-License-Identifier: MIT
 * 磁盘文件上带完成回调的读写。Learn：ReadFileEx、WriteFileEx、NtReadFile、NtWriteFile、
 * 「Alertable I/O」「Synchronous and Asynchronous I/O」。只记结果和先后，不记耗时。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef VOID (NTAPI *Apc)(PVOID, PIO_STATUS_BLOCK, ULONG);
typedef NTSTATUS (NTAPI *Rw)(HANDLE, HANDLE, Apc, PVOID, PIO_STATUS_BLOCK, PVOID, ULONG, PLARGE_INTEGER, PULONG);
static Rw nt_write;
static char path[MAX_PATH], big[300000], back[300000];
static volatile int calls;
static DWORD owner;

static VOID CALLBACK done(DWORD error, DWORD bytes, LPOVERLAPPED o)
{
    ++calls;
    printf("  回调 %d 错误 %lu 字节 %lu hEvent %d Internal %08lx High %lu 同线程 %d\n", calls, error, bytes,
        (int)(INT_PTR)o->hEvent, (unsigned long)o->Internal, (unsigned long)o->InternalHigh, GetCurrentThreadId() == owner);
}
static void *volatile context_seen;
static volatile ULONG reserved_seen;
static VOID NTAPI raw(PVOID context, PIO_STATUS_BLOCK io, ULONG reserved)
{
    (void)io;
    context_seen = context;
    reserved_seen = reserved;
    ++calls;
}
static void alert(const char *when)
{
    int before = calls;
    DWORD r = SleepEx(0, TRUE);
    printf("  %s SleepEx %lu 来了 %d\n", when, r, calls - before);
}
static HANDLE file(DWORD how, DWORD flags)
{
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, how, flags, NULL);
    if (f == INVALID_HANDLE_VALUE) printf("CreateFile %lu\n", GetLastError());
    return f;
}
#define EX(what, f, buf, n, at, tag) do { \
    memset(&o[tag], 0, sizeof o[tag]); o[tag].Offset = (at); o[tag].hEvent = (HANDLE)(INT_PTR)(tag); \
    SetLastError(12345); BOOL ok = what(f, buf, n, &o[tag], done); DWORD e = GetLastError(); \
    printf("  " #what " %d 答 %d 错误 %lu 已来 %d\n", tag, ok, ok && e == 12345 ? 0 : e, calls); } while (0)

static void group(const char *name, DWORD flags)
{
    OVERLAPPED o[16];
    HANDLE f = file(CREATE_ALWAYS, flags);
    printf("%s\n", name);
    calls = 0;
    EX(WriteFileEx, f, big, 100, 0, 1);
    Sleep(50);
    alert("零");
    EX(WriteFileEx, f, big + 100, 70000, 100, 2);
    Sleep(50);
    alert("半");
    EX(WriteFileEx, f, big, 0, 0, 3);
    Sleep(50);
    printf("  普通 Sleep 以后来了 %d\n", calls);
    alert("一");
    alert("二");
    printf("  大小 %lu 内部位置 %lu\n", GetFileSize(f, NULL), SetFilePointer(f, 0, NULL, FILE_CURRENT));
    calls = 0;
    memset(back, 0, sizeof back);
    EX(ReadFileEx, f, back, 70100, 0, 1);
    EX(ReadFileEx, f, back + 80000, 200, 70000, 2);
    EX(ReadFileEx, f, back + 90000, 10, 70100, 3);
    EX(ReadFileEx, f, back + 90000, 10, 900000, 4);
    EX(ReadFileEx, f, back + 90000, 0, 0, 5);
    alert("读");
    alert("读完再等");
    printf("  内容对 %d 尾巴对 %d\n", !memcmp(back, big, 70100), !memcmp(back + 80000, big + 70000, 100));
    CloseHandle(f);
}
static void native(void)
{
    int k;
    puts("原生");
    for (k = 0; k < 6; ++k) {
        IO_STATUS_BLOCK io = {0};
        LARGE_INTEGER at = {{0, 0}};
        void *context = k & 1 ? (void *)&io : (void *)(ULONG_PTR)(k * 4 + 7);
        HANDLE e = k & 2 ? CreateEventA(NULL, TRUE, FALSE, NULL) : NULL;
        HANDLE f = file(OPEN_EXISTING, k < 4 ? FILE_FLAG_OVERLAPPED : 0);
        NTSTATUS s;
        DWORD r;
        calls = 0;
        s = nt_write(f, e, raw, context, &io, big, 50, &at, NULL);
        Sleep(100);
        r = SleepEx(0, TRUE);
        printf("  %d 成 %d 等 %lu 来了 %d 参数对 %d 保留 %lu\n", k, s == 0 || s == STATUS_PENDING, r, calls,
            context_seen == context, reserved_seen);
        if (e) CloseHandle(e);
        CloseHandle(f);
    }
}
static VOID CALLBACK chain(DWORD error, DWORD bytes, LPOVERLAPPED o)
{
    HANDLE f = o->hEvent;
    printf("  接力 %d 错误 %lu 字节 %lu\n", ++calls, error, bytes);
    if (calls < 5) { o->Offset += bytes; printf("  再写 %d\n", WriteFileEx(f, big, 10, o, chain)); }
}
static void others(void)
{
    OVERLAPPED o[16], c = {0};
    HANDLE f, port;
    DWORD n = 0; ULONG_PTR key = 0; LPOVERLAPPED got = NULL;
    BOOL ok;
    puts("只读句柄写");
    f = CreateFileA(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, NULL);
    calls = 0;
    EX(WriteFileEx, f, big, 10, 0, 1);
    alert("只读");
    CloseHandle(f);
    puts("回调里再写");
    f = file(CREATE_ALWAYS, FILE_FLAG_OVERLAPPED);
    calls = 0; c.hEvent = f;
    printf("  头一次 %d\n", WriteFileEx(f, big, 10, &c, chain));
    alert("接力一");
    alert("接力二");
    printf("  大小 %lu\n", GetFileSize(f, NULL));
    puts("挂着完成端口");
    port = CreateIoCompletionPort(f, NULL, 42, 0);
    calls = 0;
    EX(WriteFileEx, f, big, 10, 0, 1);
    alert("端口");
    ok = GetQueuedCompletionStatus(port, &n, &key, &got, 100);
    printf("  端口 %d 字节 %lu 键 %lu 是这一笔 %d 错误 %lu\n", ok, n, (unsigned long)key, got == &o[1], ok ? 0 : GetLastError());
    CloseHandle(port);
    CloseHandle(f);
    puts("关了句柄再等");
    f = file(OPEN_EXISTING, FILE_FLAG_OVERLAPPED);
    calls = 0;
    EX(WriteFileEx, f, big, 10, 0, 1);
    Sleep(50);
    CloseHandle(f);
    alert("关后");
    puts("用别的办法等");
    f = file(OPEN_EXISTING, FILE_FLAG_OVERLAPPED);
    calls = 0;
    EX(WriteFileEx, f, big, 10, 0, 1);
    Sleep(50);
    port = CreateEventA(NULL, TRUE, FALSE, NULL);
    printf("  WaitForSingleObjectEx %lu", WaitForSingleObjectEx(port, 0, TRUE)); printf(" 来了 %d\n", calls);
    EX(WriteFileEx, f, big, 10, 0, 2);
    Sleep(50);
    printf("  MsgWait %lu", MsgWaitForMultipleObjectsEx(0, NULL, 0, 0, MWMO_ALERTABLE)); printf(" 来了 %d\n", calls);
    CloseHandle(port);
    CloseHandle(f);
}
int main(void)
{
    char dir[MAX_PATH];
    unsigned i;
    HMODULE nt = GetModuleHandleA("ntdll");
    setbuf(stdout, NULL);
    owner = GetCurrentThreadId();
    nt_write = (Rw)(void *)GetProcAddress(nt, "NtWriteFile");
    for (i = 0; i < sizeof big; ++i) big[i] = (char)(i * 31 + (i >> 8));
    GetTempPathA(sizeof dir, dir);
    GetTempFileNameA(dir, "apc", 0, path);
    group("异步句柄", FILE_FLAG_OVERLAPPED);
    group("同步句柄", 0);
    native();
    others();
    DeleteFileA(path);
    puts("END");
    return 0;
}
