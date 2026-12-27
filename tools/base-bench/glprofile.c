// SPDX-License-Identifier: MIT
// ADR 0329。只在自己的 x86_64 进程里采指令地址。Mesa 的活在它自己的工作线程里，getitimer(2) 的信号
// 几乎都落在主线程上（只看得到它在等），所以由一条线程每毫秒数各线程的 CPU 时间，停住花了时间的那几条、读 RIP 再放开
// （Mesa 的工作线程屏蔽了所有信号，发信号没用）。
// Rosetta 外头看不到翻译前的地址。停表后才用 dladdr(3)。--init 只到初始化，--init-profile 给初始化分账，--frame 另量逐帧读回。
// 和 glspeed.c 一样画到 640×480 的颜色缓冲。没有 PE 跳板，不上屏。
#define GL_GLEXT_PROTOTYPES
#include <GL/gl.h>
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <pthread.h>
#include <unistd.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define GL_FUNCTIONS(X) \
 X(glGetIntegerv) X(glGetStringi) X(glPixelStorei) X(glClearColor) X(glReadPixels) X(glDeleteBuffers) \
 X(glFenceSync) X(glClientWaitSync) X(glDeleteSync) X(glGetString) X(glGenFramebuffers) \
 X(glBindFramebuffer) X(glGenRenderbuffers) X(glBindRenderbuffer) \
 X(glRenderbufferStorage) X(glFramebufferRenderbuffer) X(glCheckFramebufferStatus) X(glViewport) \
 X(glClear) X(glFinish) X(glPushMatrix) X(glTranslatef) X(glBegin) X(glVertex2f) X(glEnd) X(glPopMatrix) \
 X(glBindBuffer) X(glGenBuffers) X(glBufferData) X(glEnableClientState) X(glVertexPointer) X(glGetError) \
 X(glCreateShader) X(glShaderSource) X(glCompileShader) X(glCreateProgram) X(glAttachShader) \
 X(glLinkProgram) X(glUseProgram) X(glGetUniformLocation) X(glUniform4f) X(glDrawArrays)
#define POINTER(f) __typeof__(&f) f;
static struct { GL_FUNCTIONS(POINTER) } g;

enum { LIMIT = 65536 };
static _Atomic unsigned count;
static _Atomic uintptr_t samples[LIMIT];
_Static_assert(ATOMIC_INT_LOCK_FREE == 2 && ATOMIC_LONG_LOCK_FREE == 2, "采样不能等锁");

static double now(void) { return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) * 1e-6; }

static int compare(const void *a, const void *b)
{
    uintptr_t x=*(const uintptr_t *)a, y=*(const uintptr_t *)b;
    return (x>y)-(x<y);
}

static _Atomic int running;

/* thread_info(THREAD_BASIC_INFO)：上一毫秒里真的跑过的线程才算 */
static void *sampler(void *unused)
{
    (void)unused;
    static struct { thread_t id; uint64_t used; } seen[64];
    thread_t me = pthread_mach_thread_np(pthread_self());
    while (atomic_load(&running)) {
        thread_act_array_t all; mach_msg_type_number_t n;
        if (task_threads(mach_task_self(),&all,&n) == KERN_SUCCESS) {
            for (unsigned i=0;i<n;i++) {
                thread_basic_info_data_t info; mach_msg_type_number_t size=THREAD_BASIC_INFO_COUNT;
                if (all[i]!=me && thread_info(all[i],THREAD_BASIC_INFO,(thread_info_t)&info,&size)==KERN_SUCCESS) {
                    uint64_t used=(info.user_time.seconds+info.system_time.seconds)*1000000ull+info.user_time.microseconds+info.system_time.microseconds;
                    for (unsigned k=0;k<64;k++) {
                        if (seen[k].id==0) seen[k].id=all[i], seen[k].used=used;
                        if (seen[k].id!=all[i]) continue;
                        bool ran = used>seen[k].used+200;
                        seen[k].used=used;
                        x86_thread_state64_t at; mach_msg_type_number_t words=x86_THREAD_STATE64_COUNT;
                        if (ran && thread_suspend(all[i])==KERN_SUCCESS) {
                            kern_return_t got=thread_get_state(all[i],x86_THREAD_STATE64,(thread_state_t)&at,&words);
                            thread_resume(all[i]);
                            unsigned slot=got==KERN_SUCCESS ? atomic_fetch_add(&count,1) : LIMIT;
                            if (slot<LIMIT) atomic_store(&samples[slot],at.__rip);
                        }
                        break;
                    }
                }
                mach_port_deallocate(mach_task_self(),all[i]);
            }
            vm_deallocate(mach_task_self(),(vm_address_t)all,n*sizeof(*all));
        }
        usleep(1000);
    }
    return NULL;
}

