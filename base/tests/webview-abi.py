# SPDX-License-Identifier: LGPL-2.1-or-later
"""按 SDK 的 IDL 逐槽核对，包括继承、属性、IID 和 32 位按值参数。"""
import argparse
import re
import uuid
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument('idl', type=Path, nargs='?', default=Path('cx-things/WebView2.idl'))
parser.add_argument('--write', action='store_true')
args = parser.parse_args()
dest = Path(__file__).resolve().parents[1] / 'dlls/webview/abi.h'
source = re.sub(r'//.*', '', args.idl.read_text(encoding='utf-8-sig'))
interfaces = {}
for iid, name, parent, body in re.findall(
        r'\[uuid\(([-\w]+)\)[^]]*\]\s*interface (\w+)\s*:\s*(\w+)\s*\{([^}]+)\}', source):
    interfaces[name] = (uuid.UUID(iid), parent, body)

# 用同样大的 Win32 类型。处理器收到的对象指针只经 IUnknown 和 Invoke 用。
def signature(p):
    t = re.sub(r'\w+$', '', p.strip()).replace('const', '').replace(' ', '').strip()
    if t.startswith('ICoreWebView2'):
        return ('Handler' if 'Handler' in t else 'Obj') + '*' * t.count('*')
    if t.startswith('COREWEBVIEW2_'):
        return {'COREWEBVIEW2_COLOR': 'Color', 'COREWEBVIEW2_PHYSICAL_KEY_STATUS': 'KeyStatus'}.get(
            t.rstrip('*'), 'int') + '*' * t.count('*')
    return t.replace('EventRegistrationToken', 'Token')

def methods(name):
    if name == 'IUnknown':
        return
    _, base, body = interfaces[name]
    yield from methods(base)
    for item in body.split(';'):
        if not item.strip():
            continue
        prefix = 'get_' if '[propget]' in item else 'put_' if '[propput]' in item else ''
        m = re.fullmatch(r'\s*HRESULT\s+(\w+)\s*\((.*)\)\s*', re.sub(r'\[[^]]+\]', '', item), re.S)
        if not m:
            raise ValueError(item)
        yield prefix + m[1], ['Obj*'] + [signature(p) for p in m[2].split(',') if p.strip()]

