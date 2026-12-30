/* SPDX-License-Identifier: MIT
 * 微软 WM_POWERBROADCAST、SetWaitableTimer、PowerSetRequest、WM_SETTINGCHANGE、
 * WM_APPCOMMAND、WM_MOUSEHWHEEL、EM_GETSEL。请在真 Windows 桌面手动跑，别输隐私。
 * 问题：两个窗口和 EDIT 各收到哪些消息，按什么次序？颜色通知的串是什么？
 * 连续要两次、撤三次各答什么？休眠跨过截止时刻，两个定时器何时触发？
 * 文件框只看导航，不读写文件，不打印路径。F2 到 F9 见启动提示。 */
#if defined(MACFEEL_COLORS) && defined(__cplusplus)
/* 微软 C++/WinRT 的 UISettings.ColorValuesChanged、GetColorValue 和 event_token。
 * 同一份题，用 Windows SDK 的公开投影另编。背景切换时回调在哪个线程，
 * 能否在回调里退订，退订后再切还来不来？不假定接口表布局。 */
#include <windows.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.ViewManagement.h>
#include <cstdio>

using namespace winrt::Windows::UI::ViewManagement;
static void colors(const UISettings &settings)
{
    auto bg = settings.GetColorValue(UIColorType::Background);
    auto fg = settings.GetColorValue(UIColorType::Foreground);
    std::printf("thread=%lu bg=%02x%02x%02x fg=%02x%02x%02x\n", GetCurrentThreadId(),
                bg.R,bg.G,bg.B,fg.R,fg.G,fg.B);
}

