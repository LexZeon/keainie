/* 程序自带的呈现器收到消息时，另一条线程同时问视频渲染器和它的接口（播放器自带的呈现器都有自己的混合线程）：
   哪些当场答、哪些要等这一步做完（文档「How to Write an EVR Presenter」）。MPC-BE 一类播放器靠「连着谁」当场答才放得出画面 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d9.h>
#include <dxva2api.h>
#include <dshow.h>
#include <mfidl.h>
#include <mfapi.h>
#include <mferror.h>
#include <evr.h>
#include <evr9.h>
#include <stdio.h>
DEFINE_GUID(FILTER_EVR, 0xfa10746c, 0x9b63, 0x4b6c, 0xbc, 0x49, 0xfc, 0x30, 0x0e, 0xa5, 0xf2, 0x56);
static IDirect3DDeviceManager9 *manager;
static int willing; /* 呈现器肯不肯交出设备管理器 */
static IMFVideoPresenter p1; static IMFTopologyServiceLookupClient p2; static IMFVideoDeviceID p3; static IMFGetService p4;
static const char *service(REFGUID g) { return IsEqualGUID(g, &MR_VIDEO_RENDER_SERVICE) ? "render" : IsEqualGUID(g, &MR_VIDEO_MIXER_SERVICE) ? "mixer" : IsEqualGUID(g, &MR_VIDEO_ACCELERATION_SERVICE) ? "acceleration" : "other"; }
static HRESULT STDMETHODCALLTYPE ask(void *t, REFIID r, void **o)
{
    (void)t; *o = NULL;
    if (IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IMFVideoPresenter) || IsEqualGUID(r, &IID_IMFClockStateSink)) *o = &p1;
    else if (IsEqualGUID(r, &IID_IMFTopologyServiceLookupClient)) *o = &p2;
    else if (IsEqualGUID(r, &IID_IMFVideoDeviceID)) *o = &p3;
    else if (IsEqualGUID(r, &IID_IMFGetService)) *o = &p4;
    return *o ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE hold(void *t) { (void)t; return 2; }
