/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Learn：Core.CompositorController、IAsyncAction、ICompositorInterop。
 * 测实现本身，控制器按函数名调，不能证明外部接口次序。只用空设备和模拟的交换链。 */
#include "winrt.c"
#include "dispatcherqueue.h"
#include <stdio.h>

#define CHECK(expr) do { if (!(expr)) { fprintf(stderr,"第 %d 行失败：%s\n",__LINE__,#expr); exit(1); } } while (0)
#define OK(expr) CHECK((expr) == S_OK)
static struct rt *controller;
static EventRegistrationToken subscription;
static LONG notices, completions, refs = 1;
static HANDLE signal;

static ULONG WINAPI event_add(IUnknown *i) { return InterlockedIncrement(&refs); }
static ULONG WINAPI event_drop(IUnknown *i) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI event_qi(IUnknown *i, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualIID(id,&IID_IUnknown)) return E_NOINTERFACE;
    *out = i;
    event_add(i);
    return S_OK;
}
static HRESULT WINAPI needed(struct event_handler *h, IInspectable *sender, IInspectable *args)
{
    CHECK(owner(sender) == controller);
    InterlockedIncrement(&notices);
    OK(controller_remove(controller,subscription));
    OK(controller_commit(controller));
    return S_OK;
}
static const struct event_table events = {{METHODS(event)},needed};
static struct event_handler handler = {&events};

static ULONG WINAPI completed_add(IAsyncActionCompletedHandler *i) { return InterlockedIncrement(&refs); }
static ULONG WINAPI completed_drop(IAsyncActionCompletedHandler *i) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI completed_qi(IAsyncActionCompletedHandler *i, REFIID id, void **out)
{ return event_qi((IUnknown *)i,id,out); }
static HRESULT WINAPI completed(IAsyncActionCompletedHandler *i, IAsyncAction *a, AsyncStatus state)
{
    CHECK(state == Completed);
    OK(IAsyncAction_GetResults(a));
    InterlockedIncrement(&completions);
    SetEvent(signal);
    return S_OK;
}
static const IAsyncActionCompletedHandlerVtbl callbacks = {METHODS(completed),completed};
static IAsyncActionCompletedHandler callback = {&callbacks};

static void pump(void)
{
    MSG msg;
    while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE))
    {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

static void wait_completion(BOOL late)
{
    IAsyncAction *a;
    IAsyncInfo *info;
    AsyncStatus state = Started;
    ULONGLONG until = GetTickCount64()+5000;
    OK(controller_ensure(controller,&a));
    pump();
    OK(IAsyncAction_QueryInterface(a,&IID_IAsyncInfo,(void **)&info));
    if (late)
    {
        while (state == Started && GetTickCount64() < until)
        {
            OK(IAsyncInfo_get_Status(info,&state));
            if (state == Started) Sleep(1);
        }
        CHECK(state == Completed);
    }
    OK(IAsyncAction_put_Completed(a,&callback));
    CHECK(IAsyncAction_put_Completed(a,&callback) == E_ILLEGAL_DELEGATE_ASSIGNMENT);
    CHECK(WaitForSingleObject(signal,5000) == WAIT_OBJECT_0);
    OK(IAsyncInfo_get_Status(info,&state));
    CHECK(state == Completed);
    OK(IAsyncInfo_Close(info));
    IAsyncInfo_Release(info);
    IAsyncAction_Release(a);
}

static LONG swap_refs = 1, device_refs = 1;
static ULONG WINAPI sc_add(IDXGISwapChain1 *i) { return InterlockedIncrement(&swap_refs); }
static ULONG WINAPI sc_drop(IDXGISwapChain1 *i) { return InterlockedDecrement(&swap_refs); }
static HRESULT WINAPI sc_qi(IDXGISwapChain1 *i, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualIID(id,&IID_IDXGISwapChain1)) return E_NOINTERFACE;
    *out = i;
    sc_add(i);
    return S_OK;
}
static HRESULT WINAPI sc_desc(IDXGISwapChain1 *i, DXGI_SWAP_CHAIN_DESC1 *desc)
{
    memset(desc,0,sizeof(*desc));
    desc->Width = desc->Height = 64;
    desc->AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
    return S_OK;
}
static HRESULT lease_result = E_NOINTERFACE;
static HRESULT WINAPI sc_buffer(IDXGISwapChain1 *i, UINT index, REFIID id, void **out)
{ *out = NULL; return lease_result; }
static HRESULT WINAPI sc_device(IDXGISwapChain1 *i, REFIID id, void **out) { *out = NULL; return E_NOINTERFACE; }
static const IDXGISwapChain1Vtbl swap_table =
{ .QueryInterface=sc_qi,.AddRef=sc_add,.Release=sc_drop,.GetDevice=sc_device,.GetDesc1=sc_desc,.GetBuffer=sc_buffer };
static IDXGISwapChain1 fake_swap = {&swap_table};

