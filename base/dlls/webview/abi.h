// Copyright (C) Microsoft Corporation. All rights reserved. BSD-3-Clause，见同目录 LICENSE.txt。
// 用 base/tests/webview-abi.py 和 SDK 的 WebView2.idl、WebView2.h 核对，带 --write 重做。
#ifndef WEBVIEW_TABLES
enum Kind { Env, Ctl, Web, Settings, Failure, Dialog, CertificateError, Deferred, Operation, OptionsArg, Dom, Move, Start, Done, Load, Change, Message, Popup, Permission, Download, Resource, Request, Headers, ReplyHeaders, Iterator, Reply, Receipt, ReplyView, Features, Menu, MenuTarget, MenuItems, Key, Profile, Cookies, List, Cookie, Kinds };
static const IID id_Env_Environment2 = {0x41f3632b,0x5ef4,0x404f,{0xad,0x82,0x2d,0x60,0x6c,0x5a,0x9a,0x21}};
static const IID id_Env_Environment = {0xb96d755e,0x0319,0x4e92,{0xa2,0x96,0x23,0x43,0x6f,0x46,0xa1,0xfc}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *CreateCoreWebView2Controller)(Obj*, HWND, Handler*);
    HRESULT (WINAPI *CreateWebResourceResponse)(Obj*, IStream*, int, LPCWSTR, LPCWSTR, Obj**);
    HRESULT (WINAPI *get_BrowserVersionString)(Obj*, LPWSTR*);
    HRESULT (WINAPI *add_NewBrowserVersionAvailable)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_NewBrowserVersionAvailable)(Obj*, Token);
    HRESULT (WINAPI *CreateWebResourceRequest)(Obj*, LPCWSTR, LPCWSTR, IStream*, LPCWSTR, Obj**);
} EnvTable;
static const IID id_Ctl_Controller2 = {0xc979903e,0xd4ca,0x4228,{0x92,0xeb,0x47,0xee,0x3f,0xa9,0x6e,0xab}};
static const IID id_Ctl_Controller = {0x4d00c0d1,0x9434,0x4eb6,{0x80,0x78,0x86,0x97,0xa5,0x60,0x33,0x4f}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_IsVisible)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsVisible)(Obj*, BOOL);
    HRESULT (WINAPI *get_Bounds)(Obj*, RECT*);
    HRESULT (WINAPI *put_Bounds)(Obj*, RECT);
    HRESULT (WINAPI *get_ZoomFactor)(Obj*, double*);
    HRESULT (WINAPI *put_ZoomFactor)(Obj*, double);
    HRESULT (WINAPI *add_ZoomFactorChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ZoomFactorChanged)(Obj*, Token);
    HRESULT (WINAPI *SetBoundsAndZoomFactor)(Obj*, RECT, double);
    HRESULT (WINAPI *MoveFocus)(Obj*, int);
    HRESULT (WINAPI *add_MoveFocusRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_MoveFocusRequested)(Obj*, Token);
    HRESULT (WINAPI *add_GotFocus)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_GotFocus)(Obj*, Token);
    HRESULT (WINAPI *add_LostFocus)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_LostFocus)(Obj*, Token);
    HRESULT (WINAPI *add_AcceleratorKeyPressed)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_AcceleratorKeyPressed)(Obj*, Token);
    HRESULT (WINAPI *get_ParentWindow)(Obj*, HWND*);
    HRESULT (WINAPI *put_ParentWindow)(Obj*, HWND);
    HRESULT (WINAPI *NotifyParentWindowPositionChanged)(Obj*);
    HRESULT (WINAPI *Close)(Obj*);
    HRESULT (WINAPI *get_CoreWebView2)(Obj*, Obj**);
    HRESULT (WINAPI *get_DefaultBackgroundColor)(Obj*, Color*);
    HRESULT (WINAPI *put_DefaultBackgroundColor)(Obj*, Color);
} CtlTable;
static const IID id_Web__14 = {0x6daa4f10,0x4a90,0x4753,{0x88,0x98,0x77,0xc5,0xdf,0x53,0x41,0x65}};
static const IID id_Web__13 = {0xf75f09a8,0x667e,0x4983,{0x88,0xd6,0xc8,0x77,0x3f,0x31,0x5e,0x84}};
static const IID id_Web__12 = {0x35d69927,0xbcfa,0x4566,{0x93,0x49,0x6b,0x3e,0xd,0x15,0x4c,0xac}};
static const IID id_Web__11 = {0x0be78e56,0xc193,0x4051,{0xb9,0x43,0x23,0xb4,0x60,0xc0,0x8b,0xdb}};
static const IID id_Web__10 = {0xb1690564,0x6f5a,0x4983,{0x8e,0x48,0x31,0xd1,0x14,0x3f,0xec,0xdb}};
static const IID id_Web__9 = {0x4d7b2eab,0x9fdc,0x468d,{0xb9,0x98,0xa9,0x26,0xb,0x5e,0xd6,0x51}};
static const IID id_Web__8 = {0xe9632730,0x6e1e,0x43ab,{0xb7,0xb8,0x7b,0x2c,0x9e,0x62,0xe0,0x94}};
static const IID id_Web__7 = {0x79c24d83,0x09a3,0x45ae,{0x94,0x18,0x48,0x7f,0x32,0xa5,0x87,0x40}};
static const IID id_Web__6 = {0x499aadac,0xd92c,0x4589,{0x8a,0x75,0x11,0x1b,0xfc,0x16,0x77,0x95}};
static const IID id_Web__5 = {0xbedb11b8,0xd63c,0x11eb,{0xb8,0xbc,0x2,0x42,0xac,0x13,0x0,0x3}};
static const IID id_Web__4 = {0x20d02d59,0x6df2,0x42dc,{0xbd,0x6,0xf9,0x8a,0x69,0x4b,0x13,0x2}};
static const IID id_Web__3 = {0xa0d6df20,0x3b92,0x416d,{0xaa,0xc,0x43,0x7a,0x9c,0x72,0x78,0x57}};
static const IID id_Web__2 = {0x9e8f0cf8,0xe670,0x4b5e,{0xb2,0xbc,0x73,0xe0,0x61,0xe3,0x18,0x4c}};
static const IID id_Web_Base = {0x76eceacb,0x0462,0x4d94,{0xac,0x83,0x42,0x3a,0x67,0x93,0x77,0x5e}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Settings)(Obj*, Obj**);
    HRESULT (WINAPI *get_Source)(Obj*, LPWSTR*);
    HRESULT (WINAPI *Navigate)(Obj*, LPCWSTR);
    HRESULT (WINAPI *NavigateToString)(Obj*, LPCWSTR);
    HRESULT (WINAPI *add_NavigationStarting)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_NavigationStarting)(Obj*, Token);
    HRESULT (WINAPI *add_ContentLoading)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ContentLoading)(Obj*, Token);
    HRESULT (WINAPI *add_SourceChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_SourceChanged)(Obj*, Token);
    HRESULT (WINAPI *add_HistoryChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_HistoryChanged)(Obj*, Token);
    HRESULT (WINAPI *add_NavigationCompleted)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_NavigationCompleted)(Obj*, Token);
    HRESULT (WINAPI *add_FrameNavigationStarting)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_FrameNavigationStarting)(Obj*, Token);
    HRESULT (WINAPI *add_FrameNavigationCompleted)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_FrameNavigationCompleted)(Obj*, Token);
    HRESULT (WINAPI *add_ScriptDialogOpening)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ScriptDialogOpening)(Obj*, Token);
    HRESULT (WINAPI *add_PermissionRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_PermissionRequested)(Obj*, Token);
    HRESULT (WINAPI *add_ProcessFailed)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ProcessFailed)(Obj*, Token);
    HRESULT (WINAPI *AddScriptToExecuteOnDocumentCreated)(Obj*, LPCWSTR, Handler*);
    HRESULT (WINAPI *RemoveScriptToExecuteOnDocumentCreated)(Obj*, LPCWSTR);
    HRESULT (WINAPI *ExecuteScript)(Obj*, LPCWSTR, Handler*);
    HRESULT (WINAPI *CapturePreview)(Obj*, int, IStream*, Handler*);
    HRESULT (WINAPI *Reload)(Obj*);
    HRESULT (WINAPI *PostWebMessageAsJson)(Obj*, LPCWSTR);
    HRESULT (WINAPI *PostWebMessageAsString)(Obj*, LPCWSTR);
    HRESULT (WINAPI *add_WebMessageReceived)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_WebMessageReceived)(Obj*, Token);
    HRESULT (WINAPI *CallDevToolsProtocolMethod)(Obj*, LPCWSTR, LPCWSTR, Handler*);
    HRESULT (WINAPI *get_BrowserProcessId)(Obj*, UINT32*);
    HRESULT (WINAPI *get_CanGoBack)(Obj*, BOOL*);
    HRESULT (WINAPI *get_CanGoForward)(Obj*, BOOL*);
    HRESULT (WINAPI *GoBack)(Obj*);
    HRESULT (WINAPI *GoForward)(Obj*);
    HRESULT (WINAPI *GetDevToolsProtocolEventReceiver)(Obj*, LPCWSTR, Obj**);
    HRESULT (WINAPI *Stop)(Obj*);
    HRESULT (WINAPI *add_NewWindowRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_NewWindowRequested)(Obj*, Token);
    HRESULT (WINAPI *add_DocumentTitleChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_DocumentTitleChanged)(Obj*, Token);
    HRESULT (WINAPI *get_DocumentTitle)(Obj*, LPWSTR*);
    HRESULT (WINAPI *AddHostObjectToScript)(Obj*, LPCWSTR, VARIANT*);
    HRESULT (WINAPI *RemoveHostObjectFromScript)(Obj*, LPCWSTR);
    HRESULT (WINAPI *OpenDevToolsWindow)(Obj*);
    HRESULT (WINAPI *add_ContainsFullScreenElementChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ContainsFullScreenElementChanged)(Obj*, Token);
    HRESULT (WINAPI *get_ContainsFullScreenElement)(Obj*, BOOL*);
    HRESULT (WINAPI *add_WebResourceRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_WebResourceRequested)(Obj*, Token);
    HRESULT (WINAPI *AddWebResourceRequestedFilter)(Obj*, LPCWSTR, int);
    HRESULT (WINAPI *RemoveWebResourceRequestedFilter)(Obj*, LPCWSTR, int);
    HRESULT (WINAPI *add_WindowCloseRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_WindowCloseRequested)(Obj*, Token);
    HRESULT (WINAPI *add_WebResourceResponseReceived)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_WebResourceResponseReceived)(Obj*, Token);
    HRESULT (WINAPI *NavigateWithWebResourceRequest)(Obj*, Obj*);
    HRESULT (WINAPI *add_DOMContentLoaded)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_DOMContentLoaded)(Obj*, Token);
    HRESULT (WINAPI *get_CookieManager)(Obj*, Obj**);
    HRESULT (WINAPI *get_Environment)(Obj*, Obj**);
    HRESULT (WINAPI *TrySuspend)(Obj*, Handler*);
    HRESULT (WINAPI *Resume)(Obj*);
    HRESULT (WINAPI *get_IsSuspended)(Obj*, BOOL*);
    HRESULT (WINAPI *SetVirtualHostNameToFolderMapping)(Obj*, LPCWSTR, LPCWSTR, int);
    HRESULT (WINAPI *ClearVirtualHostNameToFolderMapping)(Obj*, LPCWSTR);
    HRESULT (WINAPI *add_FrameCreated)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_FrameCreated)(Obj*, Token);
    HRESULT (WINAPI *add_DownloadStarting)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_DownloadStarting)(Obj*, Token);
    HRESULT (WINAPI *add_ClientCertificateRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ClientCertificateRequested)(Obj*, Token);
    HRESULT (WINAPI *OpenTaskManagerWindow)(Obj*);
    HRESULT (WINAPI *PrintToPdf)(Obj*, LPCWSTR, Obj*, Handler*);
    HRESULT (WINAPI *add_IsMutedChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_IsMutedChanged)(Obj*, Token);
    HRESULT (WINAPI *get_IsMuted)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsMuted)(Obj*, BOOL);
    HRESULT (WINAPI *add_IsDocumentPlayingAudioChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_IsDocumentPlayingAudioChanged)(Obj*, Token);
    HRESULT (WINAPI *get_IsDocumentPlayingAudio)(Obj*, BOOL*);
    HRESULT (WINAPI *add_IsDefaultDownloadDialogOpenChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_IsDefaultDownloadDialogOpenChanged)(Obj*, Token);
    HRESULT (WINAPI *get_IsDefaultDownloadDialogOpen)(Obj*, BOOL*);
    HRESULT (WINAPI *OpenDefaultDownloadDialog)(Obj*);
    HRESULT (WINAPI *CloseDefaultDownloadDialog)(Obj*);
    HRESULT (WINAPI *get_DefaultDownloadDialogCornerAlignment)(Obj*, int*);
    HRESULT (WINAPI *put_DefaultDownloadDialogCornerAlignment)(Obj*, int);
    HRESULT (WINAPI *get_DefaultDownloadDialogMargin)(Obj*, POINT*);
    HRESULT (WINAPI *put_DefaultDownloadDialogMargin)(Obj*, POINT);
    HRESULT (WINAPI *add_BasicAuthenticationRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_BasicAuthenticationRequested)(Obj*, Token);
    HRESULT (WINAPI *CallDevToolsProtocolMethodForSession)(Obj*, LPCWSTR, LPCWSTR, LPCWSTR, Handler*);
    HRESULT (WINAPI *add_ContextMenuRequested)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ContextMenuRequested)(Obj*, Token);
    HRESULT (WINAPI *add_StatusBarTextChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_StatusBarTextChanged)(Obj*, Token);
    HRESULT (WINAPI *get_StatusBarText)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_Profile)(Obj*, Obj**);
    HRESULT (WINAPI *add_ServerCertificateErrorDetected)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_ServerCertificateErrorDetected)(Obj*, Token);
    HRESULT (WINAPI *ClearServerCertificateErrorActions)(Obj*, Handler*);
} WebTable;
static const IID id_Settings_Settings = {0xe562e4f0,0xd7fa,0x43ac,{0x8d,0x71,0xc0,0x51,0x50,0x49,0x9f,0x0}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_IsScriptEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsScriptEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_IsWebMessageEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsWebMessageEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_AreDefaultScriptDialogsEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_AreDefaultScriptDialogsEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_IsStatusBarEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsStatusBarEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_AreDevToolsEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_AreDevToolsEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_AreDefaultContextMenusEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_AreDefaultContextMenusEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_AreHostObjectsAllowed)(Obj*, BOOL*);
    HRESULT (WINAPI *put_AreHostObjectsAllowed)(Obj*, BOOL);
    HRESULT (WINAPI *get_IsZoomControlEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsZoomControlEnabled)(Obj*, BOOL);
    HRESULT (WINAPI *get_IsBuiltInErrorPageEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsBuiltInErrorPageEnabled)(Obj*, BOOL);
} SettingsTable;
static const IID id_Failure_ProcessFailedEventArgs = {0x8155a9a4,0x1474,0x4a86,{0x8c,0xae,0x15,0x1b,0xf,0xa6,0xb8,0xca}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_ProcessFailedKind)(Obj*, int*);
} FailureTable;
static const IID id_Dialog_ScriptDialogOpeningEventArgs = {0x7390bb70,0xabe0,0x4843,{0x95,0x29,0xf1,0x43,0xb3,0x1b,0x3,0xd6}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_Kind)(Obj*, int*);
    HRESULT (WINAPI *get_Message)(Obj*, LPWSTR*);
    HRESULT (WINAPI *Accept)(Obj*);
    HRESULT (WINAPI *get_DefaultText)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_ResultText)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_ResultText)(Obj*, LPCWSTR);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
} DialogTable;
static const IID id_CertificateError_ServerCertificateErrorDetectedEventArgs = {0x012193ed,0x7c13,0x48ff,{0x96,0x9d,0xa8,0x4c,0x1f,0x43,0x2a,0x14}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_ErrorStatus)(Obj*, int*);
    HRESULT (WINAPI *get_RequestUri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_ServerCertificate)(Obj*, Obj**);
    HRESULT (WINAPI *get_Action)(Obj*, int*);
    HRESULT (WINAPI *put_Action)(Obj*, int);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
} CertificateErrorTable;
static const IID id_Deferred_Deferral = {0xc10e7f7b,0xb585,0x46f0,{0xa6,0x23,0x8b,0xef,0xbf,0x3e,0x4e,0xe0}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *Complete)(Obj*);
} DeferredTable;
static const IID id_Operation_DownloadOperation = {0x3d6b6cf2,0xafe1,0x44c7,{0xa9,0x95,0xc6,0x51,0x17,0x71,0x43,0x36}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *add_BytesReceivedChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_BytesReceivedChanged)(Obj*, Token);
    HRESULT (WINAPI *add_EstimatedEndTimeChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_EstimatedEndTimeChanged)(Obj*, Token);
    HRESULT (WINAPI *add_StateChanged)(Obj*, Handler*, Token*);
    HRESULT (WINAPI *remove_StateChanged)(Obj*, Token);
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_ContentDisposition)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_MimeType)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_TotalBytesToReceive)(Obj*, INT64*);
    HRESULT (WINAPI *get_BytesReceived)(Obj*, INT64*);
    HRESULT (WINAPI *get_EstimatedEndTime)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_ResultFilePath)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_State)(Obj*, int*);
    HRESULT (WINAPI *get_InterruptReason)(Obj*, int*);
    HRESULT (WINAPI *Cancel)(Obj*);
    HRESULT (WINAPI *Pause)(Obj*);
    HRESULT (WINAPI *Resume)(Obj*);
    HRESULT (WINAPI *get_CanResume)(Obj*, BOOL*);
} OperationTable;
static const IID id_OptionsArg_EnvironmentOptions = {0x2fde08a8,0x1e9a,0x4766,{0x8c,0x5,0x95,0xa9,0xce,0xb9,0xd1,0xc5}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_AdditionalBrowserArguments)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_AdditionalBrowserArguments)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_Language)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_Language)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_TargetCompatibleBrowserVersion)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_TargetCompatibleBrowserVersion)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_AllowSingleSignOnUsingOSPrimaryAccount)(Obj*, BOOL*);
    HRESULT (WINAPI *put_AllowSingleSignOnUsingOSPrimaryAccount)(Obj*, BOOL);
} OptionsArgTable;
static const IID id_Dom_DOMContentLoadedEventArgs = {0x16b1e21a,0xc503,0x44f2,{0x84,0xc9,0x70,0xab,0xa5,0x3,0x12,0x83}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_NavigationId)(Obj*, UINT64*);
} DomTable;
static const IID id_Move_MoveFocusRequestedEventArgs = {0x2d6aa13b,0x3839,0x4a15,{0x92,0xfc,0xd8,0x8b,0x3c,0xd,0x9c,0x9d}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Reason)(Obj*, int*);
    HRESULT (WINAPI *get_Handled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_Handled)(Obj*, BOOL);
} MoveTable;
static const IID id_Start_NavigationStartingEventArgs = {0x5b495469,0xe119,0x438a,{0x9b,0x18,0x76,0x4,0xf2,0x5f,0x2e,0x49}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_IsUserInitiated)(Obj*, BOOL*);
    HRESULT (WINAPI *get_IsRedirected)(Obj*, BOOL*);
    HRESULT (WINAPI *get_RequestHeaders)(Obj*, Obj**);
    HRESULT (WINAPI *get_Cancel)(Obj*, BOOL*);
    HRESULT (WINAPI *put_Cancel)(Obj*, BOOL);
    HRESULT (WINAPI *get_NavigationId)(Obj*, UINT64*);
} StartTable;
static const IID id_Done_NavigationCompletedEventArgs = {0x30d68b7d,0x20d9,0x4752,{0xa9,0xca,0xec,0x84,0x48,0xfb,0xb5,0xc1}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_IsSuccess)(Obj*, BOOL*);
    HRESULT (WINAPI *get_WebErrorStatus)(Obj*, int*);
    HRESULT (WINAPI *get_NavigationId)(Obj*, UINT64*);
} DoneTable;
static const IID id_Load_ContentLoadingEventArgs = {0x0c8a1275,0x9b6b,0x4901,{0x87,0xad,0x70,0xdf,0x25,0xba,0xfa,0x6e}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_IsErrorPage)(Obj*, BOOL*);
    HRESULT (WINAPI *get_NavigationId)(Obj*, UINT64*);
} LoadTable;
static const IID id_Change_SourceChangedEventArgs = {0x31e0e545,0x1dba,0x4266,{0x89,0x14,0xf6,0x38,0x48,0xa1,0xf7,0xd7}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_IsNewDocument)(Obj*, BOOL*);
} ChangeTable;
static const IID id_Message_WebMessageReceivedEventArgs = {0x0f99a40c,0xe962,0x4207,{0x9e,0x92,0xe3,0xd5,0x42,0xef,0xf8,0x49}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Source)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_WebMessageAsJson)(Obj*, LPWSTR*);
    HRESULT (WINAPI *TryGetWebMessageAsString)(Obj*, LPWSTR*);
} MessageTable;
static const IID id_Popup_NewWindowRequestedEventArgs = {0x34acb11c,0xfc37,0x4418,{0x91,0x32,0xf9,0xc2,0x1d,0x1e,0xaf,0xb9}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_NewWindow)(Obj*, Obj*);
    HRESULT (WINAPI *get_NewWindow)(Obj*, Obj**);
    HRESULT (WINAPI *put_Handled)(Obj*, BOOL);
    HRESULT (WINAPI *get_Handled)(Obj*, BOOL*);
    HRESULT (WINAPI *get_IsUserInitiated)(Obj*, BOOL*);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
    HRESULT (WINAPI *get_WindowFeatures)(Obj*, Obj**);
} PopupTable;
static const IID id_Permission_PermissionRequestedEventArgs = {0x973ae2ef,0xff18,0x4894,{0x8f,0xb2,0x3c,0x75,0x8f,0x4,0x68,0x10}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_PermissionKind)(Obj*, int*);
    HRESULT (WINAPI *get_IsUserInitiated)(Obj*, BOOL*);
    HRESULT (WINAPI *get_State)(Obj*, int*);
    HRESULT (WINAPI *put_State)(Obj*, int);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
} PermissionTable;
static const IID id_Download_DownloadStartingEventArgs = {0xe99bbe21,0x43e9,0x4544,{0xa7,0x32,0x28,0x27,0x64,0xea,0xfa,0x60}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_DownloadOperation)(Obj*, Obj**);
    HRESULT (WINAPI *get_Cancel)(Obj*, BOOL*);
    HRESULT (WINAPI *put_Cancel)(Obj*, BOOL);
    HRESULT (WINAPI *get_ResultFilePath)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_ResultFilePath)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_Handled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_Handled)(Obj*, BOOL);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
} DownloadTable;
static const IID id_Resource_WebResourceRequestedEventArgs = {0x453e667f,0x12c7,0x49d4,{0xbe,0x6d,0xdd,0xbe,0x79,0x56,0xf5,0x7a}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Request)(Obj*, Obj**);
    HRESULT (WINAPI *get_Response)(Obj*, Obj**);
    HRESULT (WINAPI *put_Response)(Obj*, Obj*);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
    HRESULT (WINAPI *get_ResourceContext)(Obj*, int*);
} ResourceTable;
static const IID id_Request_WebResourceRequest = {0x97055cd4,0x512c,0x4264,{0x8b,0x5f,0xe3,0xf4,0x46,0xce,0xa6,0xa5}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Uri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_Uri)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_Method)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_Method)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_Content)(Obj*, IStream**);
    HRESULT (WINAPI *put_Content)(Obj*, IStream*);
    HRESULT (WINAPI *get_Headers)(Obj*, Obj**);
} RequestTable;
static const IID id_Headers_HttpRequestHeaders = {0xe86cac0e,0x5523,0x465c,{0xb5,0x36,0x8f,0xb9,0xfc,0x8c,0x8c,0x60}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *GetHeader)(Obj*, LPCWSTR, LPWSTR*);
    HRESULT (WINAPI *GetHeaders)(Obj*, LPCWSTR, Obj**);
    HRESULT (WINAPI *Contains)(Obj*, LPCWSTR, BOOL*);
    HRESULT (WINAPI *SetHeader)(Obj*, LPCWSTR, LPCWSTR);
    HRESULT (WINAPI *RemoveHeader)(Obj*, LPCWSTR);
    HRESULT (WINAPI *GetIterator)(Obj*, Obj**);
} HeadersTable;
static const IID id_ReplyHeaders_HttpResponseHeaders = {0x03c5ff5a,0x9b45,0x4a88,{0x88,0x1c,0x89,0xa9,0xf3,0x28,0x61,0x9c}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *AppendHeader)(Obj*, LPCWSTR, LPCWSTR);
    HRESULT (WINAPI *Contains)(Obj*, LPCWSTR, BOOL*);
    HRESULT (WINAPI *GetHeader)(Obj*, LPCWSTR, LPWSTR*);
    HRESULT (WINAPI *GetHeaders)(Obj*, LPCWSTR, Obj**);
    HRESULT (WINAPI *GetIterator)(Obj*, Obj**);
} ReplyHeadersTable;
static const IID id_Iterator_HttpHeadersCollectionIterator = {0x0702fc30,0xf43b,0x47bb,{0xab,0x52,0xa4,0x2c,0xb5,0x52,0xad,0x9f}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *GetCurrentHeader)(Obj*, LPWSTR*, LPWSTR*);
    HRESULT (WINAPI *get_HasCurrentHeader)(Obj*, BOOL*);
    HRESULT (WINAPI *MoveNext)(Obj*, BOOL*);
} IteratorTable;
static const IID id_Reply_WebResourceResponse = {0xaafcc94f,0xfa27,0x48fd,{0x97,0xdf,0x83,0xe,0xf7,0x5a,0xae,0xc9}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Content)(Obj*, IStream**);
    HRESULT (WINAPI *put_Content)(Obj*, IStream*);
    HRESULT (WINAPI *get_Headers)(Obj*, Obj**);
    HRESULT (WINAPI *get_StatusCode)(Obj*, int*);
    HRESULT (WINAPI *put_StatusCode)(Obj*, int);
    HRESULT (WINAPI *get_ReasonPhrase)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_ReasonPhrase)(Obj*, LPCWSTR);
} ReplyTable;
static const IID id_Receipt_WebResourceResponseReceivedEventArgs = {0xd1db483d,0x6796,0x4b8b,{0x80,0xfc,0x13,0x71,0x2b,0xb7,0x16,0xf4}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Request)(Obj*, Obj**);
    HRESULT (WINAPI *get_Response)(Obj*, Obj**);
} ReceiptTable;
static const IID id_ReplyView_WebResourceResponseView = {0x79701053,0x7759,0x4162,{0x8f,0x7d,0xf1,0xb3,0xf0,0x84,0x92,0x8d}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Headers)(Obj*, Obj**);
    HRESULT (WINAPI *get_StatusCode)(Obj*, int*);
    HRESULT (WINAPI *get_ReasonPhrase)(Obj*, LPWSTR*);
    HRESULT (WINAPI *GetContent)(Obj*, Handler*);
} ReplyViewTable;
static const IID id_Features_WindowFeatures = {0x5eaf559f,0xb46e,0x4397,{0x88,0x60,0xe4,0x22,0xf2,0x87,0xff,0x1e}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_HasPosition)(Obj*, BOOL*);
    HRESULT (WINAPI *get_HasSize)(Obj*, BOOL*);
    HRESULT (WINAPI *get_Left)(Obj*, UINT32*);
    HRESULT (WINAPI *get_Top)(Obj*, UINT32*);
    HRESULT (WINAPI *get_Height)(Obj*, UINT32*);
    HRESULT (WINAPI *get_Width)(Obj*, UINT32*);
    HRESULT (WINAPI *get_ShouldDisplayMenuBar)(Obj*, BOOL*);
    HRESULT (WINAPI *get_ShouldDisplayStatus)(Obj*, BOOL*);
    HRESULT (WINAPI *get_ShouldDisplayToolbar)(Obj*, BOOL*);
    HRESULT (WINAPI *get_ShouldDisplayScrollBars)(Obj*, BOOL*);
} FeaturesTable;
static const IID id_Menu_ContextMenuRequestedEventArgs = {0xa1d309ee,0xc03f,0x11eb,{0x85,0x29,0x2,0x42,0xac,0x13,0x0,0x3}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_MenuItems)(Obj*, Obj**);
    HRESULT (WINAPI *get_ContextMenuTarget)(Obj*, Obj**);
    HRESULT (WINAPI *get_Location)(Obj*, POINT*);
    HRESULT (WINAPI *put_SelectedCommandId)(Obj*, INT32);
    HRESULT (WINAPI *get_SelectedCommandId)(Obj*, INT32*);
    HRESULT (WINAPI *put_Handled)(Obj*, BOOL);
    HRESULT (WINAPI *get_Handled)(Obj*, BOOL*);
    HRESULT (WINAPI *GetDeferral)(Obj*, Obj**);
} MenuTable;
static const IID id_MenuTarget_ContextMenuTarget = {0xb8611d99,0xeed6,0x4f3f,{0x90,0x2c,0xa1,0x98,0x50,0x2a,0xd4,0x72}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Kind)(Obj*, int*);
    HRESULT (WINAPI *get_IsEditable)(Obj*, BOOL*);
    HRESULT (WINAPI *get_IsRequestedForMainFrame)(Obj*, BOOL*);
    HRESULT (WINAPI *get_PageUri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_FrameUri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_HasLinkUri)(Obj*, BOOL*);
    HRESULT (WINAPI *get_LinkUri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_HasLinkText)(Obj*, BOOL*);
    HRESULT (WINAPI *get_LinkText)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_HasSourceUri)(Obj*, BOOL*);
    HRESULT (WINAPI *get_SourceUri)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_HasSelection)(Obj*, BOOL*);
    HRESULT (WINAPI *get_SelectionText)(Obj*, LPWSTR*);
} MenuTargetTable;
static const IID id_MenuItems_ContextMenuItemCollection = {0xf562a2f5,0xc415,0x45cf,{0xb9,0x9,0xd4,0xb7,0xc1,0xe2,0x76,0xd3}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Count)(Obj*, UINT32*);
    HRESULT (WINAPI *GetValueAtIndex)(Obj*, UINT32, Obj**);
    HRESULT (WINAPI *RemoveValueAtIndex)(Obj*, UINT32);
    HRESULT (WINAPI *InsertValueAtIndex)(Obj*, UINT32, Obj*);
} MenuItemsTable;
static const IID id_Key_AcceleratorKeyPressedEventArgs = {0x9f760f8a,0xfb79,0x42be,{0x99,0x90,0x7b,0x56,0x90,0xf,0xa9,0xc7}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_KeyEventKind)(Obj*, int*);
    HRESULT (WINAPI *get_VirtualKey)(Obj*, UINT*);
    HRESULT (WINAPI *get_KeyEventLParam)(Obj*, INT*);
    HRESULT (WINAPI *get_PhysicalKeyStatus)(Obj*, KeyStatus*);
    HRESULT (WINAPI *get_Handled)(Obj*, BOOL*);
    HRESULT (WINAPI *put_Handled)(Obj*, BOOL);
} KeyTable;
static const IID id_Profile_Profile = {0x79110ad3,0xcd5d,0x4373,{0x8b,0xc3,0xc6,0x6,0x58,0xf1,0x7a,0x5f}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_ProfileName)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_IsInPrivateModeEnabled)(Obj*, BOOL*);
    HRESULT (WINAPI *get_ProfilePath)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_DefaultDownloadFolderPath)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_DefaultDownloadFolderPath)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_PreferredColorScheme)(Obj*, int*);
    HRESULT (WINAPI *put_PreferredColorScheme)(Obj*, int);
} ProfileTable;
static const IID id_Cookies_CookieManager = {0x177cd9e7,0xb6f5,0x451a,{0x94,0xa0,0x5d,0x7a,0x3a,0x4c,0x41,0x41}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *CreateCookie)(Obj*, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, Obj**);
    HRESULT (WINAPI *CopyCookie)(Obj*, Obj*, Obj**);
    HRESULT (WINAPI *GetCookies)(Obj*, LPCWSTR, Handler*);
    HRESULT (WINAPI *AddOrUpdateCookie)(Obj*, Obj*);
    HRESULT (WINAPI *DeleteCookie)(Obj*, Obj*);
    HRESULT (WINAPI *DeleteCookies)(Obj*, LPCWSTR, LPCWSTR);
    HRESULT (WINAPI *DeleteCookiesWithDomainAndPath)(Obj*, LPCWSTR, LPCWSTR, LPCWSTR);
    HRESULT (WINAPI *DeleteAllCookies)(Obj*);
} CookiesTable;
static const IID id_List_CookieList = {0xf7f6f714,0x5d2a,0x43c6,{0x95,0x3,0x34,0x6e,0xce,0x2,0xd1,0x86}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Count)(Obj*, UINT32*);
    HRESULT (WINAPI *GetValueAtIndex)(Obj*, UINT32, Obj**);
} ListTable;
static const IID id_Cookie_Cookie = {0xad26d6be,0x1486,0x43e6,{0xbf,0x87,0xa2,0x3,0x40,0x6,0xca,0x21}};
typedef struct { UNKNOWN;
    HRESULT (WINAPI *get_Name)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_Value)(Obj*, LPWSTR*);
    HRESULT (WINAPI *put_Value)(Obj*, LPCWSTR);
    HRESULT (WINAPI *get_Domain)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_Path)(Obj*, LPWSTR*);
    HRESULT (WINAPI *get_Expires)(Obj*, double*);
    HRESULT (WINAPI *put_Expires)(Obj*, double);
    HRESULT (WINAPI *get_IsHttpOnly)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsHttpOnly)(Obj*, BOOL);
    HRESULT (WINAPI *get_SameSite)(Obj*, int*);
    HRESULT (WINAPI *put_SameSite)(Obj*, int);
    HRESULT (WINAPI *get_IsSecure)(Obj*, BOOL*);
    HRESULT (WINAPI *put_IsSecure)(Obj*, BOOL);
    HRESULT (WINAPI *get_IsSession)(Obj*, BOOL*);
} CookieTable;
#else
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-parameter"
static HRESULT WINAPI missing0(Obj* a0, Handler* a1, Token* a2) { if (!a2) return E_POINTER; *a2=(Token){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing1(Obj* a0, Token a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing2(Obj* a0, LPCWSTR a1, LPCWSTR a2, Handler* a3) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing3(Obj* a0, UINT32* a1) { if (!a1) return E_POINTER; *a1=(UINT32){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing4(Obj* a0, LPCWSTR a1, Obj** a2) { if (!a2) return E_POINTER; *a2=(Obj*){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing5(Obj* a0) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing6(Obj* a0, Handler* a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing7(Obj* a0, BOOL* a1) { if (!a1) return E_POINTER; *a1=(BOOL){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing8(Obj* a0, BOOL a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing9(Obj* a0, int* a1) { if (!a1) return E_POINTER; *a1=(int){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing10(Obj* a0, int a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing11(Obj* a0, POINT* a1) { if (!a1) return E_POINTER; *a1=(POINT){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing12(Obj* a0, POINT a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing13(Obj* a0, LPCWSTR a1, LPCWSTR a2, LPCWSTR a3, Handler* a4) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing14(Obj* a0, LPWSTR* a1) { if (!a1) return E_POINTER; *a1=(LPWSTR){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing15(Obj* a0, Obj** a1) { if (!a1) return E_POINTER; *a1=(Obj*){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing16(Obj* a0, LPCWSTR a1) { CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing17(Obj* a0, INT* a1) { if (!a1) return E_POINTER; *a1=(INT){0}; CHECK(a0); return E_NOTIMPL; }
static HRESULT WINAPI missing18(Obj* a0, KeyStatus* a1) { if (!a1) return E_POINTER; *a1=(KeyStatus){0}; CHECK(a0); return E_NOTIMPL; }
#pragma GCC diagnostic pop
static const EnvTable vt_Env = { query, retain, release,
    .CreateCoreWebView2Controller = Env_CreateCoreWebView2Controller,
    .CreateWebResourceResponse = Env_CreateWebResourceResponse,
    .get_BrowserVersionString = Env_get_BrowserVersionString,
    .add_NewBrowserVersionAvailable = missing0,
    .remove_NewBrowserVersionAvailable = missing1,
    .CreateWebResourceRequest = Env_CreateWebResourceRequest,
};
static const CtlTable vt_Ctl = { query, retain, release,
    .get_IsVisible = Ctl_get_IsVisible,
    .put_IsVisible = Ctl_put_IsVisible,
    .get_Bounds = Ctl_get_Bounds,
    .put_Bounds = Ctl_put_Bounds,
    .get_ZoomFactor = Ctl_get_ZoomFactor,
    .put_ZoomFactor = Ctl_put_ZoomFactor,
    .add_ZoomFactorChanged = Ctl_add_ZoomFactorChanged,
    .remove_ZoomFactorChanged = Ctl_remove_ZoomFactorChanged,
    .SetBoundsAndZoomFactor = Ctl_SetBoundsAndZoomFactor,
    .MoveFocus = Ctl_MoveFocus,
    .add_MoveFocusRequested = Ctl_add_MoveFocusRequested,
    .remove_MoveFocusRequested = Ctl_remove_MoveFocusRequested,
    .add_GotFocus = Ctl_add_GotFocus,
    .remove_GotFocus = Ctl_remove_GotFocus,
    .add_LostFocus = Ctl_add_LostFocus,
    .remove_LostFocus = Ctl_remove_LostFocus,
    .add_AcceleratorKeyPressed = Ctl_add_AcceleratorKeyPressed,
    .remove_AcceleratorKeyPressed = Ctl_remove_AcceleratorKeyPressed,
    .get_ParentWindow = Ctl_get_ParentWindow,
    .put_ParentWindow = Ctl_put_ParentWindow,
    .NotifyParentWindowPositionChanged = Ctl_NotifyParentWindowPositionChanged,
    .Close = Ctl_Close,
    .get_CoreWebView2 = Ctl_get_CoreWebView2,
    .get_DefaultBackgroundColor = Ctl_get_DefaultBackgroundColor,
    .put_DefaultBackgroundColor = Ctl_put_DefaultBackgroundColor,
};
static const WebTable vt_Web = { query, retain, release,
    .get_Settings = Web_get_Settings,
    .get_Source = Web_get_Source,
    .Navigate = Web_Navigate,
    .NavigateToString = Web_NavigateToString,
    .add_NavigationStarting = Web_add_NavigationStarting,
    .remove_NavigationStarting = Web_remove_NavigationStarting,
    .add_ContentLoading = Web_add_ContentLoading,
    .remove_ContentLoading = Web_remove_ContentLoading,
    .add_SourceChanged = Web_add_SourceChanged,
    .remove_SourceChanged = Web_remove_SourceChanged,
    .add_HistoryChanged = Web_add_HistoryChanged,
    .remove_HistoryChanged = Web_remove_HistoryChanged,
    .add_NavigationCompleted = Web_add_NavigationCompleted,
    .remove_NavigationCompleted = Web_remove_NavigationCompleted,
    .add_FrameNavigationStarting = missing0,
    .remove_FrameNavigationStarting = missing1,
    .add_FrameNavigationCompleted = missing0,
    .remove_FrameNavigationCompleted = missing1,
    .add_ScriptDialogOpening = Web_add_ScriptDialogOpening,
    .remove_ScriptDialogOpening = Web_remove_ScriptDialogOpening,
    .add_PermissionRequested = Web_add_PermissionRequested,
    .remove_PermissionRequested = Web_remove_PermissionRequested,
    .add_ProcessFailed = Web_add_ProcessFailed,
    .remove_ProcessFailed = Web_remove_ProcessFailed,
    .AddScriptToExecuteOnDocumentCreated = Web_AddScriptToExecuteOnDocumentCreated,
    .RemoveScriptToExecuteOnDocumentCreated = Web_RemoveScriptToExecuteOnDocumentCreated,
    .ExecuteScript = Web_ExecuteScript,
    .CapturePreview = Web_CapturePreview,
    .Reload = Web_Reload,
    .PostWebMessageAsJson = Web_PostWebMessageAsJson,
    .PostWebMessageAsString = Web_PostWebMessageAsString,
    .add_WebMessageReceived = Web_add_WebMessageReceived,
    .remove_WebMessageReceived = Web_remove_WebMessageReceived,
    .CallDevToolsProtocolMethod = missing2,
    .get_BrowserProcessId = missing3,
    .get_CanGoBack = Web_get_CanGoBack,
    .get_CanGoForward = Web_get_CanGoForward,
    .GoBack = Web_GoBack,
    .GoForward = Web_GoForward,
    .GetDevToolsProtocolEventReceiver = missing4,
    .Stop = Web_Stop,
    .add_NewWindowRequested = Web_add_NewWindowRequested,
    .remove_NewWindowRequested = Web_remove_NewWindowRequested,
    .add_DocumentTitleChanged = Web_add_DocumentTitleChanged,
    .remove_DocumentTitleChanged = Web_remove_DocumentTitleChanged,
    .get_DocumentTitle = Web_get_DocumentTitle,
    .AddHostObjectToScript = Web_AddHostObjectToScript,
    .RemoveHostObjectFromScript = Web_RemoveHostObjectFromScript,
    .OpenDevToolsWindow = missing5,
    .add_ContainsFullScreenElementChanged = Web_add_ContainsFullScreenElementChanged,
    .remove_ContainsFullScreenElementChanged = Web_remove_ContainsFullScreenElementChanged,
    .get_ContainsFullScreenElement = Web_get_ContainsFullScreenElement,
    .add_WebResourceRequested = Web_add_WebResourceRequested,
    .remove_WebResourceRequested = Web_remove_WebResourceRequested,
    .AddWebResourceRequestedFilter = Web_AddWebResourceRequestedFilter,
    .RemoveWebResourceRequestedFilter = Web_RemoveWebResourceRequestedFilter,
    .add_WindowCloseRequested = Web_add_WindowCloseRequested,
    .remove_WindowCloseRequested = Web_remove_WindowCloseRequested,
    .add_WebResourceResponseReceived = Web_add_WebResourceResponseReceived,
    .remove_WebResourceResponseReceived = Web_remove_WebResourceResponseReceived,
    .NavigateWithWebResourceRequest = Web_NavigateWithWebResourceRequest,
    .add_DOMContentLoaded = Web_add_DOMContentLoaded,
    .remove_DOMContentLoaded = Web_remove_DOMContentLoaded,
    .get_CookieManager = Web_get_CookieManager,
    .get_Environment = Web_get_Environment,
    .TrySuspend = missing6,
    .Resume = missing5,
    .get_IsSuspended = missing7,
    .SetVirtualHostNameToFolderMapping = Web_SetVirtualHostNameToFolderMapping,
    .ClearVirtualHostNameToFolderMapping = Web_ClearVirtualHostNameToFolderMapping,
    .add_FrameCreated = missing0,
    .remove_FrameCreated = missing1,
    .add_DownloadStarting = Web_add_DownloadStarting,
    .remove_DownloadStarting = Web_remove_DownloadStarting,
    .add_ClientCertificateRequested = missing0,
    .remove_ClientCertificateRequested = missing1,
    .OpenTaskManagerWindow = missing5,
    .PrintToPdf = Web_PrintToPdf,
    .add_IsMutedChanged = missing0,
    .remove_IsMutedChanged = missing1,
    .get_IsMuted = missing7,
    .put_IsMuted = missing8,
    .add_IsDocumentPlayingAudioChanged = missing0,
    .remove_IsDocumentPlayingAudioChanged = missing1,
    .get_IsDocumentPlayingAudio = missing7,
    .add_IsDefaultDownloadDialogOpenChanged = missing0,
    .remove_IsDefaultDownloadDialogOpenChanged = missing1,
    .get_IsDefaultDownloadDialogOpen = missing7,
    .OpenDefaultDownloadDialog = missing5,
    .CloseDefaultDownloadDialog = missing5,
    .get_DefaultDownloadDialogCornerAlignment = missing9,
    .put_DefaultDownloadDialogCornerAlignment = missing10,
    .get_DefaultDownloadDialogMargin = missing11,
    .put_DefaultDownloadDialogMargin = missing12,
    .add_BasicAuthenticationRequested = missing0,
    .remove_BasicAuthenticationRequested = missing1,
    .CallDevToolsProtocolMethodForSession = missing13,
    .add_ContextMenuRequested = Web_add_ContextMenuRequested,
    .remove_ContextMenuRequested = Web_remove_ContextMenuRequested,
    .add_StatusBarTextChanged = missing0,
    .remove_StatusBarTextChanged = missing1,
    .get_StatusBarText = missing14,
    .get_Profile = Web_get_Profile,
    .add_ServerCertificateErrorDetected = Web_add_ServerCertificateErrorDetected,
    .remove_ServerCertificateErrorDetected = Web_remove_ServerCertificateErrorDetected,
    .ClearServerCertificateErrorActions = missing6,
};
static const SettingsTable vt_Settings = { query, retain, release,
    .get_IsScriptEnabled = Settings_get_IsScriptEnabled,
    .put_IsScriptEnabled = Settings_put_IsScriptEnabled,
    .get_IsWebMessageEnabled = Settings_get_IsWebMessageEnabled,
    .put_IsWebMessageEnabled = Settings_put_IsWebMessageEnabled,
    .get_AreDefaultScriptDialogsEnabled = Settings_get_AreDefaultScriptDialogsEnabled,
    .put_AreDefaultScriptDialogsEnabled = Settings_put_AreDefaultScriptDialogsEnabled,
    .get_IsStatusBarEnabled = missing7,
    .put_IsStatusBarEnabled = missing8,
    .get_AreDevToolsEnabled = Settings_get_AreDevToolsEnabled,
    .put_AreDevToolsEnabled = Settings_put_AreDevToolsEnabled,
    .get_AreDefaultContextMenusEnabled = Settings_get_AreDefaultContextMenusEnabled,
    .put_AreDefaultContextMenusEnabled = Settings_put_AreDefaultContextMenusEnabled,
    .get_AreHostObjectsAllowed = Settings_get_AreHostObjectsAllowed,
    .put_AreHostObjectsAllowed = Settings_put_AreHostObjectsAllowed,
    .get_IsZoomControlEnabled = Settings_get_IsZoomControlEnabled,
    .put_IsZoomControlEnabled = Settings_put_IsZoomControlEnabled,
    .get_IsBuiltInErrorPageEnabled = missing7,
    .put_IsBuiltInErrorPageEnabled = missing8,
};
static const FailureTable vt_Failure = { query, retain, release,
    .get_ProcessFailedKind = Failure_get_ProcessFailedKind,
};
static const DialogTable vt_Dialog = { query, retain, release,
    .get_Uri = Dialog_get_Uri,
    .get_Kind = Dialog_get_Kind,
    .get_Message = Dialog_get_Message,
    .Accept = Dialog_Accept,
    .get_DefaultText = Dialog_get_DefaultText,
    .get_ResultText = Dialog_get_ResultText,
    .put_ResultText = Dialog_put_ResultText,
    .GetDeferral = Dialog_GetDeferral,
};
static const CertificateErrorTable vt_CertificateError = { query, retain, release,
    .get_ErrorStatus = CertificateError_get_ErrorStatus,
    .get_RequestUri = CertificateError_get_RequestUri,
    .get_ServerCertificate = missing15,
    .get_Action = CertificateError_get_Action,
    .put_Action = CertificateError_put_Action,
    .GetDeferral = missing15,
};
static const DeferredTable vt_Deferred = { query, retain, release,
    .Complete = Deferred_Complete,
};
static const OperationTable vt_Operation = { query, retain, release,
    .add_BytesReceivedChanged = Operation_add_BytesReceivedChanged,
    .remove_BytesReceivedChanged = Operation_remove_BytesReceivedChanged,
    .add_EstimatedEndTimeChanged = missing0,
    .remove_EstimatedEndTimeChanged = missing1,
    .add_StateChanged = Operation_add_StateChanged,
    .remove_StateChanged = Operation_remove_StateChanged,
    .get_Uri = Operation_get_Uri,
    .get_ContentDisposition = Operation_get_ContentDisposition,
    .get_MimeType = Operation_get_MimeType,
    .get_TotalBytesToReceive = Operation_get_TotalBytesToReceive,
    .get_BytesReceived = Operation_get_BytesReceived,
    .get_EstimatedEndTime = missing14,
    .get_ResultFilePath = Operation_get_ResultFilePath,
    .get_State = Operation_get_State,
    .get_InterruptReason = missing9,
    .Cancel = Operation_Cancel,
    .Pause = missing5,
    .Resume = missing5,
    .get_CanResume = Operation_get_CanResume,
};
static const OptionsArgTable vt_OptionsArg = { query, retain, release,
    .get_AdditionalBrowserArguments = missing14,
    .put_AdditionalBrowserArguments = missing16,
    .get_Language = missing14,
    .put_Language = missing16,
    .get_TargetCompatibleBrowserVersion = missing14,
    .put_TargetCompatibleBrowserVersion = missing16,
    .get_AllowSingleSignOnUsingOSPrimaryAccount = missing7,
    .put_AllowSingleSignOnUsingOSPrimaryAccount = missing8,
};
static const DomTable vt_Dom = { query, retain, release,
    .get_NavigationId = Dom_get_NavigationId,
};
static const MoveTable vt_Move = { query, retain, release,
    .get_Reason = Move_get_Reason,
    .get_Handled = Move_get_Handled,
    .put_Handled = Move_put_Handled,
};
static const StartTable vt_Start = { query, retain, release,
    .get_Uri = Start_get_Uri,
    .get_IsUserInitiated = Start_get_IsUserInitiated,
    .get_IsRedirected = Start_get_IsRedirected,
    .get_RequestHeaders = Start_get_RequestHeaders,
    .get_Cancel = Start_get_Cancel,
    .put_Cancel = Start_put_Cancel,
    .get_NavigationId = Start_get_NavigationId,
};
static const DoneTable vt_Done = { query, retain, release,
    .get_IsSuccess = Done_get_IsSuccess,
    .get_WebErrorStatus = Done_get_WebErrorStatus,
    .get_NavigationId = Done_get_NavigationId,
};
static const LoadTable vt_Load = { query, retain, release,
    .get_IsErrorPage = Load_get_IsErrorPage,
    .get_NavigationId = Load_get_NavigationId,
};
static const ChangeTable vt_Change = { query, retain, release,
    .get_IsNewDocument = Change_get_IsNewDocument,
};
static const MessageTable vt_Message = { query, retain, release,
    .get_Source = Message_get_Source,
    .get_WebMessageAsJson = Message_get_WebMessageAsJson,
    .TryGetWebMessageAsString = Message_TryGetWebMessageAsString,
};
static const PopupTable vt_Popup = { query, retain, release,
    .get_Uri = Popup_get_Uri,
    .put_NewWindow = Popup_put_NewWindow,
    .get_NewWindow = Popup_get_NewWindow,
    .put_Handled = Popup_put_Handled,
    .get_Handled = Popup_get_Handled,
    .get_IsUserInitiated = Popup_get_IsUserInitiated,
    .GetDeferral = Popup_GetDeferral,
    .get_WindowFeatures = Popup_get_WindowFeatures,
};
static const PermissionTable vt_Permission = { query, retain, release,
    .get_Uri = Permission_get_Uri,
    .get_PermissionKind = Permission_get_PermissionKind,
    .get_IsUserInitiated = Permission_get_IsUserInitiated,
    .get_State = Permission_get_State,
    .put_State = Permission_put_State,
    .GetDeferral = Permission_GetDeferral,
};
static const DownloadTable vt_Download = { query, retain, release,
    .get_DownloadOperation = Download_get_DownloadOperation,
    .get_Cancel = Download_get_Cancel,
    .put_Cancel = Download_put_Cancel,
    .get_ResultFilePath = Download_get_ResultFilePath,
    .put_ResultFilePath = Download_put_ResultFilePath,
    .get_Handled = Download_get_Handled,
    .put_Handled = Download_put_Handled,
    .GetDeferral = Download_GetDeferral,
};
static const ResourceTable vt_Resource = { query, retain, release,
    .get_Request = Resource_get_Request,
    .get_Response = Resource_get_Response,
    .put_Response = Resource_put_Response,
    .GetDeferral = Resource_GetDeferral,
    .get_ResourceContext = Resource_get_ResourceContext,
};
static const RequestTable vt_Request = { query, retain, release,
    .get_Uri = Request_get_Uri,
    .put_Uri = Request_put_Uri,
    .get_Method = Request_get_Method,
    .put_Method = Request_put_Method,
    .get_Content = Request_get_Content,
    .put_Content = Request_put_Content,
    .get_Headers = Request_get_Headers,
};
static const HeadersTable vt_Headers = { query, retain, release,
    .GetHeader = Headers_GetHeader,
    .GetHeaders = Headers_GetHeaders,
    .Contains = Headers_Contains,
    .SetHeader = Headers_SetHeader,
    .RemoveHeader = Headers_RemoveHeader,
    .GetIterator = Headers_GetIterator,
};
static const ReplyHeadersTable vt_ReplyHeaders = { query, retain, release,
    .AppendHeader = ReplyHeaders_AppendHeader,
    .Contains = ReplyHeaders_Contains,
    .GetHeader = ReplyHeaders_GetHeader,
    .GetHeaders = ReplyHeaders_GetHeaders,
    .GetIterator = ReplyHeaders_GetIterator,
};
static const IteratorTable vt_Iterator = { query, retain, release,
    .GetCurrentHeader = Iterator_GetCurrentHeader,
    .get_HasCurrentHeader = Iterator_get_HasCurrentHeader,
    .MoveNext = Iterator_MoveNext,
};
static const ReplyTable vt_Reply = { query, retain, release,
    .get_Content = Reply_get_Content,
    .put_Content = Reply_put_Content,
    .get_Headers = Reply_get_Headers,
    .get_StatusCode = Reply_get_StatusCode,
    .put_StatusCode = Reply_put_StatusCode,
    .get_ReasonPhrase = Reply_get_ReasonPhrase,
    .put_ReasonPhrase = Reply_put_ReasonPhrase,
};
static const ReceiptTable vt_Receipt = { query, retain, release,
    .get_Request = Receipt_get_Request,
    .get_Response = Receipt_get_Response,
};
static const ReplyViewTable vt_ReplyView = { query, retain, release,
    .get_Headers = ReplyView_get_Headers,
    .get_StatusCode = ReplyView_get_StatusCode,
    .get_ReasonPhrase = ReplyView_get_ReasonPhrase,
    .GetContent = ReplyView_GetContent,
};
static const FeaturesTable vt_Features = { query, retain, release,
    .get_HasPosition = Features_get_HasPosition,
    .get_HasSize = Features_get_HasSize,
    .get_Left = Features_get_Left,
    .get_Top = Features_get_Top,
    .get_Height = Features_get_Height,
    .get_Width = Features_get_Width,
    .get_ShouldDisplayMenuBar = Features_get_ShouldDisplayMenuBar,
    .get_ShouldDisplayStatus = Features_get_ShouldDisplayStatus,
    .get_ShouldDisplayToolbar = Features_get_ShouldDisplayToolbar,
    .get_ShouldDisplayScrollBars = Features_get_ShouldDisplayScrollBars,
};
static const MenuTable vt_Menu = { query, retain, release,
    .get_MenuItems = Menu_get_MenuItems,
    .get_ContextMenuTarget = Menu_get_ContextMenuTarget,
    .get_Location = Menu_get_Location,
    .put_SelectedCommandId = Menu_put_SelectedCommandId,
    .get_SelectedCommandId = Menu_get_SelectedCommandId,
    .put_Handled = Menu_put_Handled,
    .get_Handled = Menu_get_Handled,
    .GetDeferral = Menu_GetDeferral,
};
static const MenuTargetTable vt_MenuTarget = { query, retain, release,
    .get_Kind = MenuTarget_get_Kind,
    .get_IsEditable = MenuTarget_get_IsEditable,
    .get_IsRequestedForMainFrame = MenuTarget_get_IsRequestedForMainFrame,
    .get_PageUri = MenuTarget_get_PageUri,
    .get_FrameUri = MenuTarget_get_FrameUri,
    .get_HasLinkUri = MenuTarget_get_HasLinkUri,
    .get_LinkUri = MenuTarget_get_LinkUri,
    .get_HasLinkText = MenuTarget_get_HasLinkText,
    .get_LinkText = MenuTarget_get_LinkText,
    .get_HasSourceUri = MenuTarget_get_HasSourceUri,
    .get_SourceUri = MenuTarget_get_SourceUri,
    .get_HasSelection = MenuTarget_get_HasSelection,
    .get_SelectionText = MenuTarget_get_SelectionText,
};
static const MenuItemsTable vt_MenuItems = { query, retain, release,
    .get_Count = MenuItems_get_Count,
    .GetValueAtIndex = MenuItems_GetValueAtIndex,
    .RemoveValueAtIndex = MenuItems_RemoveValueAtIndex,
    .InsertValueAtIndex = MenuItems_InsertValueAtIndex,
};
static const KeyTable vt_Key = { query, retain, release,
    .get_KeyEventKind = Key_get_KeyEventKind,
    .get_VirtualKey = Key_get_VirtualKey,
    .get_KeyEventLParam = missing17,
    .get_PhysicalKeyStatus = missing18,
    .get_Handled = Key_get_Handled,
    .put_Handled = Key_put_Handled,
};
static const ProfileTable vt_Profile = { query, retain, release,
    .get_ProfileName = Profile_get_ProfileName,
    .get_IsInPrivateModeEnabled = Profile_get_IsInPrivateModeEnabled,
    .get_ProfilePath = missing14,
    .get_DefaultDownloadFolderPath = Profile_get_DefaultDownloadFolderPath,
    .put_DefaultDownloadFolderPath = Profile_put_DefaultDownloadFolderPath,
    .get_PreferredColorScheme = missing9,
    .put_PreferredColorScheme = missing10,
};
static const CookiesTable vt_Cookies = { query, retain, release,
    .CreateCookie = Cookies_CreateCookie,
    .CopyCookie = Cookies_CopyCookie,
    .GetCookies = Cookies_GetCookies,
    .AddOrUpdateCookie = Cookies_AddOrUpdateCookie,
    .DeleteCookie = Cookies_DeleteCookie,
    .DeleteCookies = Cookies_DeleteCookies,
    .DeleteCookiesWithDomainAndPath = Cookies_DeleteCookiesWithDomainAndPath,
    .DeleteAllCookies = Cookies_DeleteAllCookies,
};
static const ListTable vt_List = { query, retain, release,
    .get_Count = List_get_Count,
    .GetValueAtIndex = List_GetValueAtIndex,
};
static const CookieTable vt_Cookie = { query, retain, release,
    .get_Name = Cookie_get_Name,
    .get_Value = Cookie_get_Value,
    .put_Value = Cookie_put_Value,
    .get_Domain = Cookie_get_Domain,
    .get_Path = Cookie_get_Path,
    .get_Expires = Cookie_get_Expires,
    .put_Expires = Cookie_put_Expires,
    .get_IsHttpOnly = Cookie_get_IsHttpOnly,
    .put_IsHttpOnly = Cookie_put_IsHttpOnly,
    .get_SameSite = Cookie_get_SameSite,
    .put_SameSite = Cookie_put_SameSite,
    .get_IsSecure = Cookie_get_IsSecure,
    .put_IsSecure = Cookie_put_IsSecure,
    .get_IsSession = Cookie_get_IsSession,
};
static const void *const tables[Kinds] = {
    [Env] = &vt_Env,
    [Ctl] = &vt_Ctl,
    [Web] = &vt_Web,
    [Settings] = &vt_Settings,
    [Failure] = &vt_Failure,
    [Dialog] = &vt_Dialog,
    [CertificateError] = &vt_CertificateError,
    [Deferred] = &vt_Deferred,
    [Operation] = &vt_Operation,
    [OptionsArg] = &vt_OptionsArg,
    [Dom] = &vt_Dom,
    [Move] = &vt_Move,
    [Start] = &vt_Start,
    [Done] = &vt_Done,
    [Load] = &vt_Load,
    [Change] = &vt_Change,
    [Message] = &vt_Message,
    [Popup] = &vt_Popup,
    [Permission] = &vt_Permission,
    [Download] = &vt_Download,
    [Resource] = &vt_Resource,
    [Request] = &vt_Request,
    [Headers] = &vt_Headers,
    [ReplyHeaders] = &vt_ReplyHeaders,
    [Iterator] = &vt_Iterator,
    [Reply] = &vt_Reply,
    [Receipt] = &vt_Receipt,
    [ReplyView] = &vt_ReplyView,
    [Features] = &vt_Features,
    [Menu] = &vt_Menu,
    [MenuTarget] = &vt_MenuTarget,
    [MenuItems] = &vt_MenuItems,
    [Key] = &vt_Key,
    [Profile] = &vt_Profile,
    [Cookies] = &vt_Cookies,
    [List] = &vt_List,
    [Cookie] = &vt_Cookie,
};
static BOOL supports(enum Kind k, REFIID iid) {
    switch (k) {
    case Env:
        if (IsEqualIID(iid, &id_Env_Environment2)) return TRUE;
        if (IsEqualIID(iid, &id_Env_Environment)) return TRUE;
        return FALSE;
    case Ctl:
        if (IsEqualIID(iid, &id_Ctl_Controller2)) return TRUE;
        if (IsEqualIID(iid, &id_Ctl_Controller)) return TRUE;
        return FALSE;
    case Web:
        if (IsEqualIID(iid, &id_Web__14)) return TRUE;
        if (IsEqualIID(iid, &id_Web__13)) return TRUE;
        if (IsEqualIID(iid, &id_Web__12)) return TRUE;
        if (IsEqualIID(iid, &id_Web__11)) return TRUE;
        if (IsEqualIID(iid, &id_Web__10)) return TRUE;
        if (IsEqualIID(iid, &id_Web__9)) return TRUE;
        if (IsEqualIID(iid, &id_Web__8)) return TRUE;
        if (IsEqualIID(iid, &id_Web__7)) return TRUE;
        if (IsEqualIID(iid, &id_Web__6)) return TRUE;
        if (IsEqualIID(iid, &id_Web__5)) return TRUE;
        if (IsEqualIID(iid, &id_Web__4)) return TRUE;
        if (IsEqualIID(iid, &id_Web__3)) return TRUE;
        if (IsEqualIID(iid, &id_Web__2)) return TRUE;
        if (IsEqualIID(iid, &id_Web_Base)) return TRUE;
        return FALSE;
    case Settings:
        if (IsEqualIID(iid, &id_Settings_Settings)) return TRUE;
        return FALSE;
    case Failure:
        if (IsEqualIID(iid, &id_Failure_ProcessFailedEventArgs)) return TRUE;
        return FALSE;
    case Dialog:
        if (IsEqualIID(iid, &id_Dialog_ScriptDialogOpeningEventArgs)) return TRUE;
        return FALSE;
    case CertificateError:
        if (IsEqualIID(iid, &id_CertificateError_ServerCertificateErrorDetectedEventArgs)) return TRUE;
        return FALSE;
    case Deferred:
        if (IsEqualIID(iid, &id_Deferred_Deferral)) return TRUE;
        return FALSE;
    case Operation:
        if (IsEqualIID(iid, &id_Operation_DownloadOperation)) return TRUE;
        return FALSE;
    case OptionsArg:
        if (IsEqualIID(iid, &id_OptionsArg_EnvironmentOptions)) return TRUE;
        return FALSE;
    case Dom:
        if (IsEqualIID(iid, &id_Dom_DOMContentLoadedEventArgs)) return TRUE;
        return FALSE;
    case Move:
        if (IsEqualIID(iid, &id_Move_MoveFocusRequestedEventArgs)) return TRUE;
        return FALSE;
    case Start:
        if (IsEqualIID(iid, &id_Start_NavigationStartingEventArgs)) return TRUE;
        return FALSE;
    case Done:
        if (IsEqualIID(iid, &id_Done_NavigationCompletedEventArgs)) return TRUE;
        return FALSE;
    case Load:
        if (IsEqualIID(iid, &id_Load_ContentLoadingEventArgs)) return TRUE;
        return FALSE;
    case Change:
        if (IsEqualIID(iid, &id_Change_SourceChangedEventArgs)) return TRUE;
        return FALSE;
    case Message:
        if (IsEqualIID(iid, &id_Message_WebMessageReceivedEventArgs)) return TRUE;
        return FALSE;
    case Popup:
        if (IsEqualIID(iid, &id_Popup_NewWindowRequestedEventArgs)) return TRUE;
        return FALSE;
    case Permission:
        if (IsEqualIID(iid, &id_Permission_PermissionRequestedEventArgs)) return TRUE;
        return FALSE;
    case Download:
        if (IsEqualIID(iid, &id_Download_DownloadStartingEventArgs)) return TRUE;
        return FALSE;
    case Resource:
        if (IsEqualIID(iid, &id_Resource_WebResourceRequestedEventArgs)) return TRUE;
        return FALSE;
    case Request:
        if (IsEqualIID(iid, &id_Request_WebResourceRequest)) return TRUE;
        return FALSE;
    case Headers:
        if (IsEqualIID(iid, &id_Headers_HttpRequestHeaders)) return TRUE;
        return FALSE;
    case ReplyHeaders:
        if (IsEqualIID(iid, &id_ReplyHeaders_HttpResponseHeaders)) return TRUE;
        return FALSE;
    case Iterator:
        if (IsEqualIID(iid, &id_Iterator_HttpHeadersCollectionIterator)) return TRUE;
        return FALSE;
    case Reply:
        if (IsEqualIID(iid, &id_Reply_WebResourceResponse)) return TRUE;
        return FALSE;
    case Receipt:
        if (IsEqualIID(iid, &id_Receipt_WebResourceResponseReceivedEventArgs)) return TRUE;
        return FALSE;
    case ReplyView:
        if (IsEqualIID(iid, &id_ReplyView_WebResourceResponseView)) return TRUE;
        return FALSE;
    case Features:
        if (IsEqualIID(iid, &id_Features_WindowFeatures)) return TRUE;
        return FALSE;
    case Menu:
        if (IsEqualIID(iid, &id_Menu_ContextMenuRequestedEventArgs)) return TRUE;
        return FALSE;
    case MenuTarget:
        if (IsEqualIID(iid, &id_MenuTarget_ContextMenuTarget)) return TRUE;
        return FALSE;
    case MenuItems:
        if (IsEqualIID(iid, &id_MenuItems_ContextMenuItemCollection)) return TRUE;
        return FALSE;
    case Key:
        if (IsEqualIID(iid, &id_Key_AcceleratorKeyPressedEventArgs)) return TRUE;
        return FALSE;
    case Profile:
        if (IsEqualIID(iid, &id_Profile_Profile)) return TRUE;
        return FALSE;
    case Cookies:
        if (IsEqualIID(iid, &id_Cookies_CookieManager)) return TRUE;
        return FALSE;
    case List:
        if (IsEqualIID(iid, &id_List_CookieList)) return TRUE;
        return FALSE;
    case Cookie:
        if (IsEqualIID(iid, &id_Cookie_Cookie)) return TRUE;
        return FALSE;
    default: return FALSE;
    }
}
#endif
