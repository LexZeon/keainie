// SPDX-License-Identifier: MIT
// 一张共享贴图几个进程接力（文档「ID3D11Device1::OpenSharedResourceByName」「IDXGIKeyedMutex」）：建的走了、开过的一个个走，只要还有一个拿着，
// 新来的就开得出、看得到原来的画面、互斥也接着用。另外两件：互斥拿了什么都不画就放，两边连着来；两个进程在等，拿着的那个被结束。
// 浏览器、录屏、合成器都是好几个进程，中间的先崩、先退是常事。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#define NAME(n) (sizeof(void *) == 8 ? L"Local\\keainie.shrelay." n : L"Local\\keainie32.shrelay." n)
typedef ID3D11Texture2D Tex; typedef IDXGIKeyedMutex Key;
static ID3D11Device *a; static ID3D11Device1 *a1; static ID3D11DeviceContext *ca;
static HRESULT device() { D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &a, &l, &ca); if (!h) h = a->QueryInterface(__uuidof(ID3D11Device1), (void **)&a1); return h; }
static Tex *texture(UINT misc) { D3D11_TEXTURE2D_DESC q = { 64, 48, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32, 0, misc }; Tex *t = 0; a->CreateTexture2D(&q, 0, &t); return t; }
static Key *key(Tex *t) { Key *k = 0; t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&k); return k; }
static HANDLE old(Tex *t) { IDXGIResource *r; HANDLE h = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&h); r->Release(); return h; }
static HRESULT named(Tex *t, const wchar_t *name) { IDXGIResource1 *r; HANDLE h = 0; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); HRESULT s = r->CreateSharedHandle(0, 0x80000001, name, &h); r->Release(); return s; }
static void paint(Tex *t, UINT i) { float c[4] = { i / 255.0f, 0, 0, 1 }; ID3D11RenderTargetView *v = 0; if (a->CreateRenderTargetView(t, 0, &v)) return; ca->ClearRenderTargetView(v, c); v->Release(); }
static UINT look(Tex *t) { D3D11_TEXTURE2D_DESC z; t->GetDesc(&z); z.MiscFlags = z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; Tex *g = 0; UINT v = 0; if (a->CreateTexture2D(&z, 0, &g)) return 1; ca->CopyResource(g, t); D3D11_MAPPED_SUBRESOURCE m; if (!ca->Map(g, 0, D3D11_MAP_READ, 0, &m)) { v = *(UINT *)m.pData; ca->Unmap(g, 0); } g->Release(); return v; }

// 接力的一个：照管道里来的一个字母办一件事，回一行
static int runner(bool keyed) {
    Tex *t = 0; Key *k = 0; char c; DWORD n;
    while (ReadFile(GetStdHandle(STD_INPUT_HANDLE), &c, 1, &n, 0) && n) {
        char b[200] = "bye"; HRESULT s = 0;
        if (c == 'm') { t = texture(keyed ? 0x900 : 0x802); snprintf(b, sizeof b, "makes %08lx", (unsigned long)named(t, NAME(L"tex"))); }
        if (c == 'o' || c == 'O') { s = a1->OpenSharedResourceByName(c == 'o' ? NAME(L"tex") : NAME(L"again"), 0x80000001, __uuidof(Tex), (void **)&t); snprintf(b, sizeof b, "opens %08lx", (unsigned long)s); }
        if (c == 'n') snprintf(b, sizeof b, "names it again %08lx", (unsigned long)named(t, NAME(L"again")));
        if (c == 'p' || c == 'l') { if (!t) strcpy(b, "has nothing"); else { if (keyed && !k) k = key(t); if (keyed) s = k->AcquireSync(0, 5000); if (c == 'p') paint(t, 77); UINT v = look(t); if (keyed) k->ReleaseSync(0); snprintf(b, sizeof b, "takes %08lx sees %08x", (unsigned long)s, v); } }
        strcat(b, "\n"); WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), b, (DWORD)strlen(b), &n, 0); if (c == 'q') return 0;
    }
    return 0;
}
struct Kid { HANDLE in, out, process; };
static Kid kid(const char *what) {
    char me[MAX_PATH], line[600]; GetModuleFileNameA(0, me, sizeof me); snprintf(line, sizeof line, "\"%s\" %s 0", me, what); SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE }; Kid k; HANDLE r, w; CreatePipe(&r, &k.in, &sa, 0); CreatePipe(&k.out, &w, &sa, 0); SetHandleInformation(k.in, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(k.out, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA s = { sizeof s }; s.dwFlags = STARTF_USESTDHANDLES; s.hStdInput = r; s.hStdOutput = w; s.hStdError = GetStdHandle(STD_ERROR_HANDLE); PROCESS_INFORMATION p = { 0 }; CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &s, &p); CloseHandle(p.hThread); CloseHandle(r); CloseHandle(w); k.process = p.hProcess; return k;
}
static void tell(const char *how, const char *who, Kid &k, char c) { DWORD n; char b[200]; size_t at = 0; WriteFile(k.in, &c, 1, &n, 0); while (at < sizeof b - 1 && ReadFile(k.out, b + at, 1, &n, 0) && n && b[at] != '\n') at++; b[at] = 0; printf("%s: %s %s\n", how, who, b); if (c == 'q') WaitForSingleObject(k.process, 10000); }

