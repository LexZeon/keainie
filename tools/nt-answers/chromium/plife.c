/* SPDX-License-Identifier: MIT
 * 进程正在来、正在走的时候，别的进程看到什么：退出码、继承和复制正在结束的进程的句柄、没人放的互斥体、
 * 一边开子进程一边结束作业（文档「OpenProcess」「GetExitCodeProcess」「Handle Inheritance」「Mutex Objects」「Job Objects」）。
 * 每行一个答案：PL/<题>\t<答案>。参数是哪一组：codes、mutex、inherit、ended、owner、many（开一百多个进程的），front 是前四组，不给就都做。
 * 全做光空等就要五十多秒，题单里分三段跑。
 * 库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char self[400];

static HANDLE start(const char *what, BOOL inherit, DWORD flags, HANDLE *thread)
{
    char line[600]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
    snprintf(line, sizeof line, "\"%s\" %s", self, what);
    if (!CreateProcessA(0, line, 0, 0, inherit, flags, 0, 0, &si, &pi)) return 0;
    if (thread) *thread = pi.hThread; else CloseHandle(pi.hThread);
    return pi.hProcess;
}
static void signal_named(const char *name) { HANDLE e = OpenEventA(EVENT_MODIFY_STATE, 0, name); SetEvent(e); CloseHandle(e); }

/* 作业里的每个进程一开始把自己的号记在这里：结束以后一个个去看还在不在 */
struct Log { LONG count; DWORD ids[4000]; };
static struct Log *log_of(BOOL make)
{
    HANDLE m = make ? CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(struct Log), "kn-pl-log") : OpenFileMappingA(FILE_MAP_ALL_ACCESS, 0, "kn-pl-log");
    return m ? MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0) : 0;
}
static void sign(void) { struct Log *l = log_of(FALSE); if (l) { LONG i = InterlockedIncrement(&l->count) - 1; if (i < 4000) l->ids[i] = GetCurrentProcessId(); } }
static int alive(struct Log *l)
{
    int i, n = 0, k = l->count < 4000 ? l->count : 4000;
    for (i = 0; i < k; i++) {
        HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, l->ids[i]);
        if (!h) continue;
        if (WaitForSingleObject(h, 0) == WAIT_TIMEOUT) n++;
        CloseHandle(h);
    }
    return n;
}
static void limit(HANDLE job, DWORD flags, DWORD active)
{
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION e; memset(&e, 0, sizeof e);
    e.BasicLimitInformation.LimitFlags = flags; e.BasicLimitInformation.ActiveProcessLimit = active;
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, &e, sizeof e);
}
static void put_in(HANDLE job, const char *what)
{
    HANDLE t, p = start(what, FALSE, CREATE_SUSPENDED, &t);
    if (!p) return;
    AssignProcessToJobObject(job, p); ResumeThread(t); CloseHandle(t); CloseHandle(p);
}
static DWORD listed(HANDLE job)
{
    struct { DWORD all, listed; ULONG_PTR ids[4]; } l; memset(&l, 0, sizeof l);
    QueryInformationJobObject(job, JobObjectBasicProcessIdList, &l, sizeof l, 0);
    return l.all;
}
static DWORD active(HANDLE job)
{
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION a; memset(&a, 0, sizeof a);
    QueryInformationJobObject(job, JobObjectBasicAccountingInformation, &a, sizeof a, 0);
    return a.ActiveProcesses;
}

/* 别的进程反复开、关它，再等它结束：退出码还是真的 */
static void codes(void)
{
    static const int times[] = { 5, 130 }; int i;
    for (i = 0; i < 2; i++) {
        char s[60]; HANDLE h; snprintf(s, sizeof s, "polled %d", times[i]);
        h = start(s, TRUE, 0, 0); WaitForSingleObject(h, 60000); CloseHandle(h); Sleep(300);
    }
}
static int polled(int n)
{
    char s[60]; HANDLE h, e = CreateEventA(0, 0, 0, "kn-pl-polled");
    snprintf(s, sizeof s, "poll %d %lu", n, GetCurrentProcessId());
    h = start(s, TRUE, 0, 0); CloseHandle(h); WaitForSingleObject(e, 40000); Sleep(50); return 42;
}
static void poll(int n, DWORD who)
{
    DWORD code = 0xdead, r; int i, bad = 0; HANDLE h;
    for (i = 0; i < n; i++) { h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, who); if (h) CloseHandle(h); else bad++; }
    h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, who);
    signal_named("kn-pl-polled");
    r = WaitForSingleObject(h, 20000); GetExitCodeProcess(h, &code);
    printf("PL/exit_code_after_%d\tbad=%d wait=%lx code=%lu\n", n, bad, r, code);
}

