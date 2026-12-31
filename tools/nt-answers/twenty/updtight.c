/* SPDX-License-Identifier: MIT */
/* 文件头里已经没有地方再写一节的 exe，UpdateResource 要加一节 .rsrc：怎么加，加完开不开得了。
 * 很多节的 exe 是调试信息没去掉的 gcc 程序的样子。依据：微软文档 EndUpdateResource、PE Format。 */
#include <windows.h>
#include <stdio.h>
#define KEEP(n) __attribute__((section(".k" #n), used)) int keep##n = n;
KEEP(0) KEEP(1) KEEP(2) KEEP(3) KEEP(4) KEEP(5) KEEP(6) KEEP(7)
#ifdef MANY
KEEP(8) KEEP(9)
#endif
static const char *path = "C:\\updtight.exe"; static WCHAR big[3000];
static int look(const char *what, BOOL sizes)
{
    static BYTE b[0x200000]; HANDLE f = CreateFileA(path, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); DWORD n = 0, i, first = ~0u, low = ~0u; IMAGE_NT_HEADERS *nt; IMAGE_SECTION_HEADER *s; ReadFile(f, b, sizeof(b), &n, 0); CloseHandle(f);
    nt = (void *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew); s = IMAGE_FIRST_SECTION(nt); for (i = 0; i < nt->FileHeader.NumberOfSections; i++) { if (s[i].PointerToRawData && s[i].PointerToRawData < first) first = s[i].PointerToRawData; if (s[i].VirtualAddress < low) low = s[i].VirtualAddress; }
    n = (BYTE *)(s + nt->FileHeader.NumberOfSections) - b; printf("%s: table fits the headers %d, clear of the first section %d, room for one more %d, headers under the first page %d", what, n <= nt->OptionalHeader.SizeOfHeaders, n <= first, n + 40 <= first, nt->OptionalHeader.SizeOfHeaders <= low); if (sizes) printf(", headers grew %d", nt->OptionalHeader.SizeOfHeaders > 0x400); printf("\n"); return n;
}
static void go(const char *what)
{
    STARTUPINFOA si = {sizeof(si)}; PROCESS_INFORMATION pi; DWORD code = 0; char line[] = "C:\\updtight.exe x"; if (!CreateProcessA(0, line, 0, 0, 0, 0, 0, 0, &si, &pi)) { printf("%s: not started %lu\n", what, GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 9000); GetExitCodeProcess(pi.hProcess, &code); printf("%s: %lx\n", what, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}
/* 加没用到的节，直到头里一节也放不下 */
static void fill(void)
{
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); BYTE b[0x1000]; DWORD n, i, first = ~0u, end = 0, size; IMAGE_NT_HEADERS *nt; IMAGE_SECTION_HEADER *s; ReadFile(f, b, sizeof(b), &n, 0); nt = (void *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew); s = IMAGE_FIRST_SECTION(nt);
    for (i = 0; i < nt->FileHeader.NumberOfSections; i++) { if (s[i].PointerToRawData && s[i].PointerToRawData < first) first = s[i].PointerToRawData; size = (s[i].Misc.VirtualSize + 0xfff) & ~0xfff; if (s[i].VirtualAddress + size > end) end = s[i].VirtualAddress + size; }
    while ((BYTE *)(s + i + 1) - b <= first) { memset(&s[i], 0, 40); memcpy(s[i].Name, ".pad", 4); s[i].Misc.VirtualSize = 16; s[i].VirtualAddress = end; s[i].Characteristics = 0xc0000080; end += 0x1000; i++; } nt->FileHeader.NumberOfSections = i; nt->OptionalHeader.SizeOfImage = end; SetFilePointer(f, 0, 0, 0); WriteFile(f, b, first, &n, 0); CloseHandle(f);
}
static void update(const char *what, const char *name, DWORD size) { HANDLE u; BOOL ok; SetLastError(0xdead); u = BeginUpdateResourceA(path, FALSE); if (!u) { printf("%s: cannot begin %lu\n", what, GetLastError()); return; } ok = UpdateResourceA(u, "DATA", name, 0x409, big, size); SetLastError(0xdead); ok = EndUpdateResourceA(u, FALSE); printf("%s: %d", what, ok); if (!ok) printf(" %lu", GetLastError()); printf("\n"); }
static BOOL has(const char *name) { HMODULE m = LoadLibraryExA(path, 0, LOAD_LIBRARY_AS_DATAFILE); BOOL r = FindResourceA(m, name, "DATA") != 0; FreeLibrary(m); return r; }
int main(int argc, char **argv)
{
    char me[MAX_PATH]; if (argc > 1) return 7; setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, me, MAX_PATH); CopyFileA(me, path, FALSE); go("a copy"); fill(); look("filled", FALSE); go("filled");
    update("one resource", "ONE", 100); look("after one", TRUE); go("after one"); printf("has it %d\n", has("ONE")); update("a big one", "TWO", 6000); look("after two", TRUE); go("after two"); printf("has both %d %d\n", has("ONE"), has("TWO")); DeleteFileA(path); return 0;
}
