// SPDX-License-Identifier: MIT
// 微软 Direct3D 9 文档 DrawPrimitive、SetTransform、GetRenderTargetData。
// 每帧换世界矩阵画两千笔，用读回等这帧完成，不把显示器刷新算在内。
#define COBJMACROS
#include <windows.h>
#include <d3d9.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

#define TRY(expr) do { HRESULT hr=(expr); if (FAILED(hr)) { \
    printf("第 %d 行失败 %#lx\n",__LINE__,(unsigned long)hr); return 1; } } while (0)
static LARGE_INTEGER hz;
static double now(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart*1000./hz.QuadPart;
}
struct vertex { float x,y,z; DWORD color; };

int main(void) {
    setbuf(stdout,NULL);
    QueryPerformanceFrequency(&hz);
    HWND w=CreateWindowA("static","d3d9",WS_POPUP|WS_VISIBLE,0,0,640,480,0,0,0,0);
    if (!w) return 1;
    double t=now();
    // Wine 的 MaxVersionGL。两边都要 3.2，KEAINIE_BASE_GL 选宿主。旧包也能跑同一题。
    if (_putenv("WINE_D3D_CONFIG=MaxVersionGL=0x30002") || !SetEnvironmentVariableA("WINE_D3D_CONFIG","MaxVersionGL=0x30002")) return 1;
    HMODULE lib=LoadLibraryA("d3d9.dll");
    IDirect3D9 *(WINAPI *create)(UINT) = lib ? (void *)GetProcAddress(lib,"Direct3DCreate9") : NULL;
    IDirect3D9 *api=create ? create(D3D_SDK_VERSION) : NULL;
    if (!api) { puts("Direct3DCreate9 失败"); return 1; }
    D3DADAPTER_IDENTIFIER9 id;
    TRY(IDirect3D9_GetAdapterIdentifier(api,0,0,&id));
    printf("显卡 %s\n",id.Description);
    D3DPRESENT_PARAMETERS pp={.BackBufferWidth=640,.BackBufferHeight=480,.BackBufferFormat=D3DFMT_X8R8G8B8,
        .Windowed=TRUE,.SwapEffect=D3DSWAPEFFECT_DISCARD,.hDeviceWindow=w,.PresentationInterval=D3DPRESENT_INTERVAL_IMMEDIATE};
    IDirect3DDevice9 *d;
    TRY(IDirect3D9_CreateDevice(api,0,D3DDEVTYPE_HAL,w,D3DCREATE_HARDWARE_VERTEXPROCESSING,&pp,&d));
    printf("建设备 %.3f 毫秒\n",now()-t);
    const struct vertex data[]={{0,0,.5f,0xff00ff00},{.03f,0,.5f,0xff00ff00},{0,.03f,.5f,0xff00ff00}};
    IDirect3DVertexBuffer9 *vb;
    void *ptr;
    DWORD fvf=D3DFVF_XYZ|D3DFVF_DIFFUSE;
    TRY(IDirect3DDevice9_CreateVertexBuffer(d,sizeof data,D3DUSAGE_WRITEONLY,fvf,D3DPOOL_DEFAULT,&vb,NULL));
    TRY(IDirect3DVertexBuffer9_Lock(vb,0,sizeof data,&ptr,0));
    memcpy(ptr,data,sizeof data);
    TRY(IDirect3DVertexBuffer9_Unlock(vb));
    TRY(IDirect3DDevice9_SetStreamSource(d,0,vb,0,sizeof data[0]));
    TRY(IDirect3DDevice9_SetFVF(d,fvf));
    TRY(IDirect3DDevice9_SetRenderState(d,D3DRS_LIGHTING,FALSE));
    TRY(IDirect3DDevice9_SetRenderState(d,D3DRS_CULLMODE,D3DCULL_NONE));
    IDirect3DSurface9 *src,*dst;
    TRY(IDirect3DDevice9_GetRenderTarget(d,0,&src));
    TRY(IDirect3DDevice9_CreateOffscreenPlainSurface(d,640,480,D3DFMT_X8R8G8B8,D3DPOOL_SYSTEMMEM,&dst,NULL));
    D3DMATRIX m={0};
    m._11=m._22=m._33=m._44=1;
    for (int round=0;round<3;round++) {
        t=now();
        for (int n=0;n<100;n++) {
            TRY(IDirect3DDevice9_Clear(d,0,NULL,D3DCLEAR_TARGET,0xff0000ff,1,0));
            TRY(IDirect3DDevice9_BeginScene(d));
            for (int i=0;i<2000;i++) {
                m._41=(i%50)/25.f-1; m._42=(i/50)/20.f-1;
                TRY(IDirect3DDevice9_SetTransform(d,D3DTS_WORLD,&m));
                TRY(IDirect3DDevice9_DrawPrimitive(d,D3DPT_TRIANGLELIST,0,1));
            }
            TRY(IDirect3DDevice9_EndScene(d));
            TRY(IDirect3DDevice9_GetRenderTargetData(d,src,dst));
        }
        double ms=now()-t;
        D3DLOCKED_RECT r;
        TRY(IDirect3DSurface9_LockRect(dst,&r,NULL,D3DLOCK_READONLY));
        unsigned green=0,blue=0;
        for (int y=0;y<480;y++) {
            const DWORD *row=(const DWORD *)((const BYTE *)r.pBits+y*r.Pitch);
            for (int x=0;x<640;x++) {
                green+=(row[x]&0xffffff)==0x00ff00;
                blue+=(row[x]&0xffffff)==0x0000ff;
            }
        }
        TRY(IDirect3DSurface9_UnlockRect(dst));
        printf("第 %d 轮 20 万笔加 100 次读回 %.3f 毫秒，绿 %u 蓝 %u\n",round,ms,green,blue);
        if (green<40000 || green>100000 || green+blue!=640*480) return 2;
    }
    IDirect3DSurface9_Release(dst); IDirect3DSurface9_Release(src);
    IDirect3DVertexBuffer9_Release(vb); IDirect3DDevice9_Release(d); IDirect3D9_Release(api);
    FreeLibrary(lib); DestroyWindow(w);
    puts("done");
    return 0;
}
