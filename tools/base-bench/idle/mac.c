/* SPDX-License-Identifier: MIT
 * 苹果公开的 kqueue、AudioQueueNewOutput 和 POSIX 等待。无界面，窗口和托盘只留
 * 对应数量的事件源。和 windows.c 一样，声音队列不提交缓冲，不启动播放。 */
#include <AudioToolbox/AudioToolbox.h>
#include <sys/event.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <netinet/in.h>
#include <pthread.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define IS(x) (!strcmp(mode,x))
#define LIFE 13000
static void ready(void) { puts("ready"); fflush(stdout); }
static void silent(void *p, AudioQueueRef q, AudioQueueBufferRef b) { (void)p; (void)q; (void)b; }
static void *reader(void *p)
{
    char c;
    return read(*(int *)p,&c,1)==1 ? NULL : p;
}

static int timer(int k, int ms)
{
    struct kevent e;
    EV_SET(&e, 1, EVFILT_TIMER, EV_ADD | EV_ONESHOT, NOTE_CRITICAL, ms, NULL);
    return kevent(k,&e,1,&e,1,NULL)==1 && e.filter==EVFILT_TIMER && !(e.flags & EV_ERROR);
}

int main(int argc, char **argv)
{
    if (argc!=2) return 1;
    const char *mode=argv[1];
    int k=kqueue();
    if (k<0) return 2;
    if (IS("pair") || IS("child")) {
        pid_t p=fork();
        if (p<0) return 3;
        if (!p) { ready(); sleep(13); _exit(0); }
        printf("child %d\n",p);
        ready();
        if (IS("pair")) sleep(13);
        int status;
        return waitpid(p,&status,0)!=p || status!=0;
    }
    if (IS("socket")) {
        int s=socket(AF_INET,SOCK_DGRAM,0);
        struct sockaddr_in a={.sin_family=AF_INET,.sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
        if (s<0 || bind(s,(struct sockaddr *)&a,sizeof(a))) { perror("bind"); return 4; }
        struct pollfd fd={.fd=s,.events=POLLIN};
        ready();
        return poll(&fd,1,LIFE)!=0;
    }
    if (IS("threads") || IS("pipe")) {
        int n=IS("threads")?10:1, f[10][2];
        pthread_t t[10];
        for (int i=0;i<n;i++)
            if (pipe(f[i]) || pthread_create(&t[i],NULL,reader,&f[i][0])) return 5;
        ready();
        if (!timer(k,LIFE)) return 6;
        for (int i=0;i<n;i++) {
            void *error;
            if (write(f[i][1],"x",1)!=1 || pthread_join(t[i],&error) || error) return 7;
        }
        return 0;
    }
    AudioQueueRef q=NULL;
    if (IS("audio")) {
        AudioStreamBasicDescription fmt={48000,kAudioFormatLinearPCM,kLinearPCMFormatFlagIsSignedInteger |
            kLinearPCMFormatFlagIsPacked,4,1,4,2,16,0};
        OSStatus status=AudioQueueNewOutput(&fmt,silent,NULL,NULL,NULL,0,&q);
        if (status) { fprintf(stderr,"AudioQueueNewOutput %d\n",(int)status); return 8; }
    }
    if (IS("unlisten")) {
        /* 和撤掉最后一个监听的空窗比较。这里没有打开系统剪贴板。 */
        for (int i=0; i<2; i++) {
            struct kevent e;
            EV_SET(&e, 2, EVFILT_USER, EV_ADD|EV_CLEAR, 0, 0, NULL);
            if (kevent(k,&e,1,NULL,0,NULL)) return 11;
            e.flags=EV_DELETE;
            if (kevent(k,&e,1,NULL,0,NULL) || !timer(k,350)) return 12;
        }
    }
    int sources=IS("twenty")?20:IS("tray")?2:1;
    for (int i=0;i<sources;i++) {
        struct kevent e;
        EV_SET(&e,i,EVFILT_USER,EV_ADD|EV_CLEAR,0,0,NULL);
        if (kevent(k,&e,1,NULL,0,NULL)) return 9;
    }
    int ms=IS("sleep")||IS("fine")?1:IS("msg10")?10:IS("timer15")?15:
           IS("timer1000")||IS("msg1000")?1000:LIFE;
    ready();
    uint64_t start=clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    int calls=0;
    do {
        if (!timer(k,ms)) return 10;
        calls++;
    } while (ms<LIFE && clock_gettime_nsec_np(CLOCK_UPTIME_RAW)-start<13000000000ull);
    printf("calls %d\n",calls);
    return q && AudioQueueDispose(q,true);
}
