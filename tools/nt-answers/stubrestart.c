// SPDX-License-Identifier: MIT
// 微软 RegisterApplicationRestart、GetApplicationRestartSettings、UnregisterApplicationRestart。
// 仅本进程内登记和撤销，禁止四种重启，不请求重启、注销或终止。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

int main(void)
{
    HANDLE self = GetCurrentProcess();
    DWORD stop = RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_PATCH | RESTART_NO_REBOOT;
    WCHAR arg[] = L"test \"two words\"", buf[80], large[RESTART_MAX_CMD_LINE + 2];
    DWORD size = 0, flags = 0, required = sizeof(arg) / sizeof(WCHAR);
    HRESULT hr = GetApplicationRestartSettings(self, NULL, &size, &flags);
    printf("restart/none %d\n", hr == HRESULT_FROM_WIN32(ERROR_NOT_FOUND));
    printf("restart/set %d\n", RegisterApplicationRestart(arg, stop) == S_OK);
    size = 0;
    hr = GetApplicationRestartSettings(self, NULL, &size, &flags);
    printf("restart/size %d\n", hr == S_OK && size == required);
    size = required - 1;
    hr = GetApplicationRestartSettings(self, buf, &size, &flags);
    printf("restart/short %d\n", hr == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && size == required);
    size = sizeof(buf) / sizeof(WCHAR);
    hr = GetApplicationRestartSettings(self, buf, &size, &flags);
    printf("restart/read %d\n", hr == S_OK && size == required && flags == stop && !wcscmp(buf, arg));
    for (unsigned i = 0; i <= RESTART_MAX_CMD_LINE; i++) large[i] = 'x';
    large[RESTART_MAX_CMD_LINE + 1] = 0;
    printf("restart/long %d\n", RegisterApplicationRestart(large, stop) == E_INVALIDARG);
    size = sizeof(buf) / sizeof(WCHAR);
    printf("restart/replace %d\n", RegisterApplicationRestart(L"again", stop) == S_OK &&
           GetApplicationRestartSettings(self, buf, &size, &flags) == S_OK && !wcscmp(buf, L"again"));
    printf("restart/clear %d\n", UnregisterApplicationRestart() == S_OK);
    size = 0;
    printf("restart/gone %d\n", GetApplicationRestartSettings(self, NULL, &size, &flags) ==
           HRESULT_FROM_WIN32(ERROR_NOT_FOUND));
    return 0;
}
