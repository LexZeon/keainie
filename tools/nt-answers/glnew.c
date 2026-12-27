// SPDX-License-Identifier: MIT
// WGL_ARB_create_context_profile、GLSL 1.30、3.30、4.50。逐项运行见 glmesa.py。
//   x86_64-w64-mingw32-gcc -O1 -static glnew.c -lopengl32 -lgdi32 -luser32 -o glnew.exe
// 32 位换 i686。加 old 只量原来的上下文。加 hold 留三秒给台子截图。
#include <windows.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <GL/wglext.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define FUNCS(X) \
    X(CreateShader, CREATESHADER) X(ShaderSource, SHADERSOURCE) X(CompileShader, COMPILESHADER) \
    X(GetShaderiv, GETSHADERIV) X(GetShaderInfoLog, GETSHADERINFOLOG) X(DeleteShader, DELETESHADER) \
    X(CreateProgram, CREATEPROGRAM) X(AttachShader, ATTACHSHADER) X(LinkProgram, LINKPROGRAM) \
    X(GetProgramiv, GETPROGRAMIV) X(GetProgramInfoLog, GETPROGRAMINFOLOG) X(UseProgram, USEPROGRAM) \
    X(DeleteProgram, DELETEPROGRAM)
#define DECL(name, upper) static PFNGL##upper##PROC name;
FUNCS(DECL)