static ULONG WINAPI gpu_add(ID3D11Device *i) { return InterlockedIncrement(&device_refs); }
static ULONG WINAPI gpu_drop(ID3D11Device *i) { return InterlockedDecrement(&device_refs); }
static HRESULT WINAPI gpu_qi(ID3D11Device *i, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualIID(id,&IID_ID3D11Device)) return E_NOINTERFACE;
    *out = i;
    gpu_add(i);
    return S_OK;
}
static HRESULT WINAPI no_texture(ID3D11Device *i, const D3D11_TEXTURE2D_DESC *desc,
        const D3D11_SUBRESOURCE_DATA *data, ID3D11Texture2D **out)
{ *out = NULL; return E_OUTOFMEMORY; }
/* 占住设备要问上下文认不认 ID3D11Multithread，假的答不认。 */
static ULONG WINAPI ctx_count(ID3D11DeviceContext *i) { return 1; }
static HRESULT WINAPI ctx_qi(ID3D11DeviceContext *i, REFIID id, void **out) { *out = NULL; return E_NOINTERFACE; }
static const ID3D11DeviceContextVtbl ctx_table = { .QueryInterface=ctx_qi,.AddRef=ctx_count,.Release=ctx_count };
static ID3D11DeviceContext fake_ctx = {&ctx_table};
static void WINAPI gpu_ctx(ID3D11Device *i, ID3D11DeviceContext **out) { *out = &fake_ctx; }
static const ID3D11DeviceVtbl gpu_table =
{ .QueryInterface=gpu_qi,.AddRef=gpu_add,.Release=gpu_drop,.CreateTexture2D=no_texture,.GetImmediateContext=gpu_ctx };
static ID3D11Device fake_gpu = {&gpu_table};

static ID3D11Device other_gpu = {&gpu_table};
static LONG replacements;
static EventRegistrationToken replaced_token;
static HRESULT WINAPI replaced_notice(struct event_handler *h, IInspectable *sender, IInspectable *args)
{
    ICompositionGraphicsDevice *device;
    IUnknown *interop, *v;
    CHECK(args);
    OK(IRenderingDeviceReplacedEventArgs_get_GraphicsDevice((IRenderingDeviceReplacedEventArgs *)args,&device));
    CHECK((void *)device == (void *)sender);
    OK(ICompositionGraphicsDevice_QueryInterface(device,&graphics_iid,(void **)&interop));
    OK(rendering_table.get(interop,&v));
    CHECK(v == (IUnknown *)&other_gpu);
    IUnknown_Release(v);
    IUnknown_Release(interop);
    OK(ICompositionGraphicsDevice_remove_RenderingDeviceReplaced(device,replaced_token));
    ICompositionGraphicsDevice_Release(device);
    ++replacements;
    return S_OK;
}
static const struct event_table replaced_vt = {{METHODS(event)},replaced_notice};
static struct event_handler replaced_handler = {&replaced_vt};

