/* SPDX-License-Identifier: MIT
 * 同步的管道上读 0 字节：等到有数据才回来，还是马上回来（文档「ReadFile」没有说）。libuv（Node、Electron）在一条线程里
 * 这样盯着子进程的输出，马上回来的话它就一直空转。匿名管道、按名字的字节管道、按消息的都问，再问别的端写 0 字节、关掉时怎样，
 * 等着的时候别的线程能不能看有多少（PeekNamedPipe）、能不能写。
 * 每行一个答案：ZR/<题>\t<答案>。
 * 库： */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ANS(name, ...) do { printf("ZR/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static HANDLE in; static DWORD want; static BOOL ok; static DWORD got, error_;
static DWORD WINAPI reader(void *p) { char b[64]; (void)p; got = 77; SetLastError(0); ok = ReadFile(in, b, want, &got, NULL); error_ = GetLastError(); return 0; }
static HANDLE begin(HANDLE h, DWORD n) { in = h; want = n; HANDLE t = CreateThread(0, 0, reader, 0, 0, 0); WaitForSingleObject(t, 300); return t; }
/* 回来了没有；回来了说答了什么 */
static const char *ended(HANDLE t, DWORD ms)
{
    static char b[8][64]; static int n; char *o = b[n = (n + 1) & 7];
    if (WaitForSingleObject(t, ms)) return "waiting";
    sprintf(o, "ok=%d got=%lu e=%lu", ok, got, ok ? 0 : error_); return o;
}
static const char *left(HANDLE h) { static char b[64]; DWORD total = 77, message = 77; BOOL r = PeekNamedPipe(h, 0, 0, 0, &total, &message); if (r) sprintf(b, "%lu,%lu", total, message); else sprintf(b, "e%lu", GetLastError()); return b; }
/* 同一个句柄上有同步的读挂着时看有多少：真 Windows 也得等，所以在另一条线程里看 */
static char seen[64]; static DWORD WINAPI look(void *h) { strcpy(seen, left(h)); return 0; }
static void ask(const char *kind, HANDLE r, HANDLE w)
{
    char name[64]; DWORD d; HANDLE t;
#define A(what, ...) do { sprintf(name, "%s_%s", kind, what); ANS(name, __VA_ARGS__); } while (0)
    t = begin(r, 0); A("empty", "%s", ended(t, 0));
    { HANDLE l = CreateThread(0, 0, look, r, 0, 0); BOOL late = WaitForSingleObject(l, 300); A("peek_while", "%s", late ? "waiting" : seen);
      WriteFile(w, "abc", 3, &d, 0); A("after_write", "%s", ended(t, 2000)); A("peek_later", "%s", WaitForSingleObject(l, 2000) ? "waiting" : late ? seen : "-"); CloseHandle(l); }
    A("left", "%s", left(r));
    if (WaitForSingleObject(t, 0)) { CloseHandle(t); return; }
    CloseHandle(t);
    t = begin(r, 0); A("with_data", "%s", ended(t, 2000)); A("left_again", "%s", left(r)); CloseHandle(t);
    t = begin(r, 16); A("rest", "%s", ended(t, 2000)); CloseHandle(t);
    t = begin(r, 0); { BOOL o = WriteFile(w, "", 0, &d, 0); A("zero_write", "%d %lu", o, d); } A("after_zero_write", "%s", ended(t, 500));
    if (WaitForSingleObject(t, 0)) { WriteFile(w, "x", 1, &d, 0); A("then_write", "%s", ended(t, 2000)); }
    CloseHandle(t);
    { DWORD a = 0; PeekNamedPipe(r, 0, 0, 0, &a, 0); if (a) { t = begin(r, 16); A("drain", "%s", ended(t, 2000)); CloseHandle(t); } }
    /* 平常的读等着的时候来一个写 0 字节的 */
    t = begin(r, 16); WriteFile(w, "", 0, &d, 0); A("plain_read_zero_write", "%s", ended(t, 500));
    if (WaitForSingleObject(t, 0)) { WriteFile(w, "yz", 2, &d, 0); A("plain_read_then", "%s", ended(t, 2000)); }
    CloseHandle(t);
    t = begin(r, 0); CloseHandle(w); A("after_close", "%s", ended(t, 2000)); CloseHandle(t);
    t = begin(r, 0); A("closed", "%s", ended(t, 2000)); CloseHandle(t);
    CloseHandle(r);
}
int main(void)
{
    HANDLE r, w; int i;
    CreatePipe(&r, &w, 0, 0); ask("anon", r, w);
    for (i = 0; i < 2; i++) {
        DWORD mode = i ? PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE : PIPE_TYPE_BYTE;
        char name[64]; sprintf(name, "\\\\.\\pipe\\zeroread-%lu-%d", GetCurrentProcessId(), i);
        r = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, mode | PIPE_WAIT, 1, 4096, 4096, 0, NULL);
        w = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        if (r == INVALID_HANDLE_VALUE || w == INVALID_HANDLE_VALUE) { ANS("open", "%lu", GetLastError()); continue; }
        ask(i ? "message" : "byte", r, w);
    }
    return 0;
}