/* 线程拥有着互斥体、没放就结束；它自己的句柄关了没有，别处拿着句柄等的都该等到「被放弃了」 */
static HANDLE theirs, kid, shared; static DWORD how; static const char *name;
static DWORD WINAPI owner_moves(void *p) { HANDLE m = CreateMutexA(0, TRUE, 0); (void)p; DuplicateHandle(GetCurrentProcess(), m, kid, &theirs, 0, 0, how); return 0; }
static DWORD WINAPI owner_named(void *close) { HANDLE m = CreateMutexA(0, TRUE, name); if (GetLastError() == ERROR_ALREADY_EXISTS) WaitForSingleObject(m, 1000); if (close) CloseHandle(m); return 0; }
static DWORD WINAPI owner_dup(void *p) { (void)p; WaitForSingleObject(shared, 1000); CloseHandle(shared); return 0; }
static void run(LPTHREAD_START_ROUTINE f, void *p) { HANDLE t = CreateThread(0, 0, f, p, 0, 0); WaitForSingleObject(t, 5000); CloseHandle(t); }
static void mutex(void)
{
    int i; HANDLE h, k;
    kid = start("nap 30000", 0, 0, 0);
    for (i = 0; i < 2; i++) {
        HANDLE back = 0; how = DUPLICATE_SAME_ACCESS | (i ? DUPLICATE_CLOSE_SOURCE : 0); run(owner_moves, 0);
        DuplicateHandle(kid, theirs, GetCurrentProcess(), &back, 0, 0, DUPLICATE_SAME_ACCESS);
        printf("PL/mutex_moved_%s\twait=%lx\n", i ? "closed" : "kept", WaitForSingleObject(back, 2000)); CloseHandle(back);
    }
    TerminateProcess(kid, 0);
    for (i = 0; i < 2; i++) {
        name = i ? "kn-pl-b" : "kn-pl-a"; h = CreateMutexA(0, FALSE, name); run(owner_named, (void *)(ULONG_PTR)i);
        printf("PL/mutex_named_%s\twait=%lx\n", i ? "closed" : "kept", WaitForSingleObject(h, 2000)); CloseHandle(h);
    }
    shared = CreateMutexA(0, FALSE, 0); DuplicateHandle(GetCurrentProcess(), shared, GetCurrentProcess(), &h, 0, 0, DUPLICATE_SAME_ACCESS);
    run(owner_dup, 0); printf("PL/mutex_dup_closed\twait=%lx\n", WaitForSingleObject(h, 2000)); CloseHandle(h);
    { HANDLE up = CreateEventA(0, 0, 0, "kn-pl-up"), gone = CreateEventA(0, 1, 0, "kn-pl-gone"), keep = CreateMutexA(0, FALSE, "kn-pl-c");
        k = start("mutexkid", TRUE, 0, 0); WaitForSingleObject(up, 20000); CloseHandle(keep); name = "kn-pl-c"; run(owner_named, (void *)1);
        SetEvent(gone); WaitForSingleObject(k, 20000); CloseHandle(k); CloseHandle(up); CloseHandle(gone); }
}
static void mutexkid(void)
{
    HANDLE gone = OpenEventA(SYNCHRONIZE, 0, "kn-pl-gone"), h = OpenMutexA(SYNCHRONIZE | MUTEX_MODIFY_STATE, 0, "kn-pl-c");
    signal_named("kn-pl-up"); WaitForSingleObject(gone, 10000);
    printf("PL/mutex_named_other_process\twait=%lx\n", WaitForSingleObject(h, 2000));
}

/* 正在结束的进程的句柄：开子进程时继承、复制给别的进程，那边都用得了，退出码也对 */
static void inherit(void)
{
    int i, made = 0, failed = 0, code7 = 0; DWORD e = 0; HANDLE k = start("nap 60000", 0, 0, 0);
    for (i = 0; i < 90; i++) {
        char s[60]; HANDLE a, b; snprintf(s, sizeof s, "nap %d", i);
        a = start(s, 0, 0, 0); SetHandleInformation(a, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT); Sleep(30);
        SetLastError(0); snprintf(s, sizeof s, "waitfor %d", (int)(ULONG_PTR)a); b = start(s, TRUE, 0, 0);
        if (b) { DWORD c = 0; made++; WaitForSingleObject(b, 5000); GetExitCodeProcess(b, &c); code7 += c == 7; CloseHandle(b); } else { failed++; e = GetLastError(); }
        WaitForSingleObject(a, 5000); CloseHandle(a);
    }
    printf("PL/inherit_ending\tmade=%d failed=%d e=%lu saw_the_code=%d\n", made, failed, e, code7);
    failed = 0; e = 0;
    for (i = 0; i < 40; i++) {
        HANDLE a = start("nap 10", 0, 0, 0); int gone; DWORD t0 = GetTickCount();
        do { HANDLE t = 0; gone = WaitForSingleObject(a, 0) == 0;
            if (DuplicateHandle(GetCurrentProcess(), a, k, &t, 0, 0, DUPLICATE_SAME_ACCESS)) DuplicateHandle(k, t, 0, 0, 0, 0, DUPLICATE_CLOSE_SOURCE);
            else { failed++; e = GetLastError(); }
        } while (!gone && GetTickCount() - t0 < 8000);
        CloseHandle(a);
    }
    printf("PL/duplicate_ending\tfailed=%d e=%lu\n", failed, e); TerminateProcess(k, 0); CloseHandle(k);
}

