/* SPDX-License-Identifier: MIT
 * 连着快打字，一个都不能丢：窗口照 SDL2 的收法（每帧把 PeekMessage 取空、TranslateMessage、DispatchMessage，另收原始输入），
 * 另一条线程一毫秒一个地送，数收到几个 WM_KEYDOWN、WM_CHAR、WM_KEYUP、WM_INPUT，次序对不对。
 * 据微软「SendInput」「TranslateMessage」「WM_CHAR」「About Keyboard Input」。
 * 带参数 stage：不自己送，等外面（底座的台子）送，回车结束。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const char text[] = "thequickbrownfoxjumpsoverthelazydogscanscanscanscan0123456789the quick brown fox";
static char down[400], got[400], up[400], raw_down[400], raw_up[400];
static int downs, gots, ups, raw_downs, raw_ups, prev, done, gap = 1, hold;
static HWND window;

static void add(char *s, int *n, int c)
{
    if (*n < 399) s[(*n)++] = (char)c, s[*n] = 0;
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_KEYDOWN) {
        if (lp >> 30 & 1) ++prev;
        if (wp == VK_RETURN) done = 1;
        else add(down, &downs, (int)wp);
        return 0;
    }
    if (m == WM_KEYUP) return wp == VK_RETURN ? 0 : (add(up, &ups, (int)wp), 0);
    if (m == WM_CHAR) return wp == '\r' ? 0 : (add(got, &gots, (int)wp), 0);
    if (m == WM_INPUT) {
        RAWINPUT r;
        UINT size = sizeof r;
        if ((int)GetRawInputData((HRAWINPUT)lp, RID_INPUT, &r, &size, sizeof(RAWINPUTHEADER)) > 0 && r.header.dwType == RIM_TYPEKEYBOARD && r.data.keyboard.VKey != VK_RETURN)
            r.data.keyboard.Flags & RI_KEY_BREAK ? add(raw_up, &raw_ups, r.data.keyboard.VKey) : add(raw_down, &raw_downs, r.data.keyboard.VKey);
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI sender(void *unused)
{
    (void)unused;
    for (const char *p = text;; ++p) {
        INPUT in[2] = {{.type = INPUT_KEYBOARD}, {.type = INPUT_KEYBOARD}};
        WORD vk = *p ? (WORD)(*p >= 'a' ? *p - 32 : *p) : VK_RETURN;
        for (int i = 0; i < 2; ++i) in[i].ki.wVk = vk, in[i].ki.wScan = (WORD)MapVirtualKeyW(vk, MAPVK_VK_TO_VSC), in[i].ki.dwFlags = i ? KEYEVENTF_KEYUP : 0;
        if (!hold) SendInput(2, in, sizeof *in);
        else SendInput(1, in, sizeof *in), Sleep(hold), SendInput(1, in + 1, sizeof *in);
        if (!*p) return 0;
        if (gap) Sleep(gap);
    }
}

static int same(const char *got_text, int n, int fold)
{
    int len = (int)strlen(text);
    if (n != len) return 0;
    for (int i = 0; i < len; ++i)
        if (got_text[i] != (fold && text[i] >= 'a' ? text[i] - 32 : text[i])) return 0;
    return 1;
}

static void round_of(const char *name, int frame, int raw, int stage)
{
    downs = gots = ups = raw_downs = raw_ups = prev = done = 0;
    *down = *got = *up = *raw_down = *raw_up = 0;
    RAWINPUTDEVICE d = {1, 6, raw ? 0 : RIDEV_REMOVE, raw ? window : NULL};
    RegisterRawInputDevices(&d, 1, sizeof d);
    HANDLE t = stage ? NULL : CreateThread(NULL, 0, sender, NULL, 0, NULL);
    DWORD end = GetTickCount() + 20000;
    MSG m;
    while (!done && (int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m);
        if (frame) Sleep(frame);
    }
    if (t) WaitForSingleObject(t, 5000), CloseHandle(t);
    for (int i = 0; i < 20; ++i, Sleep(5))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m);
    if (stage) printf("%s\tdown [%s] char [%s] up %d repeat %d raw %d %d\n", name, down, got, ups, prev, raw_downs, raw_ups);
    else {
        printf("%s\tdown %d %s char %d %s up %d %s repeat %d", name, downs, same(down, downs, 1) ? "in order" : down, gots, same(got, gots, 0) ? "in order" : got, ups, same(up, ups, 1) ? "in order" : up, prev);
        if (raw) printf(" raw %d %s %d %s", raw_downs, same(raw_down, raw_downs, 1) ? "in order" : raw_down, raw_ups, same(raw_up, raw_ups, 1) ? "in order" : raw_up);
        printf("\n");
    }
    fflush(stdout);
}

int main(int argc, char **argv)
{
    int stage = argc > 1 && !strcmp(argv[1], "stage");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"fasttype"};
    RegisterClassW(&c);
    window = CreateWindowW(L"fasttype", L"fasttype", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL, NULL, c.hInstance, NULL);
    SetForegroundWindow(window), SetFocus(window);
    if (stage) {
        printf("ready\n"), fflush(stdout);
        round_of("stage", 16, 0, 1);
        round_of("stage_raw", 16, 1, 1);
        return 0;
    }
    static const struct { const char *name; int frame, gap, hold, raw; } way[] = {
        {"busy", 0, 1, 0, 0}, {"frame", 16, 1, 0, 0}, {"frame_raw", 16, 1, 0, 1}, {"burst", 16, 0, 0, 0}, {"burst_raw", 16, 0, 0, 1}, {"slow_frame", 100, 1, 0, 0}, {"held", 16, 1, 3, 0}, {"held_raw", 16, 1, 3, 1},
    };
    for (int i = 0; i < (int)ARRAYSIZE(way); ++i) gap = way[i].gap, hold = way[i].hold, round_of(way[i].name, way[i].frame, way[i].raw, 0);
    return 0;
}