static HRESULT STDMETHODCALLTYPE ok2(IMFVideoPresenter *t, MFTIME a) { (void)t; (void)a; return S_OK; }
static HRESULT STDMETHODCALLTYPE ok3(IMFVideoPresenter *t, MFTIME a, LONGLONG b) { (void)t; (void)a; (void)b; return S_OK; }
static HRESULT STDMETHODCALLTYPE rate(IMFVideoPresenter *t, MFTIME a, float b) { (void)t; (void)a; (void)b; return S_OK; }
static void meanwhile(const char *when);
static HRESULT STDMETHODCALLTYPE message(IMFVideoPresenter *t, MFVP_MESSAGE_TYPE m, ULONG_PTR a)
{
    static const char *names[] = {"flush", "invalidate", "process", "begin", "end", "eos", "step", "cancel"};
    (void)t; (void)a; printf("  message %s\n", (unsigned)m < 8 ? names[m] : "?");
    if (m == MFVP_MESSAGE_INVALIDATEMEDIATYPE || m == MFVP_MESSAGE_BEGINSTREAMING || m == MFVP_MESSAGE_ENDSTREAMING || m == MFVP_MESSAGE_FLUSH) meanwhile((unsigned)m < 8 ? names[m] : "?");
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE type(IMFVideoPresenter *t, IMFVideoMediaType **m) { (void)t; *m = NULL; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE device(IMFVideoDeviceID *t, IID *id) { (void)t; printf("  which device\n"); *id = IID_IDirect3DDevice9; return S_OK; }
static HRESULT STDMETHODCALLTYPE give(IMFGetService *t, REFGUID s, REFIID r, void **o)
{
    (void)t; *o = NULL; printf("  asked %s %s\n", service(s), IsEqualGUID(r, &IID_IDirect3DDeviceManager9) ? "manager" : "other");
    if (willing && manager) return IDirect3DDeviceManager9_QueryInterface(manager, r, o);
    return MF_E_UNSUPPORTED_SERVICE;
}
static IMFTopologyServiceLookup *kept; static IMediaEventSink *sink;
static HRESULT STDMETHODCALLTYPE start(IMFTopologyServiceLookupClient *t, IMFTopologyServiceLookup *l)
{
    (void)t; printf("  start\n"); kept = l;
    { DWORD n = 1; sink = NULL; IMFTopologyServiceLookup_LookupService(l, MF_SERVICE_LOOKUP_GLOBAL, 0, &MR_VIDEO_RENDER_SERVICE, &IID_IMediaEventSink, (void **)&sink, &n); printf("  sink %d\n", sink != NULL); }
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE stop(IMFTopologyServiceLookupClient *t) { (void)t; printf("  stop\n"); return S_OK; }
static IMFVideoPresenterVtbl v1 = {(void *)ask, (void *)hold, (void *)hold, ok3, ok2, ok2, ok2, rate, message, type};
static IMFTopologyServiceLookupClientVtbl v2 = {(void *)ask, (void *)hold, (void *)hold, start, stop};
static IMFVideoDeviceIDVtbl v3 = {(void *)ask, (void *)hold, (void *)hold, device};
static IMFGetServiceVtbl v4 = {(void *)ask, (void *)hold, (void *)hold, give};
#define SAY(what, h) printf("%s %08lx\n", what, (unsigned long)(h))
#include <dvdmedia.h>
static IBaseFilter *evr; static IPin *in; static int quiet;
/* 一个只会答「我是谁」的输出口 */
static IPin out; static IBaseFilter src; static AM_MEDIA_TYPE mt; static VIDEOINFOHEADER2 vih;
static HRESULT STDMETHODCALLTYPE o_ask(IPin *t, REFIID r, void **o) { *o = IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IPin) ? t : NULL; return *o ? S_OK : E_NOINTERFACE; }
static HRESULT STDMETHODCALLTYPE o_connect(IPin *t, IPin *p, const AM_MEDIA_TYPE *m) { (void)t; (void)p; (void)m; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE o_disconnect(IPin *t) { (void)t; return S_OK; }
static HRESULT STDMETHODCALLTYPE o_to(IPin *t, IPin **p) { (void)t; *p = in; if (in) IPin_AddRef(in); return S_OK; }
static HRESULT STDMETHODCALLTYPE o_type(IPin *t, AM_MEDIA_TYPE *m) { (void)t; *m = mt; m->pbFormat = CoTaskMemAlloc(mt.cbFormat); memcpy(m->pbFormat, mt.pbFormat, mt.cbFormat); return S_OK; }
static HRESULT STDMETHODCALLTYPE o_info(IPin *t, PIN_INFO *i) { (void)t; i->pFilter = NULL; i->dir = PINDIR_OUTPUT; lstrcpyW(i->achName, L"out"); return S_OK; }
static HRESULT STDMETHODCALLTYPE o_dir(IPin *t, PIN_DIRECTION *d) { (void)t; *d = PINDIR_OUTPUT; return S_OK; }
static HRESULT STDMETHODCALLTYPE o_id(IPin *t, LPWSTR *d) { (void)t; *d = CoTaskMemAlloc(8); lstrcpyW(*d, L"out"); return S_OK; }
static HRESULT STDMETHODCALLTYPE o_accept(IPin *t, const AM_MEDIA_TYPE *m) { (void)t; (void)m; return S_OK; }
static HRESULT STDMETHODCALLTYPE o_enum(IPin *t, IEnumMediaTypes **e) { (void)t; *e = NULL; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE o_inner(IPin *t, IPin **p, ULONG *n) { (void)t; (void)p; (void)n; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE o_new(IPin *t, REFERENCE_TIME a, REFERENCE_TIME b, double c) { (void)t; (void)a; (void)b; (void)c; return S_OK; }
static IPinVtbl vo = {(void *)o_ask, (void *)hold, (void *)hold, o_connect, o_connect, o_disconnect, o_to, o_type, o_info, o_dir, o_id, o_accept, o_enum, o_inner, o_disconnect, o_disconnect, o_disconnect, o_new};

struct asked { int which; HRESULT h; char more[40]; HANDLE thread; };
static const char *questions[] = {"pin to", "pin type", "pin info", "pin direction", "pin id", "pin accepts", "pin types", "pin inner", "filter pins", "filter state", "filter info", "filter clock", "filter find", "filter class", "filter vendor", "mixer control", "renderer", "streams", "event size", "event needed", "allocator", "next pin"};
static DWORD WINAPI one(void *arg)
{
    struct asked *a = arg; PIN_INFO pi; FILTER_INFO fi; IPin *p = NULL, *some[4]; AM_MEDIA_TYPE t; PIN_DIRECTION d; WCHAR *w = NULL; IUnknown *u = NULL; ULONG n = 4; FILTER_STATE st = 9; CLSID id;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    switch (a->which) {
    case 0: a->h = IPin_ConnectedTo(in, &p); sprintf(a->more, "mine %d", p == &out); break;
    case 1: memset(&t, 0, sizeof t); a->h = IPin_ConnectionMediaType(in, &t); sprintf(a->more, "format %lu", (unsigned long)t.cbFormat); break;
    case 2: memset(&pi, 0, sizeof pi); a->h = IPin_QueryPinInfo(in, &pi); sprintf(a->more, "filter %d", pi.pFilter == evr); break;
    case 3: a->h = IPin_QueryDirection(in, &d); break;
    case 4: a->h = IPin_QueryId(in, &w); break;
    case 5: a->h = IPin_QueryAccept(in, &mt); break;
    case 6: a->h = IPin_EnumMediaTypes(in, (IEnumMediaTypes **)&u); break;
    case 7: a->h = IPin_QueryInternalConnections(in, some, &n); break;
    case 8: a->h = IBaseFilter_EnumPins(evr, (IEnumPins **)&u); break;
    case 9: a->h = IBaseFilter_GetState(evr, 0, &st); sprintf(a->more, "state %d", st); break;
    case 10: memset(&fi, 0, sizeof fi); a->h = IBaseFilter_QueryFilterInfo(evr, &fi); sprintf(a->more, "graph %d", fi.pGraph != NULL); break;
    case 11: a->h = IBaseFilter_GetSyncSource(evr, (IReferenceClock **)&u); sprintf(a->more, "clock %d", u != NULL); break;
    case 12: a->h = IBaseFilter_FindPin(evr, L"EVR Input0", &p); sprintf(a->more, "same %d", p == in); break;
    case 13: a->h = IBaseFilter_GetClassID(evr, &id); break;
    case 14: a->h = IBaseFilter_QueryVendorInfo(evr, &w); break;
    case 15: case 16: { IMFGetService *g; IBaseFilter_QueryInterface(evr, &IID_IMFGetService, (void **)&g);
        a->h = a->which == 15 ? IMFGetService_GetService(g, &MR_VIDEO_MIXER_SERVICE, &IID_IMFVideoMixerControl, (void **)&u) : IMFGetService_GetService(g, &MR_VIDEO_RENDER_SERVICE, &IID_IMFVideoRenderer, (void **)&u); break; }
    case 17: { IEVRFilterConfig *c; DWORD k = 0; IBaseFilter_QueryInterface(evr, &IID_IEVRFilterConfig, (void **)&c); a->h = IEVRFilterConfig_GetNumberOfStreams(c, &k); sprintf(a->more, "%lu", (unsigned long)k); break; }
    case 18: a->h = sink ? IMediaEventSink_Notify(sink, EC_VIDEO_SIZE_CHANGED, 0x400040, 0) : 1; break;
    case 19: a->h = sink ? IMediaEventSink_Notify(sink, 0x28 /* EC_SAMPLE_LATENCY 一类：没人认的号 */ + 0x7000, 0, 0) : 1; break;
    case 20: { IMemInputPin *m = NULL; IPin_QueryInterface(in, &IID_IMemInputPin, (void **)&m); a->h = m ? IMemInputPin_GetAllocator(m, (IMemAllocator **)&u) : 2; break; }
    case 21: { IEnumPins *e = NULL; a->h = IBaseFilter_EnumPins(evr, &e); if (e) a->h = IEnumPins_Next(e, 1, &p, NULL); sprintf(a->more, "same %d", p == in); break; }
    }
    return 0;
}
static void meanwhile(const char *when)
{
    static struct asked all[40][22]; static int round; struct asked *a; int i, left = 300; DWORD start;
    if (quiet || round >= 40) return;
    a = all[round++]; start = GetTickCount();
    for (i = 0; i < 22; i++) { a[i].which = i; a[i].thread = CreateThread(NULL, 0, one, &a[i], 0, NULL); }
    for (i = 0; i < 22; i++) {
        DWORD spent = GetTickCount() - start; BOOL done;
        left = spent < 1500 ? 1500 - spent : 0; done = WaitForSingleObject(a[i].thread, left) == WAIT_OBJECT_0;
        if (done) printf("    %s, %s: %08lx %s\n", when, questions[i], (unsigned long)a[i].h, a[i].more);
        else printf("    %s, %s: waits\n", when, questions[i]);
    }
}
#define SAY(what, h) printf("%s %08lx\n", what, (unsigned long)(h))
int main(int argc, char **argv)
{
    UINT token = 0; HRESULT h; IMFGetService *g = NULL; IMFVideoRenderer *r = NULL; IEnumPins *e; IFilterGraph *graph = NULL; FILTER_STATE st;
    IDirect3D9Ex *d = NULL; IDirect3DDevice9Ex *v = NULL; D3DPRESENT_PARAMETERS p; HWND w = CreateWindowA("Static", "a", WS_OVERLAPPEDWINDOW, 0, 0, 200, 200, 0, 0, 0, 0);
    int plain = argc > 1 && !strcmp(argv[1], "calm");
    setvbuf(stdout, NULL, _IONBF, 0);
    p1.lpVtbl = &v1; p2.lpVtbl = &v2; p3.lpVtbl = &v3; p4.lpVtbl = &v4; out.lpVtbl = &vo; (void)src;
    CoInitializeEx(NULL, COINIT_MULTITHREADED); MFStartup(MF_VERSION, MFSTARTUP_LITE);
    memset(&p, 0, sizeof p); p.Windowed = TRUE; p.hDeviceWindow = w; p.SwapEffect = D3DSWAPEFFECT_COPY; p.BackBufferCount = 1; p.BackBufferWidth = p.BackBufferHeight = 64;
    SAY("manager", DXVA2CreateDirect3DDeviceManager9(&token, &manager));
    if (!Direct3DCreate9Ex(D3D_SDK_VERSION, &d) && !IDirect3D9Ex_CreateDeviceEx(d, 0, D3DDEVTYPE_HAL, w, D3DCREATE_HARDWARE_VERTEXPROCESSING | D3DCREATE_MULTITHREADED, &p, NULL, &v)) SAY("reset", IDirect3DDeviceManager9_ResetDevice(manager, (IDirect3DDevice9 *)v, token));
    SAY("filter", CoCreateInstance(&FILTER_EVR, NULL, CLSCTX_INPROC_SERVER, &IID_IBaseFilter, (void **)&evr)); if (!evr) return 0;
    SAY("graph", CoCreateInstance(&CLSID_FilterGraphNoThread, NULL, CLSCTX_INPROC_SERVER, &IID_IFilterGraph, (void **)&graph));
    SAY("joined", IFilterGraph_AddFilter(graph, evr, L"evr"));
    IBaseFilter_QueryInterface(evr, &IID_IMFGetService, (void **)&g); IMFGetService_GetService(g, &MR_VIDEO_RENDER_SERVICE, &IID_IMFVideoRenderer, (void **)&r); if (!r) return 0;
    IBaseFilter_EnumPins(evr, &e); IEnumPins_Next(e, 1, &in, NULL);
    willing = 1; quiet = plain; SAY("initialize", IMFVideoRenderer_InitializeRenderer(r, NULL, &p1));
    vih.bmiHeader.biSize = sizeof vih.bmiHeader; vih.bmiHeader.biWidth = 64; vih.bmiHeader.biHeight = 64; vih.bmiHeader.biPlanes = 1; vih.bmiHeader.biBitCount = 32; vih.bmiHeader.biSizeImage = 64 * 64 * 4; vih.AvgTimePerFrame = 333333; vih.dwPictAspectRatioX = vih.dwPictAspectRatioY = 1;
    vih.rcSource.right = vih.rcSource.bottom = 64; vih.rcTarget = vih.rcSource;
    mt.majortype = MEDIATYPE_Video; mt.subtype = MEDIASUBTYPE_RGB32; mt.bFixedSizeSamples = TRUE; mt.lSampleSize = 64 * 64 * 4; mt.formattype = FORMAT_VideoInfo2; mt.cbFormat = sizeof vih; mt.pbFormat = (BYTE *)&vih;
    printf("connecting\n"); h = IPin_ReceiveConnection(in, &out, &mt); SAY("connected", h);
    { IPin *q = NULL; h = IPin_ConnectedTo(in, &q); printf("then to %08lx mine %d\n", (unsigned long)h, q == &out); }
    printf("pausing\n"); h = IBaseFilter_Pause(evr); printf("paused %s\n", FAILED(h) ? "no" : "yes");
    printf("running\n"); h = IBaseFilter_Run(evr, 0); printf("run %s\n", FAILED(h) ? "no" : "yes");
    printf("flushing\n"); SAY("flush", IPin_BeginFlush(in)); SAY("flushed", IPin_EndFlush(in));
    printf("stopping\n"); SAY("stopped", IBaseFilter_Stop(evr)); IBaseFilter_GetState(evr, 0, &st); printf("state %d\n", st);
    printf("parting\n"); SAY("parted", IPin_Disconnect(in));
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
