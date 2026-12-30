// SPDX-License-Identifier: MIT
// 共享贴图上的键控互斥（文档「IDXGIKeyedMutex」）：等不到、钥匙不对、没拿就放、拿两次、别的线程放、六十四位的钥匙、拿着的设备没了。
// 浏览器、录屏、播放器两边轮流用一张贴图靠它。只打状态和「等了没有」，不打时间。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
typedef IDXGIKeyedMutex Key;
static HRESULT device(ID3D11Device **d, ID3D11DeviceContext **c) {
    D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, d, &l, c);
    return h;
}
static ID3D11Texture2D *texture(ID3D11Device *d, UINT misc) {
    D3D11_TEXTURE2D_DESC s = { 64, 48, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, 0, misc };
    ID3D11Texture2D *t = 0; d->CreateTexture2D(&s, 0, &t); return t;
}
static HANDLE handle(ID3D11Texture2D *t) { IDXGIResource *r; HANDLE h = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&h); r->Release(); return h; }
static ID3D11Texture2D *open(ID3D11Device *d, HANDLE h) { ID3D11Texture2D *t = 0; d->OpenSharedResource(h, __uuidof(ID3D11Texture2D), (void **)&t); return t; }
static Key *key(ID3D11Texture2D *t) { Key *k = 0; t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&k); return k; }
// 等 ms 毫秒的，打答了什么、是不是真等够了（差一点的算够）
static void take(const char *n, Key *k, UINT64 v, DWORD ms) { ULONGLONG t = GetTickCount64(); HRESULT h = k->AcquireSync(v, ms); t = GetTickCount64() - t; printf("%s %08lx %s\n", n, h, ms == INFINITE ? "-" : t + 16 >= ms && ms ? "waited" : "at once"); }
static void give(const char *n, Key *k, UINT64 v) { printf("%s %08lx\n", n, k->ReleaseSync(v)); }
struct Job { Key *k; UINT64 v; DWORD ms, before; int release; HRESULT h; };
static DWORD WINAPI job(void *p) { Job *j = (Job *)p; if (j->before) Sleep(j->before); j->h = j->release ? j->k->ReleaseSync(j->v) : j->k->AcquireSync(j->v, j->ms); return 0; }
static HRESULT there(Key *k, int release, UINT64 v, DWORD ms) { Job j = { k, v, ms, 0, release, 0 }; HANDLE t = CreateThread(0, 0, job, &j, 0, 0); WaitForSingleObject(t, INFINITE); CloseHandle(t); return j.h; }
int main() {
    setvbuf(stdout, 0, _IONBF, 0);
    ID3D11Device *a, *b; ID3D11DeviceContext *ca, *cb; HRESULT h = device(&a, &ca); if (!h) h = device(&b, &cb); printf("devices %08lx\n", h); if (h) return 1;
    ID3D11Texture2D *t = texture(a, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX), *o = open(b, handle(t)); Key *m = key(t), *n = key(o);
    printf("mutex %d %d same on one texture %d\n", !!m, !!n, m == key(t));
    ID3D11Texture2D *plain = texture(a, 0), *simple = texture(a, D3D11_RESOURCE_MISC_SHARED); Key *none = (Key *)1;
    printf("plain %08lx %d\n", plain->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&none), !!none); none = (Key *)1;
    printf("shared %08lx %d\n", simple->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&none), !!none);
    give("release never taken", m, 0);
    take("wrong key at once", m, 7, 0);
    take("wrong key 60", m, 7, 60);
    take("other side first", n, 0, 0);
    give("release by the one who has not", m, 0);
    take("taken by the other 60", m, 0, 60);
    take("twice by the owner 0", n, 0, 0);
    take("twice by the owner 60", n, 0, 60);
    give("release 5", n, 5);
    give("release again", n, 5);
    take("old key", m, 0, 0);
    take("new key", m, 5, 0);
    give("release big", m, 0x100000009ull);
    take("low half of big", n, 9, 0);
    take("big", n, 0x100000009ull, 0);
    give("release max", n, ~0ull);
    take("max", m, ~0ull, 0);
    // 同一个键放两回：放的人自己能再拿
    give("release 1", m, 1);
    take("same side again", m, 1, 0);
    give("release 2", m, 2);
    // 拿和放在两条线程上
    printf("taken on another thread %08lx\n", there(m, 0, 2, 100));
    give("released here", m, 3);
    take("taken here", m, 3, 0);
    printf("released on another thread %08lx\n", there(m, 1, 4, 0));
    printf("taken by a gone thread %08lx\n", there(m, 0, 4, 0));
    take("gone thread, other side 60", n, 4, 60);
    give("gone thread, released here", m, 4);
    // 等着的：过一会儿放，叫醒的是等这把钥匙的
    take("hold", m, 4, 0);
    Job j = { m, 6, 0, 80, 1, 0 }; HANDLE w = CreateThread(0, 0, job, &j, 0, 0);
    take("woken 5000", n, 6, 5000); WaitForSingleObject(w, INFINITE); printf("released %08lx\n", j.h);
    Job j2 = { m, 8, 0, 80, 1, 0 }; give("back", n, 7); take("hold again", m, 7, 0); w = CreateThread(0, 0, job, &j2, 0, 0);
    take("woken forever", n, 8, INFINITE); WaitForSingleObject(w, INFINITE);
    // 两个都等，各等各的钥匙
    Job x = { m, 21, 3000, 0, 0, 0 }, y = { m, 22, 300, 0, 0, 0 }; HANDLE two[2] = { CreateThread(0, 0, job, &x, 0, 0), CreateThread(0, 0, job, &y, 0, 0) };
    Sleep(60); give("release 21", n, 21); WaitForMultipleObjects(2, two, TRUE, INFINITE); printf("waiter of 21 %08lx, waiter of 22 %08lx\n", x.h, y.h);
    give("done", m, 0);
    // 同一个设备再打开一次、别的设备打开两次：是不是各算各的
    ID3D11Texture2D *self = open(a, handle(t)), *second = open(b, handle(t)); printf("opened on the maker %d is it the same %d, twice on another %d same %d\n", !!self, self == t, !!second, second == o);
    Key *ms = key(self), *ns = key(second);
    take("maker takes", m, 0, 0); take("its other opening 0", ms, 0, 0); give("its other opening releases", ms, 0); give("maker releases", m, 0); give("maker releases again", m, 0);
    take("other takes", n, 0, 0); take("its second opening 0", ns, 0, 0); give("its second opening releases", ns, 0); give("other releases", n, 0);
    // 没拿就画、就拷
    float c[4] = { 1, 0, 0, 1 }; ID3D11RenderTargetView *v; h = a->CreateRenderTargetView(t, 0, &v); printf("view without taking %08lx\n", h);
    ca->ClearRenderTargetView(v, c); ca->Flush(); printf("removed %08lx\n", a->GetDeviceRemovedReason());
    // 拿着的那一边没了
    ID3D11Texture2D *f = texture(a, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX), *g = open(b, handle(f)); Key *mf = key(f), *mg = key(g);
    take("holder takes", mg, 0, 0); mg->Release(); g->Release(); cb->Flush(); Sleep(50);
    take("holder gone, key 0", mf, 0, 60); take("holder gone, again", mf, 0, 60); give("holder gone, release", mf, 1); take("holder gone, key 1", mf, 1, 60);
    g = open(b, handle(f)); printf("open after it %d\n", !!g); if (g) { mg = key(g); take("new side", mg, 0, 60); take("new side 1", mg, 1, 60); }
    // 拿着的那个设备整个没了
    ID3D11Device *d; ID3D11DeviceContext *cd; device(&d, &cd); f = texture(a, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX); g = open(d, handle(f)); mf = key(f); mg = key(g);
    take("doomed device takes", mg, 0, 0); mg->Release(); g->Release(); cd->ClearState(); cd->Flush(); cd->Release(); printf("device left %lu\n", d->Release());
    take("device gone, key 0", mf, 0, 60); give("device gone, release", mf, 1); take("device gone, key 1", mf, 1, 60);
    return 0;
}