static int measure(void (*run)(void), const char *name)
{
    unsigned start = count;
    pthread_t clock;
    atomic_store(&running,1);
    if (pthread_create(&clock,NULL,sampler,NULL)) { perror("pthread_create"); return 1; }
    double t=now();
    run();
    double elapsed=now()-t;
    atomic_store(&running,0);
    pthread_join(clock,NULL);
    unsigned end=count;
    if (end>LIMIT || end<=start) { fprintf(stderr,"采样数异常 %u..%u\n",start,end); return 1; }
    printf("%s %.3f 毫秒，%u 点\n",name,elapsed,end-start);
    static uintptr_t pcs[LIMIT];
    for (unsigned i=start;i<end;i++) pcs[i]=atomic_load_explicit(&samples[i],memory_order_acquire);
    qsort(pcs+start,end-start,sizeof(*pcs),compare);
    for (unsigned i=start;i<end;) {
        Dl_info d={0};
        unsigned j=i+1;
        while (j<end && pcs[j]==pcs[i]) j++;
        const char *file="?", *sym="?";
        if (dladdr((void *)pcs[i],&d) && d.dli_fname) {
            const char *base=strrchr(d.dli_fname,'/');
            file=base ? base+1 : d.dli_fname;
            if (d.dli_sname) sym=d.dli_sname;
        }
        printf("%s\t%u\t%s\t%s\n",name,j-i,file,sym);
        i=j;
    }
    return 0;
}

static void warm(void)
{
    volatile unsigned x=0;
    for (unsigned i=0;i<100000000;i++) x+=i;
}

static void matrices(void)
{
    for (int n=0;n<100;n++) {
        g.glClear(GL_COLOR_BUFFER_BIT);
        for (int i=0;i<2000;i++) {
            g.glPushMatrix(); g.glTranslatef((i%50)/25.f-1,(i/50)/20.f-1,0);
            g.glBegin(GL_TRIANGLES);
            g.glVertex2f(0,0); g.glVertex2f(.03f,0); g.glVertex2f(0,.03f);
            g.glEnd(); g.glPopMatrix();
        }
        g.glFinish();
    }
}

static GLint offset;
static void uniforms(void)
{
    for (int n=0;n<100;n++) {
        g.glClear(GL_COLOR_BUFFER_BIT);
        for (int i=0;i<3000;i++) {
            g.glUniform4f(offset,(i%50)/25.f-1,(i/50)/30.f-1,0,0);
            g.glDrawArrays(GL_TRIANGLES,(i*30)%200000,30);
        }
        g.glFinish();
    }
}

