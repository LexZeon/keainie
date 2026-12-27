/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 照 Wine 的 wine/list.h 和补丁 0271、0290。只把锁换成 pthread，把消息、时钟和委托换成计数，
 * 让本机的 ASan、UBSan 直接检查那份入队、出队、启停和找最早到期项的代码。 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <pthread.h>
#include <stdatomic.h>
#include "wine/list.h"
typedef int BOOL, LONG, HRESULT, IDispatcherQueue, IDispatcherQueue2, IDispatcherQueueTimer, IAsyncAction, DWORD, HWND, HANDLE, DispatcherQueuePriority;
typedef unsigned char boolean;
typedef uint64_t ULONGLONG;
typedef int64_t INT64;
typedef struct {INT64 Duration;} TimeSpan;
typedef struct {atomic_int refs; int seen;} IDispatcherQueueHandler;
typedef pthread_mutex_t SRWLOCK;
struct queue;
struct timer;
#define WINAPI
#define TRUE 1
#define FALSE 0
#define E_FAIL -4
#define E_POINTER -1
#define E_OUTOFMEMORY -2
#define E_INVALIDARG -3
#define S_OK 0
#define DispatcherQueuePriority_High 10
#define DispatcherQueuePriority_Normal 0
#define DispatcherQueuePriority_Low -10
#define CHECK_HIGH 0
#define WAKE 1
#define ENTER_IDLE 2
#define RUN_IDLE 3
#define WM_TIMER 4
#define ARRAY_SIZE(a) (sizeof(a)/sizeof(*(a)))
#define PostMessageW(...) 1
#define SetTimer(...) 1
#define KillTimer(...) ((void)0)
#define HRESULT_FROM_WIN32(...) -4
#define dq_from(i) ((struct queue *)(i))
#define timer_from(i) ((struct timer *)(i))
#define lock(q) pthread_mutex_lock(&(q)->lock)
#define unlock(q) pthread_mutex_unlock(&(q)->lock)
#define IDispatcherQueueHandler_AddRef(h) atomic_fetch_add(&(h)->refs,1)
#define IDispatcherQueueHandler_Release(h) atomic_fetch_sub(&(h)->refs,1)
#define IDispatcherQueueHandler_Invoke(h) ((h)->seen++)
#define timer_add(i) (timer_from(i)->ref++)
#define timer_release(i) (timer_from(i)->ref--)
#define args_release(i) ((void)0)
#define notify(...) ((void)0)
#define finish(...) ((void)0)
static ULONGLONG now;
#define GetTickCount64() now
#include "schedule.inc"
static struct queue q;
static IDispatcherQueueHandler jobs[65536];
static atomic_int done,failed;
static void *producer(void *p) {
    unsigned k=(uintptr_t)p;
    for (;k<65536;k+=4) {
        boolean ok=0;
        if (enqueue_priority(&q.IDispatcherQueue_iface,((int)(k%3)-1)*10,jobs+k,&ok) || !ok) { atomic_store(&failed,1); break; }
    }
    atomic_fetch_add(&done,1);
    return NULL;
}
int main(void) {
    pthread_t threads[4];
    struct timer timers[8]={0};
    unsigned seed=1;
    int n;
    if(pthread_mutex_init(&q.lock,NULL)) return 1;
    list_init(&q.timers);
    for(n=0;n<4;n++) list_init(&q.tasks[n]);
    for(n=0;n<4;n++) if(pthread_create(&threads[n],NULL,producer,(void*)(uintptr_t)n)) return 1;
    while(atomic_load(&done)<4) dispatch(&q,RUN_IDLE);
    for(n=0;n<4;n++) pthread_join(threads[n],NULL);
    if(atomic_load(&failed)) return 5;
    while(pending(&q)) dispatch(&q,RUN_IDLE);
    for(n=0;n<65536;n++) if(jobs[n].seen!=1 || jobs[n].refs) return 2;
    for(n=0;n<8;n++) timers[n].queue=&q;
    for(n=0;n<100000;n++) {
        seed=1664525*seed+1013904223;
        IDispatcherQueueTimer *i=&timers[(seed>>10)%8].iface;
        TimeSpan span={(int32_t)seed};
        switch(seed%6) {
        case 0: start_timer(i); break;
        case 1: stop_timer(i); break;
        case 2: set_repeating(i,(seed>>16)&1); break;
        case 3: set_interval(i,span); break;
        default: now+=1000; dispatch(&q,seed%2 ? WM_TIMER : WAKE);
        }
    }
    q.phase=REQUESTED;
    dispatch(&q,RUN_IDLE);
    for(n=0;n<8;n++) if(timers[n].ref || timers[n].running) return 3;
    if(!list_empty(&q.timers)||q.phase!=FINISHED) return 4;
    pthread_mutex_destroy(&q.lock);
    puts("jobs=65536 timer_ops=100000 refs=0");
    return 0;
}
