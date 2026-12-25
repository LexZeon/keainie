/* SPDX-License-Identifier: MIT
 * 32 位进程里的映像放在哪、每个进程是不是同一处（文档「/DYNAMICBASE」只说会重定位）。开三个子进程，各先占一些内存。
 * 每行：DA/<哪个>\t<三个子进程各和自己一样不一样> <在哪一段>。exe 要带 --dynamicbase 链。库： */
#include <windows.h>
#include <stdio.h>
static const char *names[] = {"ntdll", "kernel32", "kernelbase", "user32", "gdi32", "advapi32", "ole32", "winhttp", "version", NULL};
#define N 10
static void fill(ULONG64 *t) { for (int i = 0; i < N; i++) t[i] = (ULONG64)(ULONG_PTR)(names[i] ? LoadLibraryA(names[i]) : GetModuleHandleA(NULL)); }
int main(int argc, char **argv)
{
    static ULONG64 t[4][N]; char me[MAX_PATH], line[MAX_PATH + 60]; int i, k;
    if (argc > 1) {
        int which = atoi(argv[1]); HANDLE pipe = (HANDLE)(ULONG_PTR)strtoull(argv[2], 0, 10); DWORD d;
        for (i = 0; i < which * 40; i++) VirtualAlloc(NULL, 0x10000 + (i % 7) * 0x31000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        if (which == 2) { LoadLibraryA("version"); LoadLibraryA("winhttp"); }
        fill(t[0]); WriteFile(pipe, t[0], sizeof t[0], &d, 0); return 0;
    }
    fill(t[0]); GetModuleFileNameA(NULL, me, MAX_PATH);
    for (i = 1; i < 4; i++) {
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; HANDLE r, w; STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION p; DWORD d;
        CreatePipe(&r, &w, &sa, 0); sprintf(line, "\"%s\" %d %llu", me, i, (ULONG64)(ULONG_PTR)w);
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &p)) { printf("DA/create\te%lu\n", GetLastError()); return 1; }
        CloseHandle(w); ReadFile(r, t[i], sizeof t[i], &d, 0); WaitForSingleObject(p.hProcess, 20000); CloseHandle(r); CloseHandle(p.hProcess); CloseHandle(p.hThread);
    }
    for (k = 0; k < N; k++) {
        ULONG64 a = t[0][k]; const char *where = a >> 32 ? "above_4gb" : a >= 0x7fff0000 ? "above_2gb" : a >= 0x50000000 ? "high" : a >= 0x10000000 ? "middle" : "low";
        printf("DA/%s\t%d %d %d %s\n", names[k] ? names[k] : "exe", t[1][k] == a, t[2][k] == a, t[3][k] == a, where);
        printf("DA/info_%s\t%llx %llx %llx %llx\n", names[k] ? names[k] : "exe", a, t[1][k], t[2][k], t[3][k]);
    }
    return 0;
}
