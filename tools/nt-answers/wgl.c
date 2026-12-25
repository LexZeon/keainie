// SPDX-License-Identifier: MIT
// OpenGL 的窗口这一头（wgl）：单缓冲的什么时候看得见、窗口没了以后答什么、两个上下文画一扇窗口、换的不是这条线程在画的窗口、
// 带着当前上下文退出的线程、整个屏幕的 DC、比一张贴图还宽的窗口。看得见没有拿 GetPixel(GetDC(0)) 数屏幕上的点。
//   x86_64-w64-mingw32-gcc -O1 -static -o wgl.exe wgl.c -lopengl32 -lgdi32 -luser32        （32 位换 i686-w64-mingw32-gcc）
#include <windows.h>
#include <GL/gl.h>
#include <stdio.h>

static void pump(void) { MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static HWND open_at(int x, int y, int w, int h) {
    HWND hwnd = CreateWindowExA(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "keainie-gl", "gl", WS_POPUP | WS_VISIBLE, x, y, w, h, 0, 0, GetModuleHandleA(0), 0);
    pump();
    return hwnd;
}
static int format(HDC dc, int flags) {
    PIXELFORMATDESCRIPTOR p = {sizeof p, 1, PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | flags, PFD_TYPE_RGBA, 32};
    p.cDepthBits = 24;
    return SetPixelFormat(dc, ChoosePixelFormat(dc, &p), &p);
}
static void paint(unsigned rgb) {
    glClearColor((rgb >> 16 & 255) / 255.0f, (rgb >> 8 & 255) / 255.0f, (rgb & 255) / 255.0f, 1);
    glClear(GL_COLOR_BUFFER_BIT);
}
// 屏幕上这一点是不是 want：画面要一小会儿才到，等到了就答，两秒还不是的答最后看到的
static const char *seen(int x, int y, unsigned want) {
    static char text[4][32]; static int at; char *out = text[at++ & 3];
    unsigned c = 0;
    for (int i = 0; i < 100; i++) {
        HDC screen = GetDC(0); COLORREF p = GetPixel(screen, x, y); ReleaseDC(0, screen);
        c = GetRValue(p) << 16 | GetGValue(p) << 8 | GetBValue(p);
        if (c == want) break;
        pump(); Sleep(20);
    }
    sprintf(out, "%06x", c);
    return c == want ? strcpy(out, "看得见") : out;
}
static unsigned back(void) {
    unsigned char p[4] = {0};
    glReadPixels(5, 5, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
    return p[0] << 16 | p[1] << 8 | p[2];
}

static void single(void) {
    static const char *how[] = {"glFlush", "glFinish", "SwapBuffers", "放下上下文"};
    for (int i = 0; i < 4; i++) {
        HWND w = open_at(100, 100, 120, 80); HDC dc = GetDC(w);
        int set = format(dc, 0); PIXELFORMATDESCRIPTOR p;
        DescribePixelFormat(dc, GetPixelFormat(dc), sizeof p, &p);
        HGLRC c = wglCreateContext(dc); wglMakeCurrent(dc, c);
        paint(0x00ff00);
        if (i == 0) glFlush(); else if (i == 1) glFinish(); else if (i == 2) SwapBuffers(dc); else wglMakeCurrent(0, 0);
        printf("single %s：设格式 %d 有背面 %d %s\n", how[i], set, !!(p.dwFlags & PFD_DOUBLEBUFFER), seen(150, 140, 0x00ff00));
        wglMakeCurrent(0, 0); wglDeleteContext(c); DestroyWindow(w); pump();
    }
}

static HANDLE drawing;
static DWORD WINAPI painter(void *window) {
    HDC dc = GetDC(window); HGLRC c = wglCreateContext(dc);
    wglMakeCurrent(dc, c);
    unsigned long n = 0;
    do { paint(0x808080); if (++n == 3) SetEvent(drawing); } while (SwapBuffers(dc));
    DWORD error = GetLastError();
    wglMakeCurrent(0, 0); wglDeleteContext(c);
    return error;
}
static void gone(void) {
    HWND w = open_at(100, 100, 120, 80); HDC dc = GetDC(w);
    SetLastError(0); int number = GetPixelFormat(dc);
    printf("gone 没设过格式：GetPixelFormat %d 错误码 %lu\n", number, GetLastError());
    format(dc, PFD_DOUBLEBUFFER);
    HGLRC c = wglCreateContext(dc); wglMakeCurrent(dc, c);
    paint(0x123456); SwapBuffers(dc);
    printf("gone 开着：有格式 %d 是这扇 %d\n", GetPixelFormat(dc) != 0, WindowFromDC(dc) == w);
    DestroyWindow(w); pump();
    printf("gone 关了：WindowFromDC %d\n", WindowFromDC(dc) != 0);
    SetLastError(0); int r = GetPixelFormat(dc); printf("gone GetPixelFormat %d 错误码 %lu\n", r, GetLastError());
    SetLastError(0); r = SwapBuffers(dc); printf("gone SwapBuffers %d 错误码 %lu\n", r, GetLastError());
    // 这两个的错误码看 DC 收到哪一步：同一份程序 64 位的一回答 2000、2004，32 位的一回答 6、6，所以只问有没有
    SetLastError(0); HGLRC other = wglCreateContext(dc); printf("gone wglCreateContext %d 有错误码 %d\n", other != 0, GetLastError() != 0);
    SetLastError(0); r = wglMakeCurrent(dc, c); printf("gone wglMakeCurrent %d 有错误码 %d\n", r, GetLastError() != 0);
    SetLastError(0); r = wglMakeCurrent(0, 0); printf("gone 放下 %d\n", r);
    r = wglDeleteContext(c); printf("gone 删上下文 %d\n", r);
    for (int i = 0; i < 2; i++) {
        w = open_at(100, 100, 120, 80); dc = GetDC(w); format(dc, PFD_DOUBLEBUFFER);
        drawing = CreateEventA(0, 0, 0, 0);
        HANDLE t = CreateThread(0, 0, painter, w, 0, 0); DWORD code = 0;
        WaitForSingleObject(drawing, 5000);
        DestroyWindow(w);
        DWORD wait = WaitForSingleObject(t, 5000); GetExitCodeThread(t, &code);
        printf("gone 一直换画面的线程：等 %lu，SwapBuffers 失败的错误码 %lu\n", wait, code);
    }
}

static void two(void) {
    HWND w = open_at(100, 100, 120, 80); HDC dc = GetDC(w); format(dc, PFD_DOUBLEBUFFER);
    HGLRC a = wglCreateContext(dc), b = wglCreateContext(dc);
    static const unsigned colors[] = {0xff0000, 0x0000ff, 0x00ff00, 0xff00ff, 0x00ffff};
    for (int i = 0; i < 5; i++) {
        wglMakeCurrent(dc, i & 1 ? b : a); paint(colors[i]); int r = SwapBuffers(dc);
        printf("two 第 %d 次，第 %d 个上下文：%d %s\n", i, i & 1, r, seen(150, 140, colors[i]));
    }
    wglMakeCurrent(dc, a); wglDeleteContext(b);
    paint(0xffff00); SwapBuffers(dc);
    printf("two 删掉另一个以后：%s\n", seen(150, 140, 0xffff00));
    wglMakeCurrent(0, 0); wglDeleteContext(a); DestroyWindow(w); pump();
}

static HANDLE painted, finish; static HWND shown;
static DWORD WINAPI holder(void *context) {
    HDC dc = GetDC(shown); wglMakeCurrent(dc, context); paint(0x4080c0); glFinish(); SetEvent(painted);
    WaitForSingleObject(finish, 10000); wglMakeCurrent(0, 0);
    return 0;
}
static DWORD WINAPI swapper(void *window) { HDC dc = GetDC(window); return SwapBuffers(dc); }
static void elsewhere(void) {
    HWND w1 = open_at(100, 100, 120, 80), w2 = open_at(300, 100, 120, 80), w3 = open_at(500, 100, 120, 80);
    HDC d1 = GetDC(w1), d2 = GetDC(w2), d3 = GetDC(w3);
    format(d1, PFD_DOUBLEBUFFER); format(d2, PFD_DOUBLEBUFFER); format(d3, PFD_DOUBLEBUFFER);
    HGLRC c = wglCreateContext(d1);
    wglMakeCurrent(d1, c); paint(0xc00000); wglMakeCurrent(d2, c); paint(0x00c000);
    SetLastError(0); int r = SwapBuffers(d1);
    printf("elsewhere 上下文切去画别的窗口了：%d %s\n", r, seen(150, 140, 0xc00000));
    r = SwapBuffers(d2); printf("elsewhere 正画着的：%d %s\n", r, seen(350, 140, 0x00c000));
    paint(0x0000c0); wglMakeCurrent(0, 0);
    r = SwapBuffers(d2); printf("elsewhere 放下以后换：%d %s\n", r, seen(350, 140, 0x0000c0));
    SetLastError(0); r = SwapBuffers(d3); printf("elsewhere 从来没画过的：%d 有错误码 %d\n", r, GetLastError() != 0);
    // 另一条没有上下文的线程换：上下文放下了的
    wglMakeCurrent(d1, c); paint(0x204060); glFinish(); wglMakeCurrent(0, 0);
    HANDLE t = CreateThread(0, 0, swapper, w1, 0, 0); DWORD code = 99;
    WaitForSingleObject(t, 5000); GetExitCodeThread(t, &code);
    printf("elsewhere 别的线程替着换：%lu %s\n", code, seen(150, 140, 0x204060));
    // 有别的当前上下文的线程换一扇它自己没画过的
    HGLRC e = wglCreateContext(d3); wglMakeCurrent(d3, e); paint(0x606060);
    HGLRC f = wglCreateContext(d1); wglMakeCurrent(d1, f); paint(0xa0b0c0); wglMakeCurrent(d3, e);
    r = SwapBuffers(d1); printf("elsewhere 手里是别的上下文：%d %s\n", r, seen(150, 140, 0xa0b0c0));
    r = back(); printf("elsewhere 换完手里的还是原来那个：%06x\n", r);
    wglMakeCurrent(0, 0); wglDeleteContext(e); wglDeleteContext(f);
    // 上下文正在别的线程手里
    painted = CreateEventA(0, 0, 0, 0); finish = CreateEventA(0, 0, 0, 0); shown = w2;
    t = CreateThread(0, 0, holder, c, 0, 0); WaitForSingleObject(painted, 5000);
    r = SwapBuffers(d2); printf("elsewhere 上下文在别的线程手里：%d %s\n", r, seen(350, 140, 0x4080c0));
    SetEvent(finish); WaitForSingleObject(t, 5000);
    wglDeleteContext(c); DestroyWindow(w1); DestroyWindow(w2); DestroyWindow(w3); pump();
}

static HWND kept;
static DWORD WINAPI leaver(void *context) { HDC dc = GetDC(kept); wglMakeCurrent(dc, context); paint(0x112233); glFinish(); return 0; }
static void leaving(void) {
    kept = open_at(100, 100, 120, 80); HDC dc = GetDC(kept); format(dc, PFD_DOUBLEBUFFER);
    for (int i = 0; i < 2; i++) {
        HGLRC c = wglCreateContext(dc); HANDLE t = CreateThread(0, 0, leaver, c, 0, 0);
        WaitForSingleObject(t, 5000);
        SetLastError(0);
        if (i == 0) {
            int r = wglMakeCurrent(dc, c); DWORD error = GetLastError();
            printf("leaving 带着上下文退出的线程，别的线程接着用：%d 错误码 %lu 里面是 %06x\n", r, error, r ? back() : 0);
            wglMakeCurrent(0, 0);
        }
        SetLastError(0); int r = wglDeleteContext(c); DWORD error = GetLastError();
        printf("leaving 删掉：%d 错误码 %lu\n", r, error);
    }
    DestroyWindow(kept); pump();
}

static void whole(void) {
    for (int i = 0; i < 2; i++) {
        HWND desktop = i ? GetDesktopWindow() : 0; HDC dc = GetDC(desktop); int v[4] = {-1, -1, -1, -1};
        int set = format(dc, PFD_DOUBLEBUFFER); HGLRC c = wglCreateContext(dc); int r = wglMakeCurrent(dc, c);
        glGetIntegerv(GL_VIEWPORT, v); paint(0x00ff00); unsigned p = back(), error = glGetError();
        printf("whole %s：%d %d 视口是屏幕那么大 %d 读回 %06x 错误码 %u\n", i ? "桌面窗口" : "GetDC(0)", set, r,
               v[0] == 0 && v[1] == 0 && v[2] == GetSystemMetrics(SM_CXSCREEN) && v[3] == GetSystemMetrics(SM_CYSCREEN), p, error);
        wglMakeCurrent(0, 0); wglDeleteContext(c); ReleaseDC(desktop, dc);
    }
}

static void wide(void) {
    HWND w = open_at(0, 0, 17000, 50); HDC dc = GetDC(w); RECT r; GetClientRect(w, &r);
    int set = format(dc, PFD_DOUBLEBUFFER); HGLRC c = wglCreateContext(dc); int made = wglMakeCurrent(dc, c);
    paint(0x00ff00); unsigned p = back(), error = glGetError(); int swapped = SwapBuffers(dc);
    printf("wide %ldx%ld：%d %d 读回 %06x 错误码 %u 换 %d %s\n", r.right, r.bottom, set, made, p, error, swapped, seen(50, 25, 0x00ff00));
    wglMakeCurrent(0, 0); wglDeleteContext(c); DestroyWindow(w); pump();
}

int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    WNDCLASSA k = {CS_OWNDC, DefWindowProcA, 0, 0, GetModuleHandleA(0), 0, LoadCursorA(0, IDC_ARROW), 0, 0, "keainie-gl"};
    RegisterClassA(&k);
    single(); gone(); two(); elsewhere(); leaving(); whole(); wide();
    puts("done");
    return 0;
}
