# B175 原有 108 个空槽的先后

依据是公开 SDK 各接口说明和使用场景。没有软件样本计数，顺序是对覆盖面的估计。普通网页宿主可能在每次创建时设置选项，接着要知道页面何时能操作、怎样进出焦点。再往后是对页面内容有要求的功能。自管下载浮窗、运行时更新等专用场景放在后面。同一功能的读写或登记撤销放在一起，组内先后没有统计意义。

取上一轮 19 张表中直接指向 missing 的槽，沿用 [接口清单](../../base/tests/webview-abi.py) 的表名。每行从左到右递增。前 20 个第二轮已接线。第三轮又接了 15 个，这轮按下表把余下 73 个分成三档。新增接口和参数表另计，覆盖边界见[实测记录](webview2.md)。

| 第三轮序号 | 接到哪里 |
|---|---|
| 21～22 | 内容进程退出，报告渲染进程退出 |
| 25～28 | 默认脚本对话框开关、登记和撤销事件 |
| 51 | 权限请求延迟答复，仍只拒绝 |
| 54～59 | 两种选择删除、过期时间、SameSite。写入只接 Lax 和 Strict |
| 79、82 | 下载对象的 URI、延迟答复，仍不保存文件 |

## 第四轮的 73 槽

依据公开 SDK 的常规操作次序估计。主文档的导航、脚本、资源应答、下载、右键、新窗口、Cookie、PDF 和缩放排第一档。
脚本、Cookie 和缩放在前三轮已接，本轮重跑。子框架、开发工具协议、下载浮窗分别按场景另列。
下列编号指向后面的完整方法名，[逐槽自检](../../base/tests/webview-order.py)只核接线，[实测和限制](webmore.md)另记。

| 档 | 数量 | 原编号与处理 |
|---|---:|---|
| 一 | 24 | 34～46 主文档请求、改写、应答和通知，47～50 新窗口，68～69 右键，80～81、83～84 下载路径，85 PDF。已接线，功能边界见实测 |
| 二 | 31 | 23～24 错误页，29～33 状态栏，52～53 基本认证，60～65 子框架，66～67 主题，70～71 键盘细节，72～78 音频，86 浏览器进程号，91～94 挂起、恢复和配置路径。答 E_NOTIMPL，输出清零 |
| 三 | 18 | 87～90 开发工具和协议，95～96 客户端证书，97～98 运行时更新，99～107 下载浮窗，108 任务管理器。暂不实现 |

第五轮（[ADR 0403](../adr/0403-webview2-sites.md)）把第二、三档也接了：软件一问到新版接口就照用，登记事件、写设置项答失败，不少程序当场退出。
还空着的只有 76 音频播放状态、88～90 开发工具协议、99 打开下载浮窗、108 任务管理器。接上的里头哪些真生效、哪些只记住值，见[实测和限制](webmore.md)。

客户端证书选择与服务器证书错误是两件事。后者仍只报告系统已拒绝的导航。

## 原表