# 没接的槽也要按原签名退栈。
tables = {
    'Env': ('Environment14', 'CreateCoreWebView2Controller get_BrowserVersionString CreateWebResourceRequest CreateWebResourceResponse '
            '+NewBrowserVersionAvailable +BrowserProcessExited +ProcessInfosChanged get_UserDataFolder CreatePrintSettings '
            'GetProcessInfos CreateCoreWebView2ControllerOptions CreateCoreWebView2ControllerWithOptions '
            'CreateCoreWebView2CompositionController CreateCoreWebView2CompositionControllerWithOptions'),
    'Ctl': ('Controller4', 'get_RasterizationScale put_RasterizationScale get_ShouldDetectMonitorScaleChanges '
            'put_ShouldDetectMonitorScaleChanges +RasterizationScaleChanged get_BoundsMode put_BoundsMode '
            'get_AllowExternalDrop put_AllowExternalDrop get_IsVisible put_IsVisible get_Bounds put_Bounds get_ZoomFactor put_ZoomFactor '
            'SetBoundsAndZoomFactor MoveFocus get_ParentWindow NotifyParentWindowPositionChanged Close get_CoreWebView2 '
            'get_DefaultBackgroundColor put_DefaultBackgroundColor +ZoomFactorChanged +AcceleratorKeyPressed '
            'put_ParentWindow +GotFocus +LostFocus +MoveFocusRequested'),
    'Web': ('_25', '+FrameNavigationStarting +FrameNavigationCompleted +FrameCreated +ClientCertificateRequested '
            '+BasicAuthenticationRequested +IsMutedChanged +IsDocumentPlayingAudioChanged +StatusBarTextChanged '
            '+IsDefaultDownloadDialogOpenChanged +FaviconChanged +LaunchingExternalUriScheme +NotificationReceived '
            '+SaveAsUIShowing get_BrowserProcessId OpenDevToolsWindow TrySuspend Resume get_IsSuspended '
            'get_IsMuted put_IsMuted get_IsDefaultDownloadDialogOpen CloseDefaultDownloadDialog '
            'get_DefaultDownloadDialogCornerAlignment put_DefaultDownloadDialogCornerAlignment '
            'get_DefaultDownloadDialogMargin put_DefaultDownloadDialogMargin get_StatusBarText '
            'ClearServerCertificateErrorActions get_MemoryUsageTargetLevel put_MemoryUsageTargetLevel '
            'ExecuteScriptWithResult AddWebResourceRequestedFilterWithRequestSourceKinds '
            'RemoveWebResourceRequestedFilterWithRequestSourceKinds PostWebMessageAsJsonWithAdditionalObjects '
            'get_Settings get_Source Navigate NavigateToString Reload Stop get_CanGoBack get_CanGoForward '
            'GoBack GoForward get_DocumentTitle ExecuteScript AddScriptToExecuteOnDocumentCreated '
            'RemoveScriptToExecuteOnDocumentCreated PostWebMessageAsJson PostWebMessageAsString get_Environment '
            'AddWebResourceRequestedFilter RemoveWebResourceRequestedFilter SetVirtualHostNameToFolderMapping '
            'ClearVirtualHostNameToFolderMapping AddHostObjectToScript RemoveHostObjectFromScript '
            'get_CookieManager get_Profile +NavigationStarting +ContentLoading +SourceChanged +HistoryChanged '
            '+NavigationCompleted +NewWindowRequested +WindowCloseRequested +DocumentTitleChanged '
            '+WebMessageReceived +WebResourceRequested +DownloadStarting +PermissionRequested '
            '+DOMContentLoaded +ContainsFullScreenElementChanged get_ContainsFullScreenElement CapturePreview '
            '+ProcessFailed +ScriptDialogOpening +ServerCertificateErrorDetected '
            'PrintToPdf +ContextMenuRequested NavigateWithWebResourceRequest +WebResourceResponseReceived'),
    'Settings': ('Settings9', '*'),
    'Failure': ('ProcessFailedEventArgs3', 'get_ProcessFailedKind get_Reason get_ExitCode get_ProcessDescription get_FailureSourceModulePath'),
    'Dialog': ('ScriptDialogOpeningEventArgs', '*'),
    'CertificateError': ('ServerCertificateErrorDetectedEventArgs', 'get_ErrorStatus get_RequestUri get_Action put_Action'),
    'Deferred': ('Deferral', '*'),
    'Operation': ('DownloadOperation', 'get_Uri get_ResultFilePath get_State get_TotalBytesToReceive get_BytesReceived '
                  'get_MimeType get_ContentDisposition +StateChanged +BytesReceivedChanged Cancel get_CanResume'),
    'OptionsArg': ('EnvironmentOptions', ''),
    'Dom': ('DOMContentLoadedEventArgs', '*'),
    'Move': ('MoveFocusRequestedEventArgs', '*'),
    'Start': ('NavigationStartingEventArgs3', 'get_NavigationKind get_AdditionalAllowedFrameAncestors get_Uri get_Cancel put_Cancel get_NavigationId get_IsUserInitiated get_IsRedirected get_RequestHeaders'),
    'Done': ('NavigationCompletedEventArgs2', '*'),
    'Load': ('ContentLoadingEventArgs', '*'),
    'Change': ('SourceChangedEventArgs', '*'),
    'Message': ('WebMessageReceivedEventArgs2', '*'),
    'Popup': ('NewWindowRequestedEventArgs3', 'get_Uri put_NewWindow get_NewWindow put_Handled get_Handled get_IsUserInitiated '
              'GetDeferral get_WindowFeatures get_Name'),
    'Permission': ('PermissionRequestedEventArgs3', 'get_Handled put_Handled get_SavesInProfile put_SavesInProfile get_Uri get_PermissionKind get_State put_State GetDeferral get_IsUserInitiated'),
    'Download': ('DownloadStartingEventArgs', '*'),
    'Resource': ('WebResourceRequestedEventArgs2', '*'),
    'Request': ('WebResourceRequest', '*'),
    'Headers': ('HttpRequestHeaders', '*'),
    'ReplyHeaders': ('HttpResponseHeaders', '*'),
    'Iterator': ('HttpHeadersCollectionIterator', '*'),
    'Reply': ('WebResourceResponse', '*'),
    'Receipt': ('WebResourceResponseReceivedEventArgs', '*'),
    'ReplyView': ('WebResourceResponseView', '*'),
    'Features': ('WindowFeatures', '*'),
    'Menu': ('ContextMenuRequestedEventArgs', '*'),
    'MenuTarget': ('ContextMenuTarget', '*'),
    'MenuItems': ('ContextMenuItemCollection', '*'),
    'Key': ('AcceleratorKeyPressedEventArgs2', '*'),
    'Profile': ('Profile8', 'get_ProfilePath get_PreferredColorScheme put_PreferredColorScheme ClearBrowsingData '
                'ClearBrowsingDataInTimeRange ClearBrowsingDataAll get_PreferredTrackingPreventionLevel '
                'put_PreferredTrackingPreventionLevel get_CookieManager get_IsPasswordAutosaveEnabled '
                'put_IsPasswordAutosaveEnabled get_IsGeneralAutofillEnabled put_IsGeneralAutofillEnabled +Deleted '
                'get_ProfileName get_IsInPrivateModeEnabled get_DefaultDownloadFolderPath put_DefaultDownloadFolderPath'),
    'Cookies': ('CookieManager', 'CreateCookie AddOrUpdateCookie GetCookies DeleteAllCookies DeleteCookie CopyCookie DeleteCookies DeleteCookiesWithDomainAndPath'),
    'List': ('CookieList', '*'),
    'Cookie': ('Cookie', 'get_Name get_Value put_Value get_Domain get_Path get_IsSecure put_IsSecure get_IsHttpOnly put_IsHttpOnly get_IsSession get_Expires put_Expires '
               'get_SameSite put_SameSite'),
    'ViewOptions': ('ControllerOptions2', '*'),
    'Answer': ('ExecuteScriptResult', '*'),
    'ScriptError': ('ScriptException', '*'),
    'Print': ('PrintSettings2', '*'),
    'Processes': ('ProcessInfoCollection', '*'),
    'Face': ('CompositionController5', 'get_RootVisualTarget put_RootVisualTarget SendMouseInput SendPointerInput get_Cursor get_SystemCursorId '
             '+CursorChanged DragEnter DragLeave DragOver Drop GetNonClientRegionAtPoint +NonClientRegionChanged +DragStarting'),
}
# 另外用 SDK 的 C 声明独立核对，避免把解析 IDL 时漏掉的一格原样重做进仓库。
header = args.idl.with_suffix('.h').read_text(encoding='utf-8-sig')
for suffix, _ in tables.values():
    name = 'ICoreWebView2' + suffix
    body = header.split('typedef struct ' + name + 'Vtbl', 1)[1].split('END_INTERFACE', 1)[0]
    expected = re.findall(r'STDMETHODCALLTYPE\s+\*(\w+)\s*\)', body)
    actual = ['QueryInterface', 'AddRef', 'Release'] + [m for m, _ in methods(name)]
    if expected != actual:
        raise SystemExit(f'{name} 与 SDK 的 C 声明不符')

