/* SPDX-License-Identifier: MIT */
/* 微软「IDXGIFactory::CreateSwapChain」「IDXGISwapChain::ResizeBuffers」「Present」。
 * 每次换一扇窗口。窗口主人照常取消息，画图的直接拿别的进程的 HWND。
 * -ld3d11 -ldxgi -ldwmapi -lgdi32 -luser32 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <stdio.h>
#include <stdlib.h>

static const char *names[]={"discard","sequential","flip-sequential","flip-discard"};
static const DXGI_SWAP_EFFECT effects[]={DXGI_SWAP_EFFECT_DISCARD,DXGI_SWAP_EFFECT_SEQUENTIAL,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,DXGI_SWAP_EFFECT_FLIP_DISCARD};
static const char *tag;
static void size(HWND w,const char *key) {
    RECT r={0};
    BOOL ok=GetClientRect(w,&r);
    printf("%s/%s/GetClientRect %d %ldx%ld\n",tag,key,ok,r.right,r.bottom);
}
static void frame(HWND w,ID3D11Device *dev,ID3D11DeviceContext *ctx,IDXGISwapChain *chain,int second) {
    const char *key=second?"after":"before";
    ID3D11Texture2D *back=NULL;
    ID3D11RenderTargetView *view=NULL;
    HRESULT hr=IDXGISwapChain_GetBuffer(chain,0,&IID_ID3D11Texture2D,(void **)&back);
    if (SUCCEEDED(hr)) {
        D3D11_TEXTURE2D_DESC desc;
        ID3D11Texture2D_GetDesc(back,&desc);
        printf("%s/%s/buffer %ux%u\n",tag,key,desc.Width,desc.Height);
        hr=ID3D11Device_CreateRenderTargetView(dev,(ID3D11Resource *)back,NULL,&view);
        ID3D11Texture2D_Release(back);
    }
    if (FAILED(hr)) { printf("%s/%s/target %08lx\n",tag,key,(DWORD)hr); return; }
    const float rgba[]={second?1.f:0.f,second?0.f:1.f,0,1};
    ID3D11DeviceContext_ClearRenderTargetView(ctx,view,rgba);
    ID3D11RenderTargetView_Release(view);
    hr=IDXGISwapChain_Present(chain,1,0);
    printf("%s/%s/Present %08lx\n",tag,key,(DWORD)hr);
    DwmFlush(); Sleep(120);
    POINT pt={0,0};
    if (!ClientToScreen(w,&pt)) return;
    HDC screen=GetDC(NULL);
    printf("%s/%s/pixels %06lx %06lx\n",tag,key,GetPixel(screen,pt.x+40,pt.y+40),GetPixel(screen,pt.x+(second?210:190),pt.y+(second?125:110)));
    ReleaseDC(NULL,screen);
}
static int draw(HWND w,int i) {
    tag=names[i];
    ID3D11Device *dev=NULL;
    ID3D11DeviceContext *ctx=NULL;
    IDXGIFactory *factory=NULL;
    IDXGISwapChain *chain=NULL;
    HRESULT hr=D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,0,NULL,0,D3D11_SDK_VERSION,&dev,NULL,&ctx);
    printf("%s/device %08lx\n",tag,(DWORD)hr);
    if (FAILED(hr)) return 1;
    /* 微软 IDXGIDevice::GetAdapter、IDXGIObject::GetParent。用建这台设备的工厂。 */
    IDXGIDevice *dxgi=NULL;
    IDXGIAdapter *adapter=NULL;
    hr=ID3D11Device_QueryInterface(dev,&IID_IDXGIDevice,(void **)&dxgi);
    if (SUCCEEDED(hr)) hr=IDXGIDevice_GetAdapter(dxgi,&adapter);
    if (SUCCEEDED(hr)) hr=IDXGIAdapter_GetParent(adapter,&IID_IDXGIFactory,(void **)&factory);
    if (adapter) IDXGIAdapter_Release(adapter);
    if (dxgi) IDXGIDevice_Release(dxgi);
    if (FAILED(hr)) {
        printf("%s/factory %08lx\n",tag,(DWORD)hr);
        ID3D11DeviceContext_Release(ctx);
        ID3D11Device_Release(dev);
        return 2;
    }
    DXGI_SWAP_CHAIN_DESC desc={.BufferDesc.Format=DXGI_FORMAT_B8G8R8A8_UNORM,.SampleDesc.Count=1,
        .BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT,.BufferCount=2,.Windowed=TRUE,.OutputWindow=w,.SwapEffect=effects[i]};
    size(w,"before");
    hr=IDXGIFactory_CreateSwapChain(factory,(IUnknown *)dev,&desc,&chain);
    printf("%s/CreateSwapChain %08lx\n",tag,(DWORD)hr);
    if (SUCCEEDED(hr)) {
        frame(w,dev,ctx,chain,0);
        printf("%s/move %d\n",tag,MoveWindow(w,100,100,240,160,TRUE));
        size(w,"after");
        hr=IDXGISwapChain_ResizeBuffers(chain,0,0,0,DXGI_FORMAT_UNKNOWN,0);
        printf("%s/ResizeBuffers %08lx\n",tag,(DWORD)hr);
        frame(w,dev,ctx,chain,1);
        IDXGISwapChain_Release(chain);
    }
    IDXGIFactory_Release(factory);
    ID3D11DeviceContext_Release(ctx);
    ID3D11Device_Release(dev);
    return 0;
}
int main(int argc,char **argv) {
    setbuf(stdout,NULL);
    SetProcessDPIAware();
    if (argc==3) {
        int i=atoi(argv[2]);
        return i>=0 && i<4 ? draw((HWND)(ULONG_PTR)strtoull(argv[1],NULL,16),i) : 1;
    }
    WNDCLASSA wc={.lpfnWndProc=DefWindowProcA,.hInstance=GetModuleHandleA(NULL),.lpszClassName="FarSwap"};
    if (!RegisterClassA(&wc)) return 1;
    char path[MAX_PATH],cmd[2*MAX_PATH];
    GetModuleFileNameA(NULL,path,MAX_PATH);
    for (int i=0;i<4;i++) {
        HWND w=CreateWindowExA(WS_EX_TOPMOST,"FarSwap","",WS_POPUP|WS_VISIBLE,100,100,200,120,NULL,NULL,wc.hInstance,NULL);
        if (!w) return 2;
        STARTUPINFOA si={.cb=sizeof(si)};
        PROCESS_INFORMATION pi;
        snprintf(cmd,sizeof(cmd),"\"%s\" %llx %d",path,(unsigned long long)(ULONG_PTR)w,i);
        if (!CreateProcessA(path,cmd,NULL,NULL,TRUE,0,NULL,NULL,&si,&pi)) return 3;
        CloseHandle(pi.hThread);
        DWORD start=GetTickCount();
        while (WaitForSingleObject(pi.hProcess,5)==WAIT_TIMEOUT) {
            MSG m;
            while (PeekMessageA(&m,NULL,0,0,PM_REMOVE)) DispatchMessageA(&m);
            if (GetTickCount()-start>20000) {
                printf("%s/no-answer\n",names[i]);
                TerminateProcess(pi.hProcess,9);
                WaitForSingleObject(pi.hProcess,3000);
                break;
            }
        }
        CloseHandle(pi.hProcess);
        DestroyWindow(w);
    }
    return 0;
}
