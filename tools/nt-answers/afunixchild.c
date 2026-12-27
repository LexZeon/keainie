/* SPDX-License-Identifier: MIT
 * 文档「AF_UNIX comes to Windows」「WSAIoctl」。父子各看见对面谁，互送一个字节。
 * x86_64-w64-mingw32-gcc -O2 afunixchild.c -lws2_32 -o afunixchild.exe */
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <afunix.h>
#include <windows.h>
#include <stdio.h>
static int peer(SOCKET s,DWORD pid)
{
    DWORD got=0,n=99;
    return !WSAIoctl(s,SIO_AF_UNIX_GETPEERPID,NULL,0,&got,sizeof got,&n,NULL,NULL)&&got==pid&&!n;
}
static DWORD WINAPI timer(void *unused)
{
    (void)unused;
    Sleep(12000);
    ExitProcess(99);
}
int main(int argc,char **argv)
{
    WSADATA w;
    SOCKADDR_UN a={.sun_family=AF_UNIX};
    if (WSAStartup(MAKEWORD(2,2),&w)||!CreateThread(NULL,0,timer,NULL,0,NULL)) return 1;
    DWORD pid=argc==2?strtoul(argv[1],NULL,10):GetCurrentProcessId();
    snprintf(a.sun_path,sizeof a.sun_path,"local-%lu.sock",pid);
    SOCKET s=socket(AF_UNIX,SOCK_STREAM,0);
    char ch=0;
    if(argc==2) {
        if(connect(s,(SOCKADDR *)&a,sizeof a)||!peer(s,pid)) return 2;
        return !(send(s,"a",1,0)==1&&recv(s,&ch,1,0)==1&&ch=='b');
    }
    if(bind(s,(SOCKADDR *)&a,sizeof a)){
        printf("绑定错误\t%d\nEND\n",WSAGetLastError());
        return 3;
    }
    int ok=0;
    STARTUPINFOA si={.cb=sizeof si};
    PROCESS_INFORMATION pi={0};
    char exe[MAX_PATH],cmd[2*MAX_PATH];
    GetModuleFileNameA(NULL,exe,MAX_PATH);
    snprintf(cmd,sizeof cmd,"\"%s\" %lu",exe,pid);
    if(!listen(s,1)&&CreateProcessA(exe,cmd,NULL,NULL,FALSE,0,NULL,NULL,&si,&pi)) {
        SOCKET c=accept(s,NULL,NULL);
        DWORD code=99;
        ok=peer(c,pi.dwProcessId)&&recv(c,&ch,1,0)==1&&ch=='a'&&send(c,"b",1,0)==1&&
            !WaitForSingleObject(pi.hProcess,4000)&&GetExitCodeProcess(pi.hProcess,&code)&&!code;
        closesocket(c);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    closesocket(s);
    DeleteFileA(a.sun_path);
    printf("父子互查互传\t%d\nEND\n",ok);
    return !ok;
}
