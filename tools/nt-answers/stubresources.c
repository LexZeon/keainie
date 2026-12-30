// SPDX-License-Identifier: MIT
// 微软 cfgmgr32.h，六组查询从 Windows 8 起在 WOW64 上报告 CR_CALL_NOT_IMPLEMENTED。
// -lcfgmgr32。底座没有硬件资源分配器，不能交给上层一个有效的配置或描述符。
// 只测返回状态，不设置、修改或释放资源。真机只问 WOW64。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <cfgmgr32.h>
#include <stdio.h>

int main(void)
{
    LOG_CONF config = 0;
    RES_DES descriptor = 0;
    RESOURCEID kind = 0;
    PRIORITY priority = 0;
    ULONG size = 0, value = 0;
#ifndef STUBRES_FIXTURE
    BOOL wow = FALSE;
    if (!IsWow64Process(GetCurrentProcess(), &wow) || !wow) return 0;
#endif
#define TEST(key, expr) printf("res/" key " %d\n", (expr) == CR_CALL_NOT_IMPLEMENTED)
    TEST("first", CM_Get_First_Log_Conf(&config, 0, ALLOC_LOG_CONF));
    TEST("firstEx", CM_Get_First_Log_Conf_Ex(&config, 0, ALLOC_LOG_CONF, NULL));
    TEST("next", CM_Get_Next_Log_Conf(&config, 0, 0));
    TEST("nextEx", CM_Get_Next_Log_Conf_Ex(&config, 0, 0, NULL));
    TEST("priority", CM_Get_Log_Conf_Priority(0, &priority, 0));
    TEST("priorityEx", CM_Get_Log_Conf_Priority_Ex(0, &priority, 0, NULL));
    TEST("descriptor", CM_Get_Next_Res_Des(&descriptor, 0, ResType_All, &kind, 0));
    TEST("descriptorEx", CM_Get_Next_Res_Des_Ex(&descriptor, 0, ResType_All, &kind, 0, NULL));
    TEST("size", CM_Get_Res_Des_Data_Size(&size, 0, 0));
    TEST("sizeEx", CM_Get_Res_Des_Data_Size_Ex(&size, 0, 0, NULL));
    TEST("data", CM_Get_Res_Des_Data(0, &value, sizeof(value), 0));
    TEST("dataEx", CM_Get_Res_Des_Data_Ex(0, &value, sizeof(value), 0, NULL));
    return 0;
}
