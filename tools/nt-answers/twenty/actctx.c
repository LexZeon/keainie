// SPDX-License-Identifier: MIT
/* 开着激活上下文的线程往别的进程建线程：自己的上下文栈不能动（那条线程的 TEB 在别的进程）。
   x86_64-w64-mingw32-gcc -O1 actctx.c */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static DWORD WINAPI plain(void *x) { return (DWORD)(ULONG_PTR)x + 1; }
int main(int c, char **v) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (c > 1 && !strcmp(v[1], "kid")) { Sleep(8000); return 0; }
    char me[300], l[400], dir[300], file[340]; GetModuleFileNameA(0, me, 300); GetTempPathA(300, dir); sprintf(file, "%skwactx.manifest", dir);
    FILE *f = fopen(file, "w"); fputs("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><assemblyIdentity type=\"win32\" name=\"a.b\" version=\"1.0.0.0\"/></assembly>", f); fclose(f);
    ACTCTXA a = {sizeof a}; a.lpSource = file; HANDLE ctx = CreateActCtxA(&a), now = 0; ULONG_PTR cookie = 0; printf("made %d\n", ctx != INVALID_HANDLE_VALUE);
    STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION p; sprintf(l, "\"%s\" kid", me); CreateProcessA(me, l, 0, 0, 0, 0, 0, 0, &si, &p); Sleep(200);
    printf("on %d\n", ActivateActCtx(ctx, &cookie));
    for (int i = 0; i < 3; i++) { HANDLE t = CreateRemoteThread(p.hProcess, 0, 0, plain, (void *)4, 0, 0); DWORD x = 0; WaitForSingleObject(t, 3000); GetExitCodeThread(t, &x); GetCurrentActCtx(&now); printf("thread %d gave %lu, still ours %d\n", t != 0, x, now == ctx); CloseHandle(t); }
    printf("off %d\n", DeactivateActCtx(0, cookie)); GetCurrentActCtx(&now); printf("then none %d\n", now == 0); TerminateProcess(p.hProcess, 0); DeleteFileA(file); printf("done\n"); return 0;
}