out = ['// Copyright (C) Microsoft Corporation. All rights reserved. BSD-3-Clause，见同目录 LICENSE.txt。',
       '// 用 base/tests/webview-abi.py 和 SDK 的 WebView2.idl、WebView2.h 核对，带 --write 重做。',
       '#ifndef WEBVIEW_TABLES', 'enum Kind { ' + ', '.join(tables) + ', Kinds };']
slots = []
stubs = {}
for short, (suffix, active) in tables.items():
    name = 'ICoreWebView2' + suffix
    current = name
    while current != 'IUnknown':
        ident, parent, _ = interfaces[current]
        a, b, c = ident.fields[:3]
        tail = ','.join(hex(x) for x in ident.bytes[8:])
        label = current.replace('ICoreWebView2', '') or 'Base'
        current = parent
        out.append(f'static const IID id_{short}_{label} = {{0x{a:08x},0x{b:04x},0x{c:04x},{{{tail}}}}};')
    out.append(f'typedef struct {{ UNKNOWN;')
    slots.append(f'static const {short}Table vt_{short} = {{ query, retain, release,')
    selected = set(re.sub(r'\+(\w+)', r'add_\1 remove_\1', active).split())
    for method, types in methods(name):
        sig = ', '.join(types)
        out.append(f'    HRESULT (WINAPI *{method})({sig});')
        if method in selected or active == '*':
            impl = short + '_' + method
            selected.discard(method)
        else:
            impl = stubs.setdefault(sig, 'missing' + str(len(stubs)))
        slots.append(f'    .{method} = {impl},')
    if selected - {'*'}:
        raise ValueError(selected)
    slots.append('};')
    out.append(f'}} {short}Table;')
out += ['#else', '#pragma GCC diagnostic push', '#pragma GCC diagnostic ignored "-Wunused-parameter"']
for sig, func in stubs.items():
    params = ', '.join(f'{t} a{i}' for i, t in enumerate(sig.split(', ')))
    # COM 输出参数在失败时也初始化。空输出指针、线程和关闭状态仍按普通方法检查。
    last = sig.split(', ')[-1]
    clear = ''
    if last in ('Token*', 'Obj**', 'LPWSTR*', 'int*', 'INT*', 'UINT32*', 'INT64*', 'UINT64*', 'double*', 'BOOL*', 'POINT*', 'KeyStatus*', 'IUnknown**'):
        name = 'a' + str(sig.count(','))
        clear = f'if (!{name}) return E_POINTER; *{name}=({last[:-1]}){{0}}; '
    out.append(f'static HRESULT WINAPI {func}({params}) {{ {clear}CHECK(a0); return E_NOTIMPL; }}')
out += ['#pragma GCC diagnostic pop'] + slots + ['static const void *const tables[Kinds] = {']
out += [f'    [{name}] = &vt_{name},' for name in tables]
out += ['};', 'static BOOL supports(enum Kind k, REFIID iid) {', '    switch (k) {']
for short, (suffix, _) in tables.items():
    current = 'ICoreWebView2' + suffix
    out.append(f'    case {short}:')
    while current != 'IUnknown':
        _, parent, _ = interfaces[current]
        label = current.replace('ICoreWebView2', '') or 'Base'
        current = parent
        out.append(f'        if (IsEqualIID(iid, &id_{short}_{label})) return TRUE;')
    out.append('        return FALSE;')
out += ['    default: return FALSE;', '    }', '}', '#endif', '']
result = '\n'.join(out)
if args.write:
    dest.write_text(result)
if dest.read_text() != result:
    raise SystemExit('接口、IID 或槽次序不合 WebView2.idl')
print(f'IDL 一致，{len(tables)} 张表，{result.count("WINAPI *")} 个业务槽')
