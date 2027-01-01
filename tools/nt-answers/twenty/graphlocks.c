/* 图在自己的线程上重接到一半（EC_DISPLAY_CHANGED）时，别的线程来问图：哪些要等它接完，哪些当场答 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dshow.h>
#include <stdio.h>
static DWORD mainthread; static int loud, late, holding; static HANDLE inside, go; static IFilterGraph *graph; static IMediaEventSink *sink;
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
    struct filter *f = P(t); HRESULT h; LOG(f, "connect type %d", m != NULL); if (holding) { holding = 0; SetEvent(inside); WaitForSingleObject(go, 3000); }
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
static IMediaEvent *ev; static IMediaControl *mc; static IGraphBuilder *gb; static IFilterGraph2 *g2; static IMediaFilter *mf; static IMediaSeeking *ms; static IGraphConfig *gc; static IGraphVersion *gv;
static IEnumFilters *early; static struct filter C; static int which; static HRESULT answer; static HANDLE done;
static const char *names[] = {"EnumFilters", "early Next", "early Reset", "early Skip", "early Clone", "FindFilterByName", "AddFilter", "RemoveFilter", "ConnectDirect", "Disconnect", "Reconnect", "SetDefaultSyncSource",
    "Connect", "MediaControl GetState", "MediaControl Run", "MediaControl Stop", "MediaFilter GetState", "MediaFilter GetSyncSource", "MediaFilter SetSyncSource", "GetEvent", "Notify", "GetEventHandle", "CancelDefaultHandling",
    "SetNotifyWindow", "GetCapabilities", "GetCurrentPosition", "GetDuration", "QueryVersion", "QueryInterface", "RenderFile none", "SetLogFile", "ShouldOperationContinue", "RemoveFilterEx", "GetFilterFlags", "MediaControl Pause"};
static DWORD WINAPI probe(void *arg)
{
    IEnumFilters *e; IBaseFilter *f = NULL; LONG code, n; LONG_PTR a, b; OAFilterState st; FILTER_STATE fs; IReferenceClock *ck; OAEVENT oe; LONGLONG ll; DWORD fl; void *o; HRESULT h = E_FAIL; (void)arg;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    switch (which)
    {
    case 0: h = IFilterGraph_EnumFilters(graph, &e); break;
    case 1: h = IEnumFilters_Next(early, 1, &f, NULL); break;
    case 2: h = IEnumFilters_Reset(early); break;
    case 3: h = IEnumFilters_Skip(early, 1); break;
    case 4: h = IEnumFilters_Clone(early, &e); break;
    case 5: h = IFilterGraph_FindFilterByName(graph, L"B", &f); break;
    case 6: h = IFilterGraph_AddFilter(graph, &C.f, L"C"); break;
    case 7: h = IFilterGraph_RemoveFilter(graph, &C.f); break;
    case 8: h = IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL); break;
    case 9: h = IFilterGraph_Disconnect(graph, &C.p); break;
    case 10: h = IFilterGraph_Reconnect(graph, &C.p); break;
    case 11: h = IFilterGraph_SetDefaultSyncSource(graph); break;
    case 12: h = IGraphBuilder_Connect(gb, &A.p, &B.p); break;
    case 13: h = IMediaControl_GetState(mc, 0, &st); break;
    case 14: h = IMediaControl_Run(mc); break;
    case 15: h = IMediaControl_Stop(mc); break;
    case 16: h = IMediaFilter_GetState(mf, 0, &fs); break;
    case 17: h = IMediaFilter_GetSyncSource(mf, &ck); break;
    case 18: h = IMediaFilter_SetSyncSource(mf, NULL); break;
    case 19: h = IMediaEvent_GetEvent(ev, &code, &a, &b, 0); break;
    case 20: h = IMediaEventSink_Notify(sink, EC_USER, 1, 2); break;
    case 21: h = IMediaEvent_GetEventHandle(ev, &oe); break;
    case 22: h = IMediaEvent_CancelDefaultHandling(ev, EC_REPAINT); break;
    case 23: h = IMediaEventEx_SetNotifyWindow((IMediaEventEx *)ev, 0, 0, 0); break;
    case 24: h = IMediaSeeking_GetCapabilities(ms, &fl); break;
    case 25: h = IMediaSeeking_GetCurrentPosition(ms, &ll); break;
    case 26: h = IMediaSeeking_GetDuration(ms, &ll); break;
    case 27: h = IGraphVersion_QueryVersion(gv, &n); break;
    case 28: h = IGraphBuilder_QueryInterface(gb, &IID_IVideoWindow, &o); break;
    case 29: h = IGraphBuilder_RenderFile(gb, L"C:\\no such file.avi", NULL); break;
    case 30: h = IGraphBuilder_SetLogFile(gb, 0); break;
    case 31: h = IGraphBuilder_ShouldOperationContinue(gb); break;
    case 32: h = IGraphConfig_RemoveFilterEx(gc, &C.f, 0); break;
    case 33: h = IGraphConfig_GetFilterFlags(gc, &B.f, &fl); break;
    case 34: h = IMediaControl_Pause(mc); break;
    }
    answer = h; SetEvent(done); CoUninitialize(); return 0;
}
int main(int argc, char **argv)
{
    HANDLE t; int i, waited, only = argc > 1 ? atoi(argv[1]) : -1;
    setvbuf(stdout, NULL, _IONBF, 0); mainthread = GetCurrentThreadId(); CoInitializeEx(NULL, COINIT_MULTITHREADED);
    inside = CreateEventA(0, 0, 0, 0); go = CreateEventA(0, 0, 0, 0); done = CreateEventA(0, 0, 0, 0);
    A.f.lpVtbl = B.f.lpVtbl = C.f.lpVtbl = &vf; A.p.lpVtbl = B.p.lpVtbl = C.p.lpVtbl = &vp; A.name = "A"; B.name = "B"; C.name = "C"; A.dir = PINDIR_OUTPUT; B.dir = C.dir = PINDIR_INPUT;
    vih.bmiHeader.biSize = 40; vih.bmiHeader.biWidth = vih.bmiHeader.biHeight = 64; vih.bmiHeader.biPlanes = 1; vih.bmiHeader.biBitCount = 32; vih.bmiHeader.biSizeImage = 16384;
    mt.majortype = MEDIATYPE_Video; mt.subtype = MEDIASUBTYPE_RGB32; mt.bFixedSizeSamples = TRUE; mt.lSampleSize = 16384; mt.formattype = FORMAT_VideoInfo; mt.cbFormat = sizeof vih; mt.pbFormat = (BYTE *)&vih;
    for (i = 0; i < (int)(sizeof names / sizeof *names); i++)
    {
        if (only >= 0 && only != i) continue;
        A.peer = B.peer = C.peer = NULL; A.state = B.state = C.state = State_Stopped; A.graph = B.graph = C.graph = NULL;
        CoCreateInstance(&CLSID_FilterGraph, NULL, CLSCTX_INPROC_SERVER, &IID_IGraphBuilder, (void **)&gb); if (!gb) return 1;
        graph = (IFilterGraph *)gb;
        IGraphBuilder_QueryInterface(gb, &IID_IMediaEventSink, (void **)&sink); IGraphBuilder_QueryInterface(gb, &IID_IMediaEvent, (void **)&ev); IGraphBuilder_QueryInterface(gb, &IID_IMediaControl, (void **)&mc);
        IGraphBuilder_QueryInterface(gb, &IID_IMediaFilter, (void **)&mf); IGraphBuilder_QueryInterface(gb, &IID_IMediaSeeking, (void **)&ms); IGraphBuilder_QueryInterface(gb, &IID_IGraphConfig, (void **)&gc); IGraphBuilder_QueryInterface(gb, &IID_IGraphVersion, (void **)&gv);
        IGraphBuilder_AddFilter(gb, &A.f, L"A"); IGraphBuilder_AddFilter(gb, &B.f, L"B"); if (i == 7 || i == 32) IGraphBuilder_AddFilter(gb, &C.f, L"C");
        IGraphBuilder_ConnectDirect(gb, &A.p, &B.p, NULL); IFilterGraph_EnumFilters(graph, &early);
        holding = 1; IMediaEventSink_Notify(sink, EC_DISPLAY_CHANGED, (LONG_PTR)&B.p, 0);
        if (WaitForSingleObject(inside, 2000)) { printf("%s: never reconnected\n", names[i]); continue; }
        which = i; t = CreateThread(0, 0, probe, 0, 0, 0); waited = WaitForSingleObject(done, 250) != 0; SetEvent(go);
        if (waited) WaitForSingleObject(done, 3000);
        printf("%s: %s %08lx\n", names[i], waited ? "waits" : "at once", (unsigned long)answer); CloseHandle(t); Sleep(60);
    }
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
