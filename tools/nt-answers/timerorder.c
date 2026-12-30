// SPDX-License-Identifier: MIT
// 据微软 SetTimer、KillTimer、PeekMessageW（PM_QS_*）。几个都到点了先给哪个：先后设的、到点先后不同的、
// 重设过的、撤了再设的、线程自己的、别的窗口的；一回只取一个、每回都又到点时轮不轮得到别的。
// 再问 PM_QS_* 只要一种时，投递的、计时器的各拿不拿得到。只用隐藏的消息窗口。库：-luser32
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND a, b;
static UINT_PTR own;

static void show(const MSG *m)
{
    if (m->message == WM_TIMER)
        printf(" %c%u", m->hwnd == a ? 'a' : m->hwnd == b ? 'b' : m->hwnd ? '?' : 't',
               !m->hwnd && m->wParam == own ? 0 : (unsigned)m->wParam);
    else printf(" m%x", m->message);
}

static void drain(int most)
{
    MSG m;
    for (int i = 0; i < most && PeekMessageW(&m, NULL, 0, 0, PM_REMOVE); i++) show(&m);
}

static void clear(void)
{
    MSG m;
    for (UINT_PTR i = 1; i <= 5; i++) { KillTimer(a, i); KillTimer(b, i); }
    if (own) KillTimer(NULL, own);
    own = 0;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
    puts("");
}

