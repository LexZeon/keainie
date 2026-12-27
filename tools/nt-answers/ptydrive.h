/* SPDX-License-Identifier: MIT
 * 文档「Creating a Pseudoconsole session」：让排空输出的线程跟读键、等进程的线程分开。
 * 每一段输入是一串十六进制字节；段间等 500 毫秒。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static HANDLE destination;
static DWORD WINAPI pump(void *in)
{
    char buf[8192];
    DWORD n, sent;
    while (ReadFile(in, buf, sizeof buf, &n, NULL) && n)
        if (destination) WriteFile(destination, buf, n, &sent, NULL);
    return 0;
}

static DWORD WINAPI limit(void *unused)
{
    (void)unused;
    Sleep(60000);
    ExitProcess(98);
}

static int drive(WCHAR *command, int count, WCHAR **keys, BOOL show)
{
    HANDLE in, send, receive, out;
    HPCON pc;
    STARTUPINFOEXW si = {.StartupInfo.cb = sizeof(si)};
    PROCESS_INFORMATION pi = {0};
    SIZE_T size = 0;
    DWORD status = 99;
    if (!CreateThread(NULL, 0, limit, NULL, 0, NULL)) return 1;
    if (show) destination = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD ids[] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
    HANDLE old[3];
    for (int i=0; i<3; ++i) {
        old[i] = GetStdHandle(ids[i]);
        SetStdHandle(ids[i], NULL);
    }
    if (!CreatePipe(&in,&send,NULL,0) || !CreatePipe(&receive,&out,NULL,0) ||
        FAILED(CreatePseudoConsole((COORD){80,25},in,out,0,&pc))) return 2;
    CloseHandle(in);
    CloseHandle(out);
    HANDLE reader = CreateThread(NULL,0,pump,receive,0,NULL);
    InitializeProcThreadAttributeList(NULL,1,0,&size);
    si.lpAttributeList = malloc(size);
    if (!reader || !si.lpAttributeList || !InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size) ||
        !UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,pc,sizeof pc,NULL,NULL) ||
        !CreateProcessW(NULL,command,NULL,NULL,FALSE,EXTENDED_STARTUPINFO_PRESENT,NULL,NULL,&si.StartupInfo,&pi))
        return 3;
    for (int i=0; i<3; ++i) SetStdHandle(ids[i],old[i]);
    DeleteProcThreadAttributeList(si.lpAttributeList);
    free(si.lpAttributeList);
    for (int i=0; i<count; ++i) {
        if (WaitForSingleObject(pi.hProcess,500)!=WAIT_TIMEOUT) break;
        unsigned char buf[4096];
        DWORD n=0, written;
        WCHAR *s=keys[i];
        if (!wcscmp(s,L"resize")) {
            ResizePseudoConsole(pc,(COORD){90,30});
            continue;
        }
        while (*s && n<sizeof buf) {
            if (!iswxdigit(s[0]) || !iswxdigit(s[1])) return 4;
            WCHAR pair[]={s[0],s[1],0};
            buf[n++]=(unsigned char)wcstoul(pair,NULL,16);
            s+=2;
        }
        if (*s || (n && (!WriteFile(send,buf,n,&written,NULL) || written!=n))) return 5;
    }
    if (WaitForSingleObject(pi.hProcess,8000)==WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess,&status);
    ClosePseudoConsole(pc);
    CloseHandle(send);
    WaitForSingleObject(reader,3000);
    CloseHandle(reader);
    CloseHandle(receive);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return (int)status;
}