// GL_AMD_pinned_memory、GL_MESA_pack_invert、ARB_sync，照 Frame::pack 的读回顺序。
// 只量交给 Metal 以前那一段，另用无读回的同一张图量每帧等 GPU 本身的代价。
static int packing(GLuint rb)
{
    GLint count=0;
    int invert=0, pinned=0;
    g.glGetIntegerv(GL_NUM_EXTENSIONS,&count);
    for (int i=0;i<count;i++) {
        const char *ext=(const char *)g.glGetStringi(GL_EXTENSIONS,i);
        if (!ext) return 1;
        invert |= !strcmp(ext,"GL_MESA_pack_invert");
        pinned |= !strcmp(ext,"GL_AMD_pinned_memory");
    }
    if (!pinned) { puts("没有 GL_AMD_pinned_memory"); return 1; }
    enum { side=128, bytes=side*side*4 };
    GLuint buffers[3];
    void *pages[3];
    g.glGenBuffers(3,buffers);
    for (int i=0;i<3;i++) {
        if (posix_memalign(&pages[i],16384,bytes)) return 1;
        g.glBindBuffer(GL_EXTERNAL_VIRTUAL_MEMORY_BUFFER_AMD,buffers[i]);
        g.glBufferData(GL_EXTERNAL_VIRTUAL_MEMORY_BUFFER_AMD,bytes,pages[i],GL_STREAM_READ);
    }
    g.glBindBuffer(GL_EXTERNAL_VIRTUAL_MEMORY_BUFFER_AMD,0);
    g.glBindRenderbuffer(GL_RENDERBUFFER,rb);
    g.glRenderbufferStorage(GL_RENDERBUFFER,GL_RGBA8,side,side);
    if (g.glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE) return 1;
    g.glViewport(0,0,side,side);
    if (invert) g.glPixelStorei(GL_PACK_INVERT_MESA,1);
    if (g.glGetError()) return 1;
    for (int copy=0;copy<2;copy++) {
        double draw=0,pack=0,fence=0,wait=0;
        for (int i=0;i<1010;i++) {
            double t=now();
            g.glClearColor(0,0,i&1,1);
            g.glClear(GL_COLOR_BUFFER_BIT);
            g.glBegin(GL_TRIANGLES);
            g.glVertex2f(0,0); g.glVertex2f(1,0); g.glVertex2f(0,1);
            g.glEnd();
            double a=now();
            if (copy) {
                g.glBindBuffer(GL_PIXEL_PACK_BUFFER,buffers[i%3]);
                g.glReadPixels(0,0,side,side,GL_BGRA,GL_UNSIGNED_BYTE,NULL);
            }
            double b=now();
            GLsync sync=g.glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE,0);
            if (!sync) return 1;
            if (copy) g.glBindBuffer(GL_PIXEL_PACK_BUFFER,0);
            double c=now();
            GLenum status=g.glClientWaitSync(sync,GL_SYNC_FLUSH_COMMANDS_BIT,GL_TIMEOUT_IGNORED);
            g.glDeleteSync(sync);
            if (status!=GL_ALREADY_SIGNALED && status!=GL_CONDITION_SATISFIED) return 1;
            double d=now();
            if (copy && ((unsigned char *)pages[i%3])[0]!=(i&1)*255) return 1;
            if (i>=10) {
                draw+=a-t; pack+=b-a; fence+=c-b; wait+=d-c;
            }
        }
        if (g.glGetError()) return 1;
        printf("千帧 读回=%d 倒行=%d 绘图 %.3f 读回调用 %.3f 插栅栏 %.3f 冲出和等完成 %.3f ms\n",
               copy,invert,draw,pack,fence,wait);
    }
    g.glDeleteBuffers(3,buffers);
    for (int i=0;i<3;i++) free(pages[i]);
    return 0;
}

static EGLDisplay display;
static __typeof__(&eglInitialize) initialize;
static bool initialized;
static void start_egl(void) { initialized=initialize(display,NULL,NULL); }

int main(int argc, char **argv)
{
    setbuf(stdout,NULL);
    if (argc!=2 && (argc!=3 || (strcmp(argv[2],"--frame") && strcmp(argv[2],"--init") && strcmp(argv[2],"--init-profile")))) return 2;
    if (!strcmp(argv[1],"--self-test")) return measure(warm,"自测");
    double t=now();
    void *lib=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL|RTLD_FIRST);
    if (!lib) { fprintf(stderr,"%s\n",dlerror()); return 1; }
    printf("载库 %.3f 毫秒\n",now()-t);