static void test_properties(ICompositor *c, IVisual *v)
{
    ICompositionPropertySet *a, *b;
    ICompositionObject *obj;
    CompositionGetValueStatus result;
    Vector2 vec;
    HSTRING name;
    float value;
    OK(WindowsCreateString(L"factor",6,&name));
    OK(ICompositor_CreatePropertySet(c,&a));
    OK(ICompositionPropertySet_TryGetScalar(a,name,&value,&result));
    CHECK(result == CompositionGetValueStatus_NotFound);
    OK(ICompositionPropertySet_InsertScalar(a,name,2));
    OK(ICompositionPropertySet_TryGetVector2(a,name,&vec,&result));
    CHECK(result == CompositionGetValueStatus_TypeMismatch);
    OK(ICompositionPropertySet_InsertScalar(a,name,3));
    OK(ICompositionPropertySet_TryGetScalar(a,name,&value,&result));
    CHECK(result == CompositionGetValueStatus_Succeeded && value == 3);
    ICompositionPropertySet_Release(a);
    OK(IVisual_QueryInterface(v,&IID_ICompositionObject,(void **)&obj));
    OK(ICompositionObject_get_Properties(obj,&a));
    OK(ICompositionObject_get_Properties(obj,&b));
    CHECK(a == b);
    ICompositionPropertySet_Release(a);
    ICompositionPropertySet_Release(b);
    ICompositionObject_Release(obj);
    WindowsDeleteString(name);
    puts("properties=missing,mismatch,overwrite,shared");
}

/* handle 的先后顺序。用同一个 DLL 里的关联表，模拟生产者，不向显卡发命令。 */
static void handles(void)
{
    typedef HRESULT (WINAPI *CreateHandle)(DWORD,SECURITY_ATTRIBUTES *,HANDLE *);
    typedef HRESULT (WINAPI *Bind)(HANDLE,IDXGISwapChain1 *);
    typedef HRESULT (WINAPI *Device)(IUnknown *,REFIID,void **);
    HMODULE lib = LoadLibraryW(L"dcomp.dll");
    CreateHandle create = (CreateHandle)GetProcAddress(lib,"DCompositionCreateSurfaceHandle");
    Bind bind = (Bind)GetProcAddress(lib,"__wine_dcomp_bind");
    Device make = (Device)GetProcAddress(lib,"DCompositionCreateDevice2");
    IDCompositionDevice *dev;
    IDCompositionVisual *visual;
    IUnknown *content;
    HANDLE h, copy;
    HSTRING cls;
    IInspectable *instance;
    ICompositorInterop *interop;
    ICompositionSurface *image;
    CHECK(create && bind && make);
    OK(create(COMPOSITIONOBJECT_ALL_ACCESS,NULL,&h));
    CHECK(DuplicateHandle(GetCurrentProcess(),h,GetCurrentProcess(),&copy,0,FALSE,DUPLICATE_SAME_ACCESS));
    /* DXMT 0012 的私有引用如果分配失败，不能让关联表反过来留住公开引用。 */
    lease_result = E_OUTOFMEMORY;
    CHECK(bind(h,&fake_swap) == E_OUTOFMEMORY && swap_refs == 1);
    lease_result = E_NOINTERFACE;
    OK(bind(h,&fake_swap));
    CloseHandle(h);
    OK(make(NULL,&IID_IDCompositionDevice,(void **)&dev));
    OK(IDCompositionDevice_CreateSurfaceFromHandle(dev,copy,&content));
    /* wincomp 的 surface。两种入口都要能取得内容，解绑后分别归还。 */
    OK(WindowsCreateString(compositor_class,ARRAY_SIZE(compositor_class)-1,&cls));
    OK(RoActivateInstance(cls,&instance));
    WindowsDeleteString(cls);
    OK(IInspectable_QueryInterface(instance,&IID_ICompositorInterop,(void **)&interop));
    OK(ICompositorInterop_CreateCompositionSurfaceForHandle(interop,copy,&image));
    ICompositorInterop_Release(interop);
    IInspectable_Release(instance);
    CloseHandle(copy);
    OK(IDCompositionDevice_CreateVisual(dev,&visual));
    OK(IDCompositionVisual_SetContent(visual,content));
    OK(bind(NULL,&fake_swap));
    CHECK(!IUnknown_Release(content) && swap_refs == 2);
    IDCompositionVisual_Release(visual);
    IDCompositionDevice_Release(dev);
    CHECK(swap_refs == 2);
    ICompositionSurface_Release(image);
    CHECK(swap_refs == 1);
    FreeLibrary(lib);
    puts("handle=oom,duplicate,bind,content,winrt,detach");
}

