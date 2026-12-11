/* crash-probe：故意在空指针上写入，检验程序崩溃时 Keainie 不会卡住（MIT）。
 * 期望：崩溃信息（和调用栈）写进日志，进程以非零退出码结束，不弹对话框、不等人点。 */
#include <stdio.h>

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("crash-probe: about to crash\n");
    *(volatile int *)0 = 1;
    printf("crash-probe: still alive?\n");
    return 0;
}