int wmain()
{
    std::setvbuf(stdout,NULL,_IONBF,0);
    try {
        winrt::init_apartment(winrt::apartment_type::single_threaded);
        UISettings settings;
        colors(settings);
        static winrt::event_token token;
        token = settings.ColorValuesChanged([](const UISettings &sender, const auto &) {
            colors(sender);
            sender.ColorValuesChanged(token);
            std::puts("removed");
        });
        std::puts("Change appearance twice. Stops after 60 seconds.");
        UINT_PTR timeout = SetTimer(NULL,0,60000,NULL);
        if (!timeout) return 2;
        MSG msg;
        while (GetMessageW(&msg,NULL,0,0)>0) {
            if (msg.message==WM_TIMER && msg.wParam==timeout) break;
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(NULL,timeout);
        return 0;
    } catch (const winrt::hresult_error &error) {
        std::printf("HRESULT=%08lx\n",(DWORD)error.code().value);
        return 1;
    }
}
#else
#define WINVER 0x0602
#define _WIN32_WINNT 0x0602
#define COBJMACROS
#include <windows.h>
#include <commdlg.h>
#include <shobjidl.h>
#include <stdio.h>

static HANDLE timers[2], request;
static int windows;
static BOOL fine;
static const WCHAR property[] = L"Keainie.PreciseWheel";

static void result(const char *name, BOOL ok)
{
    DWORD error = ok ? 0 : GetLastError();
    printf("%s ok=%d error=%lu\n", name, !!ok, error);
}

static void requests(void)
{
    if (request) {
        result("close", CloseHandle(request));
        request = NULL;
        return;
    }
    REASON_CONTEXT reason = {0};
    reason.Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING;
    reason.Reason.SimpleReasonString = L"Keainie B162";
    request = PowerCreateRequest(&reason);
    result("create", request != INVALID_HANDLE_VALUE);
    if (request == INVALID_HANDLE_VALUE) { request = NULL; return; }
    for (int i=0; i<2; ++i) result("set-display", PowerSetRequest(request,PowerRequestDisplayRequired));
    for (int i=0; i<3; ++i) result("clear-display", PowerClearRequest(request,PowerRequestDisplayRequired));
    result("hold-display", PowerSetRequest(request,PowerRequestDisplayRequired));
}

static void arm(void)
{
    FILETIME ft;
    LARGE_INTEGER due;
    GetSystemTimeAsFileTime(&ft);
    due.LowPart = ft.dwLowDateTime;
    due.HighPart = ft.dwHighDateTime;
    due.QuadPart += 300000000;
    result("absolute", SetWaitableTimer(timers[0],&due,0,NULL,NULL,FALSE));
    due.QuadPart = -300000000;
    result("relative", SetWaitableTimer(timers[1],&due,0,NULL,NULL,FALSE));
}

static void dialog(HWND w, UINT key)
{
    if (key == VK_F4) {
        IFileOpenDialog *d = NULL;
        HRESULT hr = CoCreateInstance(&CLSID_FileOpenDialog,NULL,CLSCTX_INPROC_SERVER,
                                      &IID_IFileOpenDialog,(void **)&d);
        if (SUCCEEDED(hr)) { hr = IFileOpenDialog_Show(d,w); IFileOpenDialog_Release(d); }
        printf("IFileOpenDialog %08lx\n",(DWORD)hr);
        return;
    }
    WCHAR file[MAX_PATH] = {0};
    OPENFILENAMEW ofn = {0};
    ofn.lStructSize = sizeof(ofn);
    ofn.hwndOwner = w;
    ofn.lpstrFile = file;
    ofn.nMaxFile = MAX_PATH;
    ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR;
    BOOL ok = key == VK_F2 ? GetOpenFileNameW(&ofn) : GetSaveFileNameW(&ofn);
    printf("file ok=%d error=%lu\n",ok,ok ? 0 : CommDlgExtendedError());
}

static void text(HWND edit)
{
    WCHAR s[256];
    DWORD start=0, end=0;
    int n = GetWindowTextW(edit,s,256);
    SendMessageW(edit,EM_GETSEL,(WPARAM)&start,(LPARAM)&end);
    printf("EDIT %lu..%lu UTF16",start,end);
    for (int i=0; i<n; ++i) printf(" %04x",s[i]);
    puts("");
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    switch (m) {
    case WM_CREATE: {
        SCROLLINFO bar = {sizeof(bar), SIF_RANGE|SIF_POS|SIF_PAGE, 0, 100, 10, 40, 0};
        SetScrollInfo(w,SB_HORZ,&bar,TRUE);
        CreateWindowExW(WS_EX_CLIENTEDGE,L"Edit",L"A\U0001F600中B",
            WS_CHILD|WS_VISIBLE|ES_AUTOHSCROLL,10,10,340,28,w,(HMENU)1,GetModuleHandleW(NULL),NULL);
        ++windows;
        break;
    }
    case WM_HSCROLL:
    case WM_MOUSEHWHEEL: {
        int pos = GetScrollPos(w,SB_HORZ);
        if (m == WM_MOUSEHWHEEL) pos += GET_WHEEL_DELTA_WPARAM(wp)/12;
        else if (LOWORD(wp)==SB_THUMBTRACK) pos = HIWORD(wp);
        else if (LOWORD(wp)==SB_LEFT || LOWORD(wp)==SB_LINELEFT) pos=0;
        else if (LOWORD(wp)==SB_RIGHT || LOWORD(wp)==SB_LINERIGHT) pos=91;
        SetScrollPos(w,SB_HORZ,pos,TRUE);
        printf("h=%d pos=%d\n",GET_WHEEL_DELTA_WPARAM(wp),GetScrollPos(w,SB_HORZ));
        return 0;
    }
    case WM_MOUSEWHEEL: printf("v=%d\n",GET_WHEEL_DELTA_WPARAM(wp)); return 0;
    case WM_COMMAND:
        if (HIWORD(wp)==EN_CHANGE) text((HWND)lp);
        break;
    case WM_POWERBROADCAST: printf("%p power %u\n",w,(UINT)wp); return TRUE;
    case WM_SETTINGCHANGE:
        printf("%p setting %u immersive=%d\n",w,(UINT)wp,!IS_INTRESOURCE(lp) && !lstrcmpW((LPCWSTR)lp,L"ImmersiveColorSet"));
        break;
    case WM_APPCOMMAND: printf("%p command %d\n",w,GET_APPCOMMAND_LPARAM(lp)); return TRUE;
    case WM_DESTROY: if (!--windows) PostQuitMessage(0); break;
    }
    return DefWindowProcW(w,m,wp,lp);
}

int wmain(void)
{
    WNDCLASSW cls = {0};
    MSG msg;
    setvbuf(stdout,NULL,_IONBF,0);
    puts("F2 open F3 save F4 COM F5 fine F6 timers F7 display request/close F8 selection F9 execution/reset");
    HRESULT hr = CoInitializeEx(NULL,COINIT_APARTMENTTHREADED);
    cls.lpfnWndProc = proc;
    cls.hInstance = GetModuleHandleW(NULL);
    cls.hCursor = LoadCursorW(NULL,IDC_ARROW);
    cls.hbrBackground = (HBRUSH)(COLOR_WINDOW+1);
    cls.lpszClassName = L"Macfeel3";
    if (!RegisterClassW(&cls)) return 1;
    for (int i=0; i<2; ++i) {
        timers[i] = CreateWaitableTimerW(NULL,FALSE,NULL);
        if (!timers[i] || !CreateWindowW(cls.lpszClassName,i ? L"B162 B" : L"B162 A",
            WS_OVERLAPPEDWINDOW|WS_VISIBLE|WS_HSCROLL,80+i*180,100+i*210,400,200,NULL,NULL,cls.hInstance,NULL)) return 2;
    }
    BOOL execution = FALSE;
    for (;;) {
        DWORD wake = MsgWaitForMultipleObjects(2,timers,FALSE,INFINITE,QS_ALLINPUT);
        if (wake == WAIT_FAILED) { result("wait", FALSE); break; }
        if (wake < 2) { printf("%llu timer %s\n",GetTickCount64(),wake ? "relative" : "absolute"); continue; }
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) {
            if (msg.message == WM_QUIT) goto done;
            if (msg.message == WM_KEYDOWN || msg.message == WM_KEYUP) {
                UINT key = (UINT)msg.wParam;
                if (key >= VK_MEDIA_NEXT_TRACK && key <= VK_MEDIA_PLAY_PAUSE)
                    printf("%p media %x vk=%x\n",msg.hwnd,msg.message,key);
                if (msg.message == WM_KEYDOWN && key >= VK_F2 && key <= VK_F9 && !(msg.lParam & (1<<30))) {
                    HWND w = GetAncestor(msg.hwnd,GA_ROOT);
                    printf("%llu F%u\n",GetTickCount64(),key-VK_F1+1);
                    if (key<=VK_F4) dialog(w,key);
                    if (key==VK_F5) {
                        fine = !GetPropW(w,property);
                        if (fine) SetPropW(w,property,(HANDLE)1);
                        else RemovePropW(w,property);
                        printf("fine=%d\n",fine);
                    }
                    if (key==VK_F6) arm();
                    if (key==VK_F7) requests();
                    if (key==VK_F8) text(GetDlgItem(w,1));
                    if (key==VK_F9) {
                        execution = !execution;
                        printf("execution old=%lx\n",(DWORD)SetThreadExecutionState(ES_CONTINUOUS |
                            (execution ? ES_DISPLAY_REQUIRED|ES_SYSTEM_REQUIRED : 0)));
                    }
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
done:
    if (request) CloseHandle(request);
    if (execution) SetThreadExecutionState(ES_CONTINUOUS);
    for (int i=0; i<2; ++i) CloseHandle(timers[i]);
    if (SUCCEEDED(hr)) CoUninitialize();
    return 0;
}
#endif