/* 作业里的进程正在不停开子进程，这时结束作业 */
static void ended(void)
{
    int i; DWORD at_once = 0, active_once = 0, later = 0; int left = 0;
    for (i = 0; i < 12; i++) {
        struct Log *l = log_of(TRUE); HANDLE job = CreateJobObjectA(0, 0), ev = CreateEventA(0, 0, 0, "kn-pl-go");
        l->count = 0; put_in(job, "mid"); WaitForSingleObject(ev, 20000); Sleep(60 + 41 * i);
        TerminateJobObject(job, 9); at_once += listed(job); active_once += active(job);
        Sleep(1200); later += listed(job); left += alive(l);
        if (!i) {
            HANDLE t, p = start("nap 300", 0, CREATE_SUSPENDED, &t); BOOL ok; DWORD e, c = 77;
            SetLastError(0); ok = AssignProcessToJobObject(job, p); e = GetLastError();
            printf("PL/job_ended_takes_new\t%d %lu listed=%lu", ok, e, listed(job)); ResumeThread(t); WaitForSingleObject(p, 5000); GetExitCodeProcess(p, &c); printf(" code=%lu\n", c);
            CloseHandle(t); CloseHandle(p);
        }
        TerminateJobObject(job, 9); CloseHandle(ev); CloseHandle(job); UnmapViewOfFile(l);
    }
    printf("PL/job_ended\tat_once=%lu active=%lu later=%lu left=%d\n", at_once, active_once, later, left);
    for (i = 0; i < 2; i++) { /* 里面的刚被结束、还没走完，谁都进不来；等它走了，最多一个的作业也放得进新的 */
        HANDLE job = CreateJobObjectA(0, 0), t, p, was, wt; BOOL ok; DWORD e, c = 77; limit(job, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, 1);
        was = start("nap 20000", 0, CREATE_SUSPENDED, &wt); AssignProcessToJobObject(job, was); ResumeThread(wt); CloseHandle(wt);
        p = start("nap 300", 0, CREATE_SUSPENDED, &t); TerminateJobObject(job, 9); if (i) WaitForSingleObject(was, 5000);
        SetLastError(0); ok = AssignProcessToJobObject(job, p); e = GetLastError(); ResumeThread(t); WaitForSingleObject(p, 5000); GetExitCodeProcess(p, &c);
        printf("PL/job_ended_%s\t%d %lu code=%lu\n", i ? "makes_room" : "just_now", ok, e, c);
        CloseHandle(was); CloseHandle(t); CloseHandle(p); CloseHandle(job);
    }
    {   /* 满了的作业不收，那个进程不受牵连，作业关了就结束的也一样 */
        HANDLE job = CreateJobObjectA(0, 0), t, p; BOOL ok; DWORD e; limit(job, JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 1);
        put_in(job, "nap 20000"); p = start("nap 20000", 0, CREATE_SUSPENDED, &t);
        SetLastError(0); ok = AssignProcessToJobObject(job, p); e = GetLastError(); ResumeThread(t);
        printf("PL/job_full\t%d %lu", ok, e); printf(" then=%lx", WaitForSingleObject(p, 500)); CloseHandle(job); printf(" closed=%lx\n", WaitForSingleObject(p, 500));
        TerminateProcess(p, 0); CloseHandle(t); CloseHandle(p);
    }
}

/* 建作业的进程没了，作业说了「关了就结束」：里面的正在开子进程，也一个不剩 */
static void owner(void)
{
    static const char *const ways[] = { "", " kill" }; int i, w;
    for (w = 0; w < 2; w++) {
        int left = 0;
        for (i = 0; i < 12; i++) {
            struct Log *l = log_of(TRUE); char s[60]; HANDLE p; l->count = 0;
            snprintf(s, sizeof s, "holder %d%s", 5 + i * 31, ways[w]); p = start(s, 0, 0, 0); WaitForSingleObject(p, 20000); CloseHandle(p);
            Sleep(1200); left += alive(l); UnmapViewOfFile(l);
        }
        printf("PL/job_owner_%s\tleft=%d\n", w ? "killed" : "exits", left);
    }
}
static int holder(int n, BOOL kill)
{
    HANDLE job = CreateJobObjectA(0, 0); int i; limit(job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 0);
    for (i = 0; i < 5; i++) put_in(job, "spawn");
    for (i = 0; i < 1000 && log_of(FALSE)->count < 5; i++) Sleep(10); /* 五个都起来了再数 */
    Sleep(n); if (kill) TerminateProcess(GetCurrentProcess(), 5);
    return 0;
}

