/* SPDX-License-Identifier: MIT
 * 依据微软「AF_UNIX comes to Windows」和「WSAIoctl」。问路径名的流套接字。
 * 在当前目录建自己独占的子目录，连不上也只清自己的文件。不使用外网。
 * x86_64-w64-mingw32-gcc -O2 afunix.c -lws2_32 -o afunix.exe */
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <afunix.h>
#include <windows.h>
#include <stdio.h>

static DWORD WINAPI timeout(void *unused) {
    (void)unused;
    Sleep(12000);
    puts("答 超时\t1\nEND");
    TerminateProcess(GetCurrentProcess(), 99);
    return 99;
}
static int result(const char *key, int ok) {
    int err = ok ? 0 : WSAGetLastError();
    printf("答 %s\t%d %d\n", key, ok, err);
    return ok;
}
static SOCKET stream(void) { return socket(AF_UNIX, SOCK_STREAM, 0); }
static void peer(const char *key, SOCKET s) {
    DWORD pid=0, got=0;
    int ok=WSAIoctl(s,SIO_AF_UNIX_GETPEERPID,NULL,0,&pid,sizeof pid,&got,NULL,NULL)==0;
    int err=ok ? 0 : WSAGetLastError();
    printf("答 %s\t%d %d 字节%lu 本进程%d\n",key,ok,err,got,pid==GetCurrentProcessId());
}
static void try_address(const char *name, SOCKADDR_UN *addr, int connect_it) {
    SOCKET s=stream();
    if (s==INVALID_SOCKET) { result(name,0); return; }
    int ret=connect_it ? connect(s,(SOCKADDR *)addr,sizeof *addr) : bind(s,(SOCKADDR *)addr,sizeof *addr);
    result(name,ret==0);
    closesocket(s);
}
int main(void) {
    WSADATA w;
    SOCKET server=INVALID_SOCKET, client=INVALID_SOCKET, accepted=INVALID_SOCKET;
    SOCKADDR_UN addr={.sun_family=AF_UNIX}, longaddr={.sun_family=AF_UNIX};
    char dir[48];
    setbuf(stdout,NULL);
    if (!CreateThread(NULL,0,timeout,NULL,0,NULL) || WSAStartup(MAKEWORD(2,2),&w)) {
        puts("答 初始化\t失败\nEND"); return 1;
    }
    sprintf(dir,"afunix-%lu-%lu",GetCurrentProcessId(),GetTickCount());
    if (!CreateDirectoryA(dir,NULL)) { printf("答 建目录\t%lu\nEND\n",GetLastError()); return 1; }
    sprintf(addr.sun_path,"%s\\s",dir);
    server=stream();
    if (!result("socket",server!=INVALID_SOCKET)) goto done;
    peer("未连接查进程",server);
    try_address("路径不存在时连接",&addr,1);
    if (!result("bind",bind(server,(SOCKADDR *)&addr,sizeof addr)==0)) goto done;
    try_address("重复绑定",&addr,0);
    try_address("未监听时连接",&addr,1);
    if (!result("listen",listen(server,2)==0)) goto done;
    client=stream();
    if (client==INVALID_SOCKET || !result("connect",connect(client,(SOCKADDR *)&addr,sizeof addr)==0)) goto done;
    fd_set set;
    FD_ZERO(&set); FD_SET(server,&set);
    struct timeval limit={2,0};
    if (select(0,&set,NULL,NULL,&limit)!=1) { puts("答 accept\t未就绪"); goto done; }
    accepted=accept(server,NULL,NULL);
    if (!result("accept",accepted!=INVALID_SOCKET)) goto done;
    peer("客户查进程",client);
    peer("接收端查进程",accepted);
    char ch=0;
    DWORD wait=2000;
    setsockopt(accepted,SOL_SOCKET,SO_RCVTIMEO,(char *)&wait,sizeof wait);
    if (result("发送",send(client,"a",1,0)==1))
        result("接收",recv(accepted,&ch,1,0)==1 && ch=='a');
done:
    if (accepted!=INVALID_SOCKET) closesocket(accepted);
    if (client!=INVALID_SOCKET) closesocket(client);
    if (server!=INVALID_SOCKET) {
        closesocket(server);
        printf("答 关闭后文件在\t%d\n",GetFileAttributesA(addr.sun_path)!=INVALID_FILE_ATTRIBUTES);
        try_address("关闭后连接",&addr,1);
        DeleteFileA(addr.sun_path);
        HANDLE f=CreateFileA(addr.sun_path,GENERIC_WRITE,0,NULL,CREATE_NEW,0,NULL);
        if (f!=INVALID_HANDLE_VALUE) {
            CloseHandle(f);
            try_address("已有普通文件",&addr,0);
        }
        /* sun_path 填满，没有结尾的零。另备一个同前缀、截在 107 字节的名字，防止自动截短。 */
        sprintf(longaddr.sun_path,"%s\\",dir);
        size_t prefix=strlen(longaddr.sun_path);
        memset(longaddr.sun_path+prefix,'x',sizeof longaddr.sun_path-prefix);
        try_address("路径太长",&longaddr,0);
        char path[UNIX_PATH_MAX+1]={0};
        memcpy(path,longaddr.sun_path,UNIX_PATH_MAX);
        DeleteFileA(path);
        path[UNIX_PATH_MAX-1]=0;
        DeleteFileA(path);
    }
    DeleteFileA(addr.sun_path);
    RemoveDirectoryA(dir);
    WSACleanup();
    puts("END");
    return 0;
}
