/* SPDX-License-Identifier: MIT
 * 原始输入（ADR 0261，文档「RegisterRawInputDevices」「RAWINPUTDEVICE」「GetRegisteredRawInputDevices」「GetRawInputDeviceList」、
 * 系统错误码）：注册、同一类再注册、去掉、各种给错，读回来的表（个数、次序、标志、窗口是不是自己的）。
 * 只打和机器无关的：设备个数只打有没有，不打句柄。错误码在调用后单独一句读。用一个自己的隐藏窗口，用完全去掉。 */
static HWND raw_window;

static const char *raw_target(HWND h)
{
    return h == raw_window ? "w" : h ? "other" : "0";
}

/* 读回注册表：给 8 格 */
static void raw_list(const char *id)
{
    RAWINPUTDEVICE got[8];
    UINT n = 8, r, i;
    DWORD e;
    SetLastError(0);
    r = GetRegisteredRawInputDevices(got, &n, sizeof got[0]);
    e = GetLastError();
    printf("Window/raw_%s\tret=%d n=%u error=%lu", id, (int)r, n, (unsigned long)e);
    for (i = 0; (int)r > 0 && i < r && i < 8; i++)
        printf(" %x:%x:%lx:%s", got[i].usUsagePage, got[i].usUsage, (unsigned long)got[i].dwFlags, raw_target(got[i].hwndTarget));
    printf("\n");
}

/* 注册一个（count 是传进去的个数，devices 为假时给 NULL） */
static void raw_one(const char *id, USHORT page, USHORT usage, DWORD flags, HWND target, BOOL devices, UINT count, UINT size)
{
    RAWINPUTDEVICE d;
    BOOL ok;
    DWORD e;
    d.usUsagePage = page; d.usUsage = usage; d.dwFlags = flags; d.hwndTarget = target;
    SetLastError(0);
    ok = RegisterRawInputDevices(devices ? &d : NULL, count, size);
    e = GetLastError();
    printf("Window/raw_%s\tok=%d error=%lu\n", id, ok != 0, (unsigned long)e);
}

