// SPDX-License-Identifier: MIT
/* 微软 GetKeyboardState、SetKeyboardState、AttachThreadInput、TranslateMessage。
 * 各线程只改自己的队列，不送实际按键。用事件逐步交班，不靠 Sleep 排先后。
 * 无参数另印每次接断前后的状态。check 只核连接中的共享和独立队列的隔离。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { READ_KEYS, WRITE_KEYS, STOP };
typedef struct {
    DWORD id;
    HANDLE thread, go, done;
    int op, pattern, failed;
    BYTE bytes[256];
    UINT letter;
} Worker;
static Worker team[3];
static int check, bad;
static const BYTE sample[] = {VK_SHIFT, VK_LSHIFT, VK_CONTROL, VK_RCONTROL,
                              VK_MENU, VK_LBUTTON, VK_CAPITAL, 'Q', VK_F8};

static void exercise(Worker *p)
{
    MSG m = {0};
    BYTE keys[256] = {0};
    if (p->op == WRITE_KEYS) {
        for (unsigned i = 0; i < sizeof sample; ++i)
            keys[sample[i]] = (p->pattern & (1 << i) ? 0x80 : 0) | ((p->pattern >> (8-i)) & 1);
        if (!SetKeyboardState(keys)) p->failed = 1;
    }
    if (!GetKeyboardState(p->bytes)) p->failed = 1;
    if (p->op == WRITE_KEYS && memcmp(keys, p->bytes, 256)) p->failed = 1;
    for (unsigned i = 0; i < sizeof sample; ++i) {
        BYTE v = sample[i];
        SHORT s = GetKeyState(v);
        if ((s < 0) != !!(p->bytes[v] & 128) || (s & 1) != (p->bytes[v] & 1)) p->failed = 1;
    }
    m.message = WM_KEYDOWN;
    m.wParam = 'A';
    m.lParam = 0x001e0001;
    p->letter = TranslateMessage(&m) && PeekMessageW(&m, NULL, WM_CHAR, WM_CHAR, PM_REMOVE)
        ? (UINT)m.wParam : 0;
}
static DWORD WINAPI work(void *arg)
{
    Worker *p = arg;
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    for (;;) {
        if (!SetEvent(p->done) || WaitForSingleObject(p->go, 10000) != WAIT_OBJECT_0) return 1;
        if (p->op == STOP) return 0;
        exercise(p);
    }
}
static void ask(int i, int value)
{
    Worker *p = team+i;
    p->op = value < 0 ? READ_KEYS : WRITE_KEYS;
    p->pattern = value;
    if (!i) exercise(p);
    else if (!SetEvent(p->go) || WaitForSingleObject(p->done, 5000) != WAIT_OBJECT_0) ExitProcess(3);
    if (p->failed) ExitProcess(4);
}
static void stop_worker(int i)
{
    Worker *p = team+i;
    DWORD code;
    p->op = STOP;
    if (!SetEvent(p->go) || WaitForSingleObject(p->thread, 5000) != WAIT_OBJECT_0 ||
        !GetExitCodeThread(p->thread, &code) || code) ExitProcess(6);
    CloseHandle(p->thread); CloseHandle(p->done); CloseHandle(p->go);
}

static void show(const char *name)
{
    for (int i = 0; i < 3; ++i) ask(i, -1);
    if (check) return;
    printf("KeyShare/%s", name);
    for (int i = 0; i < 3; ++i) {
        printf(" ");
        for (unsigned j = 0; j < sizeof sample; ++j) printf("%02x", team[i].bytes[sample[j]]);
        printf("/%02x", team[i].letter);
    }
    puts("");
}
static void link_pair(int a, int b, BOOL on, const char *name)
{
    if (!AttachThreadInput(team[a].id, team[b].id, on)) ExitProcess(5);
    show(name);
}
static void trial(const char *name, int writer, int group)
{
    static const int patterns[] = {0, 3, 12, 16, 32, 64, 128, 256, 511};
    int keys = 0, letters = 0, outside = 0;
    Worker *src = team+writer;
    for (unsigned k = 0; k < sizeof patterns / sizeof patterns[0]; ++k) {
        BYTE before[3][256];
        for (int i = 0; i < 3; ++i) memcpy(before[i], team[i].bytes, 256);
        ask(writer, patterns[k]);
        for (int i = 0; i < 3; ++i) {
            if (i == writer) continue;
            ask(i, -1);
            if (!(group & (1 << i))) outside += memcmp(team[i].bytes, before[i], 256) != 0;
            else {
                keys += memcmp(team[i].bytes, src->bytes, 256) != 0;
                letters += team[i].letter != src->letter;
            }
        }
    }
    printf("KeyShare/%s writer=%d keys=%d char=%d outside=%d\n", name, writer, keys, letters, outside);
    bad |= keys || letters || outside;
}
int main(int argc, char **argv)
{
    MSG m;
    check = argc > 1 && !strcmp(argv[1], "check");
    team[0].id = GetCurrentThreadId();
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    for (int i = 1; i < 3; ++i) {
        Worker *p = team+i;
        p->go = CreateEventW(NULL, FALSE, FALSE, NULL);
        p->done = CreateEventW(NULL, FALSE, FALSE, NULL);
        if (!p->go || !p->done) return 1;
        p->thread = CreateThread(NULL, 0, work, p, 0, &p->id);
        if (!p->thread || WaitForSingleObject(p->done, 5000) != WAIT_OBJECT_0) return 2;
    }
    ask(0, 3); ask(1, 12); ask(2, 64);
    show("before");
    trial("alone", 0, 1);
    link_pair(1, 0, TRUE, "attach");
    trial("pair", 0, 3); trial("pair", 1, 3);
    link_pair(1, 2, TRUE, "join");
    for (int i = 0; i < 3; ++i) trial("chain", i, 7);
    link_pair(1, 0, FALSE, "split");
    trial("split", 2, 6); trial("split", 0, 1);
    link_pair(1, 2, FALSE, "end");
    trial("apart", 1, 2);
    /* 微软文档没细分同组内重复接、环中断边和中间线程退出时的重置。另问，不记分。 */
    if (argc > 1 && !strcmp(argv[1], "more")) {
        link_pair(0, 1, TRUE, "one");
        ask(1, 3);
        link_pair(0, 1, TRUE, "twice");
        ask(1, 12);
        link_pair(0, 1, FALSE, "once");
        link_pair(1, 2, TRUE, "bridge");
        ask(2, 3);
        link_pair(0, 2, TRUE, "circle");
        ask(0, 12);
        link_pair(0, 2, FALSE, "open");
        ask(1, 3);
        stop_worker(1);
        ask(0, -1); ask(2, -1);
        printf("KeyShare/exit shift=%02x,%02x\n", team[0].bytes[VK_SHIFT], team[2].bytes[VK_SHIFT]);
        ask(0, 12); ask(2, -1);
        printf("KeyShare/after ctrl=%02x,%02x\n", team[0].bytes[VK_CONTROL], team[2].bytes[VK_CONTROL]);
    } else stop_worker(1);
    stop_worker(2);
    return check && bad;
}