static void surfaces(ICompositor *c)
{
    ICompositorInterop *interop;
    ICompositionGraphicsDevice *device;
    ICompositionDrawingSurface *drawing;
    ICompositionSurface *surface, *other;
    ICompositionSurfaceBrush *brush;
    CompositionStretch mode;
    Size size;
    POINT point;
    IUnknown *draw, *render;
    void *update = NULL;
    OK(ICompositor_QueryInterface(c,&IID_ICompositorInterop,(void **)&interop));
    CHECK(ICompositorInterop_CreateGraphicsDevice(interop,NULL,&device) == E_INVALIDARG);
    OK(ICompositorInterop_CreateGraphicsDevice(interop,(IUnknown *)&fake_gpu,&device));
    OK(ICompositionGraphicsDevice_CreateDrawingSurface(device,((Size){0,0}),
            (DirectXPixelFormat)DXGI_FORMAT_B8G8R8A8_UNORM,DirectXAlphaMode_Premultiplied,&drawing));
    OK(ICompositionDrawingSurface_get_Size(drawing,&size));
    CHECK(size.Width == 0 && size.Height == 0);
    OK(ICompositionDrawingSurface_QueryInterface(drawing,&drawing_iid,(void **)&draw));
    CHECK(FAILED(draw_table.begin(draw,NULL,&IID_IDXGISurface,&update,&point)) && !update);
    OK(ICompositionGraphicsDevice_QueryInterface(device,&graphics_iid,(void **)&render));
    OK(ICompositionGraphicsDevice_add_RenderingDeviceReplaced(device,(Replaced *)&replaced_handler,&replaced_token));
    OK(rendering_table.set(render,(IUnknown *)&other_gpu));
    CHECK(replacements == 1);
    OK(draw_table.resize(draw,(SIZE){32,24}));
    OK(ICompositionDrawingSurface_get_Size(drawing,&size));
    CHECK(size.Width == 32 && size.Height == 24);
    CHECK(draw_table.begin(draw,NULL,&IID_IDXGISurface,&update,&point) == E_OUTOFMEMORY && !update);
    CHECK(((struct object *)owner(draw)->drawing)->device->gpu == &other_gpu);
    OK(rendering_table.set(render,(IUnknown *)&fake_gpu));
    CHECK(replacements == 1);
    IUnknown_Release(render);
    IUnknown_Release(draw);
    puts("drawing=empty,resize,rebind events=1");
    ICompositionGraphicsDevice_Release(device);
    ICompositionDrawingSurface_Release(drawing);
    CHECK(device_refs == 1);
    OK(ICompositorInterop_CreateCompositionSurfaceForSwapChain(interop,(IUnknown *)&fake_swap,&surface));
    OK(ICompositor_CreateSurfaceBrushWithSurface(c,surface,&brush));
    OK(ICompositionSurfaceBrush_get_Surface(brush,&other));
    CHECK(other == surface);
    ICompositionSurface_Release(other);
    ICompositionSurface_Release(surface);
    OK(ICompositionSurfaceBrush_get_Stretch(brush,&mode));
    CHECK(mode == CompositionStretch_Uniform && swap_refs == 2);
    OK(ICompositionSurfaceBrush_put_Surface(brush,NULL));
    CHECK(swap_refs == 1);
    ICompositionSurfaceBrush_Release(brush);
    ICompositorInterop_Release(interop);
}

/* 走 WinRT 方法表建和改树，再看冻结的绘制单。这里只比较命令，不在 PE 里仿显卡。 */
static struct drawing *snapshot(IVisual *root, struct plan **out)
{
    struct drawing *drawing;
    scene_lock();
    *out = scene_snapshot(owner(root)->node,1);
    scene_unlock();
    CHECK(*out && (drawing = scene_evaluate(*out,1)));
    CHECK(!drawing->animated && drawing->count == 4);
    return drawing;
}

