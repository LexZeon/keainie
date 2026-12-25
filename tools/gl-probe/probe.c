// SPDX-License-Identifier: MIT
// 编译：i686-w64-mingw32-gcc -O1 -static probe.c -lopengl32 -lgdi32 -luser32（64 位的换 x86_64-）
// OpenGL 小题：清屏、固定功能的三角形、SwapBuffers、读回、4.1 核心上下文、映射缓冲、改窗口大小。不出声、不碰别的
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <GL/gl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef HGLRC (WINAPI *CreateAttribs)(HDC, HGLRC, const int *);
typedef void (APIENTRY *GenBuffers)(GLsizei, GLuint *); typedef void (APIENTRY *BindBuffer)(GLenum, GLuint);
typedef void (APIENTRY *BufferData)(GLenum, ptrdiff_t, const void *, GLenum);
typedef void *(APIENTRY *MapBuffer)(GLenum, GLenum); typedef GLboolean (APIENTRY *UnmapBuffer)(GLenum);
typedef BOOL (WINAPI *SwapInterval)(int); typedef int (WINAPI *GetInterval)(void);
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcA(w, m, a, b); }
static void pixel(const char *name, int x, int y) {
    unsigned char p[4] = {9, 9, 9, 9}; glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
    printf("%s=%02x%02x%02x%02x\n", name, p[0], p[1], p[2], p[3]);
}
int main(int argc, char **argv) {
    int seconds = argc > 1 ? atoi(argv[1]) : 0;
    setvbuf(stdout, 0, _IONBF, 0);
    WNDCLASSA c = {CS_OWNDC, proc, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "gl"}; RegisterClassA(&c);
    HWND w = CreateWindowA("gl", "gl", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 420, 340, 0, 0, c.hInstance, 0);
    HDC dc = GetDC(w); RECT r; GetClientRect(w, &r);
    PIXELFORMATDESCRIPTOR d = {sizeof d, 1, PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, PFD_TYPE_RGBA, 32};
    d.cDepthBits = 24; d.cStencilBits = 8;
    HGLRC none = wglCreateContext(dc); printf("before_format=%d err=%lu\n", !!none, GetLastError());
    int f = ChoosePixelFormat(dc, &d); PIXELFORMATDESCRIPTOR got = {0}; int n = DescribePixelFormat(dc, f, sizeof got, &got);
    printf("format ok=%d count_ok=%d color=%d depth=%d stencil=%d double=%d\n", f > 0, n > 0, got.cColorBits, got.cDepthBits, got.cStencilBits, !!(got.dwFlags & PFD_DOUBLEBUFFER));
    printf("set=%d", SetPixelFormat(dc, f, &got)); printf(" again=%d get=%d\n", SetPixelFormat(dc, f, &got), GetPixelFormat(dc) == f);
    HGLRC rc = wglCreateContext(dc); printf("context=%d current=%d\n", !!rc, wglMakeCurrent(dc, rc));
    printf("info_version=%s\ninfo_renderer=%s\n", (const char *)glGetString(GL_VERSION), (const char *)glGetString(GL_RENDERER));
    GLint v[4]; glGetIntegerv(GL_VIEWPORT, v); printf("viewport_is_client=%d\n", v[0] == 0 && v[1] == 0 && v[2] == r.right && v[3] == r.bottom);
    GLint b; glGetIntegerv(GL_DRAW_BUFFER, &b); printf("draw_buffer=%x\n", b);
    SwapInterval si = (SwapInterval)wglGetProcAddress("wglSwapIntervalEXT"); GetInterval gi = (GetInterval)wglGetProcAddress("wglGetSwapIntervalEXT");
    if (si && gi) printf("interval=%d", gi()), printf(" set0=%d now=%d\n", si(0), gi());
    int frames = 0; DWORD t = GetTickCount();
    do {
        MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        glClearColor(0.2f, 0.4f, 0.6f, 1); glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glBegin(GL_TRIANGLES);
        glColor3f(1, 0, 0); glVertex3f(-0.8f, -0.8f, 0); glColor3f(0, 1, 0); glVertex3f(0.8f, -0.8f, 0); glColor3f(0, 0, 1); glVertex3f(0, 0.8f, 0);
        glColor3f(1, 1, 1); glVertex3f(-0.8f, -0.8f, 0.5f); glVertex3f(0.8f, -0.8f, 0.5f); glVertex3f(0, 0.8f, 0.5f);
        glEnd();
        if (!frames) { pixel("corner", 2, 2); pixel("top", r.right / 2, r.bottom * 88 / 100); printf("err=%x\n", glGetError()); }
        if (!SwapBuffers(dc)) { printf("swap failed %lu\n", GetLastError()); break; }
        frames++;
    } while (GetTickCount() - t < (DWORD)seconds * 1000);
    glFinish(); t = GetTickCount() - t; if (seconds) printf("info_fps=%.1f\n", frames * 1000.0 / t);
    GenBuffers gen = (GenBuffers)wglGetProcAddress("glGenBuffers"); BindBuffer bind = (BindBuffer)wglGetProcAddress("glBindBuffer");
    BufferData data = (BufferData)wglGetProcAddress("glBufferData"); MapBuffer map = (MapBuffer)wglGetProcAddress("glMapBuffer");
    UnmapBuffer unmap = (UnmapBuffer)wglGetProcAddress("glUnmapBuffer");
    if (gen && bind && data && map && unmap) {
        GLuint name; gen(1, &name); bind(0x8892, name); data(0x8892, 4096, 0, 0x88E8);
        unsigned *p = map(0x8892, 0x88B9); printf("map=%d", !!p); if (p) p[0] = 0x12345678, p[1023] = 0x9abcdef0; printf(" unmap=%d", unmap(0x8892));
        p = map(0x8892, 0x88B8); printf(" kept=%d\n", p && p[0] == 0x12345678 && p[1023] == 0x9abcdef0); unmap(0x8892); bind(0x8892, 0);
    } else printf("no buffers\n");
    SetWindowPos(w, 0, 0, 0, 300, 260, SWP_NOMOVE | SWP_NOZORDER); GetClientRect(w, &r);
    glViewport(0, 0, r.right, r.bottom); glClearColor(1, 0.5f, 0, 1); glClear(GL_COLOR_BUFFER_BIT); pixel("resized", r.right - 1, r.bottom - 1);
    CreateAttribs ca = (CreateAttribs)wglGetProcAddress("wglCreateContextAttribsARB");
    int a41[] = {0x2091, 4, 0x2092, 1, 0x9126, 1, 0}, a99[] = {0x2091, 9, 0x2092, 9, 0};
    HGLRC core = ca ? ca(dc, 0, a41) : 0; printf("core41=%d", !!core);
    if (core) { wglMakeCurrent(dc, core); const char *s = (const char *)glGetString(GL_VERSION); printf(" ge41=%d\n", s && (s[0] > '4' || (s[0] == '4' && s[2] >= '1')));
        glClearColor(0, 1, 0, 1); glClear(GL_COLOR_BUFFER_BIT); pixel("core", 1, 1); SwapBuffers(dc); }
    printf("v99=%d\n", ca && ca(dc, 0, a99));
    printf("release=%d delete=%d\n", wglMakeCurrent(0, 0), wglDeleteContext(rc)); if (core) wglDeleteContext(core);
    printf("done\n"); return 0;
}
