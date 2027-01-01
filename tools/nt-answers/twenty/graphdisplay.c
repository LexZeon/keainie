/* 渲染器说「显示变了」（EC_DISPLAY_CHANGED）以后，图怎么把它的接口断开再接上（文档「EC_DISPLAY_CHANGED」：
   缺省由过滤器图自己处理，第一个参数是渲染器的输入接口）。解码器退回软件解码时也靠它重接一次：MPC-BE、LAV 一类 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dshow.h>
#include <stdio.h>
static DWORD mainthread; static int loud, late; static IFilterGraph *graph; static IMediaEventSink *sink;
struct filter { IBaseFilter f; IPin p; const char *name; PIN_DIRECTION dir; FILTER_STATE state; IPin *peer; IFilterGraph *graph; int refuse; } A, B;
static struct filter *F(IBaseFilter *t) { return CONTAINING_RECORD(t, struct filter, f); }
static struct filter *P(IPin *t) { return CONTAINING_RECORD(t, struct filter, p); }
static AM_MEDIA_TYPE mt; static VIDEOINFOHEADER vih;
#define LOG(who, ...) do { if (loud) { printf("  %s %s ", GetCurrentThreadId() == mainthread ? "here " : "there", (who)->name); printf(__VA_ARGS__); printf("\n"); } } while (0)
static ULONG STDMETHODCALLTYPE hold(void *t) { (void)t; return 2; }
struct en { IEnumPins e; struct filter *o; int pos; LONG ref; };
struct et { IEnumMediaTypes e; int pos; LONG ref; };
static HRESULT STDMETHODCALLTYPE e_ask(void *t, REFIID r, void **o) { (void)r; *o = t; ((struct en *)t)->ref++; return S_OK; }
static ULONG STDMETHODCALLTYPE e_add(void *t) { return ++((struct en *)t)->ref; }
static ULONG STDMETHODCALLTYPE e_rel(void *t) { (void)t; return 1; }
static HRESULT STDMETHODCALLTYPE e_next(IEnumPins *t, ULONG n, IPin **p, ULONG *got) { struct en *e = (struct en *)t; ULONG k = 0; if (n && !e->pos) { *p = &e->o->p; e->pos = 1; k = 1; } if (got) *got = k; return k == n ? S_OK : S_FALSE; }
static HRESULT STDMETHODCALLTYPE e_skip(IEnumPins *t, ULONG n) { (void)t; (void)n; return S_FALSE; }
static HRESULT STDMETHODCALLTYPE e_reset(IEnumPins *t) { ((struct en *)t)->pos = 0; return S_OK; }
static HRESULT STDMETHODCALLTYPE e_clone(IEnumPins *t, IEnumPins **o) { (void)t; *o = NULL; return E_NOTIMPL; }
static IEnumPinsVtbl ve = {(void *)e_ask, (void *)e_add, (void *)e_rel, e_next, e_skip, e_reset, e_clone};
static HRESULT STDMETHODCALLTYPE t_next(IEnumMediaTypes *t, ULONG n, AM_MEDIA_TYPE **p, ULONG *got)
{
    struct et *e = (struct et *)t; ULONG k = 0;
    if (n && !e->pos) { AM_MEDIA_TYPE *m = CoTaskMemAlloc(sizeof *m); *m = mt; m->pbFormat = CoTaskMemAlloc(mt.cbFormat); memcpy(m->pbFormat, mt.pbFormat, mt.cbFormat); *p = m; e->pos = 1; k = 1; }
    if (got) *got = k;
    return k == n ? S_OK : S_FALSE;
}
static IEnumMediaTypesVtbl vt = {(void *)e_ask, (void *)e_add, (void *)e_rel, t_next, (void *)e_skip, (void *)e_reset, (void *)e_clone};
static HRESULT STDMETHODCALLTYPE p_ask(IPin *t, REFIID r, void **o) { *o = IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IPin) ? t : NULL; return *o ? S_OK : E_NOINTERFACE; }
static void copy(AM_MEDIA_TYPE *m) { *m = mt; m->pbFormat = CoTaskMemAlloc(mt.cbFormat); memcpy(m->pbFormat, mt.pbFormat, mt.cbFormat); }
static HRESULT STDMETHODCALLTYPE p_connect(IPin *t, IPin *p, const AM_MEDIA_TYPE *m)
{
    struct filter *f = P(t); HRESULT h; LOG(f, "connect type %d", m != NULL);
    if (f->peer) return VFW_E_ALREADY_CONNECTED;
    f->peer = p; h = IPin_ReceiveConnection(p, t, m ? m : &mt); if (FAILED(h)) f->peer = NULL;
    return h;
}
static HRESULT STDMETHODCALLTYPE p_receive(IPin *t, IPin *p, const AM_MEDIA_TYPE *m)
{
    struct filter *f = P(t); (void)m; LOG(f, "receive");
    if (f->peer) return VFW_E_ALREADY_CONNECTED;
    if (f->refuse) return VFW_E_TYPE_NOT_ACCEPTED;
    f->peer = p;
    if (late) { late = 0; printf("  told while connecting: %08lx\n", (unsigned long)IMediaEventSink_Notify(sink, EC_DISPLAY_CHANGED, (LONG_PTR)&f->p, 0)); }
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE p_disconnect(IPin *t) { struct filter *f = P(t); LOG(f, "disconnect%s", f->peer ? "" : " nothing"); if (!f->peer) return S_FALSE; f->peer = NULL; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_to(IPin *t, IPin **p) { *p = P(t)->peer; return *p ? S_OK : VFW_E_NOT_CONNECTED; }
static HRESULT STDMETHODCALLTYPE p_type(IPin *t, AM_MEDIA_TYPE *m) { if (!P(t)->peer) { memset(m, 0, sizeof *m); return VFW_E_NOT_CONNECTED; } copy(m); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_info(IPin *t, PIN_INFO *i) { i->pFilter = &P(t)->f; i->dir = P(t)->dir; lstrcpyW(i->achName, L"pin"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_dir(IPin *t, PIN_DIRECTION *d) { *d = P(t)->dir; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_id(IPin *t, LPWSTR *d) { (void)t; *d = CoTaskMemAlloc(8); lstrcpyW(*d, L"pin"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_accept(IPin *t, const AM_MEDIA_TYPE *m) { (void)m; LOG(P(t), "accepts?"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_enum(IPin *t, IEnumMediaTypes **o) { struct et *e = calloc(1, sizeof *e); (void)t; e->e.lpVtbl = &vt; *o = &e->e; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_inner(IPin *t, IPin **p, ULONG *n) { (void)t; (void)p; (void)n; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE p_flow(IPin *t) { (void)t; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_new(IPin *t, REFERENCE_TIME a, REFERENCE_TIME b, double c) { (void)t; (void)a; (void)b; (void)c; return S_OK; }
static IPinVtbl vp = {p_ask, (void *)hold, (void *)hold, p_connect, p_receive, p_disconnect, p_to, p_type, p_info, p_dir, p_id, p_accept, p_enum, p_inner, p_flow, p_flow, p_flow, p_new};
static HRESULT STDMETHODCALLTYPE f_ask(IBaseFilter *t, REFIID r, void **o) { *o = IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IPersist) || IsEqualGUID(r, &IID_IMediaFilter) || IsEqualGUID(r, &IID_IBaseFilter) ? t : NULL; return *o ? S_OK : E_NOINTERFACE; }
static HRESULT STDMETHODCALLTYPE f_class(IBaseFilter *t, CLSID *c) { (void)t; *c = IID_IUnknown; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_stop(IBaseFilter *t) { LOG(F(t), "stop"); F(t)->state = State_Stopped; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_pause(IBaseFilter *t) { LOG(F(t), "pause"); F(t)->state = State_Paused; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_run(IBaseFilter *t, REFERENCE_TIME a) { (void)a; LOG(F(t), "run"); F(t)->state = State_Running; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_state(IBaseFilter *t, DWORD w, FILTER_STATE *s) { (void)w; *s = F(t)->state; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_clock(IBaseFilter *t, IReferenceClock *c) { (void)t; (void)c; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_getclock(IBaseFilter *t, IReferenceClock **c) { (void)t; *c = NULL; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_pins(IBaseFilter *t, IEnumPins **o) { struct en *e = calloc(1, sizeof *e); e->e.lpVtbl = &ve; e->o = F(t); *o = &e->e; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_find(IBaseFilter *t, LPCWSTR n, IPin **p) { (void)n; *p = &F(t)->p; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_info(IBaseFilter *t, FILTER_INFO *i) { lstrcpyW(i->achName, F(t) == &A ? L"A" : L"B"); i->pGraph = F(t)->graph; if (i->pGraph) IFilterGraph_AddRef(i->pGraph); return S_OK; }
static HRESULT STDMETHODCALLTYPE f_join(IBaseFilter *t, IFilterGraph *g, LPCWSTR n) { (void)n; F(t)->graph = g; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_vendor(IBaseFilter *t, LPWSTR *w) { (void)t; *w = NULL; return E_NOTIMPL; }
static IBaseFilterVtbl vf = {f_ask, (void *)hold, (void *)hold, f_class, f_stop, f_pause, f_run, f_state, f_clock, f_getclock, f_pins, f_find, f_info, f_join, f_vendor};
static IMediaEvent *ev; static IMediaControl *mc; static IGraphBuilder *gb;
static void settle(void)
{
    DWORD until = GetTickCount() + 400; MSG m; LONG code; LONG_PTR a, b;
    while ((int)(until - GetTickCount()) > 0) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); }
    while (IMediaEvent_GetEvent(ev, &code, &a, &b, 0) == S_OK) { if (code == EC_DISPLAY_CHANGED) printf("  event reaches us, pin %d\n", a == (LONG_PTR)&B.p); IMediaEvent_FreeEventParams(ev, code, a, b); }
    printf("  now %s, A %d B %d\n", A.peer == &B.p && B.peer == &A.p ? "connected" : A.peer || B.peer ? "half" : "apart", A.state, B.state);
}
static void tell(const char *what, LONG_PTR a, LONG_PTR b) { printf("%s\n", what); loud = 1; printf("  told %08lx\n", (unsigned long)IMediaEventSink_Notify(sink, EC_DISPLAY_CHANGED, a, b)); settle(); loud = 0; }
static void join(void) { if (!A.peer) { HRESULT h = IGraphBuilder_ConnectDirect(gb, &A.p, &B.p, NULL); if (h) printf("connect %08lx\n", (unsigned long)h); } }
int main(int argc, char **argv)
{
    HRESULT h; int bare = argc > 1 && !strcmp(argv[1], "nothread"); LONG_PTR *list;
    setvbuf(stdout, NULL, _IONBF, 0); mainthread = GetCurrentThreadId(); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    A.f.lpVtbl = B.f.lpVtbl = &vf; A.p.lpVtbl = B.p.lpVtbl = &vp; A.name = "A"; B.name = "B"; A.dir = PINDIR_OUTPUT; B.dir = PINDIR_INPUT;
    vih.bmiHeader.biSize = 40; vih.bmiHeader.biWidth = vih.bmiHeader.biHeight = 64; vih.bmiHeader.biPlanes = 1; vih.bmiHeader.biBitCount = 32; vih.bmiHeader.biSizeImage = 16384;
    mt.majortype = MEDIATYPE_Video; mt.subtype = MEDIASUBTYPE_RGB32; mt.bFixedSizeSamples = TRUE; mt.lSampleSize = 16384; mt.formattype = FORMAT_VideoInfo; mt.cbFormat = sizeof vih; mt.pbFormat = (BYTE *)&vih;
    h = CoCreateInstance(bare ? &CLSID_FilterGraphNoThread : &CLSID_FilterGraph, NULL, CLSCTX_INPROC_SERVER, &IID_IGraphBuilder, (void **)&gb); printf("graph %08lx\n", (unsigned long)h); if (!gb) return 0;
    graph = (IFilterGraph *)gb;
    IGraphBuilder_QueryInterface(gb, &IID_IMediaEventSink, (void **)&sink); IGraphBuilder_QueryInterface(gb, &IID_IMediaEvent, (void **)&ev); IGraphBuilder_QueryInterface(gb, &IID_IMediaControl, (void **)&mc);
    printf("add %08lx %08lx\n", (unsigned long)IGraphBuilder_AddFilter(gb, &A.f, L"A"), (unsigned long)IGraphBuilder_AddFilter(gb, &B.f, L"B"));
    printf("first\n"); loud = 1; join(); settle(); loud = 0;
    tell("stopped", (LONG_PTR)&B.p, 0);
    join(); tell("no pin", 0, 0);
    join(); tell("the other end", (LONG_PTR)&A.p, 0);
    join(); list = CoTaskMemAlloc(sizeof *list * 2); list[0] = (LONG_PTR)&B.p; list[1] = 0; tell("a list of one", (LONG_PTR)list, 1);
    join(); printf("paused\n"); IMediaControl_Pause(mc); tell("paused now", (LONG_PTR)&B.p, 0);
    join(); IMediaControl_Run(mc); settle(); tell("running", (LONG_PTR)&B.p, 0);
    IMediaControl_Stop(mc); settle();
    join(); B.refuse = 1; tell("will not take it back", (LONG_PTR)&B.p, 0); B.refuse = 0;
    if (A.peer) A.peer = NULL;
    if (B.peer) B.peer = NULL;
    printf("while connecting\n"); late = 1; loud = 1; join(); settle(); loud = 0;
    join(); printf("ours to handle %08lx\n", (unsigned long)IMediaEvent_CancelDefaultHandling(ev, EC_DISPLAY_CHANGED)); tell("handled by us", (LONG_PTR)&B.p, 0);
    printf("back %08lx\n", (unsigned long)IMediaEvent_RestoreDefaultHandling(ev, EC_DISPLAY_CHANGED));
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