static void tree(ICompositor *c, ISpriteVisual *sprite, IVisual *v)
{
    IContainerVisual *container, *parent;
    IVisualCollection *list;
    IVisual *root;
    ICompositionColorBrush *color;
    ICompositionBrush *brush;
    IInsetClip *inset;
    ICompositionClip *clip;
    ICompositionObject *obj;
    ICompositor *same;
    ICompositorInterop *interop;
    ICompositionSurface *surface;
    ICompositionSurfaceBrush *bitmap;
    struct plan *p, *q;
    struct drawing *red, *cropped, *blue;
    struct paint *cmd;
    INT32 n;
    OK(ICompositor_CreateContainerVisual(c,&container));
    OK(IContainerVisual_QueryInterface(container,&IID_IVisual,(void **)&root));
    OK(IContainerVisual_get_Children(container,&list));
    OK(IVisualCollection_InsertAtTop(list,v));
    CHECK(FAILED(IVisualCollection_InsertAtBottom(list,v)));
    CHECK(FAILED(IVisualCollection_InsertAtTop(list,root)));
    OK(IVisualCollection_get_Count(list,&n));
    CHECK(n == 1);
    OK(IVisual_get_Parent(v,&parent));
    CHECK(parent == container);
    IContainerVisual_Release(parent);
    OK(IVisual_QueryInterface(v,&IID_ICompositionObject,(void **)&obj));
    OK(ICompositionObject_get_Compositor(obj,&same));
    CHECK(same == c);
    ICompositor_Release(same);
    ICompositionObject_Release(obj);
    OK(IVisual_put_Size(root,((Vector2){96,96})));
    OK(IVisual_put_Size(v,((Vector2){64,64})));
    OK(IVisual_put_Offset(v,((Vector3){8,8,0})));
    OK(IVisual_put_Opacity(v,1));
    OK(ICompositor_CreateColorBrushWithColor(c,((Color){255,255,0,0}),&color));
    OK(ICompositionColorBrush_QueryInterface(color,&IID_ICompositionBrush,(void **)&brush));
    OK(ISpriteVisual_put_Brush(sprite,brush));
    ICompositionBrush_Release(brush);
    ICompositionColorBrush_Release(color);
    red = snapshot(root,&p);
    cmd = &red->commands[1];
    CHECK(cmd->fill.solid && cmd->fill.argb == 0xffff0000 && cmd->fill.width == 64 && cmd->fill.height == 64);
    CHECK(cmd->matrix[4] == 8 && cmd->matrix[5] == 8 && cmd->opacity == 1 && !cmd->clipped);
    OK(ICompositor_CreateInsetClipWithInsets(c,16,0,0,0,&inset));
    OK(IInsetClip_QueryInterface(inset,&IID_ICompositionClip,(void **)&clip));
    OK(IVisual_put_Clip(v,clip));
    ICompositionClip_Release(clip);
    cropped = snapshot(root,&q);
    OK(IInsetClip_put_LeftInset(inset,4));
    IInsetClip_Release(inset);
    CHECK(cropped->commands[1].clipped && cropped->commands[1].clip[0] == 16 && cropped->commands[1].clip[2] == 64);
    CHECK(!cmd->clipped);
    free(cropped);
    free(red);
    scene_lock();
    plan_drop(p);
    plan_drop(q);
    scene_unlock();
    OK(IVisual_put_Clip(v,NULL));
    OK(ICompositor_QueryInterface(c,&IID_ICompositorInterop,(void **)&interop));
    OK(ICompositorInterop_CreateCompositionSurfaceForSwapChain(interop,(IUnknown *)&fake_swap,&surface));
    OK(ICompositor_CreateSurfaceBrushWithSurface(c,surface,&bitmap));
    OK(ICompositionSurfaceBrush_QueryInterface(bitmap,&IID_ICompositionBrush,(void **)&brush));
    OK(ISpriteVisual_put_Brush(sprite,brush));
    ICompositionBrush_Release(brush);
    ICompositionSurfaceBrush_Release(bitmap);
    ICompositionSurface_Release(surface);
    ICompositorInterop_Release(interop);
    blue = snapshot(root,&p);
    OK(ISpriteVisual_put_Brush(sprite,NULL));
    OK(IVisualCollection_RemoveAll(list));
    OK(IVisualCollection_get_Count(list,&n));
    CHECK(!n);
    IVisualCollection_Release(list);
    IVisual_Release(root);
    IContainerVisual_Release(container);
    cmd = &blue->commands[1];
    CHECK(cmd->image && cmd->image->data == &fake_swap && cmd->fill.stretch == 2 && cmd->fill.x == .5f);
    CHECK(swap_refs == 2);
    free(blue);
    scene_lock();
    plan_drop(p);
    scene_unlock();
    CHECK(swap_refs == 1);
    puts("commands=red,clip,chain");
}