| 顺序 | 场景 | 接口槽 |
|---|---|---|
| 1～6 | 常规嵌入控件的菜单、调试和缩放开关 | `Settings.put_AreDefaultContextMenusEnabled`、`Settings.get_AreDefaultContextMenusEnabled`、`Settings.put_AreDevToolsEnabled`、`Settings.get_AreDevToolsEnabled`、`Settings.put_IsZoomControlEnabled`、`Settings.get_IsZoomControlEnabled` |
| 7～8 | 读取 DOM 和页面初始化 | `Web.add_DOMContentLoaded`、`Web.remove_DOMContentLoaded` |
| 9～15 | 表单、键盘和切换宿主窗口 | `Ctl.add_GotFocus`、`Ctl.remove_GotFocus`、`Ctl.add_LostFocus`、`Ctl.remove_LostFocus`、`Ctl.add_MoveFocusRequested`、`Ctl.remove_MoveFocusRequested`、`Ctl.put_ParentWindow` |
| 16～18 | 视频或演示页的全屏切换 | `Web.add_ContainsFullScreenElementChanged`、`Web.remove_ContainsFullScreenElementChanged`、`Web.get_ContainsFullScreenElement` |
| 19～20 | 预览缩略图和复制登录会话里的 Cookie | `Web.CapturePreview`、`Cookies.CopyCookie` |
| 21～24 | 浏览器失败恢复和错误页 | `Web.add_ProcessFailed`、`Web.remove_ProcessFailed`、`Settings.put_IsBuiltInErrorPageEnabled`、`Settings.get_IsBuiltInErrorPageEnabled` |
| 25～33 | 页面对话框和状态栏 | `Settings.put_AreDefaultScriptDialogsEnabled`、`Settings.get_AreDefaultScriptDialogsEnabled`、`Web.add_ScriptDialogOpening`、`Web.remove_ScriptDialogOpening`、`Settings.put_IsStatusBarEnabled`、`Settings.get_IsStatusBarEnabled`、`Web.add_StatusBarTextChanged`、`Web.remove_StatusBarTextChanged`、`Web.get_StatusBarText` |
| 34～46 | 本地资源响应、请求头和改写 | `Env.CreateWebResourceResponse`、`Resource.put_Response`、`Resource.get_Response`、`Resource.GetDeferral`、`Request.get_Headers`、`Start.get_RequestHeaders`、`Web.NavigateWithWebResourceRequest`、`Request.put_Uri`、`Request.put_Method`、`Request.get_Content`、`Request.put_Content`、`Web.add_WebResourceResponseReceived`、`Web.remove_WebResourceResponseReceived` |
| 47～53 | 登录弹窗、异步授权 | `Popup.put_NewWindow`、`Popup.get_NewWindow`、`Popup.GetDeferral`、`Popup.get_WindowFeatures`、`Permission.GetDeferral`、`Web.add_BasicAuthenticationRequested`、`Web.remove_BasicAuthenticationRequested` |
| 54～59 | 会话清理、过期和站点策略 | `Cookies.DeleteCookies`、`Cookies.DeleteCookiesWithDomainAndPath`、`Cookie.get_Expires`、`Cookie.put_Expires`、`Cookie.get_SameSite`、`Cookie.put_SameSite` |
| 60～65 | 嵌入框架的导航和创建 | `Web.add_FrameNavigationStarting`、`Web.remove_FrameNavigationStarting`、`Web.add_FrameNavigationCompleted`、`Web.remove_FrameNavigationCompleted`、`Web.add_FrameCreated`、`Web.remove_FrameCreated` |
| 66～71 | 主题、菜单和键盘细节 | `Profile.get_PreferredColorScheme`、`Profile.put_PreferredColorScheme`、`Web.add_ContextMenuRequested`、`Web.remove_ContextMenuRequested`、`Key.get_KeyEventLParam`、`Key.get_PhysicalKeyStatus` |
| 72～78 | 音视频静音和播放状态 | `Web.put_IsMuted`、`Web.get_IsMuted`、`Web.add_IsMutedChanged`、`Web.remove_IsMutedChanged`、`Web.get_IsDocumentPlayingAudio`、`Web.add_IsDocumentPlayingAudioChanged`、`Web.remove_IsDocumentPlayingAudioChanged` |
| 79～84 | 下载接管和保存位置 | `Download.get_DownloadOperation`、`Download.get_ResultFilePath`、`Download.put_ResultFilePath`、`Download.GetDeferral`、`Profile.get_DefaultDownloadFolderPath`、`Profile.put_DefaultDownloadFolderPath` |
| 85～90 | 打印、诊断和开发者工具 | `Web.PrintToPdf`、`Web.get_BrowserProcessId`、`Web.OpenDevToolsWindow`、`Web.CallDevToolsProtocolMethod`、`Web.GetDevToolsProtocolEventReceiver`、`Web.CallDevToolsProtocolMethodForSession` |
| 91～93 | 后台挂起和恢复 | `Web.TrySuspend`、`Web.Resume`、`Web.get_IsSuspended` |
| 94～98 | 配置路径、企业证书和运行时更新 | `Profile.get_ProfilePath`、`Web.add_ClientCertificateRequested`、`Web.remove_ClientCertificateRequested`、`Env.add_NewBrowserVersionAvailable`、`Env.remove_NewBrowserVersionAvailable` |
| 99～107 | 内置下载浮窗的位置和显示 | `Web.OpenDefaultDownloadDialog`、`Web.CloseDefaultDownloadDialog`、`Web.get_IsDefaultDownloadDialogOpen`、`Web.add_IsDefaultDownloadDialogOpenChanged`、`Web.remove_IsDefaultDownloadDialogOpenChanged`、`Web.get_DefaultDownloadDialogCornerAlignment`、`Web.put_DefaultDownloadDialogCornerAlignment`、`Web.get_DefaultDownloadDialogMargin`、`Web.put_DefaultDownloadDialogMargin` |
| 108 | 浏览器任务管理器 | `Web.OpenTaskManagerWindow` |
