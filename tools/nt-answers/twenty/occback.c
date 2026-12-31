// SPDX-License-Identifier: MIT
/* 窗口最小化以后 Present 答「看不见」，还原以后登记过的事件、消息响不响，要不要先 Present 过。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
static int told; static HANDLE event;
static LRESULT CALLBACK proc( HWND w, UINT m, WPARAM a, LPARAM b ) { if (m == WM_APP + 5) told++; return DefWindowProcW( w, m, a, b ); }
static void settle( int ms ) { DWORD t = GetTickCount(); MSG m; while (GetTickCount() - t < (DWORD)ms) { while (PeekMessageW( &m, 0, 0, 0, PM_REMOVE )) { TranslateMessage( &m ); DispatchMessageW( &m ); } Sleep( 5 ); } }
static void state( const char *n ) { int e = 0; settle( 700 ); while (WaitForSingleObject( event, 0 ) == 0) e++; printf( "  %s: event %d, message %d\n", n, e > 0, told > 0 ); told = 0; }
int main(void)
{
    static const struct { const char *n; DXGI_SWAP_EFFECT e; UINT c; } kinds[] = { { "discard", DXGI_SWAP_EFFECT_DISCARD, 1 }, { "sequential", DXGI_SWAP_EFFECT_SEQUENTIAL, 1 }, { "flip", DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, 2 } }; int i;
    WNDCLASSW c = { 0, proc, 0, 0, GetModuleHandleW( 0 ), 0, 0, 0, 0, L"occ" }; IDXGIFactory2 *f; ID3D11Device *g; IDXGIDevice *x; IDXGIAdapter *a; DWORD k1, k2; setvbuf( stdout, 0, _IONBF, 0 ); RegisterClassW( &c );
    if (FAILED(D3D11CreateDevice( 0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &g, 0, 0 ))) D3D11CreateDevice( 0, D3D_DRIVER_TYPE_WARP, 0, 0, 0, 0, D3D11_SDK_VERSION, &g, 0, 0 );
    ID3D11Device_QueryInterface( g, &IID_IDXGIDevice, (void **)&x ); IDXGIDevice_GetAdapter( x, &a ); IDXGIAdapter_GetParent( a, &IID_IDXGIFactory2, (void **)&f ); event = CreateEventW( 0, FALSE, FALSE, 0 );
    for (i = 0; i < 3; i++)
    {
        DXGI_SWAP_CHAIN_DESC1 d = { 64, 64, DXGI_FORMAT_B8G8R8A8_UNORM, FALSE, { 1, 0 }, DXGI_USAGE_RENDER_TARGET_OUTPUT, kinds[i].c, DXGI_SCALING_STRETCH, kinds[i].e }; IDXGISwapChain1 *s; HRESULT hr; int turn;
        HWND w = CreateWindowExW( 0, L"occ", L"o", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, 0, 0, 0, 0 ); settle( 300 ); hr = IDXGIFactory2_CreateSwapChainForHwnd( f, (IUnknown *)g, w, &d, 0, 0, &s ); printf( "%s %08lx\n", kinds[i].n, hr ); if (FAILED(hr)) continue;
        printf( "  present %08lx\n", IDXGISwapChain1_Present( s, 0, 0 ) ); printf( "  register %08lx %08lx\n", IDXGIFactory2_RegisterOcclusionStatusEvent( f, event, &k1 ), IDXGIFactory2_RegisterOcclusionStatusWindow( f, w, WM_APP + 5, &k2 ) ); state( "registered" );
        for (turn = 0; turn < 3; turn++)
        {
            printf( " %s\n", turn == 0 ? "minimized, not presented" : turn == 1 ? "minimized, presented" : "hidden, presented" ); if (turn < 2) ShowWindow( w, SW_MINIMIZE ); else ShowWindow( w, SW_HIDE ); state( "gone" );
            if (turn) { printf( "  present %08lx\n", IDXGISwapChain1_Present( s, 0, 0 ) ); printf( "  test %08lx\n", IDXGISwapChain1_Present( s, 0, DXGI_PRESENT_TEST ) ); state( "presented" ); }
            if (turn < 2) ShowWindow( w, SW_RESTORE ); else ShowWindow( w, SW_SHOW ); state( "back" ); printf( "  test %08lx\n", IDXGISwapChain1_Present( s, 0, DXGI_PRESENT_TEST ) ); printf( "  present %08lx\n", IDXGISwapChain1_Present( s, 0, 0 ) ); state( "presented again" );
        }
        IDXGIFactory2_UnregisterOcclusionStatus( f, k1 ); IDXGIFactory2_UnregisterOcclusionStatus( f, k2 ); IDXGISwapChain1_Release( s ); DestroyWindow( w ); settle( 100 );
    }
    printf( "done\n" ); return 0;
}