static HSTRING text_value(const WCHAR *value)
{
    HSTRING s;
    OK(WindowsCreateString(value,wcslen(value),&s));
    return s;
}

/* wincomp 的四条表达式。另验改引用、改模板、错误表达式不覆盖上一条。 */
static void test_expression(ICompositor *c, IVisual *v)
{
    static const WCHAR *inputs[] = {L"0.5",L"Clamp(k * 2, 0, 1)",L"parent.Opacity * 0.75",
            L"Vector3(parent.Size.X / 4, 8, 0)",L"1 / 0",L"("};
    IContainerVisual *root;
    IVisual *parent;
    ICompositionObject *obj, *source;
    HSTRING k=text_value(L"k"),ref=text_value(L"parent"),opacity=text_value(L"Opacity"),offset=text_value(L"Offset");
    unsigned int j;
    OK(ICompositor_CreateContainerVisual(c,&root));
    OK(IContainerVisual_QueryInterface(root,&IID_IVisual,(void **)&parent));
    OK(IVisual_QueryInterface(parent,&IID_ICompositionObject,(void **)&source));
    OK(IVisual_QueryInterface(v,&IID_ICompositionObject,(void **)&obj));
    OK(IVisual_put_Size(parent,((Vector2){96,96})));
    for (j=0; j<ARRAY_SIZE(inputs); ++j)
    {
        IExpressionAnimation *e;
        ICompositionAnimation *a;
        HSTRING s=text_value(inputs[j]), prop=j==3 ? offset : opacity;
        float value;
        OK(ICompositor_CreateExpressionAnimationWithExpression(c,s,&e));
        OK(IExpressionAnimation_QueryInterface(e,&IID_ICompositionAnimation,(void **)&a));
        OK(ICompositionAnimation_SetScalarParameter(a,k,.125f));
        OK(ICompositionAnimation_SetReferenceParameter(a,ref,source));
        if (j<4)
        {
            OK(ICompositionObject_StartAnimation(obj,prop,a));
            OK(ICompositionAnimation_ClearAllParameters(a));
            OK(IVisual_get_Opacity(v,&value));
            CHECK(value == (j==0 ? .5f : j==1 ? .25f : .75f));
            if (j==3)
            {
                Vector3 p;
                OK(IVisual_get_Offset(v,&p));
                CHECK(p.X==24 && p.Y==8 && p.Z==0);
                OK(IVisual_put_Size(parent,((Vector2){128,96})));
                OK(IVisual_get_Offset(v,&p));
                CHECK(p.X==32);
            }
            OK(ICompositionObject_StopAnimation(obj,prop));
        }
        else CHECK(FAILED(ICompositionObject_StartAnimation(obj,prop,a)));
        ICompositionAnimation_Release(a);
        IExpressionAnimation_Release(e);
        WindowsDeleteString(s);
    }
    WindowsDeleteString(k); WindowsDeleteString(ref); WindowsDeleteString(opacity); WindowsDeleteString(offset);
    ICompositionObject_Release(obj); ICompositionObject_Release(source);
    IVisual_Release(parent); IContainerVisual_Release(root);
    puts("expression=4 live=24,32 invalid=2");
}

