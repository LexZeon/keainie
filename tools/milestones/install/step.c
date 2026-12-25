// SPDX-License-Identifier: MIT
// MSI 包里写成 dll 的自定义动作（文档「Dynamic-Link Libraries」「Obtaining Context Information for Deferred Execution Custom Actions」）：
// 每跑一个往 C:\Users\Public\nienie-steps.txt 接一行：哪一个、几位的、在哪个程序里跑、是排进去跑的还是退回来还是都成了、拿到什么。
// 编成两份：step64.dll、step32.dll（-shared -Wl,--kill-at -lmsi）
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdio.h>
#include <wchar.h>

static void line(const wchar_t *format, ...)
{
    wchar_t text[2000];
    char out[4000];
    DWORD wrote;
    va_list list;
    va_start(list, format);
    _vsnwprintf(text, 1990, format, list);
    va_end(list);
    text[1990] = 0;
    wcscat(text, L"\r\n");
    int n = WideCharToMultiByte(CP_UTF8, 0, text, -1, out, 4000, NULL, NULL);
    HANDLE f = CreateFileW(L"C:\\Users\\Public\\nienie-steps.txt", FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_ALWAYS, 0, NULL);
    WriteFile(f, out, n - 1, &wrote, NULL);
    CloseHandle(f);
}

static const wchar_t *property(MSIHANDLE install, const wchar_t *name)
{
    static wchar_t text[4][500];
    static int at;
    DWORD size = 500;
    at = (at + 1) % 4;
    text[at][0] = 0;
    UINT code = MsiGetPropertyW(install, name, text[at], &size);
    if (code) swprintf(text[at], 500, L"（%u）", code);
    return text[at];
}

static void about(MSIHANDLE install, const wchar_t *what)
{
    wchar_t host[MAX_PATH];
    GetModuleFileNameW(NULL, host, MAX_PATH);
    wchar_t *name = wcsrchr(host, '\\');
    const wchar_t *data = property(install, L"CustomActionData");
    line(L"%ls %d 位，%ls，排进去的 %d 退回来的 %d 都成了的 %d，拿到「%ls」，INSTALLDIR「%ls」，卸 %d", what, (int)sizeof(void *) * 8, _wcslwr(name + 1),
        MsiGetMode(install, MSIRUNMODE_SCHEDULED), MsiGetMode(install, MSIRUNMODE_ROLLBACK), MsiGetMode(install, MSIRUNMODE_COMMIT), data, property(install, L"INSTALLDIR"),
        !wcscmp(property(install, L"REMOVE"), L"ALL"));
}

/// 马上跑的：问属性、写属性，给后面排进去的几个备好数据
__declspec(dllexport) UINT __stdcall Prepare(MSIHANDLE install)
{
    wchar_t data[1000];
    int bits = (int)sizeof(void *) * 8;
    about(install, L"准备");
    line(L"  版本 %ls，装着 %ls，找到旧的 %ls，被谁换掉 %ls", property(install, L"ProductVersion"), property(install, L"Installed"), property(install, L"OLDER"),
        property(install, L"UPGRADINGPRODUCTCODE"));
    swprintf(data, 1000, L"%ls|%ls|%d", property(install, L"ProductVersion"), property(install, L"SLOW"), bits);
    MsiSetPropertyW(install, bits == 64 ? L"Work" : L"Work32", data);
    if (bits == 32) return ERROR_SUCCESS;
    MsiSetPropertyW(install, L"Undo", data);
    MsiSetPropertyW(install, L"Keep", data);
    MsiSetPropertyW(install, L"Break", property(install, L"FAIL"));
    swprintf(data, 1000, L"dll 写的 %ls", property(install, L"ProductVersion"));
    line(L"  写属性 %u", MsiSetPropertyW(install, L"FROMDLL", data));
    INSTALLSTATE was = 0, will = 0;
    UINT code = MsiGetFeatureStateW(install, L"Main", &was, &will);
    line(L"  功能 %u：%d 到 %d", code, was, will);
    // 从包里读一行（文档「MsiGetActiveDatabase」）
    MSIHANDLE db = MsiGetActiveDatabase(install), view = 0, record = 0;
    wchar_t text[200] = L"";
    DWORD size = 200;
    code = MsiDatabaseOpenViewW(db, L"SELECT `Value` FROM `Property` WHERE `Property` = 'Manufacturer'", &view);
    MsiViewExecute(view, 0);
    MsiViewFetch(view, &record);
    MsiRecordGetStringW(record, 1, text, &size);
    line(L"  包里写的 %u「%ls」", code, text);
    MsiCloseHandle(record);
    MsiCloseHandle(view);
    MsiCloseHandle(db);
    record = MsiCreateRecord(1);
    MsiRecordSetStringW(record, 0, L"目录 [INSTALLDIR]，版本 [ProductVersion]");
    size = 200;
    code = MsiFormatRecordW(install, record, text, &size);
    line(L"  排字 %u「%ls」", code, text);
    MsiCloseHandle(record);
    return ERROR_SUCCESS;
}

__declspec(dllexport) UINT __stdcall Work(MSIHANDLE install)
{
    about(install, L"干活");
    // 要人看得见进度的那一回：慢慢来
    if (wcsstr(property(install, L"CustomActionData"), L"|1|")) Sleep(3000);
    return ERROR_SUCCESS;
}

__declspec(dllexport) UINT __stdcall Break(MSIHANDLE install)
{
    about(install, L"可能不成");
    return wcscmp(property(install, L"CustomActionData"), L"1") ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE;
}

__declspec(dllexport) UINT __stdcall Undo(MSIHANDLE install)
{
    about(install, L"退回来");
    return ERROR_SUCCESS;
}

__declspec(dllexport) UINT __stdcall Keep(MSIHANDLE install)
{
    about(install, L"都成了");
    return ERROR_SUCCESS;
}
