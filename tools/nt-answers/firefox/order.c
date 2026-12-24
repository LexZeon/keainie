/* SPDX-License-Identifier: MIT
 * 进程开头加载 dll 的次序，从外面看：映射每个映像的时候，PEB 的模块单子（文档「PEB_LDR_DATA」的 InMemoryOrderModuleList）里有谁、
 * 它们的导入接好了没有。浏览器的启动器在子进程跑以前往 NtMapViewOfSection 上装钩子，钩子里看单子里有没有 kernel32、有就调它的函数。
 * 父进程挂起着开自己，在子进程的 ntdll 里换掉 NtMapViewOfSection 的开头（整个原样抄走 32 个字节），子进程的 main 把记下的印出来 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 LO/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
typedef LONG (NTAPI *map_t)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, DWORD, ULONG, ULONG);
struct seen { char what[32]; char list[200]; };
static volatile map_t go_on; static BYTE *ntdll; static volatile LONG count; static struct seen seen[40];
/* 钩子里一个导入的函数都不能调，连这个 exe 自己的导入都还没接 */
static __attribute__((noinline)) char *put(char *o, char *end, const char *s) { while (*s && o < end - 1) *o++ = *s++; *o = 0; return o; }
static IMAGE_NT_HEADERS64 *head(BYTE *b) { return *(WORD *)b == 0x5a4d ? (IMAGE_NT_HEADERS64 *)(b + *(LONG *)(b + 0x3c)) : NULL; }
static const char *own_name(BYTE *b) { IMAGE_NT_HEADERS64 *n = head(b); DWORD at = n ? n->OptionalHeader.DataDirectory[0].VirtualAddress : 0; return at ? (char *)b + ((IMAGE_EXPORT_DIRECTORY *)(b + at))->Name : "exe"; }
static char state(BYTE *b)
{
    IMAGE_NT_HEADERS64 *n = head(b); DWORD at = n ? n->OptionalHeader.DataDirectory[1].VirtualAddress : 0; if (!at) return '.';
    ULONG64 first = *(ULONG64 *)(b + ((IMAGE_IMPORT_DESCRIPTOR *)(b + at))->FirstThunk); return first < n->OptionalHeader.SizeOfImage ? '-' : '+';
}
static __attribute__((noinline)) LONG NTAPI hook(HANDLE s, HANDLE p, void **base, ULONG_PTR z, SIZE_T c, LARGE_INTEGER *o, SIZE_T *size, DWORD i, ULONG t, ULONG prot)
{
    LONG status = go_on(s, p, base, z, c, o, size, i, t, prot); BYTE *b = status >= 0 && base ? *base : NULL;
    if (!b || p != (HANDLE)-1 || prot == PAGE_READONLY || *(WORD *)b != 0x5a4d || count >= 40) return status;
    struct seen *r = &seen[InterlockedIncrement(&count) - 1]; put(r->what, r->what + 32, own_name(b)); char *out = r->list, *end = out + 200;
    BYTE *ldr = *(BYTE **)(__readgsqword(0x60) + 0x18); LIST_ENTRY *first = (LIST_ENTRY *)(ldr + 0x20);
    ntdll = *(BYTE **)((BYTE *)first->Flink->Flink + 0x20); /* 第二个总是它，自己有没有导入不管 */
    for (LIST_ENTRY *e = first->Flink; e != first; e = e->Flink) { BYTE *m = *(BYTE **)((BYTE *)e + 0x20); char mark[3] = { m == ntdll ? '.' : state(m), ' ', 0 }; out = put(out, end, own_name(m)); out = put(out, end, mark); }
    return status;
}
/* LdrLoadDll 只看头一次：把原来的 12 个字节放回去再从头走，不用拆它的指令 */
typedef LONG (NTAPI *load_t)(void *, ULONG *, UNICODE_STRING *, void **);
static volatile load_t load_at; static BYTE load_was[12]; static volatile LONG load_maps = -1; static WCHAR load_what[64];
static __attribute__((noinline)) LONG NTAPI load_hook(void *path, ULONG *flags, UNICODE_STRING *name, void **out)
{
    if (load_maps < 0) { load_maps = count; for (int i = 0; i < name->Length / 2 && i < 63; i++) load_what[i] = name->Buffer[i]; }
    for (volatile int i = 0; i < 12; i++) ((volatile BYTE *)load_at)[i] = load_was[i];
    return load_at(path, flags, name, out);
}
int main(int argc, char **argv)
{
    if (argc > 1) {
        CharLowerW(load_what); say("first_load", "%ls maps_before=%ld", load_what, load_maps);
        int all = count; for (int i = 0; i < all && i < 3; i++) { char id[20]; sprintf(id, "start%d", i); CharLowerA(seen[i].what); CharLowerA(seen[i].list); say(id, "%s | %s", seen[i].what, seen[i].list); }
        /* 起来以后再加载一个会带进别的 dll 的 */
        count = 0; memset(seen, 0, sizeof(seen)); HMODULE m = LoadLibraryA("winhttp.dll"); all = count; (void)m;
        for (int i = 0; i < all && i < 40; i++) { int minus = 0; for (char *q = seen[i].list; *q; q++) minus += *q == '-'; CharLowerA(seen[i].what); char id[20]; sprintf(id, "later%d", i); if (i < 1) say(id, "%s unsnapped=%d", seen[i].what, minus); else fprintf(stderr, "later %s | %s\n", seen[i].what, seen[i].list); }
        return 0;
    }
    char me[MAX_PATH], line[MAX_PATH + 20]; GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" child", me);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) return 1;
    BYTE *at = (BYTE *)GetProcAddress(GetModuleHandleA("ntdll"), "NtMapViewOfSection"); BYTE *tramp = VirtualAllocEx(pi.hProcess, NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE); SIZE_T n; DWORD old;
    PROCESS_BASIC_INFORMATION info; NtQueryInformationProcess(pi.hProcess, 0, &info, sizeof(info), NULL); BYTE *there = NULL; ReadProcessMemory(pi.hProcess, (BYTE *)info.PebBaseAddress + 0x10, &there, 8, &n);
    BYTE *mine = (BYTE *)GetModuleHandleA(NULL); ULONG64 target = (ULONG64)(there + ((BYTE *)hook - mine)); BYTE jump[12] = { 0x48, 0xb8 }; memcpy(jump + 2, &target, 8); jump[10] = 0xff; jump[11] = 0xe0;
    WriteProcessMemory(pi.hProcess, tramp, at, 32, &n); map_t entry = (map_t)(void *)tramp; WriteProcessMemory(pi.hProcess, there + ((BYTE *)&go_on - mine), &entry, 8, &n);
    VirtualProtectEx(pi.hProcess, at, 12, PAGE_EXECUTE_READWRITE, &old); BOOL ok = WriteProcessMemory(pi.hProcess, at, jump, 12, &n); VirtualProtectEx(pi.hProcess, at, 12, old, &old);
    BYTE *load = (BYTE *)GetProcAddress(GetModuleHandleA("ntdll"), "LdrLoadDll"); target = (ULONG64)(there + ((BYTE *)load_hook - mine)); memcpy(jump + 2, &target, 8);
    WriteProcessMemory(pi.hProcess, there + ((BYTE *)&load_at - mine), &load, 8, &n); WriteProcessMemory(pi.hProcess, there + ((BYTE *)load_was - mine), load, 12, &n);
    VirtualProtectEx(pi.hProcess, load, 12, PAGE_EXECUTE_READWRITE, &old); WriteProcessMemory(pi.hProcess, load, jump, 12, &n);
    ResumeThread(pi.hThread); WaitForSingleObject(pi.hProcess, 20000); DWORD code = 0; GetExitCodeProcess(pi.hProcess, &code); say("child", "%d %lx", ok, code); return 0;
}
