/* SPDX-License-Identifier: MIT
 * 窗口多的时候列窗口（文档「EnumWindows」「EnumChildWindows」「EnumThreadWindows」「EnumDesktopWindows」）：列得全、一扇一次、次序对，
 * 列完程序的堆还是好的。user32 头一回按 128 格要，放不下的再要一回；「有几格」是 32 位的参数，放在栈上传，高半截是栈上的旧东西
 * （文档「x64 calling convention」：比 8 字节短的参数，高位没定）。所以每回列以前先把栈弄脏。库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define MOST 3000
static HWND made[MOST], seen[MOST + 1];
static int count, others;

/* 把下面一段栈写成垃圾：接着调的函数，没清的地方看到的就是它 */
static __attribute__((noinline)) void dirty_stack(void)
{
    volatile unsigned char rubbish[24 * 1024];
    size_t i;
    for (i = 0; i < sizeof rubbish; i++) rubbish[i] = 0x5a;
    (void)rubbish[100];
}
static BOOL CALLBACK mine(HWND w, LPARAM l)
{
    char name[32];
    (void)l;
    if (!GetClassNameA(w, name, sizeof name) || strcmp(name, "ManyWindows")) { others++; return TRUE; }
    if (count <= MOST) seen[count++] = w;
    return TRUE;
}
/* 列出来的和建的那 n 扇比：几扇、次序（新的在前、老的在前、别的），堆是不是好的，再要、再还几百块试试 */
static void report(const char *how, int n, BOOL answer)
{
    int i, newest = count == n, oldest = count == n, heap = HeapValidate(GetProcessHeap(), 0, NULL) != 0;
    void *blocks[300];
    for (i = 0; i < n && i < count; i++) {
        newest &= seen[i] == made[n - 1 - i];
        oldest &= seen[i] == made[i];
    }
    if (heap) {
        for (i = 0; i < 300; i++) blocks[i] = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, 16 + i * 8);
        for (i = 0; i < 300; i++) HeapFree(GetProcessHeap(), 0, blocks[i]);
        heap = HeapValidate(GetProcessHeap(), 0, NULL) != 0;
    }
    printf("ManyWindows/%s_%d\tanswer=%d seen=%d order=%s heap=%d\n", how, n, answer != 0, count, n < 2 ? "-" : newest ? "newest" : oldest ? "oldest" : "other", heap);
    fflush(stdout);
}
#define LISTING(how, n, call) do { BOOL answer; count = others = 0; dirty_stack(); answer = call; report(how, n, answer); } while (0)

int main(void)
{
    static const int tops[] = { 100, 200 }, below[] = { 0, 1, 126, 127, 128, 129, 300, 3000 };
    WNDCLASSA c = { 0 };
    HWND top;
    int i, n, k;

    c.lpfnWndProc = DefWindowProcA;
    c.hInstance = GetModuleHandleA(NULL);
    c.lpszClassName = "ManyWindows";
    RegisterClassA(&c);
    for (k = n = 0; k < 2; k++) {
        for (; n < tops[k]; n++) made[n] = CreateWindowA("ManyWindows", "", WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
        LISTING("top", n, EnumWindows(mine, 0));
        LISTING("thread", n, EnumThreadWindows(GetCurrentThreadId(), mine, 0));
        LISTING("desktop", n, EnumDesktopWindows(NULL, mine, 0));
    }
    for (i = 0; i < n; i++) DestroyWindow(made[i]);
    top = CreateWindowA("ManyWindows", "", WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
    for (k = n = 0; k < (int)(sizeof below / sizeof *below); k++) {
        for (; n < below[k]; n++) made[n] = CreateWindowA("ManyWindows", "", WS_CHILD, 0, 0, 1, 1, top, NULL, c.hInstance, NULL);
        LISTING("child", n, EnumChildWindows(top, mine, 0));
    }
    /* 对话框里找控件也要列一遍 */
    SetWindowLongPtrA(made[2999], GWLP_ID, 77);
    dirty_stack();
    printf("ManyWindows/item\tfound=%d", GetDlgItem(top, 77) == made[2999]);
    dirty_stack();
    printf(" none=%d heap=%d\n", GetDlgItem(top, 78) == NULL, HeapValidate(GetProcessHeap(), 0, NULL) != 0);
    DestroyWindow(top);
    return 0;
}