#define LOAD(f) __typeof__(&f) p_##f=dlsym(lib,#f); if(!p_##f) return 2
    LOAD(eglGetPlatformDisplay); LOAD(eglInitialize); LOAD(eglBindAPI);
    LOAD(eglCreateContext); LOAD(eglMakeCurrent); LOAD(eglGetProcAddress); LOAD(eglDestroyContext);
    EGLDisplay d=p_eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA,NULL,NULL);
    if (argc==3 && !strcmp(argv[2],"--init-profile")) {
        display=d; initialize=p_eglInitialize;
        return !d || measure(start_egl,"初始化") || !initialized;
    }
    t=now();
    if (!d || !p_eglInitialize(d,NULL,NULL)) return 3;
    printf("初始化 %.3f 毫秒\n",now()-t);
    if (argc==3 && !strcmp(argv[2],"--init")) return 0;
    if (!p_eglBindAPI(EGL_OPENGL_API)) return 3;
    EGLint attrs[]={EGL_CONTEXT_MAJOR_VERSION,4,EGL_CONTEXT_MINOR_VERSION,5,
                    EGL_CONTEXT_OPENGL_PROFILE_MASK,EGL_CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT,EGL_NONE};
    t=now();
    EGLContext c=p_eglCreateContext(d,NULL,NULL,attrs);
    if (!c || !p_eglMakeCurrent(d,NULL,NULL,c)) return 4;
    printf("创建和绑定 %.3f 毫秒\n",now()-t);
#define GET(f) g.f=(__typeof__(&f))p_eglGetProcAddress(#f); if (!g.f) return 5;
    GL_FUNCTIONS(GET)
    printf("版本 %s\n",g.glGetString(GL_VERSION));
    GLuint fbo,rb;
    t=now();
    g.glGenFramebuffers(1,&fbo); g.glBindFramebuffer(GL_FRAMEBUFFER,fbo);
    g.glGenRenderbuffers(1,&rb); g.glBindRenderbuffer(GL_RENDERBUFFER,rb);
    g.glRenderbufferStorage(GL_RENDERBUFFER,GL_RGBA8,640,480);
    g.glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,rb);
    if (g.glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE) return 6;
    g.glViewport(0,0,640,480);
    g.glClear(GL_COLOR_BUFFER_BIT); g.glFinish();
    printf("建帧缓冲和第一次清屏 %.3f 毫秒\n",now()-t);
    t=now();
    g.glBegin(GL_TRIANGLES); g.glVertex2f(0,0); g.glVertex2f(1,0); g.glVertex2f(0,1); g.glEnd(); g.glFinish();
    printf("首次画三角形 %.3f 毫秒\n",now()-t);
    if (argc==3) {
        int result=packing(rb);
        p_eglMakeCurrent(d,NULL,NULL,NULL);
        p_eglDestroyContext(d,c);
        return result;
    }
    matrices();
    if (g.glGetError() || measure(matrices,"矩阵") || g.glGetError()) return 7;
    GLuint b;
    static float v[300000*3];
    for (int i=0;i<900000;i++) v[i]=((i*7919u)%2000)/1000.f-1;
    g.glGenBuffers(1,&b); g.glBindBuffer(GL_ARRAY_BUFFER,b);
    g.glBufferData(GL_ARRAY_BUFFER,sizeof v,v,GL_STATIC_DRAW);
    const char *vs="uniform vec4 o; void main(){ gl_Position=vec4(gl_Vertex.xyz*0.02+o.xyz,1.0); }";
    const char *fs="void main(){ gl_FragColor=vec4(0.2,0.6,1.0,1.0); }";
    GLuint p=g.glCreateProgram(),a=g.glCreateShader(GL_VERTEX_SHADER),z=g.glCreateShader(GL_FRAGMENT_SHADER);
    g.glShaderSource(a,1,&vs,NULL); g.glShaderSource(z,1,&fs,NULL);
    g.glCompileShader(a); g.glCompileShader(z); g.glAttachShader(p,a); g.glAttachShader(p,z);
    g.glLinkProgram(p); g.glUseProgram(p); offset=g.glGetUniformLocation(p,"o");
    if (offset<0) return 8;
    g.glEnableClientState(GL_VERTEX_ARRAY); g.glVertexPointer(3,GL_FLOAT,0,NULL);
    uniforms();
    if (g.glGetError() || measure(uniforms,"uniform") || g.glGetError()) return 9;
    p_eglMakeCurrent(d,NULL,NULL,NULL); p_eglDestroyContext(d,c);
    return 0;
}
