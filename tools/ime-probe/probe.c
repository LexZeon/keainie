/* 输入法探针（MIT，Keainie）：看 Mac 的输入法（比如系统自带的拼音）在 Wine 程序里能不能打中文（B95）。
 *
 * 用法：ime-probe.exe <模式> [秒数=20]
 *   edit     标准编辑框（记事本、安装程序那种）
 *   custom   自己画光标、自己收组字消息，并告诉输入法光标在哪（浏览器、游戏聊天框那种）
 *   plain    什么输入法消息都不处理，只收 WM_CHAR（老程序）
 *   off      用 ImmAssociateContext 关掉输入法（多数游戏在不打字的时候这样做）
 *   comp     像 custom，但得到焦点时就用 ImmSetCompositionWindow 报位置，不等组字开始
 *   cand     只用 ImmSetCandidateWindow 报位置
 *   caret    只用系统光标报位置，光标建好、移动过，但从不显示（自己画光标的程序常这样）
 * 窗口开着时由人或者自动化工具按键。每条有关的消息打一行，结束时打：
 *   text=<收到的文字>            UTF-8
 *   chars=N process=N raw=N      WM_CHAR 条数；被输入法吃掉的按键；原样收到的字母键
 *   caret=x,y                    光标在屏幕上的位置（Windows 坐标，像素），和候选窗口的位置比
 * 只打印按到这个窗口里的键，不碰别的窗口。 */
#include <windows.h>
#include <imm.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static HWND edit;
static WNDPROC edit_proc;
static enum { EDIT, CUSTOM, PLAIN, OFF, COMP, CAND, CARET } mode;
static const WCHAR *const names[] = {L"edit", L"custom", L"plain", L"off", L"comp", L"cand", L"caret"};
static int custom, chars, processed, raw;
static WCHAR text[1024];
static POINT caret = {40, 60};

static void put(const char *label, const WCHAR *s)
{
    char buf[4096];
    WideCharToMultiByte(CP_UTF8, 0, s, -1, buf, sizeof(buf), NULL, NULL);
    printf("%s%s\n", label, buf);
}

static void append(const WCHAR *s)
{
    if (wcslen(text) + wcslen(s) < ARRAYSIZE(text)) wcscat(text, s);
}

static void comp_string(HIMC imc, DWORD which, const char *label, int keep)
{
    WCHAR buf[512];
    LONG n = ImmGetCompositionStringW(imc, which, buf, sizeof(buf) - sizeof(WCHAR));
    if (n < 0) return;
    buf[n / sizeof(WCHAR)] = 0;
    put(label, buf);
    if (keep) append(buf);
}

static void place_candidates(HWND hwnd)
{
    HIMC imc = ImmGetContext(hwnd);
    COMPOSITIONFORM cf = {0};
    CANDIDATEFORM cand = {0};
    if (!imc) return;
    if (mode != CAND) {
        cf.dwStyle = CFS_POINT;
        cf.ptCurrentPos = caret;
        ImmSetCompositionWindow(imc, &cf);
    }
    if (mode != COMP) {
        cand.dwStyle = CFS_CANDIDATEPOS;
        cand.ptCurrentPos = caret;
        ImmSetCandidateWindow(imc, &cand);
    }
    ImmReleaseContext(hwnd, imc);
}

