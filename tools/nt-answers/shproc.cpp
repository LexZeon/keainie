// SPDX-License-Identifier: MIT
// 共享贴图交给别的进程（文档「ID3D11Device1::OpenSharedResource1」「DuplicateHandle」）：老的句柄直接把值传过去，NT 句柄靠继承、复制、名字。
// 两边轮流画、读，键控互斥跨进程等；几个进程一个接一个拿、画、放了就退；一边拿着没放就退出、被结束；建的那个进程先没了。浏览器的显卡进程、录屏钩子、播放器都是两个进程。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
// 两种位数会同时跑，名字分开
#define NAME(n) (sizeof(void *) == 8 ? L"Local\\keainie." n : L"Local\\keainie32." n)
typedef ID3D11Texture2D Tex;
typedef IDXGIKeyedMutex Key;
static ID3D11Device *a; static ID3D11Device1 *a1; static ID3D11DeviceContext *ca;
static HRESULT device() {
    D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &a, &l, &ca);
    if (!h) h = a->QueryInterface(__uuidof(ID3D11Device1), (void **)&a1);
    return h;
}
static Tex *texture(UINT misc) { D3D11_TEXTURE2D_DESC s = { 64, 48, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, 0, misc }; Tex *t = 0; a->CreateTexture2D(&s, 0, &t); return t; }
static HANDLE handle(Tex *t) { IDXGIResource *r; HANDLE h = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&h); r->Release(); return h; }
static HANDLE made(Tex *t, const wchar_t *name, bool inherit) { SECURITY_ATTRIBUTES sa = { sizeof sa, 0, inherit }; IDXGIResource1 *r; HANDLE h = 0; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); r->CreateSharedHandle(&sa, 0x80000001, name, &h); r->Release(); return h; }
static Key *key(Tex *t) { Key *k = 0; if (t) t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&k); return k; }
static void done() { D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; ID3D11Query *q; a->CreateQuery(&qd, &q); ca->End(q); BOOL ok = 0; while (ca->GetData(q, &ok, sizeof ok, 0) == S_FALSE) Sleep(1); q->Release(); }
static void paint(Tex *t, UINT i) { float k[4] = { (i & 255) / 255.0f, (i >> 8 & 255) / 255.0f, 0.2f, 1 }; ID3D11RenderTargetView *v = 0; if (a->CreateRenderTargetView(t, 0, &v)) return; ca->ClearRenderTargetView(v, k); v->Release(); }
static UINT look(Tex *t) { D3D11_TEXTURE2D_DESC z; t->GetDesc(&z); z.MiscFlags = z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; Tex *g = 0; UINT v = 0; if (a->CreateTexture2D(&z, 0, &g)) return 1; ca->CopyResource(g, t); D3D11_MAPPED_SUBRESOURCE m; if (!ca->Map(g, 0, D3D11_MAP_READ, 0, &m)) { v = *(UINT *)m.pData; UINT *l = (UINT *)((char *)m.pData + 47 * m.RowPitch) + 63; if (*l != v) v = 2; ca->Unmap(g, 0); } g->Release(); return v; }
static UINT shown(UINT i) { return 0xff000033u | (i & 255) << 16 | (i >> 8 & 255) << 8; }
static HANDLE child(const char *what, HANDLE h, bool inherit) {
    char me[MAX_PATH], line[600]; GetModuleFileNameA(0, me, sizeof me); snprintf(line, sizeof line, "\"%s\" %s %llu", me, what, (unsigned long long)(UINT_PTR)h);
    STARTUPINFOA s = { sizeof s }; PROCESS_INFORMATION p = { 0 }; fflush(stdout); if (!CreateProcessA(0, line, 0, 0, inherit, 0, 0, 0, &s, &p)) { printf("no child %lu\n", GetLastError()); return 0; } CloseHandle(p.hThread); return p.hProcess;
}
static DWORD ended(HANDLE p) { DWORD c = 0; if (WaitForSingleObject(p, 25000)) { TerminateProcess(p, 99); return 99; } GetExitCodeProcess(p, &c); CloseHandle(p); return c; }
static HANDLE go, ready;
static int other(const char *w, HANDLE h) {
    setvbuf(stdout, 0, _IONBF, 0); go = OpenEventW(EVENT_ALL_ACCESS, 0, NAME(L"go")); ready = OpenEventW(EVENT_ALL_ACCESS, 0, NAME(L"ready")); if (device()) return 90;
    Tex *t = 0; HRESULT s;
    if (!strcmp(w, "old") || !strcmp(w, "turn")) s = a->OpenSharedResource(h, __uuidof(ID3D11Texture2D), (void **)&t);
    else if (!strcmp(w, "name") || !strcmp(w, "frames") || !strcmp(w, "exits") || !strcmp(w, "killed")) s = a1->OpenSharedResourceByName(NAME(L"tex"), 0x80000001, __uuidof(ID3D11Texture2D), (void **)&t);
    else if (!strcmp(w, "maker")) { t = texture(0x900); HANDLE n = made(t, 0, false), q = 0; Key *m = key(t); m->AcquireSync(0, 0); paint(t, 777); m->ReleaseSync(0); done(); HANDLE p = OpenProcess(PROCESS_DUP_HANDLE, 0, (DWORD)(UINT_PTR)h); BOOL y = DuplicateHandle(GetCurrentProcess(), n, p, &q, 0, 0, DUPLICATE_SAME_ACCESS); HANDLE map = OpenFileMappingW(FILE_MAP_WRITE, 0, NAME(L"note")); *(ULONGLONG *)MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8) = (ULONGLONG)(UINT_PTR)q; SetEvent(ready); WaitForSingleObject(go, 10000); return y ? 5 : 6; }
    else if (!strcmp(w, "oldmaker")) { t = texture(2); paint(t, 778); done(); HANDLE map = OpenFileMappingW(FILE_MAP_WRITE, 0, NAME(L"note")); *(ULONGLONG *)MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8) = (ULONGLONG)(UINT_PTR)handle(t); SetEvent(ready); WaitForSingleObject(go, 10000); return 5; }
    else s = a1->OpenSharedResource1(h, __uuidof(ID3D11Texture2D), (void **)&t);
    if (s) { printf("  child %s open %08lx\n", w, s); return 91; }
    Key *k = key(t);
    if (!strcmp(w, "frames")) { int bad = 0; for (UINT i = 1; i <= 200; i++) { if (k->AcquireSync(i * 2 - 1, 5000)) return 92; if (look(t) != shown(i)) bad++; paint(t, i + 1000); if (k->ReleaseSync(i * 2)) return 93; } printf("  child saw %d wrong\n", bad); return 0; }
    // 拿、看上一个画的、画下一个、放；全关掉再开，再来一回；放了就退，不等画完（真 Windows 的软件画图偶尔也会丢这一张）
    if (!strcmp(w, "turn")) { for (int i = 0; i < 2; i++) { if (i) { k->Release(); t->Release(); ca->ClearState(); ca->Flush(); Sleep(60); if (a->OpenSharedResource(h, __uuidof(ID3D11Texture2D), (void **)&t)) return 94; k = key(t); } DWORD from = GetTickCount(); if (k->AcquireSync(0, 5000)) return 92; UINT v = look(t); v = (v >> 16 & 255) | (v >> 8 & 255) << 8; printf("  turn sees %u%s\n", v, GetTickCount() - from > 1500 ? " late" : ""); paint(t, v + 1); if (k->ReleaseSync(0)) return 93; } return 7; }
    if (!strcmp(w, "exits") || !strcmp(w, "killed")) { s = k->AcquireSync(0, 1000); paint(t, 5); done(); printf("  child took %08lx\n", s); SetEvent(ready); if (*w == 'k') Sleep(30000); return 3; }
    printf("  child %s sees %d", w, k ? !k->AcquireSync(1, 5000) && look(t) == shown(300) : look(t) == shown(300)); paint(t, 301); if (k) k->ReleaseSync(2); done(); printf(" and paints\n"); return 7;
}
int main(int n, char **v) {
    if (n > 2) return other(v[1], (HANDLE)(UINT_PTR)strtoull(v[2], 0, 10));
    setvbuf(stdout, 0, _IONBF, 0); go = CreateEventW(0, 0, 0, NAME(L"go")); ready = CreateEventW(0, 0, 0, NAME(L"ready")); HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, NAME(L"note")); volatile ULONGLONG *note = (volatile ULONGLONG *)MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8);
    HRESULT h = device(); printf("devices %08lx\n", h); if (h) return 1;
    Tex *t = texture(2); paint(t, 300); done(); DWORD c = ended(child("old", handle(t), false)); printf("old handle: child %lu, painted %d\n", c, look(t) == shown(301)); t->Release();
    t = texture(0x100); Key *k = key(t); k->AcquireSync(0, 0); paint(t, 300); k->ReleaseSync(1); c = ended(child("old", handle(t), false)); h = k->AcquireSync(2, 1000); printf("old handle with a key: child %lu, take %08lx, painted %d\n", c, h, look(t) == shown(301)); k->Release(); t->Release();
    t = texture(0x802); paint(t, 300); done(); HANDLE s = made(t, 0, true); c = ended(child("inherited", s, true)); printf("inherited: child %lu, painted %d\n", c, look(t) == shown(301)); paint(t, 300); done(); c = ended(child("not inherited", s, false)); printf("not inherited: child %lu\n", c); CloseHandle(s); t->Release();
    t = texture(0x900); s = made(t, NAME(L"tex"), false); k = key(t); k->AcquireSync(0, 0); paint(t, 300); k->ReleaseSync(1); c = ended(child("name", 0, false)); h = k->AcquireSync(2, 1000); printf("by name: child %lu, take %08lx, painted %d\n", c, h, look(t) == shown(301)); k->ReleaseSync(0);
    // 两边轮流画两百张，每张都读回来核对
    HANDLE p = child("frames", 0, false); int bad = 0; HRESULT s1 = 0; for (UINT i = 1; i <= 200 && !s1; i++) { s1 = k->AcquireSync(i * 2 - 2 ? i * 2 - 2 : 0, 10000); if (!s1 && i > 1 && look(t) != shown(i - 1 + 1000)) bad++; if (!s1) { paint(t, i); s1 = k->ReleaseSync(i * 2 - 1); } } c = ended(p); printf("frames: child %lu, mine %08lx, wrong %d\n", c, s1, bad); CloseHandle(s); k->Release(); t->Release();
    t = texture(0x100); k = key(t); k->AcquireSync(0, 0); paint(t, 400); k->ReleaseSync(0); for (int i = 0; i < 3; i++) { c = ended(child("turn", handle(t), false)); if (c != 7) printf("turn %d: child %lu\n", i, c); } h = k->AcquireSync(0, 1000); printf("one after another: take %08lx, painted %d\n", h, look(t) == shown(406)); k->Release(); t->Release();
    const char *w[] = { "exits", "killed" };
    for (int i = 0; i < 2; i++) { t = texture(0x900); s = made(t, NAME(L"tex"), false); k = key(t); p = child(w[i], 0, false); WaitForSingleObject(ready, 20000); if (i) TerminateProcess(p, 4); c = ended(p); Sleep(100); h = k->AcquireSync(0, 200); printf("holder %s: child %lu, take %08lx", w[i], c, h); h = k->AcquireSync(0, 200); printf(" again %08lx", h); h = k->ReleaseSync(1); printf(" release %08lx", h); h = k->AcquireSync(1, 200); printf(" take 1 %08lx\n", h); CloseHandle(s); k->Release(); t->Release(); }
    // 建的那个进程没了，这边只有它给的句柄
    p = child("maker", (HANDLE)(UINT_PTR)GetCurrentProcessId(), false); WaitForSingleObject(ready, 20000); SetEvent(go); c = ended(p); t = 0; h = a1->OpenSharedResource1((HANDLE)(UINT_PTR)*note, __uuidof(ID3D11Texture2D), (void **)&t); printf("maker gone, NT handle: child %lu open %08lx", c, h); k = key(t); if (k) { h = k->AcquireSync(0, 200); printf(" take %08lx", h); } printf(" pixel %d\n", t ? look(t) == shown(777) : 0);
    p = child("oldmaker", 0, false); WaitForSingleObject(ready, 20000); t = 0; h = a->OpenSharedResource((HANDLE)(UINT_PTR)*note, __uuidof(ID3D11Texture2D), (void **)&t); SetEvent(go); c = ended(p); Sleep(100); Tex *u = 0; HRESULT h2 = a->OpenSharedResource((HANDLE)(UINT_PTR)*note, __uuidof(ID3D11Texture2D), (void **)&u); printf("maker gone, old handle opened before: child %lu open %08lx pixel %d, opened after %08lx\n", c, h, t ? look(t) == shown(778) : 0, h2);
    if (u) u->Release(); if (t) t->Release(); ca->ClearState(); ca->Flush(); Sleep(100); h = a->OpenSharedResource((HANDLE)(UINT_PTR)*note, __uuidof(ID3D11Texture2D), (void **)&u); printf("nobody has it %08lx\n", h);
    return 0;
}