/* 离线指定两秒和缓动，确认中间帧和停止条件。默认时长和 IKeyFrameAnimation 另问。 */
static void test_keys(ICompositor *c, IVisual *v)
{
    IScalarKeyFrameAnimation *a;
    ICompositionAnimation *anim;
    ICompositionEasingFunction *ease;
    ICubicBezierEasingFunction *cubic;
    ILinearEasingFunction *linear;
    ICompositionObject *o;
    HSTRING prop=text_value(L"Opacity");
    struct plan *p;
    unsigned int k;
    const float expected[]={0,.25f,.5f,.75f,1};
    OK(ICompositor_CreateScalarKeyFrameAnimation(c,&a));
    OK(ICompositor_CreateLinearEasingFunction(c,&linear));
    OK(ICompositor_CreateCubicBezierEasingFunction(c,((Vector2){.5f,0}),((Vector2){.5f,1}),&cubic));
    OK(ICubicBezierEasingFunction_QueryInterface(cubic,&IID_ICompositionEasingFunction,(void **)&ease));
    OK(IScalarKeyFrameAnimation_InsertKeyFrameWithEasingFunction(a,1,1,ease));
    ICompositionEasingFunction_Release(ease);
    OK(ILinearEasingFunction_QueryInterface(linear,&IID_ICompositionEasingFunction,(void **)&ease));
    OK(IScalarKeyFrameAnimation_InsertKeyFrame(a,0,0));
    OK(IScalarKeyFrameAnimation_InsertKeyFrameWithEasingFunction(a,.5f,.5f,ease));
    ICompositionEasingFunction_Release(ease);
    ICubicBezierEasingFunction_Release(cubic);
    ILinearEasingFunction_Release(linear);
    OK(IScalarKeyFrameAnimation_QueryInterface(a,&IID_ICompositionAnimation,(void **)&anim));
    OK(IVisual_QueryInterface(v,&IID_ICompositionObject,(void **)&o));
    owner(a)->duration=2;
    OK(ICompositionObject_StartAnimation(o,prop,anim));
    ICompositionAnimation_Release(anim);
    IScalarKeyFrameAnimation_Release(a);
    scene_lock();
    p=scene_snapshot(owner(v)->node,10);
    scene_unlock();
    CHECK(p);
    for (k=0;k<5;++k)
    {
        struct drawing *d=scene_evaluate(p,10+k*.5);
        CHECK(d && fabsf(d->commands[0].opacity-expected[k])<.0001f && d->animated==(k!=4));
        free(d);
    }
    scene_lock();
    plan_drop(p);
    scene_unlock();
    OK(ICompositionObject_StopAnimation(o,prop));
    ICompositionObject_Release(o);
    WindowsDeleteString(prop);
    puts("keys=linear,bezier samples=5");
}

static LONG completed_batches;
static EventRegistrationToken batch_token;

static HRESULT WINAPI batch_notice(struct event_handler *h, IInspectable *sender, IInspectable *args)
{
    ICompositionScopedBatch *b;
    ICompositionBatchCompletedEventArgs *a;
    OK(IInspectable_QueryInterface(sender,&IID_ICompositionScopedBatch,(void **)&b));
    OK(IInspectable_QueryInterface(args,&IID_ICompositionBatchCompletedEventArgs,(void **)&a));
    ICompositionBatchCompletedEventArgs_Release(a);
    OK(ICompositionScopedBatch_remove_Completed(b,batch_token));
    ICompositionScopedBatch_Release(b);
    ++completed_batches;
    return S_OK;
}
static const struct event_table batch_events = {{METHODS(event)},batch_notice};
static struct event_handler batch_callback = {&batch_events};
static void test_batches(ICompositor *c)
{
    ICompositionScopedBatch *scope;
    ICompositionCommitBatch *a,*b;
    boolean value;
    ULONGLONG until;
    OK(ICompositor_CreateScopedBatch(c,CompositionBatchTypes_Animation,&scope));
    OK(ICompositionScopedBatch_add_Completed(scope,(BatchHandler *)&batch_callback,&batch_token));
    OK(ICompositionScopedBatch_Suspend(scope));
    OK(ICompositionScopedBatch_get_IsActive(scope,&value));
    CHECK(!value);
    OK(ICompositionScopedBatch_Resume(scope));
    OK(ICompositionScopedBatch_End(scope));
    OK(ICompositionScopedBatch_get_IsEnded(scope,&value));
    CHECK(value);
    OK(ICompositor_GetCommitBatch(c,CompositionBatchTypes_Animation,&a));
    OK(ICompositor_GetCommitBatch(c,CompositionBatchTypes_Animation,&b));
    CHECK(a==b);
    ICompositionCommitBatch_Release(b);
    OK(ICompositionCommitBatch_get_IsActive(a,&value));
    CHECK(value);
    OK(controller_commit(controller));
    OK(ICompositionCommitBatch_get_IsEnded(a,&value));
    CHECK(value);
    until=GetTickCount64()+3000;
    while (!completed_batches && GetTickCount64()<until) { pump(); Sleep(1); }
    CHECK(completed_batches==1);
    ICompositionCommitBatch_Release(a);
    ICompositionScopedBatch_Release(scope);
    puts("batch=suspend,resume,end,completed");
}

