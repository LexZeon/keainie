// SPDX-License-Identifier: MIT
// WGL_ARB_create_context_profile、GLSL 1.30 和 3.30、OpenGL 3.3 兼容配置。
//   x86_64-w64-mingw32-gcc -O1 -static glnew.c -lopengl32 -lgdi32 -luser32 -o glnew.exe
// 32 位换 i686。加 old 只量原来的上下文。加 hold 留四秒给台子截图。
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
        ok = pixel(version[9] == '1' ? "130" : "330", 1);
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

int main(int argc, char **argv) {
    int legacy = argc > 1 && !strcmp(argv[1], "old"), ok = 1;
    setvbuf(stdout, NULL, _IONBF, 0);
    char path[MAX_PATH] = {0};
    GetModuleFileNameA(GetModuleHandleA("opengl32.dll"), path, sizeof path);
    printf("opengl32=%s driver=%s\n", path, getenv("GALLIUM_DRIVER") ? getenv("GALLIUM_DRIVER") : "-");
    HINSTANCE app = GetModuleHandleA(NULL);
    WNDCLASSA wc = {.style=CS_OWNDC, .lpfnWndProc=DefWindowProcA, .hInstance=app, .lpszClassName="glnew"};
    RegisterClassA(&wc);
    HWND w = CreateWindowA("glnew", "glnew", WS_POPUP | WS_VISIBLE, 64, 64, 128, 128, NULL, NULL, app, NULL);
    HDC dc = GetDC(w);
    PIXELFORMATDESCRIPTOR p = {.nSize=sizeof p, .nVersion=1, .dwFlags=PFD_DRAW_TO_WINDOW|PFD_SUPPORT_OPENGL|PFD_DOUBLEBUFFER,
                               .iPixelType=PFD_TYPE_RGBA, .cColorBits=32};
    if (!w || !dc || !SetPixelFormat(dc, ChoosePixelFormat(dc, &p), &p)) {
        printf("pixel format error=%lu\n", GetLastError()); return 1;
    }
    HGLRC ctx = wglCreateContext(dc);
    if (!ctx || !wglMakeCurrent(dc, ctx)) { printf("initial context error=%lu\n", GetLastError()); return 1; }
    printf("initial=%s renderer=%s\n", glGetString(GL_VERSION), glGetString(GL_RENDERER));
    if (!legacy) {
        PFNWGLCREATECONTEXTATTRIBSARBPROC create = (void *)wglGetProcAddress("wglCreateContextAttribsARB");
        const int attributes[] = {WGL_CONTEXT_MAJOR_VERSION_ARB, 3, WGL_CONTEXT_MINOR_VERSION_ARB, 3,
            WGL_CONTEXT_PROFILE_MASK_ARB, WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB, 0};
        HGLRC next = create ? create(dc, NULL, attributes) : NULL;
        if (!next || !wglMakeCurrent(dc, next)) { printf("3.3 compatibility error=%lu\n", GetLastError()); return 1; }
        wglDeleteContext(ctx);
        ctx = next;
        GLint profile = 0;
        glGetIntegerv(GL_CONTEXT_PROFILE_MASK, &profile);
        printf("context=%s profile=%x GLSL=%s\n", glGetString(GL_VERSION), profile, glGetString(GL_SHADING_LANGUAGE_VERSION));
        if (!(profile & GL_CONTEXT_COMPATIBILITY_PROFILE_BIT)) return 1;
#define LOAD(name, upper) name = (void *)wglGetProcAddress("gl" #name); if (!name) { puts("missing gl" #name); return 1; }
        FUNCS(LOAD)
    }
    glViewport(0, 0, 128, 128);
    glClearColor(0, 0, 1, 1);
    if (!legacy) {
        ok &= shaders("#version 130\n");
        ok &= shaders("#version 330\n");
    }
    old();
    ok &= pixel("glBegin", 0);
    if (legacy) {
        LARGE_INTEGER a, b, hz;
        QueryPerformanceFrequency(&hz);
        glFinish();
        QueryPerformanceCounter(&a);
        for (int i = 0; i < 1000; i++) old();
        glFinish();
        QueryPerformanceCounter(&b);
        printf("1000 frames ms=%.3f\n", (b.QuadPart-a.QuadPart)*1000.0/hz.QuadPart);
    }
    if (!SwapBuffers(dc)) { puts("SwapBuffers FAIL"); ok = 0; }
    else if (argc > 1 && !strcmp(argv[1], "hold")) { puts("present ok"); Sleep(4000); }
    wglMakeCurrent(NULL, NULL);
    wglDeleteContext(ctx);
    ReleaseDC(w, dc);
    DestroyWindow(w);
    return !ok;
}