/* 打印按键和输入法消息；返回 1 表示 custom 模式已经处理，不再往下传 */
static int watch(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    switch (msg) {
    case WM_KEYDOWN:
        if (wp == VK_PROCESSKEY) processed++;
        else if (wp >= 'A' && wp <= 'Z') raw++;
        printf("WM_KEYDOWN vk=0x%02x%s\n", (unsigned)wp, wp == VK_PROCESSKEY ? "（输入法吃掉了）" : "");
        return 0;
    case WM_CHAR: {
        WCHAR s[2] = {(WCHAR)wp, 0};
        chars++;
        if (wp >= 32) { put("WM_CHAR ", s); if (hwnd != edit) append(s); }
        else printf("WM_CHAR 0x%02x\n", (unsigned)wp);
        return 0;
    }
    case WM_IME_STARTCOMPOSITION:
        printf("WM_IME_STARTCOMPOSITION\n");
        if (mode == CUSTOM) place_candidates(hwnd);
        return custom;
    case WM_IME_COMPOSITION:
        printf("WM_IME_COMPOSITION flags=0x%04lx\n", (unsigned long)lp);
        if (custom) {
            HIMC imc = ImmGetContext(hwnd);
            if (!imc) return 0;
            if (lp & GCS_RESULTSTR) comp_string(imc, GCS_RESULTSTR, "  结果 ", 1);
            if (lp & GCS_COMPSTR) comp_string(imc, GCS_COMPSTR, "  组字 ", 0);
            ImmReleaseContext(hwnd, imc);
        }
        return custom;
    case WM_IME_ENDCOMPOSITION:
        printf("WM_IME_ENDCOMPOSITION\n");
        return custom;
    case WM_IME_NOTIFY:
        printf("WM_IME_NOTIFY 0x%x\n", (unsigned)wp);
        return 0;
    case WM_SETFOCUS:
        printf("WM_SETFOCUS\n");
        if (mode == COMP || mode == CAND) place_candidates(hwnd);
        if (mode == CARET) {
            CreateCaret(hwnd, NULL, 2, 20);
            SetCaretPos(caret.x, caret.y);
        }
        return 0;
    case WM_KILLFOCUS: printf("WM_KILLFOCUS\n"); return 0;
    }
    return 0;
}

static LRESULT CALLBACK sub_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    watch(hwnd, msg, wp, lp);
    return CallWindowProcW(edit_proc, hwnd, msg, wp, lp);
}

static LRESULT CALLBACK proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (edit) {
        if (msg == WM_SETFOCUS) SetFocus(edit);
    } else if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT r = {caret.x, caret.y, caret.x + 4, caret.y + 40};
        TextOutW(dc, 40, 10, text, (int)wcslen(text));
        FillRect(dc, &r, GetStockObject(BLACK_BRUSH)); /* 假装的光标 */
        EndPaint(hwnd, &ps);
        return 0;
    } else if (watch(hwnd, msg, wp, lp)) {
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

int wmain(int argc, WCHAR **argv)
{
    const WCHAR *name = argc > 1 ? argv[1] : L"edit";
    DWORD seconds = argc > 2 ? (DWORD)_wtoi(argv[2]) : 20, end;
    WNDCLASSW wc = {0};
    HWND hwnd;
    POINT at;
    MSG msg;

    setvbuf(stdout, NULL, _IONBF, 0);
    for (mode = EDIT; mode < ARRAYSIZE(names) && wcscmp(name, names[mode]); mode++) {}
    if (mode == ARRAYSIZE(names)) {
        fprintf(stderr, "ime-probe.exe edit|custom|plain|off|comp|cand|caret [seconds]\n");
        return 2;
    }
    custom = mode == CUSTOM || mode == COMP || mode == CAND || mode == CARET;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = GetStockObject(WHITE_BRUSH);
    wc.lpszClassName = L"KeainieImeProbe";
    RegisterClassW(&wc);
    hwnd = CreateWindowW(wc.lpszClassName, L"Keainie IME probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 400, 300, 900, 400,
                         NULL, NULL, wc.hInstance, NULL);
    if (mode == EDIT) {
        edit = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL, 20, 40, 800, 50, hwnd, NULL,
                             wc.hInstance, NULL);
        edit_proc = (WNDPROC)SetWindowLongPtrW(edit, GWLP_WNDPROC, (LONG_PTR)sub_proc);
        SetFocus(edit);
    } else {
        SetFocus(hwnd);
        if (mode == OFF) ImmAssociateContext(hwnd, NULL);
    }
    SetForegroundWindow(hwnd);
    put("mode=", name);
    printf("ready foreground=%d\n", GetForegroundWindow() == hwnd);

    end = GetTickCount() + seconds * 1000;
    while ((LONG)(end - GetTickCount()) > 0) {
        MsgWaitForMultipleObjects(0, NULL, FALSE, 50, QS_ALLINPUT);
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if (edit) {
        GetWindowTextW(edit, text, ARRAYSIZE(text));
        GetCaretPos(&at);
        ClientToScreen(edit, &at);
    } else {
        at = caret;
        ClientToScreen(hwnd, &at);
    }
    put("text=", text);
    printf("chars=%d process=%d raw=%d\n", chars, processed, raw);
    printf("caret=%ld,%ld\n", at.x, at.y);
    return 0;
}
