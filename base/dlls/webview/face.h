// 画进合成画面的那种开法（ICoreWebView2CompositionController）。和控制器是同一个 COM 对象的另一面：计数、问接口都转给它。
// 网页还是父窗口里的那扇 Mac 视图，自己收鼠标、键盘和拖进来的东西，所以转交进来的输入只应声。
// 摆在哪照 Bounds：WinUI 3 在 Bounds 里写的就是它在父窗口里的位置。只靠可视块定位置、Bounds 从零起的还没接（BACKLOG B329）。
EVENT(Face,CursorChanged)
EVENT(Face,NonClientRegionChanged)
EVENT(Face,DragStarting)
HR Face_get_RootVisualTarget(Obj *o,IUnknown **p)
{
    CHECK(o);
    if (!p) return E_POINTER;
    if ((*p=o->target)) o->target->lpVtbl->AddRef(o->target);
    return S_OK;
}
// 给了可视块才画得出来，拿掉就从画面上拿掉。
HR Face_put_RootVisualTarget(Obj *o,IUnknown *target)
{
    CHECK(o);
    IUnknown *old=o->target;
    if (target) target->lpVtbl->AddRef(target);
    o->target=target;
    if (old) old->lpVtbl->Release(old);
    return Ctl_NotifyParentWindowPositionChanged(o->ctl);
}
HR Face_SendMouseInput(Obj *o,int kind,int keys,UINT32 data,POINT at) { (void)kind; (void)keys; (void)data; (void)at; CHECK(o); return S_OK; }
HR Face_SendPointerInput(Obj *o,int kind,Obj *info) { (void)kind; CHECK(o); return info?S_OK:E_INVALIDARG; }
// 光标由视图自己换，程序问到的总是箭头。
HR Face_get_Cursor(Obj *o,HCURSOR *p) { CHECK(o); RETURN_VALUE(p,LoadCursorW(NULL,(LPCWSTR)IDC_ARROW)); }
HR Face_get_SystemCursorId(Obj *o,UINT32 *p) { CHECK(o); RETURN_VALUE(p,(UINT32)(ULONG_PTR)IDC_ARROW); }
HR Face_DragEnter(Obj *o,IDataObject *data,DWORD keys,POINT at,DWORD *effect) { (void)data; (void)keys; (void)at; CHECK(o); RETURN_VALUE(effect,DROPEFFECT_NONE); }
HR Face_DragOver(Obj *o,DWORD keys,POINT at,DWORD *effect) { (void)keys; (void)at; CHECK(o); RETURN_VALUE(effect,DROPEFFECT_NONE); }
HR Face_DragLeave(Obj *o) { CHECK(o); return S_OK; }
HR Face_Drop(Obj *o,IDataObject *data,DWORD keys,POINT at,DWORD *effect) { (void)data; (void)keys; (void)at; CHECK(o); RETURN_VALUE(effect,DROPEFFECT_NONE); }
// COREWEBVIEW2_NON_CLIENT_REGION_KIND_CLIENT：网页里没有当标题栏用的地方。
HR Face_GetNonClientRegionAtPoint(Obj *o,POINT at,int *kind) { (void)at; CHECK(o); RETURN_VALUE(kind,1); }
