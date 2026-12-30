// SPDX-License-Identifier: MIT
// 等待完成包：把「等一个事件或定时器」接到完成端口上（NtCreate/Associate/CancelWaitCompletionPacket）。
// 签名照微软公开文档（Win32 devnotes）和 Go 运行时公开的用法。WinUI 3 的 CoreMessagingXP.dll 静态链着这三个，缺了一开就没。
// x86_64-w64-mingw32-gcc -O1 -static waitpacket.c -lntdll
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
typedef NTSTATUS (NTAPI *CreateP)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS (NTAPI *AssocP)(HANDLE, HANDLE, HANDLE, void *, void *, NTSTATUS, ULONG_PTR, BOOLEAN *);
typedef NTSTATUS (NTAPI *CancelP)(HANDLE, BOOLEAN);
static CreateP mk; static AssocP as; static CancelP ca; static HANDLE port;
static void take(const char *w, DWORD ms) {
    OVERLAPPED_ENTRY e = {0}; ULONG n = 0; BOOL ok = GetQueuedCompletionStatusEx(port, &e, 1, &n, ms, FALSE);
    if (ok) printf("%s got key=%llx ov=%llx status=%llx info=%lx\n", w, (ULONG64)e.lpCompletionKey, (ULONG64)(ULONG_PTR)e.lpOverlapped, (ULONG64)e.Internal, e.dwNumberOfBytesTransferred);
    else printf("%s none err=%lu\n", w, GetLastError());
}
int main(void) {
    HMODULE m = GetModuleHandleA("ntdll.dll");
    mk = (CreateP)GetProcAddress(m, "NtCreateWaitCompletionPacket"); as = (AssocP)GetProcAddress(m, "NtAssociateWaitCompletionPacket"); ca = (CancelP)GetProcAddress(m, "NtCancelWaitCompletionPacket");
    printf("exports %d %d %d\n", !!mk, !!as, !!ca); if (!mk || !as || !ca) return 0;
    HANDLE p = 0, q = 0, ev = CreateEventA(0, 0, 0, 0), man = CreateEventA(0, 1, 1, 0), tm = CreateWaitableTimerA(0, 0, 0); BOOLEAN sig = 9; port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 1);
    printf("create %08lx\n", mk(&p, 1, NULL)); printf("create-all %08lx\n", mk(&q, 0x1f0003, NULL));
    printf("assoc %08lx", as(p, port, ev, (void *)0x11, (void *)0x22, 0x103, 0x33, &sig)); printf(" sig=%d\n", sig);
    take("before", 30); SetEvent(ev); take("after", 1000);
    printf("event left %lu\n", WaitForSingleObject(ev, 0));
    take("once", 30); SetEvent(ev); take("not-again", 30); printf("event left %lu\n", WaitForSingleObject(ev, 0));
    sig = 9; printf("assoc-signaled %08lx", as(p, port, man, (void *)1, (void *)2, 0, 3, &sig)); printf(" sig=%d\n", sig); take("signaled", 1000);
    sig = 9; SetEvent(ev); printf("assoc-auto-signaled %08lx", as(p, port, ev, (void *)4, (void *)5, 0xC0000005, 6, &sig)); printf(" sig=%d\n", sig); printf("event left %lu\n", WaitForSingleObject(ev, 0)); take("auto", 1000);
    printf("assoc-busy %08lx", as(p, port, ev, (void *)7, 0, 0, 0, &sig)); printf(" again %08lx\n", as(p, port, ev, (void *)8, 0, 0, 0, NULL));
    printf("cancel-pending %08lx\n", ca(p, TRUE)); SetEvent(ev); take("cancelled", 30); ResetEvent(ev);
    printf("cancel-idle %08lx %08lx\n", ca(p, TRUE), ca(p, FALSE));
    as(p, port, man, (void *)9, 0, 0, 0, &sig); printf("cancel-queued-keep %08lx\n", ca(p, FALSE)); take("keep", 100);
    as(p, port, man, (void *)10, 0, 0, 0, &sig); printf("cancel-queued-remove %08lx\n", ca(p, TRUE)); take("remove", 100);
    as(p, port, man, (void *)11, 0, 0, 0, &sig); printf("assoc-queued %08lx\n", as(p, port, man, (void *)12, 0, 0, 0, &sig)); take("q1", 100); take("q2", 100);
    LARGE_INTEGER due; due.QuadPart = -200000; SetWaitableTimer(tm, &due, 0, 0, 0, 0);
    printf("assoc-timer %08lx", as(q, port, tm, (void *)13, 0, 0, 0, &sig)); printf(" sig=%d\n", sig); take("timer", 1000);
    printf("assoc-port-target %08lx\n", as(q, port, port, (void *)14, 0, 0, 0, NULL)); printf("cancel %08lx\n", ca(q, TRUE));
    HANDLE f = CreateFileA("one.tmp", GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0);
    printf("assoc-file %08lx\n", as(q, port, f, 0, 0, 0, 0, NULL)); ca(q, TRUE);
    printf("assoc-bad-target %08lx\n", as(q, port, (HANDLE)0x7770, 0, 0, 0, 0, NULL)); printf("assoc-bad-port %08lx\n", as(q, ev, ev, 0, 0, 0, 0, NULL)); printf("assoc-bad-packet %08lx\n", as(ev, port, ev, 0, 0, 0, 0, NULL));
    as(p, port, ev, (void *)15, 0, 0, 0, NULL); CloseHandle(p); SetEvent(ev); take("closed", 50);
    printf("wait on packet %lu\n", WaitForSingleObject(q, 0) == WAIT_FAILED ? GetLastError() : 0);
}
