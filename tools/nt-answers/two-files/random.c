/* SPDX-License-Identifier: MIT
 * 两个进程各拿各的句柄，照种子随机地建、开、改名、建硬链接、设删除、关、换：每一步答什么，都关了以后剩什么。
 * 平常跑 1～300 和几个挑出来的种子（底座在上面错过的）；自己找毛病：`random.exe <头一个种子> <几个> [0 是不建硬链接]`，
 * 前面还可以给一个文件夹（别的盘上的，写成 `Z:\\…\\`）。
 * 每行一个答案：RN/<种子> <P、Q 哪个进程做的什么=错误号>… [剩下的名字=内容(几个硬链接名)]
 * 库：-municode */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
static WCHAR folder[600], self[MAX_PATH];
static WCHAR *at(const WCHAR *name) { static WCHAR all[16][1000]; static int n; WCHAR *p = all[n++ & 15]; lstrcpyW(p, folder); lstrcatW(p, name); return p; }
static const WCHAR *const N[] = {L"a", L"b", L"c", L"d"};
typedef struct { int op, x, y, slot, flag, token; } Op;
static HANDLE h[4];
#define E(x) ((x) ? 0ul : GetLastError())
static DWORD ren(HANDLE f, const WCHAR *to, DWORD flags)
{
    char buf[2400]; FILE_RENAME_INFO *i = (void *)buf; memset(buf, 0, sizeof buf); *(DWORD *)buf = flags;
    i->FileNameLength = 2 * lstrlenW(at(to)); lstrcpyW(i->FileName, at(to));
    return E(SetFileInformationByHandle(f, flags & 2 ? 22 : FileRenameInfo, i, sizeof(FILE_RENAME_INFO) + i->FileNameLength));
}
static DWORD act(const Op *o)
{
    DWORD n; HANDLE f; char t[20];
    switch (o->op) {
    case 0: 
        f = CreateFileW(at(N[o->x]), GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL); if (f == INVALID_HANDLE_VALUE) return GetLastError();
        sprintf(t, "%d", o->token); WriteFile(f, t, strlen(t), &n, NULL); CloseHandle(f); return 0;
    case 1: return E(CreateHardLinkW(at(N[o->y]), at(N[o->x]), NULL));
    case 2: return E(MoveFileExW(at(N[o->x]), at(N[o->y]), 0));
    case 3: return E(DeleteFileW(at(N[o->x])));
    case 4: if (h[o->slot]) return 7777;
        f = CreateFileW(at(N[o->x]), GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, o->flag ? FILE_FLAG_DELETE_ON_CLOSE : 0, NULL); if (f == INVALID_HANDLE_VALUE) return GetLastError(); h[o->slot] = f; return 0;
    case 5: if (!h[o->slot]) return 7777; { static const DWORD fl[] = {0, 3, 0, 3}; return ren(h[o->slot], N[o->y], fl[o->flag & 3]); }
    case 6: if (!h[o->slot]) return 7777; { FILE_DISPOSITION_INFO d = {o->flag != 0}; return E(SetFileInformationByHandle(h[o->slot], FileDispositionInfo, &d, sizeof d)); }
    case 7: if (!h[o->slot]) return 7777; n = 3; return E(SetFileInformationByHandle(h[o->slot], 21, &n, sizeof n));
    case 8: if (!h[o->slot]) return 7777; n = E(CloseHandle(h[o->slot])); h[o->slot] = NULL; return n;
    case 9: return E(MoveFileExW(at(N[o->x]), at(N[o->y]), 1));
    case 10: return E(ReplaceFileW(at(N[o->x]), at(N[o->y]), o->flag ? at(L"k") : NULL, 0, NULL, NULL));
    case 11: for (n = 0; n < 4; n++) if (h[n]) { CloseHandle(h[n]); h[n] = NULL; } return 0;
    }
    return 9999;
}
static HANDLE to_kid, from_kid;
static DWORD run(int who, const Op *o)
{
    DWORD n, r = 0; if (!who) return act(o);
    WriteFile(to_kid, o, sizeof *o, &n, NULL); ReadFile(from_kid, &r, 4, &n, NULL); return r;
}
static unsigned long long seed; static unsigned rnd(unsigned n) { seed = seed * 6364136223846793005ull + 1442695040888963407ull; return (unsigned)(seed >> 40) % n; }
static void ls(void)
{
    WIN32_FIND_DATAW d; HANDLE f = FindFirstFileW(at(L"*"), &d); char all[60][80]; int n = 0, i, j;
    do { char b[24] = {0}, c[60]; DWORD r = 0; HANDLE g; BY_HANDLE_FILE_INFORMATION in; if (d.cFileName[0] == '.' && (d.cFileName[1] == 0 || d.cFileName[1] == '.' || d.cFileName[1] == '_')) continue;
        WideCharToMultiByte(CP_UTF8, 0, d.cFileName, -1, c, 60, 0, 0); g = CreateFileW(at(d.cFileName), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); if (g == INVALID_HANDLE_VALUE) { sprintf(all[n++], "%s=e%lu", c, GetLastError()); continue; }
        ReadFile(g, b, 20, &r, NULL); GetFileInformationByHandle(g, &in); CloseHandle(g); sprintf(all[n++], "%s=%s(%lu)", c, b, in.nNumberOfLinks);
    } while (n < 60 && FindNextFileW(f, &d)); FindClose(f);
    for (i = 0; i < n; i++) for (j = i + 1; j < n; j++) if (strcmp(all[i], all[j]) > 0) { char t[80]; strcpy(t, all[i]); strcpy(all[i], all[j]); strcpy(all[j], t); }
    printf(" ["); for (i = 0; i < n; i++) printf("%s%s", i ? " " : "", all[i]); printf("]\n");
}
static void clear(void)
{
    WIN32_FIND_DATAW d; HANDLE f = FindFirstFileW(at(L"*"), &d); if (f == INVALID_HANDLE_VALUE) return;
    do if (wcscmp(d.cFileName, L".") && wcscmp(d.cFileName, L"..")) DeleteFileW(at(d.cFileName)); while (FindNextFileW(f, &d)); FindClose(f);
}
int wmain(int c, WCHAR **v)
{
    static const int chosen[] = {398, 713, 1053, 1292, 1410, 1468, 100098, 100140, 100512, 100592, 101102, 101279, 101360, 101386};
    static const int plain[] = {200011, 200261, 200304, 201324, 201407}; /* 不建硬链接的 */
    int s, i, k, first = 0, count = 0, links = 1; WCHAR temp[MAX_PATH], line[1600]; SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; HANDLE a, b; STARTUPINFOW si; PROCESS_INFORMATION pi;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    if (c > 2 && !wcscmp(v[1], L"kid")) { Op o; DWORD n, r; lstrcpyW(folder, v[2]); folder[lstrlenW(folder) - 1] = 0; while (ReadFile(GetStdHandle(STD_INPUT_HANDLE), &o, sizeof o, &n, NULL) && n == sizeof o) { r = act(&o); WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), &r, 4, &n, NULL); } return 0; }
    setvbuf(stdout, NULL, _IOFBF, 60000);
    if (c > 1 && v[1][1] == ':') { lstrcpyW(folder, v[1]); c--; v++; } else { GetTempPathW(MAX_PATH, temp); wsprintfW(folder, L"%srandom-%lu\\", temp, GetCurrentProcessId()); }
    if (c > 1) first = _wtoi(v[1]);
    if (c > 2) count = _wtoi(v[2]);
    if (c > 3) links = _wtoi(v[3]);
    CreateDirectoryW(folder, NULL);
    memset(&si, 0, sizeof si); si.cb = sizeof si; si.dwFlags = STARTF_USESTDHANDLES;
    CreatePipe(&a, &to_kid, &sa, 0); CreatePipe(&from_kid, &b, &sa, 0); SetHandleInformation(to_kid, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(from_kid, HANDLE_FLAG_INHERIT, 0);
    si.hStdInput = a; si.hStdOutput = b; si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    wsprintfW(line, L"\"%s\" kid \"%s|\"", self, folder); if (!CreateProcessW(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("开不了 %lu\n", GetLastError()); return 1; }
    CloseHandle(a); CloseHandle(b);
    for (k = 0; k < (count ? count : 300 + (int)(sizeof chosen + sizeof plain) / 4); k++) {
        int token = 1, open[2][4] = {{0}}, total = 0, steps; Op o;
        if (count) s = first + k; else if (k < 300) s = k + 1; else if (k - 300 < (int)(sizeof chosen / 4)) s = chosen[k - 300];
        else s = plain[k - 300 - sizeof chosen / 4], links = 0;
        seed = s * 1000003ull; for (i = 0; i < 5; i++) rnd(2);
        clear(); printf("RN/%d ", s); steps = 8 + rnd(10);
        for (i = 0; i < 2; i++) { memset(&o, 0, sizeof o); o.op = 0; o.x = i; o.token = token++; run(0, &o); }
        for (i = 0; i < steps; i++) {
            static const int pick[] = {0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 7, 8, 8, 9, 10}; int who = rnd(2); DWORD r;
            o.op = pick[rnd(sizeof pick / sizeof *pick)]; o.x = rnd(4); o.y = rnd(4); o.slot = rnd(4); o.flag = rnd(5) == 0; o.token = token;
            if (o.op == 5) o.flag = rnd(2); if (o.op == 6) o.flag = rnd(3) != 0;
            if ((o.op == 1) && !links) o.op = 2;
            if (o.op == 9 || o.op == 10) { if (total || o.x == o.y) o.op = 2; }
            if (o.op == 0) token++;
            if (o.op >= 5 && o.op <= 8 && !open[who][o.slot]) { o.op = 4; }
            if (o.op == 4 && open[who][o.slot]) o.op = 5;
            r = run(who, &o);
            if (o.op == 4 && !r) open[who][o.slot] = 1, total++;
            if (o.op == 8) open[who][o.slot] = 0, total--;
            {
                static const char *const nm[] = {"建", "链", "移", "删", "开", "改名", "设删", "PX删", "关", "移盖", "换"}; char what[60];
                if (o.op == 0 || o.op == 3) sprintf(what, "%s %c", nm[o.op], 'a' + o.x);
                else if (o.op == 4) sprintf(what, "开%d %c%s", o.slot, 'a' + o.x, o.flag ? " 关时删" : "");
                else if (o.op == 5) sprintf(what, "改名%d→%c%s", o.slot, 'a' + o.y, o.flag ? " PX" : "");
                else if (o.op == 6) sprintf(what, "设删%d=%d", o.slot, o.flag); else if (o.op == 7 || o.op == 8) sprintf(what, "%s%d", nm[o.op], o.slot);
                else sprintf(what, "%s %c→%c%s", nm[o.op], 'a' + o.x, 'a' + o.y, o.op == 10 && o.flag ? " 备k" : "");
                printf("%s%s=%lu ", who ? "Q" : "P", what, r);
            }
        }
        memset(&o, 0, sizeof o); o.op = 11; { int w = rnd(2); run(w, &o); run(1 - w, &o); }
        ls();
    }
    CloseHandle(to_kid); WaitForSingleObject(pi.hProcess, 5000); clear(); RemoveDirectoryW(folder); return 0;
}
