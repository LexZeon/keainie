/* SPDX-License-Identifier: MIT
 * 窗口站和桌面：建、开、名字、换过去、列出来、关、描述符、子进程落在哪、别的桌面上的窗口看不看得见。
 * 依据（文档名）：「CreateWindowStationW」「OpenWindowStationW」「SetProcessWindowStation」「CreateDesktopW」「OpenDesktopW」「SetThreadDesktop」
 * 「CloseDesktop」「CloseWindowStation」「GetUserObjectInformationW」「SetUserObjectInformationW」「EnumDesktopsW」「EnumDesktopWindows」
 * 「Window Station and Desktop Creation」「Process Connection to a Window Station」「Thread Connection to a Desktop」。
 * 没有名字的窗口站叫什么跟着登录号走，不照抄，只说样子。 */
#include <windows.h>
#include <sddl.h>
#include <stdio.h>
#include <stdarg.h>
static void say(const char *id, const char *f, ...)
{
    char line[2000]; va_list a; va_start(a, f); vsnprintf(line, sizeof(line), f, a); va_end(a);
    printf("答 XS/%s %s\n", id, line); fflush(stdout);
}
#define E() ((unsigned long)GetLastError())
#define ZERO() SetLastError(0x309)
static char mine[80]; /* 没名字的那个叫什么 */
/* 名字里的登录号换成样子：每段连着的十六进制数字写成 # */
static const char *look(const WCHAR *w)
{
    static char out[4][200]; static int at; char *o = out[at++ & 3], *s = o;
    if (!w) return "null";
    char raw[200]; WideCharToMultiByte(CP_UTF8, 0, w, -1, raw, 200, 0, 0);
    if (strncmp(raw, "Service-", 8)) { strcpy(o, raw); return o; }
    for (char *p = raw; *p;) {
        if (p > raw && (p[-1] == 'x' || p[-1] == '-') && isxdigit((unsigned char)*p) && !(p[0] == '0' && p[1] == 'x')) { *s++ = '#'; while (isxdigit((unsigned char)*p)) p++; }
        else *s++ = *p++;
    }
    *s = 0; return o;
}
static const char *name_of(HANDLE h)
{
    static WCHAR w[4][120]; static int at; WCHAR *b = w[at++ & 3]; DWORD n = 0; b[0] = 0;
    if (!h) return "none";
    if (!GetUserObjectInformationW(h, UOI_NAME, b, 240, &n)) { static char e[4][30]; char *o = e[at & 3]; sprintf(o, "error%lu", E()); return o; }
    return look(b);
}
static void about(const char *id, HANDLE h)
{
    BYTE b[400]; DWORD n; char line[600] = "";
    for (int i = 0; i <= 8; i++) {
        memset(b, 0, sizeof(b)); n = 0xdead; ZERO(); BOOL ok = GetUserObjectInformationW(h, i, b, sizeof(b), &n);
        sprintf(line + strlen(line), " %d=%d,%lx,%lu", i, ok, i == 2 && ok ? 0ul : (unsigned long)n, ok ? 0ul : E());
        if (ok && i == 1) sprintf(line + strlen(line), ":%lx,%lx,%lx", *(DWORD *)b, *(DWORD *)(b + 4), *(DWORD *)(b + 8));
        if (ok && i == 3) sprintf(line + strlen(line), ":%ls", (WCHAR *)b);
        if (ok && i == 5) sprintf(line + strlen(line), ":%lu", *(DWORD *)b);
        if (ok && i == 6) sprintf(line + strlen(line), ":%lu", *(DWORD *)b);
    }
    say(id, "%s", line + 1);
}
static char all[1500];
static BOOL CALLBACK name_cb(LPWSTR n, LPARAM p) { strcat(all, " "); strcat(all, look(n)); (void)p; return TRUE; }
static BOOL CALLBACK wnd_cb(HWND w, LPARAM p) { char c[60]; GetClassNameA(w, c, 60); if (!strncmp(c, "Xsta", 4)) { char t[60] = ""; GetWindowTextA(w, t, 60); strcat(all, " "); strcat(all, t); } (void)p; return TRUE; }
static const char *windows_of(HDESK d) { all[0] = 0; ZERO(); BOOL ok = EnumDesktopWindows(d, wnd_cb, 0); sprintf(all + strlen(all), " ok=%d e=%lu", ok, ok ? 0ul : E()); return all + 1; }
static const char *sddl(HANDLE h, SECURITY_INFORMATION what)
{
    static char out[4][900]; static int at; char *o = out[at++ & 3]; BYTE sd[2000]; DWORD n = 0; ZERO();
    if (!GetUserObjectSecurity(h, &what, sd, sizeof(sd), &n)) { sprintf(o, "error%lu", E()); return o; }
    char *s = NULL; if (!ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, 1, what, &s, NULL)) { sprintf(o, "convert%lu", E()); return o; }
    snprintf(o, 900, "%s", s); LocalFree(s); return o;
}
static HWND make(const char *text)
{
    WNDCLASSA c = { 0, DefWindowProcA, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "Xsta" }; RegisterClassA(&c);
    return CreateWindowExA(0, "Xsta", text, WS_POPUP, 0, 0, 10, 10, 0, 0, 0, 0);
}
static HDESK other; static HWINSTA fresh; static HANDLE go, ready;
static DWORD WINAPI on_other(void *p)
{
    (void)p; ZERO(); BOOL ok = SetThreadDesktop(other); unsigned long e = ok ? 0 : E();
    say("set_thread", "%d e=%lu now=%s same=%d", ok, e, name_of(GetThreadDesktop(GetCurrentThreadId())), GetThreadDesktop(GetCurrentThreadId()) == other);
    HWND w = make("there"); say("window_there", "%d mine=%d", w != 0, IsWindow(w));
    HDESK first = GetThreadDesktop(GetCurrentThreadId()); ZERO(); ok = SetThreadDesktop((HDESK)p); say("set_thread_with_window", "%d e=%lu", ok, ok ? 0ul : E()); SetThreadDesktop(first);
    say("find_from_there", "here=%d there=%d", FindWindowA("Xsta", "here") != 0, FindWindowA("Xsta", "there") == w);
    all[0] = 0; EnumWindows(wnd_cb, 0); say("enum_from_there", "%s", all);
    say("focus_there", "fg=%d desk=%d", GetForegroundWindow() == w, GetDesktopWindow() != 0);
    SetEvent(ready); MSG m; int got = 0;
    while (MsgWaitForMultipleObjects(1, &go, FALSE, 5000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) if (m.message == WM_APP) got = (int)m.wParam;
    say("post_across", "%d", got);
    DestroyWindow(w); return 0;
}
static int child(const char *how)
{
    char id[40]; HWINSTA s = GetProcessWindowStation(); HDESK d = GetThreadDesktop(GetCurrentThreadId());
    sprintf(id, "child_%s", how);
    DWORD fs = 0, fd = 0; GetHandleInformation(s, &fs); GetHandleInformation(d, &fd);
    say(id, "station=%s desktop=%s flags=%lx,%lx", name_of(s), name_of(d), fs, fd);
    HWND w = make("child"); sprintf(id, "child_%s_window", how);
    say(id, "%d here=%d there=%d", w != 0, FindWindowA("Xsta", "here") != 0, FindWindowA("Xsta", "there") != 0);
    return 7;
}
static void run(const char *how, WCHAR *desktop)
{
    WCHAR self[MAX_PATH], line[500]; char id[40]; GetModuleFileNameW(0, self, MAX_PATH); swprintf(line, 500, L"\"%ls\" child %hs", self, how);
    STARTUPINFOW si = { sizeof(si) }; PROCESS_INFORMATION pi = { 0 }; si.lpDesktop = desktop; DWORD code = 0;
    ZERO(); BOOL ok = CreateProcessW(self, line, 0, 0, 0, 0, 0, 0, &si, &pi); unsigned long e = ok ? 0 : E();
    if (ok) { if (WaitForSingleObject(pi.hProcess, 15000)) { TerminateProcess(pi.hProcess, 99); } GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
    sprintf(id, "run_%s", how); say(id, "%d e=%lu code=%lx", ok, e, code);
}
int main(int argc, char **argv)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    if (argc > 2 && !strcmp(argv[1], "child")) return child(argv[2]);
    HWINSTA st = GetProcessWindowStation(), st2 = GetProcessWindowStation(); HDESK dk = GetThreadDesktop(GetCurrentThreadId()); DWORD f = 0, n; BOOL ok;
    make("here");
    say("own", "%s %s same=%d", name_of(st), name_of(dk), st == st2 && dk == GetThreadDesktop(GetCurrentThreadId()));
    GetHandleInformation(st, &f); say("own_flags", "%lx", f); GetHandleInformation(dk, &f); say("own_desktop_flags", "%lx", f);
    about("station_about", st); about("desktop_about", dk);
    { WCHAR w[20]; n = 0; ZERO(); ok = GetUserObjectInformationW(st, UOI_NAME, w, 4, &n); say("name_short", "%d need=%lu e=%lu", ok, n, ok ? 0ul : E()); ZERO(); ok = GetUserObjectInformationW(st, UOI_NAME, w, 16, NULL); say("name_no_need", "%d e=%lu", ok, ok ? 0ul : E()); ZERO(); ok = GetUserObjectInformationW((HANDLE)0x7ffc, UOI_NAME, w, 16, &n); say("name_bad", "%d e=%lu", ok, ok ? 0ul : E()); HANDLE ev = CreateEventW(0, 0, 0, 0); ZERO(); ok = GetUserObjectInformationW(ev, UOI_NAME, w, 16, &n); say("name_event", "%d e=%lu", ok, ok ? 0ul : E()); CloseHandle(ev); char a[20] = ""; n = 0; ok = GetUserObjectInformationA(st, UOI_NAME, a, 20, &n); say("name_narrow", "%d %s need=%lu", ok, a, n); }
    all[0] = 0; ZERO(); ok = EnumWindowStationsW(name_cb, 0); say("stations", "%d%s", ok, all);
    all[0] = 0; ZERO(); ok = EnumDesktopsW(st, name_cb, 0); say("desktops", "%d%s", ok, all);
    say("sd_station", "%d", !strncmp(sddl(st, DACL_SECURITY_INFORMATION), "D:", 2)); say("sd_desktop", "%d", !strncmp(sddl(dk, DACL_SECURITY_INFORMATION), "D:", 2));
    { SECURITY_INFORMATION si = DACL_SECURITY_INFORMATION; n = 0; ZERO(); ok = GetUserObjectSecurity(st, &si, NULL, 0, &n); say("sd_need", "%d need=%d e=%lu", ok, n > 20, ok ? 0ul : E()); }
    /* 没名字的窗口站 */
    ZERO(); fresh = CreateWindowStationW(NULL, 0, GENERIC_READ | WINSTA_CREATEDESKTOP, NULL); say("create", "%d e=%lu %s", fresh != 0, fresh ? 0ul : E(), name_of(fresh));
    ZERO(); HWINSTA again = CreateWindowStationW(NULL, 0, GENERIC_READ | WINSTA_CREATEDESKTOP, NULL); say("create_again", "%d e=%lu %s same=%d", again != 0, E(), name_of(again), again == fresh);
    ZERO(); HWINSTA only = CreateWindowStationW(NULL, CWF_CREATE_ONLY, GENERIC_READ, NULL); say("create_only", "%d e=%lu", only != 0, E()); if (only) CloseWindowStation(only);
    if (again) { ZERO(); ok = CloseWindowStation(again); say("close_station", "%d e=%lu", ok, ok ? 0ul : E()); ZERO(); ok = CloseWindowStation(again); say("close_station_twice", "%d e=%lu", ok, ok ? 0ul : E()); }
    about("fresh_about", fresh);
    ZERO(); HWINSTA named = CreateWindowStationW(L"KeainieSta", 0, WINSTA_ALL_ACCESS, NULL); say("create_named", "%d e=%lu %s", named != 0, E(), name_of(named));
    ZERO(); HWINSTA hit = OpenWindowStationW(L"keainiesta", FALSE, WINSTA_READATTRIBUTES); say("open_named", "%d e=%lu %s", hit != 0, hit ? 0ul : E(), name_of(hit)); if (hit) CloseWindowStation(hit);
    ZERO(); hit = OpenWindowStationW(L"NoSuchSta", FALSE, WINSTA_READATTRIBUTES); say("open_missing", "%d e=%lu", hit != 0, hit ? 0ul : E());
    ZERO(); hit = OpenWindowStationW(L"WinSta0", TRUE, WINSTA_READATTRIBUTES); f = 0; if (hit) GetHandleInformation(hit, &f); say("open_own", "%d e=%lu same=%d flags=%lx", hit != 0, hit ? 0ul : E(), hit == st, f); if (hit) CloseWindowStation(hit);
    ZERO(); hit = CreateWindowStationW(L"a\\b", 0, WINSTA_READATTRIBUTES, NULL); say("create_slash", "%d e=%lu", hit != 0, hit ? 0ul : E());
    ZERO(); hit = CreateWindowStationW(L"", 0, WINSTA_READATTRIBUTES, NULL); say("create_empty", "%d e=%lu %s", hit != 0, hit ? 0ul : E(), name_of(hit)); if (hit) CloseWindowStation(hit);
    all[0] = 0; EnumWindowStationsW(name_cb, 0); say("stations_now", "named=%d fresh=%d own=%d", strstr(all, "KeainieSta") != 0, strstr(all, "Service-") != 0, strstr(all, "WinSta0") != 0);
    all[0] = 0; ZERO(); ok = EnumDesktopsW(fresh, name_cb, 0); say("desktops_fresh", "%d e=%lu%s", ok, ok ? 0ul : E(), all);
    all[0] = 0; ZERO(); ok = EnumDesktopsW(named, name_cb, 0); say("desktops_named", "%d e=%lu%s", ok, ok ? 0ul : E(), all);
    /* 桌面建在进程的窗口站里；换过去再建 */
    ZERO(); other = CreateDesktopW(L"KeainieDesk", 0, 0, 0, GENERIC_ALL, 0); say("desktop", "%d e=%lu %s", other != 0, other ? 0ul : E(), name_of(other)); about("desktop_new_about", other);
    ZERO(); HDESK d2 = CreateDesktopW(L"keainiedesk", 0, 0, 0, DESKTOP_READOBJECTS, 0); say("desktop_again", "%d e=%lu %s same=%d", d2 != 0, E(), name_of(d2), d2 == other); if (d2) { ZERO(); ok = CloseDesktop(d2); say("close_desktop", "%d e=%lu", ok, ok ? 0ul : E()); ZERO(); ok = CloseDesktop(d2); say("close_desktop_twice", "%d e=%lu", ok, ok ? 0ul : E()); }
    ZERO(); d2 = OpenDesktopW(L"NoSuchDesk", 0, 0, DESKTOP_READOBJECTS); say("desktop_missing", "%d e=%lu", d2 != 0, d2 ? 0ul : E());
    ZERO(); d2 = OpenDesktopW(L"KEAINIEDESK", 0, TRUE, DESKTOP_READOBJECTS); f = 0; if (d2) GetHandleInformation(d2, &f); say("desktop_open", "%d e=%lu %s flags=%lx", d2 != 0, d2 ? 0ul : E(), name_of(d2), f); if (d2) CloseDesktop(d2);
    ZERO(); d2 = CreateDesktopW(L"a\\b", 0, 0, 0, GENERIC_ALL, 0); say("desktop_slash", "%d e=%lu", d2 != 0, d2 ? 0ul : E());
    ZERO(); d2 = CreateDesktopW(NULL, 0, 0, 0, GENERIC_ALL, 0); say("desktop_null", "%d e=%lu", d2 != 0, d2 ? 0ul : E());
    ZERO(); d2 = CreateDesktopW(L"", 0, 0, 0, GENERIC_ALL, 0); say("desktop_empty", "%d e=%lu", d2 != 0, d2 ? 0ul : E());
    ZERO(); d2 = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS); say("desktop_input", "%d e=%lu %s", d2 != 0, d2 ? 0ul : E(), name_of(d2)); if (d2) CloseDesktop(d2);
    all[0] = 0; EnumDesktopsW(st, name_cb, 0); say("desktops_now", "new=%d default=%d", strstr(all, "KeainieDesk") != 0, strstr(all, "Default") != 0);
    all[0] = 0; ZERO(); ok = EnumDesktopsW(NULL, name_cb, 0); say("desktops_null", "%d new=%d", ok, strstr(all, "KeainieDesk") != 0);
    ZERO(); ok = SetThreadDesktop(other); say("set_main", "%d e=%lu now=%s", ok, ok ? 0ul : E(), name_of(GetThreadDesktop(GetCurrentThreadId())));
    go = CreateEventW(0, 1, 0, 0); ready = CreateEventW(0, 1, 0, 0);
    HANDLE t = CreateThread(0, 0, on_other, dk, 0, 0); WaitForSingleObject(ready, 8000);
    say("windows_here", "%s", windows_of(dk)); say("windows_there", "%s", windows_of(other)); say("windows_null", "%s", windows_of(NULL));
    HWND far_one = 0; far_one = FindWindowA("Xsta", "there"); say("find_across", "%d", far_one != 0);
    { extern HWND FindWindowExA(HWND, HWND, LPCSTR, LPCSTR); say("find_ex_across", "%d", FindWindowExA(0, 0, "Xsta", "there") != 0); }
    { DWORD tid = GetThreadId(t); all[0] = 0; EnumThreadWindows(tid, wnd_cb, 0); say("thread_windows", "%s", all); ok = PostThreadMessageA(tid, WM_NULL, 0, 0); say("post_thread", "%d", ok); HDESK of = GetThreadDesktop(tid); say("desktop_of_thread", "%s same=%d", name_of(of), of == other); }
    { SetLastError(0); HWND found = 0; HWND scan = 0; (void)scan; EnumDesktopWindows(other, wnd_cb, 0); (void)found; }
    ZERO(); ok = CloseDesktop(other); say("close_in_use", "%d e=%lu", ok, ok ? 0ul : E());
    SetEvent(go); WaitForSingleObject(t, 8000);
    ZERO(); ok = CloseDesktop(dk); say("close_own", "%d e=%lu", ok, ok ? 0ul : E());
    ZERO(); ok = CloseWindowStation(st); say("close_own_station", "%d e=%lu", ok, ok ? 0ul : E());
    ZERO(); ok = CloseHandle(st); say("close_handle_station", "%d e=%lu", ok, ok ? 0ul : E());
    /* 子进程 */
    HDESK keep = CreateDesktopW(L"KeainieKeep", 0, 0, 0, GENERIC_ALL, 0);
    run("plain", NULL); run("empty", L""); run("named", L"KeainieKeep"); run("full", L"WinSta0\\KeainieKeep"); run("case", L"winsta0\\keainiekeep"); run("missing", L"WinSta0\\NoSuchDesk"); run("missing_station", L"NoSuchSta\\Default");
    /* 换到新的窗口站里建桌面 */
    ZERO(); ok = SetProcessWindowStation(fresh); say("set_station", "%d e=%lu now=%s same=%d desk=%s", ok, ok ? 0ul : E(), name_of(GetProcessWindowStation()), GetProcessWindowStation() == fresh, name_of(GetThreadDesktop(GetCurrentThreadId())));
    ZERO(); HDESK in = CreateDesktopW(L"sbox", 0, 0, 0, DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | READ_CONTROL | WRITE_DAC | WRITE_OWNER, 0); say("desktop_in_fresh", "%d e=%lu %s", in != 0, in ? 0ul : E(), name_of(in)); about("desktop_in_fresh_about", in);
    ZERO(); d2 = OpenDesktopW(L"KeainieKeep", 0, 0, DESKTOP_READOBJECTS); say("desktop_not_here", "%d e=%lu", d2 != 0, d2 ? 0ul : E()); if (d2) CloseDesktop(d2);
    ZERO(); ok = CloseWindowStation(fresh); say("close_current_station", "%d e=%lu", ok, ok ? 0ul : E());
    ZERO(); ok = SetProcessWindowStation(st); say("set_back", "%d e=%lu now=%s", ok, ok ? 0ul : E(), name_of(GetProcessWindowStation()));
    ZERO(); ok = SetProcessWindowStation((HWINSTA)0x7ffc); say("set_bad", "%d e=%lu", ok, ok ? 0ul : E()); ZERO(); ok = SetProcessWindowStation((HWINSTA)in); say("set_desktop", "%d e=%lu", ok, ok ? 0ul : E());
    all[0] = 0; ZERO(); ok = EnumDesktopsW(fresh, name_cb, 0); say("desktops_fresh_now", "%d e=%lu%s", ok, ok ? 0ul : E(), all);
    { WCHAR path[200] = L"", s[100] = L""; GetUserObjectInformationW(fresh, UOI_NAME, s, 200, &n); swprintf(path, 200, L"%ls\\sbox", s); run("sandbox", path); }
    { HDESK x = CreateDesktopW(L"KeainieInherit", 0, 0, 0, GENERIC_ALL, &(SECURITY_ATTRIBUTES){ sizeof(SECURITY_ATTRIBUTES), 0, TRUE }); f = 0; GetHandleInformation(x, &f); say("desktop_inherit", "%lx", f); if (x) CloseDesktop(x); }
    /* 描述符：照建的时候给的 */
    { PSECURITY_DESCRIPTOR sd = NULL; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;WD)(D;;0x2;;;RC)", 1, &sd, NULL); SECURITY_ATTRIBUTES sa = { sizeof(sa), sd, FALSE }; HDESK x = CreateDesktopW(L"KeainieSd", 0, 0, 0, GENERIC_ALL, &sa); say("sd_given", "%d %s", x != 0, sddl(x, DACL_SECURITY_INFORMATION));
      PSECURITY_DESCRIPTOR s2 = NULL; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;0x81;;;WD)", 1, &s2, NULL); SECURITY_INFORMATION what = DACL_SECURITY_INFORMATION; ZERO(); ok = SetUserObjectSecurity(x, &what, s2); say("sd_set", "%d e=%lu %s", ok, ok ? 0ul : E(), sddl(x, DACL_SECURITY_INFORMATION)); if (x) CloseDesktop(x);
      HWINSTA ws = CreateWindowStationW(L"KeainieSdSta", 0, GENERIC_ALL, &sa); say("sd_station_given", "%d %s", ws != 0, sddl(ws, DACL_SECURITY_INFORMATION)); if (ws) CloseWindowStation(ws); LocalFree(sd); LocalFree(s2); }
    { USEROBJECTFLAGS uf = { TRUE, 0, 0 }; ZERO(); ok = SetUserObjectInformationW(keep, UOI_FLAGS, &uf, sizeof(uf)); f = 0; GetHandleInformation(keep, &f); say("set_flags", "%d e=%lu flags=%lx", ok, ok ? 0ul : E(), f); uf.dwFlags = DF_ALLOWOTHERACCOUNTHOOK; ok = SetUserObjectInformationW(keep, UOI_FLAGS, &uf, sizeof(uf)); n = 0; memset(&uf, 0, sizeof(uf)); GetUserObjectInformationW(keep, UOI_FLAGS, &uf, sizeof(uf), &n); say("set_flags_hook", "%d now=%d,%lx", ok, uf.fInherit, uf.dwFlags); ZERO(); ok = SetUserObjectInformationW(keep, UOI_NAME, L"x", 4); say("set_name", "%d e=%lu", ok, ok ? 0ul : E()); }
    /* 桌面的名字：没人拿着就没了 */
    CloseDesktop(keep); ZERO(); d2 = OpenDesktopW(L"KeainieKeep", 0, 0, DESKTOP_READOBJECTS); say("desktop_gone", "%d e=%lu", d2 != 0, d2 ? 0ul : E());
    if (named) { CloseWindowStation(named); ZERO(); hit = OpenWindowStationW(L"KeainieSta", FALSE, WINSTA_READATTRIBUTES); say("station_gone", "%d e=%lu", hit != 0, hit ? 0ul : E()); }
    (void)mine; say("end", "ok"); return 0;
}
