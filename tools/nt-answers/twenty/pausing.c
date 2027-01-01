// SPDX-License-Identifier: LGPL-2.1-or-later

// 整个程序暂停、继续：NtSuspendProcess、NtResumeProcess。和逐条线程的次数怎么算在一起、权限、没开跑的、没了的、自己
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef LONG (WINAPI *one_fn)(HANDLE);
static one_fn pause_all, go_on; static volatile LONG *beat;
static DWORD WINAPI ticking(void *p) { volatile LONG *at = p; for (;;) { InterlockedIncrement(at); Sleep(2); } }
static DWORD WINAPI busy(void *p) { volatile LONG *at = p; for (;;) InterlockedIncrement(at); }
// 走没走：等一小会儿看动没动
static int moving(int which) { LONG a = beat[which]; for (int i = 0; i < 40; i++) { Sleep(10); if (beat[which] != a) return 1; } return 0; }
static void still(void) { Sleep(60); }
static HANDLE map(const char *name) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, name); beat = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4096); return m; }
static char shared[64], self[MAX_PATH]; static HANDLE leash; // 我走它就走
static LONG CALLBACK told(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode != 0xC0000005) return 0; printf("fault\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 1); return 0; }
static int child(void)
{
    DWORD id; HANDLE t; DWORD born = GetTickCount();
    t = CreateThread(0, 0, ticking, (void *)(beat + 0), 0, &id); beat[10] = id; CloseHandle(t);
    t = CreateThread(0, 0, busy, (void *)(beat + 1), 0, &id); beat[11] = id; CloseHandle(t);
    beat[12] = GetCurrentThreadId(); InterlockedExchange(&beat[9], 1);
    for (;;) { InterlockedIncrement(&beat[2]); if (beat[20]) ExitProcess(7); if (GetTickCount() - born > 40000) ExitProcess(8); Sleep(2); }
}
static PROCESS_INFORMATION start(DWORD flags)
{
    STARTUPINFOA si = {sizeof(si)}; PROCESS_INFORMATION pi = {0}; char line[MAX_PATH + 100]; memset((void *)beat, 0, 400);
    snprintf(line, sizeof(line), "\"%s\" child %s", self, shared); CreateProcessA(0, line, 0, 0, FALSE, flags | CREATE_NO_WINDOW, 0, 0, &si, &pi); AssignProcessToJobObject(leash, pi.hProcess);
    if (!(flags & CREATE_SUSPENDED)) for (int i = 0; i < 1000 && !beat[9]; i++) Sleep(10);
    return pi;
}
static void done(PROCESS_INFORMATION *pi) { TerminateProcess(pi->hProcess, 0); WaitForSingleObject(pi->hProcess, 5000); CloseHandle(pi->hProcess); CloseHandle(pi->hThread); }
static void line(const char *what, LONG status) { still(); printf("%-26s %08lx ticking %d busy %d main %d\n", what, status, moving(0), moving(1), moving(2)); }
static void counts(void)
{
    PROCESS_INFORMATION pi = start(0); HANDLE a = OpenThread(THREAD_SUSPEND_RESUME, 0, beat[10]), b = OpenThread(THREAD_SUSPEND_RESUME, 0, beat[11]);
    line("running", 0); line("pause", pause_all(pi.hProcess)); line("go on", go_on(pi.hProcess));
    line("go on when going", go_on(pi.hProcess));
    line("pause 1", pause_all(pi.hProcess)); line("pause 2", pause_all(pi.hProcess)); line("go on 1", go_on(pi.hProcess)); line("go on 2", go_on(pi.hProcess));
    // 单条线程的次数和整个程序的是一笔账还是两笔
    line("pause", pause_all(pi.hProcess)); printf("one thread resumes, was %lu\n", ResumeThread(a)); line("after", 0); printf("again, was %lu\n", ResumeThread(a)); line("go on", go_on(pi.hProcess));
    printf("one thread pauses, was %lu\n", SuspendThread(b)); line("then pause", pause_all(pi.hProcess)); printf("count was %lu\n", SuspendThread(b)); printf("back, was %lu\n", ResumeThread(b)); line("go on", go_on(pi.hProcess)); line("go on again", go_on(pi.hProcess));
    printf("left, was %lu\n", ResumeThread(b));
    CloseHandle(a); CloseHandle(b); done(&pi);
}
static void rights(void)
{
    static const DWORD asked[] = {PROCESS_SUSPEND_RESUME, PROCESS_QUERY_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_OPERATION, PROCESS_ALL_ACCESS};
    PROCESS_INFORMATION pi = start(0);
    for (int i = 0; i < 5; i++) { HANDLE p = OpenProcess(asked[i], 0, pi.dwProcessId); LONG x = pause_all(p), y = go_on(p); printf("%08lx pause %08lx go on %08lx\n", asked[i], x, y); CloseHandle(p); }
    HANDLE e = CreateEventA(0, 0, 0, 0); printf("none %08lx %08lx\n", pause_all(0), go_on(0)); printf("junk %08lx %08lx\n", pause_all((HANDLE)0x1234560), go_on((HANDLE)0x1234560)); printf("event %08lx %08lx\n", pause_all(e), go_on(e)); printf("thread %08lx %08lx\n", pause_all(pi.hThread), go_on(pi.hThread)); printf("myself goes on %08lx\n", go_on(GetCurrentProcess()));
    TerminateProcess(pi.hProcess, 3); WaitForSingleObject(pi.hProcess, 5000); printf("gone %08lx %08lx\n", pause_all(pi.hProcess), go_on(pi.hProcess)); CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
}
static void early(void)
{
    PROCESS_INFORMATION pi = start(CREATE_SUSPENDED); Sleep(200); printf("held at birth, started %ld\n", beat[9]); LONG s = go_on(pi.hProcess); for (int i = 0; i < 500 && !beat[9]; i++) Sleep(10); printf("go on %08lx started %ld\n", s, beat[9]); done(&pi);
    pi = start(CREATE_SUSPENDED); s = pause_all(pi.hProcess); printf("held then pause %08lx count was %lu\n", s, ResumeThread(pi.hThread)); Sleep(200); printf("started %ld\n", beat[9]); printf("count was %lu\n", ResumeThread(pi.hThread)); for (int i = 0; i < 500 && !beat[9]; i++) Sleep(10); printf("started %ld\n", beat[9]); done(&pi);
}
static void late(void)
{
    // 暂停着的时候：往里建线程、结束它、等它
    PROCESS_INFORMATION pi = start(0); LONG s = pause_all(pi.hProcess); still(); DWORD id = 0, code = 0; HANDLE t = CreateRemoteThread(pi.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)Sleep, 0, 0, &id);
    printf("pause %08lx new thread %d\n", s, t != 0); DWORD w = WaitForSingleObject(t, 400); printf("it ran %d\n", w == WAIT_OBJECT_0); printf("its count was %ld\n", (LONG)ResumeThread(t)); printf("go on %08lx\n", go_on(pi.hProcess)); printf("then ran %d\n", WaitForSingleObject(t, 3000) == WAIT_OBJECT_0); CloseHandle(t);
    pause_all(pi.hProcess); beat[20] = 1; printf("asked to leave, left %d\n", WaitForSingleObject(pi.hProcess, 300) == WAIT_OBJECT_0); s = go_on(pi.hProcess); w = WaitForSingleObject(pi.hProcess, 5000); printf("go on %08lx left %d\n", s, w == WAIT_OBJECT_0); GetExitCodeProcess(pi.hProcess, &code); printf("code %lu\n", code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    pi = start(0); pause_all(pi.hProcess); printf("end while paused %d", TerminateProcess(pi.hProcess, 9)); printf(" left %d", WaitForSingleObject(pi.hProcess, 5000) == WAIT_OBJECT_0); GetExitCodeProcess(pi.hProcess, &code); printf(" code %lu\n", code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
static void both(void)
{
    // 生下来就挂起着的，里头又建了一条线程：两条各算各的
    PROCESS_INFORMATION pi = start(CREATE_SUSPENDED); DWORD id = 0; HANDLE t = CreateRemoteThread(pi.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)Sleep, (void *)20000, 0, &id); Sleep(300); printf("new thread %d started %ld\n", t != 0, beat[9]);
    LONG s = pause_all(pi.hProcess); DWORD a = ResumeThread(t), b = ResumeThread(pi.hThread); printf("pause %08lx counts %lu %lu\n", s, a, b); s = pause_all(pi.hProcess); a = SuspendThread(t); b = SuspendThread(pi.hThread); printf("pause %08lx counts %lu %lu\n", s, a, b);
    s = go_on(pi.hProcess); a = ResumeThread(t); b = ResumeThread(pi.hThread); printf("go on %08lx counts %lu %lu\n", s, a, b); Sleep(200); printf("started %ld\n", beat[9]); s = go_on(pi.hProcess); for (int i = 0; i < 500 && !beat[9]; i++) Sleep(10); printf("go on %08lx started %ld\n", s, beat[9]); CloseHandle(t); done(&pi);
    // 里头的线程也是挂起着建的
    pi = start(CREATE_SUSPENDED); t = CreateRemoteThread(pi.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)Sleep, 0, CREATE_SUSPENDED, &id); s = go_on(pi.hProcess); a = WaitForSingleObject(t, 5000); for (int i = 0; i < 500 && !beat[9]; i++) Sleep(10); printf("go on %08lx ran %d started %ld\n", s, a == WAIT_OBJECT_0, beat[9]); CloseHandle(t); done(&pi);
}
int main(int argc, char **argv)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll"); pause_all = (one_fn)(void *)GetProcAddress(nt, "NtSuspendProcess"); go_on = (one_fn)(void *)GetProcAddress(nt, "NtResumeProcess"); setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 2 && !strcmp(argv[1], "child")) { strcpy(shared, argv[2]); map(shared); return child(); }
    GetModuleFileNameA(0, self, MAX_PATH); snprintf(shared, sizeof(shared), "pausing-%lu", GetCurrentProcessId()); map(shared);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION l = {{{{0}}}}; l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE; leash = CreateJobObjectA(0, 0); SetInformationJobObject(leash, JobObjectExtendedLimitInformation, &l, sizeof(l)); AddVectoredExceptionHandler(1, told);
    const char *what = argc > 1 ? argv[1] : "counts";
    if (!strcmp(what, "counts")) counts(); else if (!strcmp(what, "rights")) rights(); else if (!strcmp(what, "early")) early(); else if (!strcmp(what, "late")) late(); else if (!strcmp(what, "both")) both();
    printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