int main(int argc, char **argv)
{
    int near_too = argc > 1 && !strcmp(argv[1], "--near");
    HINSTANCE inst = GetModuleHandleW(NULL);
    a = CreateWindowW(L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, inst, NULL);
    b = CreateWindowW(L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, inst, NULL);
    if (!a || !b) return 1;

    printf("TO/same");
    for (int i = 1; i <= 4; i++) SetTimer(a, i, 400, NULL);
    Sleep(500); drain(9); clear();

    printf("TO/due");
    SetTimer(a, 1, 420, NULL); SetTimer(a, 2, 460, NULL); SetTimer(a, 3, 400, NULL); SetTimer(a, 4, 440, NULL);
    Sleep(560); drain(9); clear();

    printf("TO/seen");
    SetTimer(a, 1, 1000, NULL); SetTimer(a, 2, 1200, NULL);
    Sleep(1100); printf(" %x", HIWORD(GetQueueStatus(QS_TIMER)) & QS_TIMER);
    Sleep(200); drain(9); clear();

    printf("TO/again");
    for (int i = 1; i <= 3; i++) SetTimer(a, i, 400, NULL);
    SetTimer(a, 1, 350, NULL);
    Sleep(500); drain(9); clear();

    printf("TO/again_same");
    for (int i = 1; i <= 3; i++) SetTimer(a, i, 400, NULL);
    SetTimer(a, 1, 400, NULL);
    Sleep(500); drain(9); clear();

    // 差几毫秒算不算同时到点：--near 才问，各跑几回
    for (int gap = 1; near_too && gap <= 16; gap *= 2) {
        printf("TO/near_%d", gap);
        for (int k = 0; k < 6; k++) {
            SetTimer(a, 1, 100, NULL); SetTimer(a, 2, 100 + gap, NULL);
            Sleep(200); drain(9);
            KillTimer(a, 1); KillTimer(a, 2);
        }
        clear();
        printf("TO/apart_%d", gap);
        for (int k = 0; k < 6; k++) {
            LARGE_INTEGER from, now, rate;
            QueryPerformanceFrequency(&rate); QueryPerformanceCounter(&from);
            SetTimer(a, 1, 100, NULL);
            do QueryPerformanceCounter(&now); while ((now.QuadPart - from.QuadPart) * 1000 < rate.QuadPart * gap);
            SetTimer(a, 2, 100, NULL);
            Sleep(200); drain(9);
            KillTimer(a, 1); KillTimer(a, 2);
        }
        clear();
    }

    printf("TO/killed");
    for (int i = 1; i <= 3; i++) SetTimer(a, i, 400, NULL);
    KillTimer(a, 1); SetTimer(a, 1, 400, NULL); KillTimer(a, 2);
    Sleep(500); drain(9); clear();

    printf("TO/windows");
    SetTimer(a, 1, 400, NULL); own = SetTimer(NULL, 0, 400, NULL); SetTimer(b, 2, 400, NULL); SetTimer(a, 3, 400, NULL);
    Sleep(500); drain(9); clear();

    printf("TO/only_a");
    SetTimer(a, 1, 400, NULL); SetTimer(b, 2, 400, NULL); SetTimer(a, 3, 400, NULL);
    Sleep(500);
    MSG m;
    while (PeekMessageW(&m, a, 0, 0, PM_REMOVE)) show(&m);
    printf(" |"); drain(9); clear();

    // 每取一个就睡到都又到点：后设的一直占着，还是轮着来
    printf("TO/turns");
    for (int i = 1; i <= 3; i++) SetTimer(a, i, 50, NULL);
    for (int i = 0; i < 9; i++) { Sleep(120); drain(1); }
    clear();
    printf("TO/turns_two");
    for (int i = 1; i <= 3; i++) SetTimer(a, i, 50, NULL);
    for (int i = 0; i < 6; i++) { Sleep(120); drain(2); }
    clear();
    printf("TO/turns_rates");
    SetTimer(a, 1, 50, NULL); SetTimer(a, 2, 300, NULL); SetTimer(a, 3, 100, NULL);
    for (int i = 0; i < 6; i++) { Sleep(400); drain(1); }
    clear();

    // 到点很久才取（看）的，下一回从到点那刻算还是从取走那刻算：和新设的比先后
    printf("TO/anchor");
    SetTimer(a, 1, 400, NULL); Sleep(600); drain(1);
    SetTimer(a, 2, 300, NULL); Sleep(500); drain(9); clear();
    printf("TO/anchor_look");
    SetTimer(a, 1, 400, NULL); Sleep(600);
    if (PeekMessageW(&m, a, WM_TIMER, WM_TIMER, PM_NOREMOVE)) show(&m);
    SetTimer(a, 2, 300, NULL); Sleep(500); drain(9); clear();
    // 错过了好几回的
    printf("TO/anchor_late");
    SetTimer(a, 1, 400, NULL); Sleep(1500); drain(1);
    SetTimer(a, 2, 200, NULL); Sleep(500); drain(9); clear();

    // 只看不取以后留下的，和后来投的谁先
    printf("TO/look");
    SetTimer(a, 1, 400, NULL); SetTimer(a, 2, 400, NULL);
    Sleep(500);
    PostMessageW(a, WM_APP, 0, 0);
    if (PeekMessageW(&m, a, WM_TIMER, WM_TIMER, PM_NOREMOVE)) show(&m);
    if (PeekMessageW(&m, a, WM_TIMER, WM_TIMER, PM_NOREMOVE)) show(&m);
    printf(" |"); drain(9); clear();

    static const struct { const char *name; UINT flags; } kinds[] = {
        {"timer", QS_TIMER << 16}, {"post", QS_POSTMESSAGE << 16}, {"hotkey", QS_HOTKEY << 16}, {"input", PM_QS_INPUT},
        {"paint", PM_QS_PAINT}, {"sent", PM_QS_SENDMESSAGE}, {"all_post", PM_QS_POSTMESSAGE}, {"allpost", QS_ALLPOSTMESSAGE << 16},
        {"high", 0x8000u << 16}, {"none", 0} };
    for (int i = 0; i < 10; i++) {
        printf("TO/kind_%s", kinds[i].name);
        PostMessageW(a, WM_APP, 0, 0); PostThreadMessageW(GetCurrentThreadId(), WM_APP + 1, 0, 0);
        SetTimer(a, 1, 60, NULL);
        PostMessageW(a, WM_TIMER, 4, 0);
        Sleep(120);
        for (int k = 0; k < 6 && PeekMessageW(&m, NULL, 0, 0, PM_REMOVE | kinds[i].flags); k++) show(&m);
        KillTimer(a, 1);
        printf(" |"); drain(9); clear();
    }
    DestroyWindow(b); DestroyWindow(a);
    return 0;
}