static HANDLE child(const char *what, HANDLE h) { char me[MAX_PATH], line[600]; GetModuleFileNameA(0, me, sizeof me); snprintf(line, sizeof line, "\"%s\" %s %llu", me, what, (unsigned long long)(UINT_PTR)h); STARTUPINFOA s = { sizeof s }; PROCESS_INFORMATION p = { 0 }; CreateProcessA(0, line, 0, 0, 0, 0, 0, 0, &s, &p); CloseHandle(p.hThread); return p.hProcess; }
static DWORD ended(HANDLE p) { DWORD c = 0; if (WaitForSingleObject(p, 15000)) { TerminateProcess(p, 99); return 99; } GetExitCodeProcess(p, &c); CloseHandle(p); return c; }
static int other(const char *what, HANDLE h, HANDLE ready) {
    Tex *t = 0; if (a->OpenSharedResource(h, __uuidof(Tex), (void **)&t)) return 91; Key *k = key(t);
    if (!strcmp(what, "idle")) { for (int i = 0; i < 20; i++) if (k->AcquireSync(0, 5000) || k->ReleaseSync(0)) return 92; return 5; }
    if (!strcmp(what, "hold")) { k->AcquireSync(0, 1000); SetEvent(ready); Sleep(30000); return 93; }
    SetEvent(ready); return k->AcquireSync(9, INFINITE) == WAIT_ABANDONED ? 6 : 94;
}
int main(int n, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); HANDLE ready = CreateEventW(0, 0, 0, NAME(L"ready")); HRESULT h = device(); if (h) { printf("no device %08lx\n", (unsigned long)h); return 90; }
    if (n > 2) return strstr(v[1], "runner") ? runner(!strcmp(v[1], "keyed-runner")) : other(v[1], (HANDLE)(UINT_PTR)strtoull(v[2], 0, 10), ready);
    for (int i = 0; i < 2; i++) {
        const char *how = i ? "with a key" : "plain", *what = i ? "keyed-runner" : "runner"; Kid A = kid(what), B = kid(what), C = kid(what), D = kid(what);
        tell(how, "A", A, 'm'); tell(how, "A", A, 'p'); tell(how, "B", B, 'o'); tell(how, "B", B, 'l'); tell(how, "B", B, 'n'); tell(how, "C", C, 'o'); tell(how, "C", C, 'l');
        // B 不是建的，也不是最后开的，只剩它一个
        tell(how, "C", C, 'q'); tell(how, "A", A, 'q'); tell(how, "D", D, 'O'); tell(how, "D", D, 'l'); tell(how, "B", B, 'l'); tell(how, "B", B, 'q'); tell(how, "D", D, 'l'); tell(how, "D", D, 'q');
    }
    Tex *t = texture(0x100); Key *k = key(t); HANDLE p = child("idle", old(t)); int turns = 0; h = 0;
    for (; turns < 20 && !h; turns++) { h = k->AcquireSync(0, 5000); if (!h) h = k->ReleaseSync(0); Sleep(5); }
    DWORD c = ended(p); printf("nothing drawn: %d turns, last %08lx, child %lu\n", turns, (unsigned long)h, c);
    p = child("hold", old(t)); WaitForSingleObject(ready, 10000); HANDLE q = child("wait", old(t)); WaitForSingleObject(ready, 10000); Sleep(300); TerminateProcess(p, 1);
    ULONGLONG from = GetTickCount64(); h = k->AcquireSync(3, 5000); from = GetTickCount64() - from; c = ended(q); printf("holder killed while two wait: %08lx%s, child %lu\n", (unsigned long)h, from > 1500 ? " late" : "", c);
    return 0;
}
