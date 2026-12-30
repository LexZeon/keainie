/* SPDX-License-Identifier: MIT
 * 微软 GetMessage、MsgWaitForMultipleObjects、SetTimer、WaitForSingleObject。
 * 先把东西开好，再给外面的表发信号。第 13 秒才收尾，不把建窗口、退出算进去。 */
#include <winsock2.h>
#include <windows.h>
#include <shellapi.h>
#include <mmsystem.h>
#include <stdio.h>
#include <string.h>

#define IS(x) (!strcmp(mode, x))
#define LIFE 13000
static void ready(void) { puts("ready"); fflush(stdout); }
static DWORD WINAPI wait_one(void *event) { return WaitForSingleObject(event, INFINITE); }

static DWORD WINAPI read_pipe(void *pipe)
{
    char c;
    DWORD n;
    return ReadFile(pipe, &c, 1, &n, NULL) && n == 1 ? 0 : 1;
}

static int child(const char *mode)
{
    char file[MAX_PATH], line[MAX_PATH+32];
    STARTUPINFOA si = { .cb = sizeof(si) };
    PROCESS_INFORMATION pi;
    if (!GetModuleFileNameA(NULL, file, sizeof(file))) return 1;
    snprintf(line, sizeof(line), "\"%s\" quiet", file);
    if (!CreateProcessA(file, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 2;
    ready();
    if (IS("pair")) Sleep(LIFE);
    return WaitForSingleObject(pi.hProcess, LIFE+3000) != WAIT_OBJECT_0;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 1;
    const char *mode = argv[1];
    if (IS("child") || IS("pair")) return child(mode);
    if (IS("quiet")) { ready(); Sleep(LIFE); return 0; }
    if (IS("threads")) {
        HANDLE events[10], threads[10];
        for (int i=0; i<10; ++i) {
            events[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
            if (!events[i] || !(threads[i] = CreateThread(NULL, 0, wait_one, events[i], 0, NULL))) return 3;
        }
        ready();
        Sleep(LIFE);
        for (int i=0; i<10; ++i) SetEvent(events[i]);
        return WaitForMultipleObjects(10, threads, TRUE, 2000) != WAIT_OBJECT_0;
    }
    if (IS("socket")) {
        WSADATA w;
        if (WSAStartup(MAKEWORD(2,2), &w)) return 4;
        SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
        struct sockaddr_in addr = { .sin_family=AF_INET, .sin_addr.s_addr=htonl(INADDR_LOOPBACK) };
        if (s == INVALID_SOCKET || bind(s, (SOCKADDR *)&addr, sizeof(addr))) {
            fprintf(stderr, "bind %d\n", WSAGetLastError()); return 5;
        }
        WSAPOLLFD f = { .fd=s, .events=POLLRDNORM };
        ready();
        return WSAPoll(&f, 1, LIFE) != 0;
    }
    if (IS("pipe")) {
        HANDLE read_end, write_end;
        if (!CreatePipe(&read_end, &write_end, NULL, 0)) return 6;
        HANDLE t = CreateThread(NULL, 0, read_pipe, read_end, 0, NULL);
        if (!t) return 7;
        ready();
        if (WaitForSingleObject(t, LIFE) != WAIT_TIMEOUT) return 17;
        DWORD n, code;
        return !WriteFile(write_end, "x", 1, &n, NULL) || WaitForSingleObject(t, 2000) ||
               !GetExitCodeThread(t, &code) || code;
    }
    if (IS("audio")) {
        /* waveOutOpen 以后不提交任何缓冲。 */
        WAVEFORMATEX f = {WAVE_FORMAT_PCM,2,48000,192000,4,16,0};
        HWAVEOUT out;
        MMRESULT err = waveOutOpen(&out, WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL);
        if (err) { fprintf(stderr, "waveOutOpen %u\n", err); return 8; }
        ready(); Sleep(LIFE); return waveOutClose(out) != 0;
    }
    LARGE_INTEGER q, start, freq;
    QueryPerformanceFrequency(&freq);
    if (IS("sleep") || IS("fine") || IS("msg10") || IS("msg1000")) {
        MSG m;
        PeekMessageA(&m, NULL, 0, 0, PM_NOREMOVE);
        if (IS("fine") && timeBeginPeriod(1)) return 9;
        ready();
        QueryPerformanceCounter(&start);
        int count = 0;
        do {
            if (IS("sleep") || IS("fine")) Sleep(1);
            else {
                DWORD result = MsgWaitForMultipleObjects(0, NULL, FALSE, IS("msg10") ? 10 : 1000, QS_ALLINPUT);
                if (result == WAIT_FAILED) return 10;
                while (PeekMessageA(&m,NULL,0,0,PM_REMOVE)) DispatchMessageA(&m);
            }
            ++count;
            QueryPerformanceCounter(&q);
        } while (q.QuadPart-start.QuadPart < freq.QuadPart*13);
        printf("calls %d\n",count);
        if (IS("fine")) timeEndPeriod(1);
        return 0;
    }
    WNDCLASSA wc = {.lpfnWndProc=DefWindowProcA, .hInstance=GetModuleHandleA(NULL), .lpszClassName="Idle"};
    if (!RegisterClassA(&wc)) return 11;
    HWND h = NULL;
    for (int i=0; i<(IS("twenty")?20:1); ++i) {
        h = CreateWindowA("Idle","",WS_OVERLAPPEDWINDOW|WS_VISIBLE,0,0,128,128,NULL,NULL,wc.hInstance,NULL);
        if (!h) return 12;
        UpdateWindow(h);
    }
    /* 微软 RemoveClipboardFormatListener：撤掉最后一个登记，再登记一次，再撤掉。 */
    if (IS("unlisten")) {
        for (int i=0;i<2;i++) {
            if (!AddClipboardFormatListener(h) || !RemoveClipboardFormatListener(h)) return 18;
            Sleep(350);
        }
    }
    NOTIFYICONDATAA icon = {.cbSize=sizeof(icon), .hWnd=h, .uID=1, .uFlags=NIF_ICON};
    if (IS("tray")) {
        icon.hIcon = LoadIconA(NULL, IDI_APPLICATION);
        if (!icon.hIcon || !Shell_NotifyIconA(NIM_ADD, &icon)) return 13;
    }
    if ((IS("timer15") || IS("timer1000") || IS("filtered")) &&
        !SetTimer(h,1,IS("timer1000")?1000:15,NULL)) return 14;
    if (!SetTimer(h,2,LIFE,NULL)) return 15;
    ready();
    MSG m;
    int count = 0;
    for (;;) {
        if (IS("filtered") && MsgWaitForMultipleObjects(0,NULL,FALSE,LIFE,QS_KEY)==WAIT_TIMEOUT) break;
        if (GetMessageA(&m,NULL,0,0)<=0) return 16;
        if (m.message == WM_TIMER) {
            if (m.wParam==2) break;
            ++count;
        }
        DispatchMessageA(&m);
    }
    if (IS("tray")) Shell_NotifyIconA(NIM_DELETE, &icon);
    printf("timers %d\n",count);
    return 0;
}
