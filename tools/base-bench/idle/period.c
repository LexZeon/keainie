/* SPDX-License-Identifier: MIT
 * 微软 timeBeginPeriod、timeEndPeriod，真 Windows 的 q_timer_resolution.h。
 * 先要两次 1 毫秒，撤一次还得有效。只打原数，另拿去问真 Windows。 */
#include <windows.h>
#include <mmsystem.h>
#include <stdio.h>
#include <string.h>

typedef LONG (WINAPI *query_t)(ULONG *, ULONG *, ULONG *);
static ULONG sample(query_t query, const char *name)
{
    ULONG low=0, high=0, now=0;
    LARGE_INTEGER a, b, freq;
    if (query(&low,&high,&now)) return 0;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&a);
    for (int i=0; i<100; ++i) Sleep(1);
    QueryPerformanceCounter(&b);
    printf("%s resolution=%lu sleep_ms=%.3f\n",name,now,(b.QuadPart-a.QuadPart)*10.0/freq.QuadPart);
    return now;
}

/* 微软 Sleep、MsgWaitForMultipleObjects、SetTimer、CreateWaitableTimerExW。
 * 只问时间分布，不把向上对齐当成真机的答案。用线程计时器，不建可见窗口。 */
static int timings(const char *state)
{
    static const int ms[] = {1,10,15,10,15,1};
    static const char *names[] = {"sleep1","sleep10","sleep15","msg10","timer15","high1"};
    LARGE_INTEGER freq, a, b, due;
    MSG msg;
    if (!QueryPerformanceFrequency(&freq)) return 5;
    PeekMessageW(&msg,NULL,0,0,PM_NOREMOVE);
    for (int k=0; k<6; k++) {
        HANDLE timer=NULL;
        if (k==5) {
            /* CREATE_WAITABLE_TIMER_HIGH_RESOLUTION */
            timer=CreateWaitableTimerExW(NULL,NULL,2,TIMER_MODIFY_STATE|SYNCHRONIZE);
            if (!timer) { printf("%s high1 error=%lu\n",state,GetLastError()); continue; }
        }
        double lo=1.e9, hi=0, sum=0;
        for (int i=0; i<40; i++) {
            QueryPerformanceCounter(&a);
            if (k<3) Sleep(ms[k]);
            else if (k==3) {
                if (MsgWaitForMultipleObjects(0,NULL,FALSE,ms[k],QS_KEY)!=WAIT_TIMEOUT) return 6;
            } else if (k==4) {
                UINT_PTR id=SetTimer(NULL,0,ms[k],NULL);
                if (!id || GetMessageW(&msg,NULL,WM_TIMER,WM_TIMER)<=0 ||
                    msg.wParam!=id || !KillTimer(NULL,id)) return 7;
            } else {
                due.QuadPart=-10000;
                if (!SetWaitableTimer(timer,&due,0,NULL,NULL,FALSE) ||
                    WaitForSingleObject(timer,2000)!=WAIT_OBJECT_0) return 8;
            }
            QueryPerformanceCounter(&b);
            double elapsed=(b.QuadPart-a.QuadPart)*1000.0/freq.QuadPart;
            if (elapsed<lo) lo=elapsed;
            if (elapsed>hi) hi=elapsed;
            sum+=elapsed;
        }
        if (timer) CloseHandle(timer);
        printf("%s %s min=%.3f mean=%.3f max=%.3f\n",state,names[k],lo,sum/40,hi);
    }
    return 0;
}

int main(int argc, char **argv)
{
    if (argc==2 && !strcmp(argv[1],"--ask")) {
        int result=timings("default");
        if (result) return result;
        if (timeBeginPeriod(1)) return 2;
        result=timings("fine");
        if (timeEndPeriod(1)) return 3;
        return result;
    }
    query_t query=(query_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"),"NtQueryTimerResolution");
    if (!query) return 1;
    ULONG before=sample(query,"before");
    if (timeBeginPeriod(1) || timeBeginPeriod(1)) return 2;
    ULONG fine=sample(query,"twice");
    if (timeEndPeriod(1)) return 3;
    ULONG once=sample(query,"once");
    if (timeEndPeriod(1)) return 4;
    ULONG after=sample(query,"after");
    return !before || !fine || fine>10000 || once!=fine || before!=after;
}