int main(void)
{
    typedef HRESULT (WINAPI *Create)(DispatcherQueueOptions,IDispatcherQueueController **);
    DispatcherQueueOptions options = {sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
    IDispatcherQueueController *queue;
    ICompositor *c;
    ISpriteVisual *s;
    IVisual *v;
    IAsyncAction *shutdown;
    IAsyncInfo *info;
    AsyncStatus state = Started;
    ULONGLONG until;
    Create create;
    int k;
    OK(RoInitialize(RO_INIT_SINGLETHREADED));
    create = (Create)GetProcAddress(LoadLibraryW(L"coremessaging.dll"),"CreateDispatcherQueueController");
    CHECK(create && (signal = CreateEventW(NULL,FALSE,FALSE,NULL)));
    OK(create(options,&queue));
    OK(controller_create(&controller));
    OK(query(controller->compositor,&IID_ICompositor,(void **)&c));
    OK(controller_add(controller,&handler,&subscription));
    OK(ICompositor_CreateSpriteVisual(c,&s));
    OK(ISpriteVisual_QueryInterface(s,&IID_IVisual,(void **)&v));
    for (k=0; k<1000; ++k) OK(IVisual_put_Opacity(v,k/1000.f));
    CHECK(!notices);
    pump();
    CHECK(!notices);
    OK(controller_commit(controller));
    pump();
    CHECK(notices == 1);
    wait_completion(FALSE);
    test_batches(c);
    test_expression(c,v);
    test_properties(c,v);
    handles();
    surfaces(c);
    tree(c,s,v);
    test_keys(c,v);
    OK(controller_commit(controller));
    pump();
    wait_completion(TRUE);
    CHECK(notices == 1 && completions == 2);
    until = GetTickCount64()+5000;
    while (InterlockedCompareExchange(&refs,0,0) != 1 && GetTickCount64() < until) Sleep(1);
    CHECK(refs == 1);
    IVisual_Release(v);
    ISpriteVisual_Release(s);
    ICompositor_Release(c);
    drop(controller);
    CloseHandle(signal);
    OK(IDispatcherQueueController_ShutdownQueueAsync(queue,&shutdown));
    OK(IAsyncAction_QueryInterface(shutdown,&IID_IAsyncInfo,(void **)&info));
    until = GetTickCount64()+5000;
    while (state == Started && GetTickCount64() < until)
    {
        pump();
        OK(IAsyncInfo_get_Status(info,&state));
        if (state == Started) Sleep(1);
    }
    CHECK(state == Completed);
    IAsyncInfo_Release(info);
    IAsyncAction_Release(shutdown);
    IDispatcherQueueController_Release(queue);
    RoUninitialize();
    printf("changes=1000 notifications=%ld completions=%ld refs=%ld swap=%ld device=%ld\n",
            notices,completions,refs-1,swap_refs-1,device_refs-1);
    return 0;
}
