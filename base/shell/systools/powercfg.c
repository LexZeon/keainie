/* SPDX-License-Identifier: MIT
 * 微软「Powercfg command-line options」、Power Setting GUIDs 和 Processor Performance Boost Mode。
 * 只查询环境的电源接口。别名不等于已安装的方案，不从别名猜当前方案。 */
#include "common.h"
#include <powrprof.h>
#include <objbase.h>

static BOOL scheme(const GUID *id, BOOL active)
{
    WCHAR guid[40], name[512];
    DWORD len = sizeof(name);
    if (!StringFromGUID2(id, guid, ARRAYSIZE(guid))) return FALSE;
    guid[37] = 0;
    if (!put(guid+1)) return FALSE;
    if (!PowerReadFriendlyName(NULL, id, NULL, NULL, (BYTE *)name, &len) && len && len <= sizeof(name)) {
        name[ARRAYSIZE(name)-1] = 0;
        if (!put(L" (") || !put(name) || !put(L")")) return FALSE;
    }
    return put(active ? L" *\r\n" : L"\r\n");
}

static DWORD plans(BOOL list)
{
    GUID *current = NULL;
    DWORD err = PowerGetActiveScheme(NULL, &current);
    if (err) return err;
    if (!current) return ERROR_INVALID_DATA;
    if (!list) {
        if (!scheme(current, FALSE)) err = ERROR_WRITE_FAULT;
    } else {
        for (DWORD i = 0; ; i++) {
            GUID id;
            DWORD len = sizeof(id);
            err = PowerEnumerate(NULL, NULL, NULL, ACCESS_SCHEME, i, (BYTE *)&id, &len);
            if (err == ERROR_NO_MORE_ITEMS) { err = 0; break; }
            if (err) break;
            if (len != sizeof(id)) { err = ERROR_INVALID_DATA; break; }
            if (!scheme(&id, IsEqualGUID(&id, current))) { err = ERROR_WRITE_FAULT; break; }
        }
    }
    LocalFree(current);
    return err;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc != 2 || (*argv[1] != '-' && *argv[1] != '/')) return 1;
    const WCHAR *op = argv[1]+1;
    if (same(op,L"?")) return !put(L"powercfg /a | /aliases | /getactivescheme | /list\r\n");
    if (same(op,L"aliases"))
        return !put(L"381b4222-f694-41f0-9685-ff5bb260df2e SCHEME_BALANCED\r\n"
                    L"8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c SCHEME_MIN\r\n"
                    L"a1841308-3541-4fab-bc81-f71556f20b4a SCHEME_MAX\r\n");
    /* 微软 GetPwrCapabilities、SYSTEM_POWER_CAPABILITIES。底座不代理 Mac 睡眠。
     * 用状态编号和 0/1 表示支持与否，不推测固件原因。 */
    if (same(op,L"a") || same(op,L"availablesleepstates")) {
        SYSTEM_POWER_CAPABILITIES caps = {0};
        if (!GetPwrCapabilities(&caps)) return 1;
        WCHAR line[64];
        _snwprintf(line, ARRAYSIZE(line), L"S1=%d S2=%d S3=%d S4=%d\r\n",
                   !!caps.SystemS1, !!caps.SystemS2, !!caps.SystemS3, !!caps.SystemS4);
        return !put(line);
    }
    DWORD error = ERROR_NOT_SUPPORTED;
    if (same(op,L"list") || same(op,L"l")) error = plans(TRUE);
    if (same(op,L"getactivescheme")) error = plans(FALSE);
    if (error) report(error, NULL);
    return !!error;
}
