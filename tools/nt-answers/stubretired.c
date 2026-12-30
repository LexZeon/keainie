// SPDX-License-Identifier: MIT
// 微软 Learn lmmsg、lmalert：Vista 起两个服务都已停用。只传空参数，不指定收件人或消息。
// -lnetapi32
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <lm.h>
#include <stdio.h>

int main(void)
{
    BYTE *buf = NULL;
    DWORD read = 0, total = 0;
    printf("retired/add %lu\n", NetMessageNameAdd(NULL, NULL));
    printf("retired/del %lu\n", NetMessageNameDel(NULL, NULL));
    printf("retired/enum %lu\n", NetMessageNameEnum(NULL, 0, &buf, 0, &read, &total, NULL));
    printf("retired/info %lu\n", NetMessageNameGetInfo(NULL, NULL, 0, &buf));
    printf("retired/send %lu\n", NetMessageBufferSend(NULL, NULL, NULL, NULL, 0));
    printf("retired/alert %lu\n", NetAlertRaise(NULL, NULL, 0));
    printf("retired/alertEx %lu\n", NetAlertRaiseEx(NULL, NULL, 0, NULL));
    return 0;
}