static int pixel(const char *what, int green) {
    GLubyte p[4] = {0}, corner[4] = {0};
    glReadPixels(64, 64, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
    glReadPixels(1, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, corner);
    GLenum err = glGetError();
    int ok = !err && p[0] == (green ? 0 : 255) && p[1] == (green ? 255 : 0) && !p[2] &&
        !corner[0] && !corner[1] && corner[2] == 255;
    printf("%s center=%02x%02x%02x corner=%02x%02x%02x error=%x %s\n",
           what, p[0], p[1], p[2], corner[0], corner[1], corner[2], err, ok ? "ok" : "FAIL");
    return ok;
}

static int shaders(const char *version) {
    const char *source[] = {
        "void main(){vec2 p=vec2(0.,.8); if(gl_VertexID==0)p=vec2(-.8,-.8);"
        "if(gl_VertexID==1)p=vec2(.8,-.8);gl_Position=vec4(p,0.,1.);}",
        "out vec4 color; void main(){color=vec4(0.,1.,0.,1.);}"
    };
    GLuint program = CreateProgram();
    GLint ok = 0;
    char log[2048] = {0};
    for (int i = 0; i < 2; i++) {
        GLuint shader = CreateShader(i ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
        const char *parts[] = {version, source[i]};
        ShaderSource(shader, 2, parts, NULL);
        CompileShader(shader);
        GetShaderiv(shader, GL_COMPILE_STATUS, &ok);
        if (!ok) {
            GetShaderInfoLog(shader, sizeof log, NULL, log);
            printf("%s compile[%d] %s\n", version, i, log);
            DeleteShader(shader);
            DeleteProgram(program);
            return 0;
        }
        AttachShader(program, shader);
        DeleteShader(shader);
    }
    LinkProgram(program);
    GetProgramiv(program, GL_LINK_STATUS, &ok);
    if (ok) {
        UseProgram(program);
        glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        ok = pixel(version[9] == '1' ? "130" : version[9] == '3' ? "330" : "450", 1);
        UseProgram(0);
    } else {
        GetProgramInfoLog(program, sizeof log, NULL, log);
        printf("%s link %s\n", version, log);
    }
    DeleteProgram(program);
    return ok;
}

static void old(void) {
    glClear(GL_COLOR_BUFFER_BIT);
    glBegin(GL_TRIANGLES);
    glColor3f(1, 0, 0);
    glVertex2f(-.8f, -.8f);
    glVertex2f(.8f, -.8f);
    glVertex2f(0, .8f);
    glEnd();
}

// wglGetProcAddress 的 PE 跳板只取一次，切换后不重新问。
#define BUFFERS(X) X(GenBuffers,GENBUFFERS) X(BindBuffer,BINDBUFFER) X(BufferData,BUFFERDATA) \
    X(MapBuffer,MAPBUFFER) X(UnmapBuffer,UNMAPBUFFER) X(DeleteBuffers,DELETEBUFFERS)
BUFFERS(DECL)
#define LOAD(name, upper) name = (void *)wglGetProcAddress("gl" #name); if (!name) { puts("missing gl" #name); return 1; }
static PFNWGLCREATECONTEXTATTRIBSARBPROC create;
static PIXELFORMATDESCRIPTOR format = {.nSize=sizeof format, .nVersion=1,
    .dwFlags=PFD_DRAW_TO_WINDOW|PFD_SUPPORT_OPENGL|PFD_DOUBLEBUFFER, .iPixelType=PFD_TYPE_RGBA, .cColorBits=32};

static HDC window(int x, HWND *w) {
    *w = CreateWindowA("glnew", "glnew", WS_POPUP | WS_VISIBLE, x, 64, 128, 128, NULL, NULL, GetModuleHandleA(NULL), NULL);
    HDC dc = GetDC(*w);
    if (!*w || !dc || !SetPixelFormat(dc, ChoosePixelFormat(dc, &format), &format)) return NULL;
    return dc;
}

static HGLRC modern(HDC dc, HGLRC share, int major, int minor, int mask) {
    const int attributes[] = {WGL_CONTEXT_MAJOR_VERSION_ARB, major, WGL_CONTEXT_MINOR_VERSION_ARB, minor,
        mask ? WGL_CONTEXT_PROFILE_MASK_ARB : 0, mask, 0};
    return create(dc, share, attributes);
}

static int mapped(void) {
    GLuint name;
    GenBuffers(1, &name);
    BindBuffer(GL_ARRAY_BUFFER, name);
    BufferData(GL_ARRAY_BUFFER, 8192, NULL, GL_DYNAMIC_DRAW);
    unsigned *p = MapBuffer(GL_ARRAY_BUFFER, GL_WRITE_ONLY);
    if (!p) return 0;
    p[0] = 7; p[2047] = 0x12345678;
    if (!UnmapBuffer(GL_ARRAY_BUFFER)) return 0;
    p = MapBuffer(GL_ARRAY_BUFFER, GL_READ_ONLY);
    if (!p || p[0] != 7 || p[2047] != 0x12345678 || !UnmapBuffer(GL_ARRAY_BUFFER)) return 0;
    DeleteBuffers(1, &name);
    return glGetError() == GL_NO_ERROR;
}

static int color(int green, int x, int y) {
    GLubyte p[4] = {0};
    glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
    return !glGetError() && p[green] == 255 && p[!green] == 0 && p[2] == 0;
}

static int cycle(int green) {
    const char *v = (const char *)glGetString(GL_VERSION);
    if (!v || strncmp(v, green ? "4.5" : "4.1", 3)) return 0;
    glClearColor(!green, green, 0, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    return color(green, 32, 32) && mapped();
}

struct job { HGLRC rc; HDC dc; HANDLE ready, go; };
static DWORD WINAPI worker(void *arg) {
    struct job *j = arg;
    if (!wglMakeCurrent(j->dc, j->rc)) return 1;
    SetEvent(j->ready);
    if (WaitForSingleObject(j->go, 10000)) return 2;
    for (int i=0; i<32; i++) if (!cycle(1)) return 3;
    return 0; // 故意不解绑，主线程再接手
}

static int threads(HDC dc, HGLRC apple) {
    HWND other;
    HDC second = window(240, &other);
    if (!second || !wglMakeCurrent(dc, apple)) return 0;
    struct job j = {modern(second, NULL, 3, 3, 2), second, CreateEventA(NULL,TRUE,FALSE,NULL), CreateEventA(NULL,TRUE,FALSE,NULL)};
    if (!j.rc) return 0;
    HANDLE t = CreateThread(NULL, 0, worker, &j, 0, NULL);
    DWORD code = 1;
    int ok = t && !WaitForSingleObject(j.ready, 10000);
    SetEvent(j.go);
    for (int i=0; i<32 && ok; i++) ok = cycle(0);
    if (!t || WaitForSingleObject(t, 30000)) ExitProcess(2);
    GetExitCodeThread(t, &code);
    CloseHandle(t); CloseHandle(j.go); CloseHandle(j.ready);
    printf("parallel=%d worker=%lu\n", ok, code);
    int reclaimed = !code && wglMakeCurrent(second,j.rc) && cycle(1) && wglDeleteContext(j.rc);
    printf("detach=%d\n", reclaimed);
    DestroyWindow(other);
    return reclaimed && ok;
}

static int lists(HDC dc, HGLRC src, HGLRC apple) {
    // wglShareLists 要求目的上下文还没有列表。两种共用办法都实际调用源列表。
    GLuint id = glGenLists(1);
    glNewList(id, GL_COMPILE);
    glClearColor(0,1,0,1); glClear(GL_COLOR_BUFFER_BIT);
    glEndList();
    glFinish();
    SetLastError(0);
    HGLRC bad = modern(dc, apple, 3, 3, 2);
    DWORD error = GetLastError();
    printf("cross=%d error=%lu\n", !!bad, error);
    if (bad || error != ERROR_INVALID_OPERATION) return 0;
    HGLRC other = modern(dc,NULL,3,3,2);
    if (!other) return 0;
    SetLastError(0);
    if (wglShareLists(apple,other) || GetLastError()!=ERROR_INVALID_OPERATION || !wglDeleteContext(other)) return 0;
    for (int i=0; i<2; i++) {
        HGLRC dest = modern(dc, i ? NULL : src, i ? 3 : 2, i ? 3 : 1, i ? 2 : 0);
        if (!dest || (i && !wglShareLists(src,dest)) || !wglMakeCurrent(dc,dest) || !glIsList(id)) return 0;
        glCallList(id);
        if (!color(1,32,32) || !wglMakeCurrent(dc,src) || !wglDeleteContext(dest)) return 0;
    }
    glDeleteLists(id,1);
    return 1;
}

static int bench(HDC dc) {
    PFNWGLSWAPINTERVALEXTPROC set = (void *)wglGetProcAddress("wglSwapIntervalEXT");
    if (!set || !set(0)) return 0;
    LARGE_INTEGER a,b,hz;
    QueryPerformanceFrequency(&hz);
    old(); glFinish();
    if (!SwapBuffers(dc)) return 0;
    QueryPerformanceCounter(&a);
    for (int i=0; i<1000; i++) {
        glClearColor(0,0,(float)(i&1),1);
        old();
        if (!SwapBuffers(dc)) return 0;
    }
    glFinish();
    QueryPerformanceCounter(&b);
    printf("1000 swaps ms=%.3f\n",(b.QuadPart-a.QuadPart)*1000.0/hz.QuadPart);
    return pixel("glBegin",0);
}

// 微软 wglMakeCurrent、wglShareLists 和 WGL_ARB_create_context。
// 在读任何 GL 值以前共享，随后在源里编一张表，到目的里真的执行。
static int cold_share(HDC dc, HGLRC source, int at_creation) {
    create=(void *)wglGetProcAddress("wglCreateContextAttribsARB");
    if (!create) return 0;
    HGLRC dest=at_creation ? modern(dc,source,2,1,0) : wglCreateContext(dc);
    if (!dest || (!at_creation && !wglShareLists(source,dest))) return 0;
    GLuint id=glGenLists(1);
    if (!id) return 0;
    glNewList(id, GL_COMPILE);
    glClearColor(0,1,0,1); glClear(GL_COLOR_BUFFER_BIT);
    glEndList(); glFinish();
    if (!wglMakeCurrent(dc,dest) || !glIsList(id)) return 0;
    glCallList(id);
    int ok=color(1,32,32);
    glDeleteLists(id,1);
    return ok && wglDeleteContext(dest) && wglDeleteContext(source);
}

static DWORD WINAPI busy(void *arg) {
    struct job *j=arg;
    SetLastError(0);
    if (wglMakeCurrent(j->dc,j->rc)) return 0;
    return GetLastError();
}

static int errors(HDC dc,HGLRC rc) {
    // ADR 0329：挂起期间仍走原来的 DC 和线程检查，不触发 GL 初始化。
    struct job j={.rc=rc,.dc=dc};
    HANDLE t=CreateThread(NULL,0,busy,&j,0,NULL);
    DWORD code=0;
    if (!t || WaitForSingleObject(t,10000)) ExitProcess(2);
    GetExitCodeThread(t,&code); CloseHandle(t);
    HWND other=CreateWindowA("glnew","",WS_POPUP,0,0,32,32,NULL,NULL,GetModuleHandleA(NULL),NULL);
    HDC second=other ? GetDC(other) : NULL;
    if (!second || !SetPixelFormat(second,GetPixelFormat(dc)==1 ? 2 : 1,&format)) return 0;
    SetLastError(0);
    if (wglMakeCurrent(second,rc)) return 0;
    DWORD format_error=GetLastError();
    SetLastError(0);
    if (wglMakeCurrent(NULL,rc)) return 0;
    DWORD handle_error=GetLastError();
    printf("busy=%lu format=%lu handle=%lu\n",code,format_error,handle_error);
    ReleaseDC(other,second); DestroyWindow(other);
    return code==ERROR_BUSY && format_error==ERROR_INVALID_PIXEL_FORMAT && handle_error==ERROR_INVALID_HANDLE;
}

// WGL_ARB_pixel_format、WGL_ARB_multisample 和 WGL_ARB_framebuffer_sRGB。
// 用核心版让两条路都能查默认附件。每个编号用新窗口，同一个窗口不能换格式。
#define PIXEL_FUNCS(X) X(GenVertexArrays,GENVERTEXARRAYS) X(BindVertexArray,BINDVERTEXARRAY) \
    X(GetFramebufferAttachmentParameteriv,GETFRAMEBUFFERATTACHMENTPARAMETERIV) \
    X(GenFramebuffers,GENFRAMEBUFFERS) X(BindFramebuffer,BINDFRAMEBUFFER) \
    X(FramebufferTexture2D,FRAMEBUFFERTEXTURE2D) X(BlitFramebuffer,BLITFRAMEBUFFER) \
    X(CheckFramebufferStatus,CHECKFRAMEBUFFERSTATUS) X(DeleteFramebuffers,DELETEFRAMEBUFFERS)
PIXEL_FUNCS(DECL)

static HDC numbered(int n, HWND *w, int x) {
    *w=CreateWindowA("glnew","",WS_POPUP|WS_VISIBLE,x,64,128,128,NULL,NULL,GetModuleHandleA(NULL),NULL);
    HDC dc=*w ? GetDC(*w) : NULL;
    PIXELFORMATDESCRIPTOR p;
    return dc && DescribePixelFormat(dc,n,sizeof p,&p) && SetPixelFormat(dc,n,&p) ? dc : NULL;
}

static int red_at(int x,int y) {
    GLubyte p[4]={0};
    glReadPixels(x,y,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p);
    return glGetError() ? -1 : p[0];
}

// GL 4.1「Multisampling」「Blitting Pixel Rectangles」：白三角形黑底。
// 测不同斜率的边，禁抖动和混合。只数覆盖一部分的像素，不假定采样的位置。
// 里头一小块是半灰：清屏和画图走的是两条路，sRGB 编码两样都要看，drawn 记画出来的。
static int edges(int *drawn) {
    const char *src[]={
        "#version 330 core\nvoid main(){vec2 p=vec2(.27,.93); if(gl_VertexID==0)p=vec2(-.91,-.8);"
        "if(gl_VertexID==1)p=vec2(.82,-.56); gl_Position=vec4(p,0.,1.);}",
        "#version 330 core\nout vec4 c; void main(){c=vec4(abs(gl_FragCoord.x-58.)<3.&&abs(gl_FragCoord.y-62.)<3.?.5:1.);}"
    };
    GLuint vao, prog=CreateProgram();
    GenVertexArrays(1,&vao); BindVertexArray(vao);
    for (int i=0;i<2;i++) {
        GLuint shader=CreateShader(i ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
        ShaderSource(shader,1,&src[i],NULL); CompileShader(shader);
        AttachShader(prog,shader); DeleteShader(shader);
    }
    LinkProgram(prog); UseProgram(prog);
    glDisable(GL_DITHER); glDisable(GL_BLEND); glEnable(GL_MULTISAMPLE);
    glClearColor(0,0,0,1); glClear(GL_COLOR_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES,0,3);
    GLubyte pixels[128*128*4];
    glReadPixels(0,0,128,128,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
    if (glGetError() || pixels[0] || pixels[4*(64*128+64)]!=255) return -1;
    int middle=0;
    for (int i=0;i<128*128;i++)
        middle+=pixels[4*i]>0 && pixels[4*i]<255 && (abs(i%128-58)>4 || abs(i/128-62)>4);
    drawn[0]=pixels[4*(62*128+58)];
    glEnable(GL_FRAMEBUFFER_SRGB); glDrawArrays(GL_TRIANGLES,0,3); glDisable(GL_FRAMEBUFFER_SRGB);
    drawn[1]=red_at(58,62);
    UseProgram(0); DeleteProgram(prog);
    return middle;
}

// 故意缩小：直接从多样本 FBO 拷会报错。读目标时不能误解析默认缓冲。
static int scaled(void) {
    GLuint tex,fb;
    glGenTextures(1,&tex); glBindTexture(GL_TEXTURE_2D,tex);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA8,32,32,0,GL_RGBA,GL_UNSIGNED_BYTE,NULL);
    GenFramebuffers(1,&fb); BindFramebuffer(GL_DRAW_FRAMEBUFFER,fb);
    FramebufferTexture2D(GL_DRAW_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tex,0);
    if (CheckFramebufferStatus(GL_DRAW_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE) return 0;
    BlitFramebuffer(0,0,128,128,0,0,32,32,GL_COLOR_BUFFER_BIT,GL_NEAREST);
    BindFramebuffer(GL_READ_FRAMEBUFFER,fb);
    int ok=red_at(16,16)==255 && red_at(0,0)==0;
    BindFramebuffer(GL_FRAMEBUFFER,0);
    GLint draw=-1,read=-1;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING,&draw);
    glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING,&read);
    DeleteFramebuffers(1,&fb); glDeleteTextures(1,&tex);
    return ok && !draw && !read && !glGetError();
}

// WGL_ARB_create_context：对象可共享，FBO 和绑定仍各自独立。
struct sample_job { struct job j; GLuint texture; };
static DWORD WINAPI sample_worker(void *arg) {
    struct sample_job *a=arg;
    struct job *j=&a->j;
    int ok=wglMakeCurrent(j->dc,j->rc) && glIsTexture(a->texture);
    SetEvent(j->ready);
    if (WaitForSingleObject(j->go,10000)) return 1;
    for (int i=0;i<8 && ok;i++) {
        glClearColor(1,0,0,1); glClear(GL_COLOR_BUFFER_BIT);
        ok=color(0,2,2) && SwapBuffers(j->dc);
    }
    return !(wglMakeCurrent(NULL,NULL) && ok);
}

static int sample_threads(int n) {
    HWND w;
    HDC dc=numbered(n,&w,320);
    if (!dc) return 0;
    struct sample_job a={.j={modern(dc,wglGetCurrentContext(),4,1,1),dc,
        CreateEventA(NULL,TRUE,FALSE,NULL),CreateEventA(NULL,TRUE,FALSE,NULL)}};
    if (!a.j.rc) return 0;
    glGenTextures(1,&a.texture); glBindTexture(GL_TEXTURE_2D,a.texture); glFinish();
    HANDLE t=CreateThread(NULL,0,sample_worker,&a,0,NULL);
    int ok=t && !WaitForSingleObject(a.j.ready,10000);
    SetEvent(a.j.go);
    for (int i=0;i<8 && ok;i++) {
        glClearColor(0,1,0,1); glClear(GL_COLOR_BUFFER_BIT);
        ok=color(1,2,2) && SwapBuffers(wglGetCurrentDC());
    }
    if (!t || WaitForSingleObject(t,30000)) ExitProcess(2);
    DWORD code=1;
    GetExitCodeThread(t,&code);
    CloseHandle(t); CloseHandle(a.j.ready); CloseHandle(a.j.go);
    glDeleteTextures(1,&a.texture);
    ok &= !code && wglDeleteContext(a.j.rc);
    ReleaseDC(w,dc); DestroyWindow(w);
    printf("shared=%d worker=%lu\n",ok,code);
    return ok;
}

static int one_format(int n,int samples,int srgb,int dbl,int fp,int parallel) {
    HWND w;
    HDC dc=numbered(n,&w,64);
    HGLRC rc=dc ? modern(dc,NULL,4,1,1) : NULL;
    if (!rc || !wglMakeCurrent(dc,rc)) return 0;
    glViewport(0,0,128,128);
    GLint count=-1,buffers=-1,encoding=0,maximum=0;
    glGetIntegerv(GL_MAX_SAMPLES,&maximum);
    glGetIntegerv(GL_SAMPLES,&count);
    glGetIntegerv(GL_SAMPLE_BUFFERS,&buffers);
    GetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,dbl?GL_BACK_LEFT:GL_FRONT_LEFT,
                                        GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING,&encoding);
    int ok=!glGetError() && samples<=maximum && count==samples && buffers==!!samples &&
        encoding==(srgb?GL_SRGB:GL_LINEAR);
    int drawn[2]={0},middle=edges(drawn),blit=scaled();
    ok &= abs(drawn[0]-128)<=1 && abs(drawn[1]-(srgb?188:128))<=1;
    ok &= (samples ? middle>0 : middle==0) && blit;
    // ARB_framebuffer_sRGB「sRGB Conversion」：0.5 线性灰编码后约为 188。
    glClearColor(.5f,.5f,.5f,1);
    glDisable(GL_FRAMEBUFFER_SRGB); glClear(GL_COLOR_BUFFER_BIT);
    int off=red_at(64,64);
    glEnable(GL_FRAMEBUFFER_SRGB); glClear(GL_COLOR_BUFFER_BIT);
    glScissor(0,0,1,1); glEnable(GL_SCISSOR_TEST);
    int on=red_at(64,64);
    // 苹果的驱动在多重采样的附件上清屏时不编码（画图编码），2026-12 在 M2 Max 上量的；别的驱动不放过。
    int apple=strstr((const char *)glGetString(GL_VERSION),"Metal")!=NULL;
    ok &= off>=127 && off<=128 && (abs(on-(srgb?188:128))<=1 || (apple && samples && srgb && on==off));
    ok &= SwapBuffers(dc) && glIsEnabled(GL_SCISSOR_TEST) && glIsEnabled(GL_FRAMEBUFFER_SRGB);
    glFinish();
    HDC display=GetDC(w);
    COLORREF shown=GetPixel(display,64,64);
    ReleaseDC(w,display);
    ok &= shown!=CLR_INVALID && abs((int)GetRValue(shown)-on)<=1;
    if (parallel) { puts("present ok"); Sleep(3000); }
    glDisable(GL_SCISSOR_TEST); glDisable(GL_FRAMEBUFFER_SRGB);
    ok &= !!SetWindowPos(w,NULL,0,0,197,151,SWP_NOMOVE|SWP_NOZORDER);
    glViewport(0,0,197,151);
    glClearColor(0,1,0,1); glClear(GL_COLOR_BUFFER_BIT);
    ok &= color(1,196,150) && SwapBuffers(dc);
    if (fp) {
        float p[4]={0};
        glClearColor(.30125f,0,0,1); glClear(GL_COLOR_BUFFER_BIT);
        glReadPixels(0,0,1,1,GL_RGBA,GL_FLOAT,p);
        ok &= !glGetError() && p[0]>.3010f && p[0]<.3015f;
    }
    if (parallel) ok &= sample_threads(n);
    ok &= !!wglDeleteContext(rc);
    ReleaseDC(w,dc); DestroyWindow(w);
    printf("format=%d samples=%d/%d buffers=%d srgb=%d encoding=%x float=%d edge=%d blit=%d gray=%d/%d drawn=%d/%d dc=%06lx %s\n",
           n,count,samples,buffers,srgb,encoding,fp,middle,blit,off,on,drawn[0],drawn[1],shown,ok?"ok":"FAIL");
    return ok;
}

static int load_formats(void) {
    FUNCS(LOAD)
    PIXEL_FUNCS(LOAD)
    return 0;
}

static int formats(HDC dc,HGLRC initial) {
    PFNWGLCHOOSEPIXELFORMATARBPROC choose=(void *)wglGetProcAddress("wglChoosePixelFormatARB");
    PFNWGLGETPIXELFORMATATTRIBIVARBPROC attr=(void *)wglGetProcAddress("wglGetPixelFormatAttribivARB");
    PFNWGLGETEXTENSIONSSTRINGARBPROC ext=(void *)wglGetProcAddress("wglGetExtensionsStringARB");
    create=(void *)wglGetProcAddress("wglCreateContextAttribsARB");
    const char *s=ext ? ext(dc) : NULL;
    int total=DescribePixelFormat(dc,0,0,NULL),legacy=ChoosePixelFormat(dc,&format);
    if (!s || !attr || !choose || !create || !strstr(s,"WGL_ARB_multisample") ||
        !strstr(s,"WGL_ARB_framebuffer_sRGB") || !strstr(s,"WGL_ARB_pixel_format_float") ||
        total<32 || legacy<1 || legacy>16) return 0;
    int paired=0,threads_done=0,has4=0,highest=0,ok=1;
    for (int n=1;n<=total;n++) {
        const int fields[]={WGL_NUMBER_PIXEL_FORMATS_ARB,WGL_SAMPLES_ARB,WGL_SAMPLE_BUFFERS_ARB,
            WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB,WGL_DOUBLE_BUFFER_ARB,WGL_PIXEL_TYPE_ARB};
        int a[6];
        PIXELFORMATDESCRIPTOR p;
        if (DescribePixelFormat(dc,n,sizeof p,&p)!=total || !attr(dc,n,0,6,fields,a) ||
            a[0]!=total || a[2]!=!!a[1] || (n<=16 && (a[1] || a[3]))) return 0;
        int fp=a[5]==WGL_TYPE_RGBA_FLOAT_ARB;
        if (!fp && !a[3] && a[1]>highest) highest=a[1];
        if (a[1]==4 && !fp && !a[3]) has4=1;
        if (!a[1] && a[3]) paired++;
        int parallel=!threads_done && a[1] && a[3] && a[4];
        if (n==1) {
            HGLRC core=modern(dc,NULL,4,1,1);
            if (!core || !wglMakeCurrent(dc,core)) return 0;
            if (load_formats()) return 0;
            if (!wglMakeCurrent(dc,initial) || !wglDeleteContext(core)) return 0;
        }
        if (!one_format(n,a[1],a[3],a[4],fp,parallel)) ok=0;
        if (!wglMakeCurrent(dc,initial)) return 0;
        threads_done |= parallel;
    }
    for (int i=0;i<2;i++) {
        const int want[]={WGL_PIXEL_TYPE_ARB,WGL_TYPE_RGBA_ARB,WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB,!i,
            WGL_SAMPLE_BUFFERS_ARB,i,WGL_SAMPLES_ARB,4*i,0};
        int n=0,got[2],keys[]={WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB,WGL_SAMPLES_ARB};
        UINT found=0;
        if (!choose(dc,want,NULL,1,&n,&found)) ok=0;
        else if (i && highest<4) ok &= !found;
        else if (!found || !attr(dc,n,0,2,keys,got) || got[0]!=!i || got[1]<(4*i) ||
                 (has4 && i && got[1]!=4)) ok=0;
    }
    printf("formats=%d paired=%d parallel=%d legacy=%d\n",total,paired,threads_done,legacy);
    return ok && paired==16 && threads_done;
}

int main(int argc, char **argv) {
    const char *mode = argc>1 ? argv[1] : "hold";
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSA wc = {.style=CS_OWNDC, .lpfnWndProc=DefWindowProcA, .hInstance=GetModuleHandleA(NULL), .lpszClassName="glnew"};
    RegisterClassA(&wc);
    HWND w;
    HDC dc = window(64,&w);
    LARGE_INTEGER hz, start, end;
    QueryPerformanceFrequency(&hz);
    QueryPerformanceCounter(&start);
    HGLRC initial = dc ? wglCreateContext(dc) : NULL;
    if (!initial || !wglMakeCurrent(dc,initial)) { printf("initial error=%lu\n", GetLastError()); return 1; }
    if (!strcmp(mode,"errors") || !strcmp(mode,"cold-attr") || !strcmp(mode,"cold-lists")) {
        int ok=!strcmp(mode,"errors") ? errors(dc,initial) && wglDeleteContext(initial)
                                     : cold_share(dc,initial,!strcmp(mode,"cold-attr"));
        ReleaseDC(w,dc); DestroyWindow(w); puts(ok ? "done" : "FAIL"); return !ok;
    }
    if (!strcmp(mode,"probe")) {
        // wglGetProcAddress、WGL_ARB_extensions_string：只问 WGL，不读 GL_VERSION。
        PFNWGLGETEXTENSIONSSTRINGARBPROC arb = (void *)wglGetProcAddress("wglGetExtensionsStringARB");
        PFNWGLGETEXTENSIONSSTRINGEXTPROC ext = (void *)wglGetProcAddress("wglGetExtensionsStringEXT");
        const char *a = arb ? arb(dc) : NULL, *b = ext ? ext() : NULL;
        if (!a || !b || !strstr(a,"WGL_ARB_create_context") || !strstr(b,"WGL_EXT_swap_control")
            || !wglGetProcAddress("wglCreateContextAttribsARB") || !wglGetProcAddress("wglChoosePixelFormatARB")
            || wglGetCurrentContext()!=initial || wglGetCurrentDC()!=dc || !wglMakeCurrent(NULL,NULL)
            || !wglDeleteContext(initial)) return 1;
        QueryPerformanceCounter(&end);
        printf("probe ms=%.3f\n",(end.QuadPart-start.QuadPart)*1000.0/hz.QuadPart);
        ReleaseDC(w,dc); DestroyWindow(w);
        puts("done"); return 0;
    }
    printf("initial=%s renderer=%s\n", glGetString(GL_VERSION), glGetString(GL_RENDERER));
    int ok=1;
    if (!strcmp(mode,"formats")) ok=formats(dc,initial);
    else if (!strcmp(mode,"old")) {
        glViewport(0,0,128,128);
        ok=bench(dc);
        if (ok) { puts("present ok"); Sleep(3000); }
    } else {
        create=(void *)wglGetProcAddress("wglCreateContextAttribsARB");
        if (!create) return 1;
        if (!strcmp(mode,"switch") || !strcmp(mode,"threads") || !strcmp(mode,"share")) {
            // ADR 0329：普通创建也给 Mesa。另取显式核心，仍须真的跨表切换。
            HGLRC apple=modern(dc,NULL,4,1,WGL_CONTEXT_CORE_PROFILE_BIT_ARB);
            if (!apple || !wglMakeCurrent(dc,apple) || !wglDeleteContext(initial)) return 1;
            initial=apple;
            const char *v=(const char *)glGetString(GL_VERSION);
            if (!v || strncmp(v,"4.1",3)) return 1;
        }
        BUFFERS(LOAD)
        int core=!strcmp(mode,"core"), high=core || !strcmp(mode,"450");
        HGLRC next=modern(dc,NULL,high?4:3,high?5:3,core?1:2);
        if (!next || !wglMakeCurrent(dc,next)) { printf("create error=%lu\n",GetLastError()); return 1; }
        GLint profile=0;
        glGetIntegerv(GL_CONTEXT_PROFILE_MASK,&profile);
        printf("context=%s profile=%x GLSL=%s\n",glGetString(GL_VERSION),profile,glGetString(GL_SHADING_LANGUAGE_VERSION));
        if (!(profile & (core ? 1 : 2))) return 1;
        glViewport(0,0,128,128);
        glClearColor(0,0,1,1);
        if (!strcmp(mode,"switch")) {
            for (int i=0; i<32 && ok; i++) ok=wglMakeCurrent(dc,initial) && cycle(0) && wglMakeCurrent(dc,next) && cycle(1);
        } else if (!strcmp(mode,"threads")) ok=threads(dc,initial);
        else if (!strcmp(mode,"map")) ok=mapped();
        else if (!strcmp(mode,"share")) ok=lists(dc,next,initial);
        else if (!strcmp(mode,"resize")) {
            ok=SetWindowPos(w,NULL,0,0,197,151,SWP_NOMOVE|SWP_NOZORDER);
            glViewport(0,0,197,151);
            glClearColor(0,1,0,1); glClear(GL_COLOR_BUFFER_BIT);
            ok=ok && color(1,196,150) && SwapBuffers(dc);
            if (ok) { puts("present ok"); Sleep(3000); }
        } else if (!strcmp(mode,"window")) {
            old(); ok=SwapBuffers(dc) && DestroyWindow(w) && wglMakeCurrent(NULL,NULL); w=NULL;
        } else if (!strcmp(mode,"context")) {
            old(); ok=SwapBuffers(dc) && wglDeleteContext(initial) && wglDeleteContext(next);
            next=NULL; initial=NULL;
            ok=ok && SetPixel(dc,4,4,RGB(255,0,0))==RGB(255,0,0) && GetPixel(dc,4,4)==RGB(255,0,0);
        } else {
            FUNCS(LOAD)
            if (core) {
                PFNGLGENVERTEXARRAYSPROC gen=(void *)wglGetProcAddress("glGenVertexArrays");
                PFNGLBINDVERTEXARRAYPROC bind=(void *)wglGetProcAddress("glBindVertexArray");
                GLuint vao;
                if (!gen || !bind) return 1;
                gen(1,&vao); bind(vao);
            }
            if (high) ok=shaders("#version 450\n");
            else {
                ok=shaders("#version 130\n");
                ok &= shaders("#version 330\n");
                old(); ok &= pixel("glBegin",0);
                if (!SwapBuffers(dc)) ok=0;
                else if (!strcmp(mode,"hold")) { puts("present ok"); Sleep(3000); }
            }
        }
        if (next) ok &= !!wglDeleteContext(next);
    }
    if (initial) ok &= !!wglDeleteContext(initial);
    if (w) { ReleaseDC(w,dc); ok &= !!DestroyWindow(w); }
    puts(ok ? "done" : "FAIL");
    return !ok;
}