/* 同时开着一百多个进程：都接得到继承的事件，后开的那个窗口照样管得了自己的窗口 */
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }
static void many(int n)
{
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE }; HANDLE go = CreateEventA(&sa, 1, 0, 0), up = CreateSemaphoreA(0, 0, 1000, "kn-pl-many"), w; int i, made = 0, first = -1, came = 0; DWORD e = 0; char s[60];
    snprintf(s, sizeof s, "waitgo %d", (int)(ULONG_PTR)go);
    for (i = 0; i < n; i++) { HANDLE h; SetLastError(0); h = start(s, TRUE, 0, 0); if (h) { made++; CloseHandle(h); } else { if (first < 0) first = i; e = GetLastError(); } }
    for (i = 0; i < made; i++) if (WaitForSingleObject(up, 20000) == 0) came++;
    printf("PL/inherit_many\tmade=%d first_bad=%d e=%lu came=%d\n", made, first, e, came);
    w = start("window", TRUE, 0, 0); WaitForSingleObject(w, 20000); CloseHandle(w); SetEvent(go);
}
static void window(void)
{
    WNDCLASSA c = { 0 }; HWND h; RECT r = { 0 }; char t[60] = ""; int is, rect, set, gone;
    c.lpfnWndProc = proc; c.lpszClassName = "kn-pl-window"; RegisterClassA(&c);
    h = CreateWindowExA(0, "kn-pl-window", "mine", WS_POPUP, 10, 10, 123, 50, 0, 0, 0, 0);
    is = IsWindow(h); rect = GetWindowRect(h, &r); set = SetWindowTextA(h, "changed"); GetWindowTextA(h, t, 60); gone = DestroyWindow(h);
    printf("PL/window_among_many\tmade=%d is=%d rect=%d width=%ld set=%d text=%s destroyed=%d\n", h != 0, is, rect, r.right - r.left, set, t, gone);
}

int main(int argc, char **argv)
{
    const char *w = argc > 1 ? argv[1] : ""; int n = argc > 2 ? atoi(argv[2]) : 0, i;
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, self, sizeof self);
    if (!strcmp(w, "leaf")) { sign(); Sleep(15000); return 0; }
    if (!strcmp(w, "nap")) { Sleep(n); return 7; }
    if (!strcmp(w, "waitfor")) { DWORD c = 0; HANDLE h = (HANDLE)(ULONG_PTR)n; if (WaitForSingleObject(h, 5000) || !GetExitCodeProcess(h, &c)) return 99; return (int)c; }
    if (!strcmp(w, "waitgo")) { HANDLE up = OpenSemaphoreA(SEMAPHORE_ALL_ACCESS, 0, "kn-pl-many"); ReleaseSemaphore(up, 1, 0); WaitForSingleObject((HANDLE)(ULONG_PTR)n, 60000); return 0; }
    if (!strcmp(w, "spawn")) { sign(); for (i = 0; i < 40; i++) { HANDLE h = start("leaf", 0, 0, 0); if (h) CloseHandle(h); } return 0; }
    if (!strcmp(w, "mid")) { sign(); for (i = 0; i < 20; i++) CloseHandle(start("leaf", 0, 0, 0)); for (i = 0; i < 6; i++) CloseHandle(start("spawn", 0, 0, 0)); signal_named("kn-pl-go"); Sleep(15000); return 0; }
    if (!strcmp(w, "holder")) return holder(n, argc > 3);
    if (!strcmp(w, "polled")) return polled(n);
    if (!strcmp(w, "poll")) { poll(n, strtoul(argv[3], 0, 10)); return 0; }
    if (!strcmp(w, "mutexkid")) { mutexkid(); return 0; }
    if (!strcmp(w, "window")) { window(); return 0; }
    if (!*w || !strcmp(w, "front") || !strcmp(w, "codes")) codes();
    if (!*w || !strcmp(w, "front") || !strcmp(w, "mutex")) mutex();
    if (!*w || !strcmp(w, "front") || !strcmp(w, "inherit")) inherit();
    if (!*w || !strcmp(w, "front") || !strcmp(w, "ended")) ended();
    if (!*w || !strcmp(w, "owner")) owner();
    if (!*w || !strcmp(w, "many")) many(140);
    return 0;
}
