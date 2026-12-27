// SPDX-License-Identifier: MIT
// WGL_ARB_create_context_profile、GLSL 1.30、3.30、4.50。逐项运行见 glmesa.py。
//   x86_64-w64-mingw32-gcc -O1 -static glnew.c -lopengl32 -lgdi32 -luser32 -o glnew.exe
// 32 位换 i686。加 old 只量原来的上下文。加 hold 留三秒给台子截图。
#include <windows.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <GL/wglext.h>
#include <stdio.h>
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
    if (!strcmp(mode,"old")) {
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
