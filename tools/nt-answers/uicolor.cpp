// SPDX-License-Identifier: MIT
// 微软 UISettings.ColorValuesChanged：改了注册表的应用主题、广播 WM_SETTINGCHANGE 以后，事件来不来、在哪条线程、回调里退订。
#include <windows.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.ViewManagement.h>
#include <atomic>
#include <cstdio>
using namespace winrt::Windows::UI::ViewManagement;
static DWORD home; static std::atomic<int> calls;
static void set(DWORD light) { HKEY k; RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0); RegSetValueExW(k, L"AppsUseLightTheme", 0, REG_DWORD, (BYTE *)&light, 4); RegCloseKey(k); }
static void tell() { DWORD_PTR r; SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, (LPARAM)L"ImmersiveColorSet", SMTO_ABORTIFHUNG, 2000, &r); }
static void pump(int ms) { ULONGLONG end = GetTickCount64() + ms; MSG m; while (GetTickCount64() < end) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); } }
static void show(const char *what, const UISettings &s) { auto b = s.GetColorValue(UIColorType::Background), f = s.GetColorValue(UIColorType::Foreground), a = s.GetColorValue(UIColorType::Accent); printf("%s bg %02x%02x%02x%02x fg %02x%02x%02x%02x accent %02x\n", what, b.A, b.R, b.G, b.B, f.A, f.R, f.G, f.B, a.A); }
static void round(const char *name, bool broadcast)
{
    UISettings s; show(name, s); winrt::event_token token;
    int before = calls;
    token = s.ColorValuesChanged([&](const UISettings &sender, const winrt::Windows::Foundation::IInspectable &args) { ++calls; printf("event %s args %s\n", GetCurrentThreadId() == home ? "home thread" : "other thread", args ? "some" : "null"); show("  in event", sender); sender.ColorValuesChanged(token); puts("  removed inside"); });
    printf("token %s\n", token.value ? "nonzero" : "zero");
    set(0); if (broadcast) tell(); pump(1500); printf("%s dark: %d calls\n", name, calls - before); show("after dark", s);
    before = calls; set(1); if (broadcast) tell(); pump(1500); printf("%s light: %d calls\n", name, calls - before); show("after light", s);
    before = calls; auto again = s.ColorValuesChanged([&](auto &&, auto &&) { ++calls; }); if (broadcast) tell(); pump(800); printf("%s nothing changed: %d calls\n", name, calls - before);
    s.ColorValuesChanged(again); s.ColorValuesChanged(again); puts("removed twice");
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); home = GetCurrentThreadId();
    bool mta = argc > 1 && argv[1][0] == 'm';
    winrt::init_apartment(mta ? winrt::apartment_type::multi_threaded : winrt::apartment_type::single_threaded);
    try { round("broadcast", true); round("registry only", false); } catch (winrt::hresult_error const &e) { printf("error %08x\n", (unsigned)e.code()); }
    return 0;
}
