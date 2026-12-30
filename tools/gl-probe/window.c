// SPDX-License-Identifier: MIT
// 编译：i686-w64-mingw32-gcc -O1 -static window.c -o window.exe -lopengl32 -lgdi32 -luser32（64 位的换 x86_64-）
// 真开窗口看的：四角四种颜色、中间一条会动的白线，自己走「开着、改大、改小、最小化、还原」五步，每步几秒（参数，默认 3）。
// 每步打一行客户区多大、画了几帧、最后一帧背面的四角对不对；画面本身由外面截图来看
#include <windows.h>
#include <GL/gl.h>
#include <stdio.h>
#include <stdlib.h>
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcA(w, m, a, b); }
static void block(int x, int y, int w, int h, float r, float g, float b) { glScissor(x, y, w, h); glClearColor(r, g, b, 1); glClear(GL_COLOR_BUFFER_BIT); }
static unsigned at(int x, int y) { unsigned char p[4] = {0}; glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p); return p[0] << 16 | p[1] << 8 | p[2]; }
int main(int argc, char **argv) {
    int seconds = argc > 1 ? atoi(argv[1]) : 3; setvbuf(stdout, 0, _IONBF, 0);
    /* ADR 0331：加 mixed 只切建窗线程。 */
    if (argc > 2 && !strcmp(argv[2], "mixed") &&
        !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 2;
    WNDCLASSA c = {CS_OWNDC, proc, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "glw"}; RegisterClassA(&c);
    HWND w = CreateWindowA("glw", "gl window", WS_OVERLAPPEDWINDOW, 120, 120, 420, 340, 0, 0, c.hInstance, 0);
    ShowWindow(w, SW_SHOWNOACTIVATE); HDC dc = GetDC(w);
    PIXELFORMATDESCRIPTOR d = {sizeof d, 1, PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, PFD_TYPE_RGBA, 32};
    SetPixelFormat(dc, ChoosePixelFormat(dc, &d), &d); HGLRC rc = wglCreateContext(dc); wglMakeCurrent(dc, rc);
    static const char *names[] = {"open", "larger", "smaller", "minimized", "restored"};
    for (int s = 0; s < 5; s++) {
        if (s == 1) SetWindowPos(w, 0, 0, 0, 700, 520, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        if (s == 2) SetWindowPos(w, 0, 0, 0, 360, 260, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        if (s == 3) ShowWindow(w, SW_SHOWMINNOACTIVE);
        if (s == 4) ShowWindow(w, SW_SHOWNOACTIVATE);
        printf("%s begin\n", names[s]);
        int frames = 0, good = 0; RECT r = {0}; DWORD t = GetTickCount();
        while (GetTickCount() - t < (DWORD)seconds * 1000) {
            MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
            GetClientRect(w, &r); int x = r.right, y = r.bottom, u = x / 2, v = y / 2;
            glViewport(0, 0, x, y); glEnable(GL_SCISSOR_TEST);
            block(0, v, u, y - v, 1, 0, 0); block(u, v, x - u, y - v, 0, 1, 0); block(0, 0, u, v, 0, 0, 1); block(u, 0, x - u, v, 1, 1, 0);
            if (x) block((GetTickCount() / 8) % x, 0, 2, y, 1, 1, 1);
            good += x && at(1, y - 2) == 0xff0000 && at(x - 2, y - 2) == 0x00ff00 && at(1, 1) == 0x0000ff && at(x - 2, 1) == 0xffff00;
            SwapBuffers(dc); frames++;
        }
        printf("%s client=%ldx%ld info_frames=%d mostly_good=%d err=%x\n", names[s], r.right, r.bottom, frames, good * 10 >= frames * 8, glGetError());
    }
    printf("done\n"); return 0;
}