static void probe_raw(void)
{
    const UINT size = sizeof(RAWINPUTDEVICE);
    RAWINPUTDEVICE two[2];
    UINT n, r;
    BOOL ok;
    DWORD e;
    /* 用开窗口题自己的类（底座上 STATIC 这些系统类还没有，和这里要问的无关） */
    raw_window = CreateWindowExW(0, L"KeainieWindowProbe", L"raw", 0, 0, 0, 10, 10, NULL, NULL, GetModuleHandleW(NULL), NULL);
    printf("Window/raw_window\t%s\n", raw_window ? "ok" : "failed");
    if (!raw_window) return;

    raw_list("empty");
    n = 77; SetLastError(0);
    r = GetRegisteredRawInputDevices(NULL, &n, size);
    e = GetLastError();
    printf("Window/raw_count_empty\tret=%d n=%u error=%lu\n", (int)r, n, (unsigned long)e);

    /* 键盘先、鼠标后：读回来的次序 */
    raw_one("keyboard", 1, 6, 0, raw_window, TRUE, 1, size);
    raw_one("mouse", 1, 2, 0, raw_window, TRUE, 1, size);
    raw_list("two");
    n = 77; SetLastError(0);
    r = GetRegisteredRawInputDevices(NULL, &n, size);
    e = GetLastError();
    printf("Window/raw_count\tret=%d n=%u error=%lu\n", (int)r, n, (unsigned long)e);
    {
        RAWINPUTDEVICE one[1];
        n = 1; SetLastError(0);
        r = GetRegisteredRawInputDevices(one, &n, size);
        e = GetLastError();
        printf("Window/raw_small\tret=%d n=%u error=%lu\n", (int)r, n, (unsigned long)e);
        n = 8; SetLastError(0);
        r = GetRegisteredRawInputDevices(one, &n, size - 1);
        e = GetLastError();
        printf("Window/raw_list_bad_size\tret=%d n=%u error=%lu\n", (int)r, n, (unsigned long)e);
    }

    /* 同一类再注册：换掉原来的 */
    raw_one("again_sink", 1, 2, RIDEV_INPUTSINK, raw_window, TRUE, 1, size);
    raw_list("replaced");
    raw_one("again_plain", 1, 2, 0, NULL, TRUE, 1, size);
    raw_list("replaced_null");

    /* 给错 */
    raw_one("sink_null", 1, 2, RIDEV_INPUTSINK, NULL, TRUE, 1, size);
    raw_one("remove_hwnd", 1, 2, RIDEV_REMOVE, raw_window, TRUE, 1, size);
    raw_one("bad_size", 1, 5, 0, raw_window, TRUE, 1, size - 1);
    raw_one("big_size", 1, 5, 0, raw_window, TRUE, 1, size + 8);
    raw_one("zero_count", 1, 5, 0, raw_window, TRUE, 0, size);
    raw_one("null_devices", 1, 5, 0, raw_window, FALSE, 1, size);
    raw_one("bad_flag", 1, 5, 0x80000000, raw_window, TRUE, 1, size);
    raw_one("pageonly_usage", 1, 5, RIDEV_PAGEONLY, raw_window, TRUE, 1, size);
    raw_one("page_zero", 0, 5, 0, raw_window, TRUE, 1, size);
    raw_one("bad_window", 1, 5, 0, (HWND)(ULONG_PTR)0x1234, TRUE, 1, size);
    raw_list("after_errors");

    /* 一次两个、第二个给错：第一个进没进 */
    two[0].usUsagePage = 1; two[0].usUsage = 5; two[0].dwFlags = 0; two[0].hwndTarget = raw_window;
    two[1].usUsagePage = 1; two[1].usUsage = 4; two[1].dwFlags = RIDEV_INPUTSINK; two[1].hwndTarget = NULL;
    SetLastError(0);
    ok = RegisterRawInputDevices(two, 2, size);
    e = GetLastError();
    printf("Window/raw_half\tok=%d error=%lu\n", ok != 0, (unsigned long)e);
    raw_list("after_half");

    /* 一整页 */
    raw_one("pageonly", 0x0c, 0, RIDEV_PAGEONLY, raw_window, TRUE, 1, size);
    raw_list("with_page");

    /* 去掉 */
    raw_one("remove", 1, 2, RIDEV_REMOVE, NULL, TRUE, 1, size);
    raw_one("remove_missing", 1, 5, RIDEV_REMOVE, NULL, TRUE, 1, size);
    raw_list("after_remove");

    /* 设备表：个数只打有没有 */
    n = 0; SetLastError(0);
    r = GetRawInputDeviceList(NULL, &n, sizeof(RAWINPUTDEVICELIST));
    e = GetLastError();
    printf("Window/raw_devices\tret=%d error=%lu count=%s\n", (int)r, (unsigned long)e, n ? "some" : "none");
    n = 0; SetLastError(0);
    r = GetRawInputDeviceList(NULL, &n, sizeof(RAWINPUTDEVICELIST) - 1);
    e = GetLastError();
    printf("Window/raw_devices_bad_size\tret=%d error=%lu count=%s\n", (int)r, (unsigned long)e, n ? "some" : "none");

    /* 窗口没了，注册的还在不在 */
    DestroyWindow(raw_window);
    raw_list("after_destroy");
    {
        RAWINPUTDEVICE got[8];
        UINT i;
        n = 8;
        r = GetRegisteredRawInputDevices(got, &n, size);
        for (i = 0; (int)r > 0 && i < r; i++) {
            got[i].dwFlags = RIDEV_REMOVE;
            got[i].hwndTarget = NULL;
        }
        ok = (int)r > 0 ? RegisterRawInputDevices(got, r, size) : TRUE;
        printf("Window/raw_cleanup\tok=%d\n", ok != 0);
    }
    raw_list("end");
}
