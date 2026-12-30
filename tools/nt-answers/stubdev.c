// SPDX-License-Identifier: MIT
// 微软 Learn SetupDiGetDeviceInfoListClass、SetupDiGet/SetSelectedDevice、
// CM_Get_Version_Ex、CM_Get_Device_ID[_Size][_Ex]。-lsetupapi -lcfgmgr32
// 只枚举本机现有设备，选中项只活在这次打开的列表里。不打印实例名。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <stdio.h>

int main(void)
{
    SP_DEVINFO_DATA item = {sizeof(item)}, out = {sizeof(out)};
    HDEVINFO set, other;
    GUID cls;
    WCHAR id[MAX_DEVICE_ID_LEN], w[MAX_DEVICE_ID_LEN];
    char ansi[MAX_DEVICE_ID_LEN], a[MAX_DEVICE_ID_LEN];
    ULONG n = 0, len = 0;
    DEVINST dev;
    CONFIGRET r;

#ifdef STUBDEV_FIXTURE
    /* 只给空白底座用。微软 SetupDiCreateDeviceInfoW，临时列表元素，不注册、不装驱动。 */
    static const GUID fixture = {0x31ea67fe, 0x345a, 0x47e2, {0xb4,0x63,0xe1,0x77,0x19,0x24,0x27,0x90}};
    set = SetupDiCreateDeviceInfoList(NULL, NULL);
    if (set == INVALID_HANDLE_VALUE) return 1;
    if (!SetupDiCreateDeviceInfoW(set, L"ROOT\\STUBDEV\\0000", &fixture, NULL, NULL, 0, &item))
#else
    set = SetupDiGetClassDevsW(NULL, NULL, NULL, DIGCF_ALLCLASSES | DIGCF_PRESENT);
    if (set == INVALID_HANDLE_VALUE) return 1;
    if (!SetupDiEnumDeviceInfo(set, 0, &item))
#endif
    {
        printf("enum failed %lu\n", GetLastError());
        SetupDiDestroyDeviceInfoList(set);
        return 2;
    }
    dev = item.DevInst;
    other = SetupDiCreateDeviceInfoList(&item.ClassGuid, NULL);
    if (other == INVALID_HANDLE_VALUE) return 3;
    if (!SetupDiGetDeviceInstanceIdW(set, &item, id, MAX_DEVICE_ID_LEN, NULL) ||
        !SetupDiGetDeviceInstanceIdA(set, &item, ansi, MAX_DEVICE_ID_LEN, NULL)) return 4;
    n = lstrlenW(id);
    if (!n || n >= MAX_DEVICE_ID_LEN || lstrlenA(ansi) != n)
    {
        printf("length failed %lu %d\n", n, lstrlenA(ansi));
        return 5;
    }
    memset(w, 0x51, sizeof(w));
    memset(a, 0x51, sizeof(a));
    printf("id/w %d\n", !CM_Get_Device_ID_ExW(dev, w, n+1, 0, NULL) && !memcmp(id, w, (n+1)*sizeof(WCHAR)));
    printf("id/a %d\n", !CM_Get_Device_ID_ExA(dev, a, n+1, 0, NULL) && !memcmp(ansi, a, n+1));
    memset(w, 0x51, sizeof(w));
    memset(a, 0x51, sizeof(a));
    r = CM_Get_Device_ID_ExW(dev, w, n, 0, NULL);
    printf("id/shortW %d\n", r == CR_BUFFER_SMALL && !memcmp(id, w, n*sizeof(WCHAR)) && w[n] == 0x5151);
    r = CM_Get_Device_ID_ExA(dev, a, n, 0, NULL);
    printf("id/shortA %d\n", r == CR_BUFFER_SMALL && !memcmp(ansi, a, n) && a[n] == 0x51);
    printf("id/legacy %d\n", CM_Get_Device_IDW(dev, w, 1, 0) == CR_BUFFER_SMALL &&
           CM_Get_Device_IDA(dev, a, 1, 0) == CR_BUFFER_SMALL);
    fflush(stdout);
    printf("id/version %d\n", CM_Get_Version_Ex(NULL) == 0x0400);
    printf("id/size %d\n", !CM_Get_Device_ID_Size_Ex(&len, dev, 0, NULL) && len == n);
    printf("id/bad %d\n", CM_Get_Device_ID_Size_Ex(&len, ~0u, 0, NULL) != CR_SUCCESS && !len);
    printf("class/any %d\n", !SetupDiGetDeviceInfoListClass(set, &cls) && GetLastError() == ERROR_NO_ASSOCIATED_CLASS);
    printf("class/one %d\n", SetupDiGetDeviceInfoListClass(other, &cls) && IsEqualGUID(&cls, &item.ClassGuid));
    printf("select/empty %d\n", !SetupDiGetSelectedDevice(set, &out) && GetLastError() == ERROR_NO_DEVICE_SELECTED);
    printf("select/same %d\n", SetupDiSetSelectedDevice(set, &item) && SetupDiGetSelectedDevice(set, &out)
           && out.DevInst == dev && IsEqualGUID(&out.ClassGuid, &item.ClassGuid));
    printf("select/other %d\n", !SetupDiSetSelectedDevice(other, &item) && !SetupDiGetSelectedDevice(other, &out));
    printf("select/delete %d\n", SetupDiDeleteDeviceInfo(set, &item) && !SetupDiGetSelectedDevice(set, &out)
           && GetLastError() == ERROR_NO_DEVICE_SELECTED);
    SetupDiDestroyDeviceInfoList(other);
    SetupDiDestroyDeviceInfoList(set);
    return 0;
}
