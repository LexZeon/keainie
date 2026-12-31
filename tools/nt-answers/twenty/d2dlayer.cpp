/* Direct2D 的图层收回来时照哪种叠法盖：压的时候设的、收的时候设的、还是都不看。 */
#define INITGUID
#include <windows.h>
#include <stdio.h>
#include <d3d11.h>
#include <d2d1_1.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "d2d1.lib")
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1Factory1 *fac; static ID2D1DeviceContext *dc; static ID3D11Texture2D *tex, *stage; static ID2D1Bitmap1 *bmp; static ID2D1SolidColorBrush *red, *half;
static DWORD at( int x, int y ) { D3D11_MAPPED_SUBRESOURCE m; DWORD c; imm->CopyResource( stage, tex ); imm->Map( stage, 0, D3D11_MAP_READ, 0, &m ); c = *(DWORD *)((char *)m.pData + y * m.RowPitch + x * 4); imm->Unmap( stage, 0 ); for (int i = 0; i < 32; i += 8) c = (c & ~(255u << i)) | ((c >> i & 255) + 2) / 5 << i; return c; } /* 五级一档，取整差一级不算 */
static void start( void ) { D2D1_COLOR_F c = {.2f, .4f, .6f, .8f}; dc->SetTransform( D2D1::Matrix3x2F::Identity() ); dc->SetPrimitiveBlend( D2D1_PRIMITIVE_BLEND_SOURCE_OVER ); dc->BeginDraw(); dc->Clear( &c ); }
static void end( const char *n ) { HRESULT hr = dc->EndDraw(); if (hr) { printf( "  %s: %08lx\n", n, hr ); return; } printf( "  %s: painted %08lx empty %08lx outside %08lx edge %08lx\n", n, at( 10, 16 ), at( 24, 16 ), at( 50, 16 ), at( 32, 16 ) ); }
/* 画进去的只有左半边，右半边是空的；层只管 0..32 */
static void content( void ) { D2D1_RECT_F r = {4, 4, 16, 28}; dc->SetPrimitiveBlend( D2D1_PRIMITIVE_BLEND_SOURCE_OVER ); dc->FillRectangle( &r, red ); }
int main( void )
{
    setvbuf( stdout, 0, _IONBF, 0 ); CoInitializeEx( 0, COINIT_APARTMENTTHREADED ); D3D_FEATURE_LEVEL fl = D3D_FEATURE_LEVEL_11_0;
    if (D3D11CreateDevice( 0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, &fl, 1, D3D11_SDK_VERSION, &dev, 0, &imm )) D3D11CreateDevice( 0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, &fl, 1, D3D11_SDK_VERSION, &dev, 0, &imm );
    D2D1CreateFactory( D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&fac ); IDXGIDevice *dx; dev->QueryInterface( __uuidof(IDXGIDevice), (void **)&dx ); ID2D1Device *d; fac->CreateDevice( dx, &d ); d->CreateDeviceContext( D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc );
    D3D11_TEXTURE2D_DESC td = {64, 32, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D( &td, 0, &tex ); td.Usage = D3D11_USAGE_STAGING; td.BindFlags = 0; td.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D( &td, 0, &stage );
    IDXGISurface *s; tex->QueryInterface( __uuidof(IDXGISurface), (void **)&s ); D2D1_BITMAP_PROPERTIES1 bp = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, 0}; dc->CreateBitmapFromDxgiSurface( s, &bp, &bmp ); dc->SetTarget( bmp );
    dc->CreateSolidColorBrush( D2D1::ColorF( 1, .2f, 0, .6f ), &red ); dc->CreateSolidColorBrush( D2D1::ColorF( 0, 0, 0, .6f ), &half );
    static const char *const names[] = {"over", "copy", "min", "add", "max"}; char n[80]; D2D1_RECT_F b = {0, 0, 32, 32}; ID2D1EllipseGeometry *el; fac->CreateEllipseGeometry( D2D1::Ellipse( D2D1::Point2F( 16, 16 ), 16.5f, 12 ), &el ); D2D1_MATRIX_3X2_F id = D2D1::Matrix3x2F::Identity();
    printf( "said at the push, then at the pop\n" ); for (int p = 0; p < 5; p++) for (int q = 0; q < 5; q++) { start(); dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)p ); dc->PushLayer( D2D1::LayerParameters1( b ), 0 ); content(); dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)q ); dc->PopLayer(); snprintf( n, sizeof(n), "%s %s", names[p], names[q] ); end( n ); }
    printf( "other layers\n" ); for (int k = 0; k < 7; k++) for (int p = 0; p < 5; p++)
    {
        D2D1_LAYER_PARAMETERS1 l = D2D1::LayerParameters1( b ); const char *w = "half seen"; if (k == 0) l.opacity = .5f; if (k == 1) { w = "a round mask"; l.geometricMask = el; } if (k == 2) { w = "a brush"; l.opacityBrush = half; }
        if (k == 3) { w = "from what is there"; l.layerOptions = D2D1_LAYER_OPTIONS1_INITIALIZE_FROM_BACKGROUND; } if (k == 4) { w = "no alpha"; l.layerOptions = D2D1_LAYER_OPTIONS1_IGNORE_ALPHA; } if (k == 5) { w = "a jagged mask"; l.geometricMask = el; l.maskAntialiasMode = D2D1_ANTIALIAS_MODE_ALIASED; } if (k == 6) { w = "two deep"; }
        start(); dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)p ); dc->PushLayer( &l, 0 ); if (k == 6) dc->PushLayer( &l, 0 ); content(); dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)p ); if (k == 6) dc->PopLayer(); dc->PopLayer(); snprintf( n, sizeof(n), "%s, %s", w, names[p] ); end( n );
    }
    printf( "soft clips\n" ); for (int p = 0; p < 5; p++) for (int q = 0; q < 2; q++) { D2D1_RECT_F c = {0, 0, 32.5f, 32}; start(); dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)p ); dc->PushAxisAlignedClip( &c, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE ); if (!q) content(); else { D2D1_RECT_F r = {4, 4, 60, 28}; dc->FillRectangle( &r, red ); } dc->SetPrimitiveBlend( (D2D1_PRIMITIVE_BLEND)p ); dc->PopAxisAlignedClip(); snprintf( n, sizeof(n), "%s, %s", names[p], q ? "painted with it" : "painted over" ); end( n ); }
    printf( "done\n" ); return 0;
}
