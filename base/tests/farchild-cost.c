/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* B176：没有外来孩子时，量一批 CreateWindow / DestroyWindow、MoveWindow 和 PeekMessage。
 * 用管道约定批次，Mac 只读自己刚启动的子进程的累计计数，不往热路里加计时。 */
#include <stdio.h>

enum { batch = 500 };
#ifdef _WIN32
#include <windows.h>

int main(void) {
    setbuf(stdout, NULL);
    WNDCLASSA wc = {.lpfnWndProc=DefWindowProcA, .hInstance=GetModuleHandleA(NULL), .lpszClassName="Cost"};
    if (!RegisterClassA(&wc)) return 1;
    HWND w = CreateWindowA("Cost","",WS_POPUP,10,10,80,80,NULL,NULL,wc.hInstance,NULL);
    if (!w) return 2;
    for (int k=0; k<6; k++) {
        puts("start");
        if (getchar()==EOF) return 3;
        for (int i=0; i<batch; i++) {
            HWND c = CreateWindowA("Cost","",WS_CHILD,0,0,10,10,w,NULL,wc.hInstance,NULL);
            if (!c || !DestroyWindow(c)) return 4;
        }
        puts("create");
        if (getchar()==EOF) return 3;
        for (int i=0; i<batch; i++)
            if (!MoveWindow(w,10+(i&1),10,80,80,FALSE)) return 5;
        puts("move");
        if (getchar()==EOF) return 3;
        MSG m;
        for (int i=0; i<batch; i++) PeekMessageA(&m,NULL,0,0,PM_REMOVE|PM_NOYIELD);
        puts("peek");
        if (getchar()==EOF) return 3;
    }
    return 0;
}
#else
#include <libproc.h>
#include <unistd.h>
#include <sys/wait.h>
#include <time.h>

int main(int argc, char **argv) {
    int a[2], b[2];
    if (argc<2 || pipe(a) || pipe(b)) return 1;
    pid_t pid=fork();
    if (!pid) {
        if (dup2(a[0],0)<0 || dup2(b[1],1)<0) _exit(2);
        close(a[1]);
        close(b[0]);
        execv(argv[1],argv+1);
        _exit(2);
    }
    if (pid<0) return 3;
    close(a[0]);
    close(b[1]);
    FILE *out=fdopen(b[0],"r");
    char s[100];
    struct proc_taskinfo prev={0}, next={0};
    unsigned long long t=0;
    int count=0;
    while (out && fgets(s,sizeof(s),out)) {
        unsigned long long now=clock_gettime_nsec_np(CLOCK_MONOTONIC);
        if (proc_pidinfo(pid,PROC_PIDTASKINFO,0,&next,sizeof(next))!=sizeof(next)) {
            perror("proc_pidinfo");
            break;
        }
        if (*s!='s') {
            printf("%s%d %d %llu\n",s,next.pti_syscalls_unix-prev.pti_syscalls_unix,
                   next.pti_syscalls_mach-prev.pti_syscalls_mach,(now-t)/batch);
            count++;
        }
        prev=next;
        t=clock_gettime_nsec_np(CLOCK_MONOTONIC);
        if (write(a[1],"x",1)!=1) break;
    }
    close(a[1]);
    if (out) fclose(out);
    int status;
    return waitpid(pid,&status,0)!=pid || status!=0 || count!=18;
}
#endif
