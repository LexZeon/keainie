// SPDX-License-Identifier: MIT
// 微软《PeekMessageW》《GetMessageW》的 hWnd 按《IsChild》收子孙。用隐藏窗，
// 在前面放线程消息、别家的窗口和有主人的弹窗，核对只看、取走和剩下的次序。
#include <windows.h>
#include <stdio.h>

enum { TAG = WM_APP + 1, OTHER = TAG + 1 };
static HWND parent, child, grand, popup, outside;

static HWND make(DWORD style, HWND up)
{
    return CreateWindowExW(0, L"STATIC", L"", style, 0, 0, 20, 20, up, NULL, GetModuleHandleW(NULL), NULL);
}

static char name(const MSG *m)
{
    if (!m->hwnd) return 'T';
    if (m->hwnd == parent) return 'P';
    if (m->hwnd == child) return 'C';
    if (m->hwnd == grand) return 'G';
    if (m->hwnd == popup) return 'O';
    if (m->hwnd == outside) return 'X';
    return '?';
}

static char peek(HWND filter, UINT tag, UINT flags)
{
    MSG m;
    if (!PeekMessageW(&m, filter, tag, tag, flags)) return '-';
    return m.message == tag ? name(&m) : '?';
}

static int posts(BOOL get)
{
    HWND targets[] = {NULL, outside, popup, child, grand, child, parent};
    char left[9] = {0};
    MSG m;
    for (unsigned i = 0; i < 7; ++i)
        if (!PostMessageW(targets[i], i == 3 ? OTHER : TAG, i, 0)) return 0;
    char first = peek(parent, TAG, PM_NOREMOVE);
    char again = peek(parent, TAG, PM_NOREMOVE);
    // 父窗自己的消息兜底，没认出子孙的实现也能从 GetMessage 返回。
    int ok = get ? GetMessageW(&m, parent, TAG, TAG) : PeekMessageW(&m, parent, TAG, TAG, PM_REMOVE);
    if (ok <= 0 || m.message != TAG) return 0;
    char got = name(&m);
    char next = peek(parent, TAG, PM_REMOVE);
    char other = peek(parent, OTHER, PM_REMOVE);
    int n = 0;
    while (n < 8 && PeekMessageW(&m, NULL, TAG, OTHER, PM_REMOVE)) left[n++] = name(&m);
    printf("ChildFilter/%s\tlook=%c%c take=%c%c other=%c left=%s\n",
           get ? "get" : "peek", first, again, got, next, other, left);
    return n < 8;
}

static int timer(void)
{
    MSG m;
    // 先等孙窗的计时器，再等父窗的。给漏掉孙窗的实现留一个较晚的唤醒。
    if (!SetTimer(grand, 1, 30, NULL) || !SetTimer(parent, 2, 600, NULL)) return 0;
    int ok = GetMessageW(&m, parent, WM_TIMER, WM_TIMER);
    KillTimer(grand, 1);
    KillTimer(parent, 2);
    if (ok <= 0 || m.message != WM_TIMER) return 0;
    printf("ChildFilter/timer\tgot=%c id=%u left=%c\n", name(&m), (unsigned)m.wParam,
           peek(NULL, WM_TIMER, PM_REMOVE));
    return 1;
}

int main(void)
{
    parent = make(WS_POPUP, NULL);
    child = make(WS_CHILD, parent);
    grand = make(WS_CHILD, child);
    popup = make(WS_POPUP, parent);
    outside = make(WS_POPUP, NULL);
    if (!parent || !child || !grand || !popup || !outside || !IsChild(parent, grand)
        || IsChild(parent, popup) || GetWindow(popup, GW_OWNER) != parent) return 1;
    if (!posts(FALSE) || !posts(TRUE) || !timer()) return 1;
    DestroyWindow(outside);
    DestroyWindow(parent);
    puts("END");
    return 0;
}
