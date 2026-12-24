/* SPDX-License-Identifier: MIT */
/* 窗口题：设备和杂项（文档「GetRawInputDeviceInfoW」「RAWKEYBOARD」「GetRawInputBuffer」「GetCurrentInputMessageSource」
 * 「GetMouseMovePointsEx」「SetProcessDefaultLayout」「DrawCaption」「PrintWindow」「GetGUIThreadInfo」「WaitForInputIdle」）。window.c 引进来。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND od2_top, od2_kid;
static char od2_log[1500];
static int od2_used, od2_on;

static LRESULT CALLBACK od2_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (od2_on && od2_used < 1400 && (m == WM_PAINT || m == WM_PRINT || m == WM_PRINTCLIENT || m == WM_ERASEBKGND || m == WM_NCPAINT))
        od2_used += sprintf(od2_log + od2_used, " %c%04x(%llx,%llx)", w == od2_top ? 't' : 'k', m, m == WM_PRINT || m == WM_PRINTCLIENT ? 0ULL : (unsigned long long)(m == WM_NCPAINT ? a == 1 : 0), m == WM_PRINT || m == WM_PRINTCLIENT ? (unsigned long long)b : 0ULL);
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(w, &ps);
        RECT r = {5, 5, 25, 25};
        HBRUSH br = CreateSolidBrush(w == od2_top ? RGB(200, 10, 10) : RGB(10, 10, 200));
        FillRect(dc, &r, br);
        DeleteObject(br);
        EndPaint(w, &ps);
        return 0;
    }
    return DefWindowProcW(w, m, a, b);
}

#define OD2_ERR(x) (SetLastError(0xdead), (x))
static const char *od2_err(void)
{
    static char t[4][16];
    static int i;
    DWORD e = GetLastError();
    i = (i + 1) & 3;
    if (e == 0xdead) return "dead";
    sprintf(t[i], "%lu", e);
    return t[i];
}

static void od2_key(WORD vk, WORD scan, DWORD flags)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.wScan = scan;
    in.ki.dwFlags = flags;
    in.ki.dwExtraInfo = 0x55;
    SendInput(1, &in, sizeof in);
}

static void probe_odds(void)
{
    static const WCHAR name[] = L"KeainieOdds";
    WNDCLASSW wc;
    MSG m;
    int i, a;
    UINT n;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = od2_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    od2_top = CreateWindowExW(0, name, L"odds", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, NULL, NULL, wc.hInstance, NULL);
    od2_kid = CreateWindowExW(0, name, L"kid", WS_CHILD | WS_VISIBLE | WS_BORDER, 40, 30, 60, 40, od2_top, NULL, wc.hInstance, NULL);
    SetForegroundWindow(od2_top);
    SetFocus(od2_top);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);

    /* 设备叫什么、是什么：头一个鼠标、头一个键盘 */
    {
        RAWINPUTDEVICELIST list[32];
        int k;
        n = 32;
        a = (int)GetRawInputDeviceList(list, &n, sizeof list[0]);
        for (k = 0; k < 2; k++) {
            for (i = 0; i < a && list[i].dwType != (DWORD)k; i++) {}
            if (i >= a) {
                printf("Window/od_device_%d\tnone\n", k);
                continue;
            }
            {
                WCHAR text[300];
                RID_DEVICE_INFO di;
                UINT size = 0, got, need, copy;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICENAME, NULL, &size));
                need = size;
                printf("Window/od_device_%d\task=%d,%s,%d", k, (int)got, od2_err(), size > 10 && size < 300);
                memset(text, 0, sizeof text);
                size = 300;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICENAME, text, &size));
                printf(" name=%d,%s size=%d head=%.4ls tail=%d len=%d", got == need, od2_err(), size == 300, text, wcsstr(text, L"{378de44c-56ef-11d1-bc8c-00a0c91405dd}") != NULL || wcsstr(text, L"{884b96c3-56ef-11d1-bc8c-00a0c91405dd}") != NULL, (int)(need - lstrlenW(text)));
                size = 3;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICENAME, text, &size));
                printf(" small=%d,%s,%d", (int)got, od2_err(), size == need);
                memset(&di, 0, sizeof di);
                di.cbSize = sizeof di;
                size = sizeof di;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICEINFO, &di, &size));
                printf(" info=%d,%s,%u cb=%lu type=%lu", (int)got, od2_err(), size, di.cbSize, di.dwType);
                if (k) printf(" kb=%d,%lu,%lu,%lu,%lu", di.keyboard.dwType != 0, di.keyboard.dwKeyboardMode, di.keyboard.dwNumberOfFunctionKeys, di.keyboard.dwNumberOfIndicators, di.keyboard.dwNumberOfKeysTotal);
                else printf(" ms=%d,%d", di.mouse.dwNumberOfButtons >= 2, di.mouse.dwSampleRate < 1000);
                size = 0;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICEINFO, NULL, &size));
                printf(" infoask=%d,%u", (int)got, size);
                di.cbSize = 8;
                size = sizeof di;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICEINFO, &di, &size));
                printf(" badcb=%d,%s", (int)got, od2_err());
                size = 0;
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, RIDI_PREPARSEDDATA, NULL, &size));
                copy = got;
                printf(" pre=%d,%s,%u", (int)copy, od2_err(), size);
                size = 10;
                got = OD2_ERR(GetRawInputDeviceInfoW((HANDLE)0x1234, RIDI_DEVICENAME, NULL, &size));
                printf(" bad=%d,%s", (int)got, od2_err());
                got = OD2_ERR(GetRawInputDeviceInfoW(list[i].hDevice, 0x1234, NULL, &size));
                printf(" badcmd=%d,%s", (int)got, od2_err());
                got = OD2_ERR(GetRawInputDeviceInfoA(list[i].hDevice, RIDI_DEVICENAME, NULL, &size));
                printf(" ansi=%d,%d\n", (int)got, size == need);
            }
        }
    }

    /* 键盘的原始输入：按、松、扩展键、只给扫描码的、不要老消息的 */
    {
        RAWINPUTDEVICE rd = {1, 6, 0, NULL};
        static const struct { WORD vk, scan; DWORD flags; } keys[] = {{'Q', 0x10, 0}, {'Q', 0x10, KEYEVENTF_KEYUP}, {VK_RIGHT, 0x4d, KEYEVENTF_EXTENDEDKEY}, {VK_RIGHT, 0x4d, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP}, {VK_SHIFT, 0, 0}, {VK_SHIFT, 0, KEYEVENTF_KEYUP}, {0, 0x1d, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY}, {0, 0x1d, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP}, {VK_MENU, 0x38, 0}, {'Q', 0x10, 0}, {'Q', 0x10, KEYEVENTF_KEYUP}, {VK_MENU, 0x38, KEYEVENTF_KEYUP}};
        a = OD2_ERR(RegisterRawInputDevices(&rd, 1, sizeof rd));
        printf("Window/od_rawkey\treg=%d,%s", a, od2_err());
        for (i = 0; i < 12; i++) {
            od2_key(keys[i].vk, keys[i].scan, keys[i].flags);
            Sleep(20);
            printf(" [");
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_INPUT) {
                    RAWINPUT ri;
                    UINT size = sizeof ri;
                    memset(&ri, 0, sizeof ri);
                    n = GetRawInputData((HRAWINPUT)m.lParam, RID_INPUT, &ri, &size, sizeof(RAWINPUTHEADER));
                    printf("%u:%lu,%lu,%d,%llx:%x,%x,%x,%x,%x,%lx ", n, ri.header.dwType, ri.header.dwSize, ri.header.hDevice != NULL, (unsigned long long)ri.header.wParam, ri.data.keyboard.MakeCode, ri.data.keyboard.Flags, ri.data.keyboard.Reserved, ri.data.keyboard.VKey, ri.data.keyboard.Message, ri.data.keyboard.ExtraInformation);
                } else if (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST) printf("%x(%llx) ", m.message, (unsigned long long)m.wParam);
                DispatchMessageW(&m);
            }
            printf("]");
        }
        printf("\n");
        rd.dwFlags = RIDEV_NOLEGACY;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        od2_key('W', 0x11, 0);
        Sleep(20);
        printf("Window/od_rawkey_nolegacy\t");
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (m.message == WM_INPUT || (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST)) printf("%x ", m.message);
            DispatchMessageW(&m);
        }
        printf("async=%d state=%d ", GetAsyncKeyState('W') < 0, GetKeyState('W') < 0);
        od2_key('W', 0x11, KEYEVENTF_KEYUP);
        Sleep(20);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (m.message == WM_INPUT || (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST)) printf("%x ", m.message);
            DispatchMessageW(&m);
        }
        printf("\n");
        rd.dwFlags = 0;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        /* 一次拿一批 */
        od2_key('E', 0x12, 0);
        od2_key('E', 0x12, KEYEVENTF_KEYUP);
        Sleep(20);
        {
            static BYTE buf[1024];
            RAWINPUT *ri = (RAWINPUT *)buf;
            UINT size = 0;
            n = OD2_ERR(GetRawInputBuffer(NULL, &size, sizeof(RAWINPUTHEADER)));
            printf("Window/od_rawbuffer\task=%d,%s,%u", (int)n, od2_err(), size);
            size = sizeof buf;
            memset(buf, 0, sizeof buf);
            n = OD2_ERR(GetRawInputBuffer(ri, &size, sizeof(RAWINPUTHEADER)));
            printf(" got=%d,%s,%u", (int)n, od2_err(), size);
            if ((int)n > 0) printf(" first=%lu,%lu,%x,%x,%x", ri->header.dwType, ri->header.dwSize, ri->data.keyboard.MakeCode, ri->data.keyboard.Flags, ri->data.keyboard.VKey);
            if ((int)n > 1) {
                ri = (RAWINPUT *)((BYTE *)ri + ((ri->header.dwSize + 7) & ~7u));
                printf(" second=%lu,%lu,%x,%x,%x", ri->header.dwType, ri->header.dwSize, ri->data.keyboard.MakeCode, ri->data.keyboard.Flags, ri->data.keyboard.VKey);
            }
            size = sizeof buf;
            n = OD2_ERR(GetRawInputBuffer((RAWINPUT *)buf, &size, sizeof(RAWINPUTHEADER)));
            printf(" empty=%d,%s,%u", (int)n, od2_err(), size);
            n = OD2_ERR(GetRawInputBuffer((RAWINPUT *)buf, &size, 3));
            printf(" badhead=%d,%s left:", (int)n, od2_err());
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_INPUT || (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST)) printf(" %x", m.message);
                DispatchMessageW(&m);
            }
            printf("\n");
            /* 地方不够全放下的 */
            od2_key('E', 0x12, 0);
            od2_key('E', 0x12, KEYEVENTF_KEYUP);
            od2_key('D', 0x20, 0);
            od2_key('D', 0x20, KEYEVENTF_KEYUP);
            Sleep(20);
            printf("Window/od_rawbuffer_fit\t");
            {
                static const UINT rooms[] = {39, 60, 88, 1024, 1024};
                for (i = 0; i < 5; i++) {
                    memset(buf, 0, sizeof buf);
                    size = rooms[i];
                    n = OD2_ERR(GetRawInputBuffer((RAWINPUT *)buf, &size, sizeof(RAWINPUTHEADER)));
                    printf("%s%u=%d,%s,%u:%x,%x", i ? " " : "", rooms[i], (int)n, od2_err(), size, ((RAWINPUT *)buf)->data.keyboard.VKey, ((RAWINPUT *)buf)->data.keyboard.Flags);
                }
            }
            n = OD2_ERR(GetRawInputBuffer(NULL, &size, sizeof(RAWINPUTHEADER)));
            printf(" ask=%d,%s,%u\n", (int)n, od2_err(), size);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        }
        rd.dwFlags = RIDEV_REMOVE;
        rd.hwndTarget = NULL;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
    }

    /* 现在这条消息是哪来的 */
    {
        INPUT_MESSAGE_SOURCE src;
        BOOL(WINAPI *get)(INPUT_MESSAGE_SOURCE *) = (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "GetCurrentInputMessageSource");
        memset(&src, 0xff, sizeof src);
        a = OD2_ERR(get(&src));
        printf("Window/od_source\tnone=%d,%s,%x,%x", a, od2_err(), src.deviceType, src.originId);
        od2_key('R', 0x13, 0);
        Sleep(20);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (m.message == WM_KEYDOWN) {
                get(&src);
                printf(" key=%x,%x", src.deviceType, src.originId);
                TranslateMessage(&m);
            } else if (m.message == WM_CHAR) {
                get(&src);
                printf(" char=%x,%x", src.deviceType, src.originId);
            }
            DispatchMessageW(&m);
        }
        od2_key('R', 0x13, KEYEVENTF_KEYUP);
        {
            POINT p = {20, 20};
            ClientToScreen(od2_top, &p);
            SetCursorPos(p.x, p.y);
            Sleep(20);
            mouse_event(MOUSEEVENTF_MOVE, 3, 0, 0, 0);
            Sleep(20);
            a = 0;
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_MOUSEMOVE) get(&src), a = 1;
                DispatchMessageW(&m);
            }
            printf(" mouse=%d,%x,%x", a, src.deviceType, src.originId);
        }
        PostMessageW(od2_top, WM_USER, 0, 0);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            if (m.message == WM_USER) get(&src), printf(" posted=%x,%x", src.deviceType, src.originId);
        a = OD2_ERR(get(NULL));
        printf(" null=%d,%s\n", a, od2_err());
    }

    /* 光标最近走过的点 */
    {
        MOUSEMOVEPOINT in, out[64];
        POINT p;
        int x;
        GetCursorPos(&p);
        for (x = 1; x <= 3; x++) {
            mouse_event(MOUSEEVENTF_MOVE, 5, 2, 0, 0x10 + x);
            Sleep(15);
        }
        GetCursorPos(&p);
        memset(&in, 0, sizeof in);
        in.x = p.x & 0xffff;
        in.y = p.y & 0xffff;
        memset(out, 0xff, sizeof out);
        a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 3, GMMP_USE_DISPLAY_POINTS));
        printf("Window/od_points\tn=%d,%s first=%d,%d time=%d extra=%llx order=%d", a, od2_err(), out[0].x == in.x, out[0].y == in.y, out[0].time != 0, (unsigned long long)out[0].dwExtraInfo, out[1].x != out[0].x);
        in.x = 7;
        in.y = 7;
        a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 3, GMMP_USE_DISPLAY_POINTS));
        printf(" missing=%d,%s", a, od2_err());
        a = OD2_ERR(GetMouseMovePointsEx(3, &in, out, 3, GMMP_USE_DISPLAY_POINTS));
        printf(" size=%d,%s", a, od2_err());
        a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 65, GMMP_USE_DISPLAY_POINTS));
        printf(" many=%d,%s", a, od2_err());
        a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 3, 9));
        printf(" how=%d,%s\n", a, od2_err());
        /* 走过的点，分辨率给 0、9、细的 */
        {
            static const DWORD hows[] = {0, 9, GMMP_USE_HIGH_RESOLUTION_POINTS};
            GetCursorPos(&p);
            printf("Window/od_points_how\t");
            for (i = 0; i < 3; i++) {
                memset(&in, 0, sizeof in);
                memset(out, 0, sizeof out);
                in.x = i == 2 ? (p.x * 65536 + GetSystemMetrics(SM_CXVIRTUALSCREEN) - 1) / GetSystemMetrics(SM_CXVIRTUALSCREEN) : p.x;
                in.y = i == 2 ? (p.y * 65536 + GetSystemMetrics(SM_CYVIRTUALSCREEN) - 1) / GetSystemMetrics(SM_CYVIRTUALSCREEN) : p.y;
                a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 2, hows[i]));
                printf("%s%lu=%d,%s", i ? " " : "", hows[i], a > 0 ? 1 : a, od2_err());
            }
            a = OD2_ERR(GetMouseMovePointsEx(sizeof in, NULL, out, 2, GMMP_USE_DISPLAY_POINTS));
            printf(" nofrom=%d,%s", a, od2_err());
            in.x = p.x;
            in.y = p.y;
            in.time = 0;
            a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, NULL, 2, GMMP_USE_DISPLAY_POINTS));
            printf(" noroom=%d,%s", a, od2_err());
            a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 0, GMMP_USE_DISPLAY_POINTS));
            printf(" zero=%d,%s", a, od2_err());
            a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, -1, GMMP_USE_DISPLAY_POINTS));
            printf(" neg=%d,%s", a, od2_err());
            in.time = 1;
            a = OD2_ERR(GetMouseMovePointsEx(sizeof in, &in, out, 2, GMMP_USE_DISPLAY_POINTS));
            printf(" badtime=%d,%s\n", a, od2_err());
        }
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }

    /* 默认从右往左：以后建的顶层窗口带 WS_EX_LAYOUTRTL */
    {
        DWORD was = 9;
        HWND w, k;
        a = OD2_ERR(SetProcessDefaultLayout(LAYOUT_RTL));
        GetProcessDefaultLayout(&was);
        printf("Window/od_layout\tset=%d,%s,%lu", a, od2_err(), was);
        w = CreateWindowExW(0, name, L"r", WS_POPUP, 0, 0, 50, 50, NULL, NULL, wc.hInstance, NULL);
        k = CreateWindowExW(0, name, L"r", WS_CHILD, 0, 0, 50, 50, od2_top, NULL, wc.hInstance, NULL);
        printf(" top=%lx kid=%lx", (unsigned long)GetWindowLongW(w, GWL_EXSTYLE), (unsigned long)GetWindowLongW(k, GWL_EXSTYLE));
        DestroyWindow(w);
        DestroyWindow(k);
        a = OD2_ERR(SetProcessDefaultLayout(0x10));
        printf(" bad=%d,%s", a, od2_err());
        SetProcessDefaultLayout(0);
        a = OD2_ERR(GetProcessDefaultLayout(NULL));
        printf(" null=%d,%s\n", a, od2_err());
    }

    /* 印窗口：整个、只有客户区；发了哪些、画出来的在哪 */
    {
        HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
        HBITMAP bm = CreateCompatibleBitmap(screen, 320, 220);
        RECT all = {0, 0, 320, 220}, w, c;
        POINT p = {0, 0};
        int k;
        SelectObject(dc, bm);
        GetWindowRect(od2_top, &w);
        ClientToScreen(od2_top, &p);
        for (k = 0; k < 2; k++) {
            FillRect(dc, &all, GetStockObject(GRAY_BRUSH));
            od2_used = 0;
            od2_log[0] = 0;
            od2_on = 1;
            a = OD2_ERR(PrintWindow(od2_top, dc, k ? PW_CLIENTONLY : 0));
            od2_on = 0;
            c.left = k ? 0 : p.x - w.left;
            c.top = k ? 0 : p.y - w.top;
            printf("Window/od_print_%s\tret=%d,%s own=%06lx kid=%06lx back=%06lx out=%06lx msgs:%s\n", k ? "client" : "whole", a, od2_err(), (unsigned long)GetPixel(dc, c.left + 10, c.top + 10), (unsigned long)GetPixel(dc, c.left + 41 + 10, c.top + 31 + 10), (unsigned long)GetPixel(dc, c.left + 35, c.top + 15), (unsigned long)GetPixel(dc, 318, 218), od2_log);
        }
        DeleteDC(dc);
        DeleteObject(bm);
        ReleaseDC(NULL, screen);
    }

    /* 窗口上的 16 位格、显示不显示指针、触摸 */
    {
        WNDCLASSW w2 = wc;
        HWND w;
        w2.lpszClassName = L"KeainieOddsExtra";
        w2.cbWndExtra = 8;
        RegisterClassW(&w2);
        w = CreateWindowExW(0, w2.lpszClassName, L"x", WS_POPUP, 0, 0, 20, 20, NULL, NULL, wc.hInstance, NULL);
        a = OD2_ERR(SetWindowWord(w, 2, 0x1234));
        printf("Window/od_word\tset=%x,%s", a, od2_err());
        a = OD2_ERR(GetWindowWord(w, 2));
        printf(" get=%x,%s long=%lx", a, od2_err(), (unsigned long)GetWindowLongW(w, 0));
        a = OD2_ERR(SetWindowWord(w, 2, 0x5678));
        printf(" again=%x,%s", a, od2_err());
        a = OD2_ERR(GetWindowWord(w, 7));
        printf(" past=%x,%s", a, od2_err());
        a = OD2_ERR(SetWindowWord(w, 7, 1));
        printf(",%x,%s", a, od2_err());
        a = OD2_ERR(SetWindowWord(w, -12, 1));
        printf(" neg=%x,%s", a, od2_err());
        a = OD2_ERR(SetWindowWord((HWND)0x1234, 0, 1));
        printf(" bad=%x,%s\n", a, od2_err());
        DestroyWindow(w);
        UnregisterClassW(w2.lpszClassName, wc.hInstance);
    }
    {
        HMENU sys = GetSystemMenu(od2_top, FALSE), mine = CreatePopupMenu();
        AppendMenuW(mine, MF_STRING, 5, L"x");
        printf("Window/od_misc\tsys=%d", sys != NULL);
        a = OD2_ERR(DragDetect(od2_top, (POINT){5, 5}));
        printf(" drag=%d,%s", a, od2_err());
        a = OD2_ERR((int)GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) > 0);
        printf(" res=%d", a);
        a = OD2_ERR(IsHungAppWindow(od2_top));
        printf(" hung=%d", a);
        a = OD2_ERR(IsHungAppWindow((HWND)0x1234));
        printf(",%d,%s", a, od2_err());
        a = OD2_ERR(LockSetForegroundWindow(LSFW_UNLOCK));
        printf(" lock=%d,%s", a, od2_err());
        a = OD2_ERR(AllowSetForegroundWindow(GetCurrentProcessId()));
        printf(" allow=%d,%s", a, od2_err());
        a = OD2_ERR(SwitchToThread());
        a = OD2_ERR(GetWindowModuleFileNameW(od2_top, (WCHAR[300]){0}, 300) > 0);
        printf(" module=%d,%s\n", a, od2_err());
        DestroyMenu(mine);
    }
    DestroyWindow(od2_top);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    UnregisterClassW(name, wc.hInstance);
}
