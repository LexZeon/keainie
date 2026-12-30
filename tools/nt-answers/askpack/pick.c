// SPDX-License-Identifier: MIT
// 据 PeekMessageW、GetMessageW、IsChild、KillTimer。先问普通投递和孙窗计时器，
// 再问只选计时器的七种取法。两组都用隐藏窗，各自清空自己投的消息。
#define main descendants
#define child filter_child
#include "../childfilter.c"
#undef child
#undef main
#define main timers
#include "../timerpick.c"
#undef main

int main(void)
{
    int result = descendants();
    return result ? result : timers();
}
