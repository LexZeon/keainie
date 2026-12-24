/* 桌面、窗口站的描述符走 GetSecurityInfo、SetSecurityInfo（advapi32，沙箱里就这么抄给新的）；窗口过程就是 DefWindowProcA、DefWindowProcW 本身的窗口，标题记不记得住 */
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 DS/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
static const char *sd_of(HANDLE h, SE_OBJECT_TYPE type)
{
    static char out[4][900]; static int at; char *o = out[at++ & 3]; PSECURITY_DESCRIPTOR sd = NULL; PACL acl = NULL;
    DWORD e = GetSecurityInfo(h, type, DACL_SECURITY_INFORMATION, NULL, NULL, &acl, NULL, &sd);
    if (e) { sprintf(o, "error%lu", e); return o; }
    char *s = NULL; if (!ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, 1, DACL_SECURITY_INFORMATION, &s, NULL)) { sprintf(o, "convert%lu", GetLastError()); return o; }
    snprintf(o, 900, "%s", s); LocalFree(s); LocalFree(sd); return o;
}
static PACL acl_of(const char *text, PSECURITY_DESCRIPTOR *sd)
{
    BOOL there, dflt; PACL acl = NULL; ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, sd, NULL); GetSecurityDescriptorDacl(*sd, &there, &acl, &dflt); return acl;
}
int main(void)
{
    HWINSTA st = GetProcessWindowStation(); HDESK dk = GetThreadDesktop(GetCurrentThreadId());
    say("own", "station=%d desktop=%d", !strncmp(sd_of(st, SE_WINDOW_OBJECT), "D:", 2), !strncmp(sd_of(dk, SE_WINDOW_OBJECT), "D:", 2));
    PSECURITY_DESCRIPTOR sd = NULL, s2 = NULL; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;WD)(D;;0x2;;;RC)", 1, &sd, NULL);
    SECURITY_ATTRIBUTES sa = { sizeof(sa), sd, FALSE };
    HWINSTA ws = CreateWindowStationW(L"KeainieSdSta", 0, GENERIC_ALL, &sa); say("station_window", "%s", sd_of(ws, SE_WINDOW_OBJECT)); say("station_kernel", "%s", sd_of(ws, SE_KERNEL_OBJECT));
    HDESK x = CreateDesktopW(L"KeainieSd", 0, 0, 0, GENERIC_ALL, &sa); say("desktop_window", "%s", sd_of(x, SE_WINDOW_OBJECT)); say("desktop_kernel", "%s", sd_of(x, SE_KERNEL_OBJECT));
    PACL acl = acl_of("D:(A;;0x20081;;;WD)", &s2);
    say("station_set", "%lu", SetSecurityInfo(ws, SE_WINDOW_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, acl, NULL)); say("station_after", "%s", sd_of(ws, SE_WINDOW_OBJECT));
    say("desktop_set", "%lu", SetSecurityInfo(x, SE_WINDOW_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, acl, NULL)); say("desktop_after", "%s", sd_of(x, SE_WINDOW_OBJECT));
    HWINSTA few = OpenWindowStationW(L"KeainieSdSta", FALSE, WINSTA_ENUMDESKTOPS); say("station_no_read", "%s", sd_of(few, SE_WINDOW_OBJECT));
    HWINSTA plain = CreateWindowStationW(L"KeaniePlain", 0, GENERIC_ALL, NULL); say("station_default", "%d", !strncmp(sd_of(plain, SE_WINDOW_OBJECT), "D:", 2));
    PSECURITY_DESCRIPTOR low = NULL; PACL sacl = NULL; BOOL there, dflt; ConvertStringSecurityDescriptorToSecurityDescriptorA("S:(ML;;NW;;;S-1-16-0)", 1, &low, NULL); GetSecurityDescriptorSacl(low, &there, &sacl, &dflt);
    say("desktop_label", "%lu", SetSecurityInfo(x, SE_WINDOW_OBJECT, LABEL_SECURITY_INFORMATION, NULL, NULL, NULL, sacl));
    { PSECURITY_DESCRIPTOR got = NULL; char *s = NULL; DWORD e = GetSecurityInfo(x, SE_WINDOW_OBJECT, LABEL_SECURITY_INFORMATION, NULL, NULL, NULL, NULL, &got); if (!e) ConvertSecurityDescriptorToStringSecurityDescriptorA(got, 1, LABEL_SECURITY_INFORMATION, &s, NULL); say("desktop_label_is", "%lu %s", e, s ? s : ""); }
    /* 标题 */
    WNDCLASSA a = { 0, DefWindowProcA, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "DsA" }; RegisterClassA(&a); WNDCLASSW w = { 0, DefWindowProcW, 0, 0, GetModuleHandleW(0), 0, 0, 0, 0, L"DsW" }; RegisterClassW(&w);
    const DWORD styles[] = { WS_POPUP, WS_OVERLAPPEDWINDOW };
    for (int i = 0; i < 2; i++) {
        char id[30], t[60] = ""; WCHAR u[60] = L""; HWND h = CreateWindowExA(0, "DsA", "ti\xe9tle", styles[i], 0, 0, 10, 10, 0, 0, 0, 0);
        int n = GetWindowTextA(h, t, 60), m = GetWindowTextW(h, u, 60); sprintf(id, "title_a%d", i); say(id, "%d %d last=%x u=%x len=%d find=%d", n, m, n > 2 ? (BYTE)t[2] : 0, m > 2 ? u[2] : 0, GetWindowTextLengthA(h), FindWindowA("DsA", "ti\xe9tle") == h); DestroyWindow(h);
        t[0] = 0; h = CreateWindowExW(0, L"DsW", L"ti\u00e9tle", styles[i], 0, 0, 10, 10, 0, 0, 0, 0); n = GetWindowTextA(h, t, 60); m = GetWindowTextW(h, u, 60); sprintf(id, "title_w%d", i); say(id, "%d %d last=%x u=%x", n, m, n > 2 ? (BYTE)t[2] : 0, m > 2 ? u[2] : 0); DestroyWindow(h);
        h = CreateWindowExA(0, "DsW", "mixed", styles[i], 0, 0, 10, 10, 0, 0, 0, 0); t[0] = 0; n = GetWindowTextA(h, t, 60); sprintf(id, "title_a_on_w%d", i); say(id, "%d %s", n, t); DestroyWindow(h);
        h = CreateWindowExW(0, L"DsA", L"mixed", styles[i], 0, 0, 10, 10, 0, 0, 0, 0); t[0] = 0; n = GetWindowTextA(h, t, 60); sprintf(id, "title_w_on_a%d", i); say(id, "%d %s", n, t); DestroyWindow(h);
    }
    say("end", "ok"); return 0;
}
