# 底座 WebView2 探路（B175）

第四轮见[剩余接口的分档和替身结果](webmore.md)。下文记录前三轮，主文档资源拦截、菜单、下载、新窗口和 PDF 以第四轮为准。

2026-12-27。[ADR 0351](../adr/0351-webview2.md)。**前一轮两种位数的 COM 替身通过，本轮只在本机替身上运行，真网页待外测。** 只替换动态装入的 WebView2Loader.dll。上轮外测在文件页标题断言停下。此前沙盒内真引擎未到首次导航，尚未验实际软件。

## 复查（2026-12-27）

依据 [SDK 线程模型](https://learn.microsoft.com/microsoft-edge/webview2/concepts/threading-model)、Controller.Close、
GetDeferral、[苹果的非持久存储](https://developer.apple.com/documentation/webkit/wkwebsitedatastore/nonpersistent())
和 WKScriptMessageHandlerWithReply。原来最后一个视图关闭后，进程字典还留着旧存储。
现在只在同一进程、同一规范化目录的视图同时打开时共用。关闭最后一份先撤去入口，再取消请求。
旧的异步操作可能稍后才放掉对象。没有借用 Safari 默认库，没有本机监听端口、口令或信任挑战委托。
文件和虚拟主机走 WKURLSchemeHandler，宿主对象只调登记的 IDispatch，宿主自己提供的方法和消息处理器仍要自己决定能读哪些文件。

按 SDK 的异步完成约定，脚本、预览、Cookie 查询接单时预留完成位置，否则消息填满队列会让宿主一直等。
取出事件不一定完成了决定，等答复的请求另限 512 个。内容进程退出也要撤销待答请求。
[版本查询和环境创建](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/webview2-idl)通过 ExtEscape 问底座。
只查版本看库文件和已知装载结果，创建环境才在主线程试装。缺库答 `80070002`，父窗口无处挂视图仍是控制器创建失败。
登记表的 pv 仍然是兼容号。普通程序的键盘、缩放和截图路径只看 API.get()，未添加线程，未重测装库数。

在仓库根目录设好本轮的编译变量、无头开关和独立的 KEAINIE_HOME 后运行
`nice make -j 4 -C target-cx -f "$PWD/base/tests/webview.mk" root="$PWD" state`。
[委托替身](../../base/tests/webview-state.m)不建网页。下列是改前、改后节选，最后三行来自另搭的临时 Win32 调用替身，线程号和窗口都是模拟的。

```text
失败 48 !stores[@"a"] && stores[@"b"]==b
失败 61 cancelled==3
失败 93 s.events.count==510
失败 74 denied==1 && s.choices.count==512
会话、消息开关、证书失败、进程退出、延迟答复、坏 JSON、长度和队列上限通过
无后端，版本查询 80070002
无后端，环境创建 80070002
回调 1 次，处理器引用 0，失败 0
```

两种位数的 DLL、[探针](../../base/tests/webview.c)编过。缺 cx-things/rt、WebView2.idl，没跑两种位数的底座。
离线 Cargo 缺 `libc`。独立 Rust 替身只核了是否试装库。
未验真实窗口销毁时序、WebKit 清理时机、实际 TLS 或网页。父窗口销毁后没有主动 Close，能否重新挂到新窗口，留给真 Windows。

## 核对过什么

按公开 SDK 的 WebView2.idl 展开继承、属性和按值参数，再对 WebView2.h 的接口顺序。原有 108 个空槽按预计使用面[逐项排序](webview2-order.md)，前两轮接了 20 个，这轮接了 15 个。Web 扩到 _14，新增进程失败、对话框、证书错误、延迟答复、下载操作和环境选项的接口声明。合计 27 张表、288 个业务槽，含读取宿主选项所需的表。接口数不代表功能通过数。补丁 0460～0469 未用。

第三轮实测节选如下。替身把换页清空、同值重报、延迟对话框和证书失败排入 STA。它不装 WebKit，不访问站点，预览流只写测试字节。启动检查仍为 48 份，未跑全仓检查。

```text
$ python3 -I base/tests/webview.py
IDL 一致，27 张表，288 个业务槽
nice: setpriority: Operation not permitted
    Finished `dev` profile [unoptimized] target(s) in 18.09s
start 64
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
start 装了 48 份
fake 64
loader registry version compare
ExtEscape probe
STA async controller parent bounds zoom color settings
fake key popup permission download close-request
cancel completed 14
html local script 42 host-ok message ping json
file disk title DOM preview stream
mapped source loading history resource completed
settings profile cookie value
fake reload back forward stop
fake dialog deferral certificate denied
close refs 0
fake 32
loader registry version compare
ExtEscape probe
STA async controller parent bounds zoom color settings
fake key popup permission download close-request
cancel completed 14
html local script 42 host-ok message ping json
file disk title DOM preview stream
mapped source loading history resource completed
settings profile cookie value
fake reload back forward stop
fake dialog deferral certificate denied
close refs 0

$ node base/tests/webview-js.mjs
脚本替身通过，字符串、JSON、宿主方法、定位拒绝、通知拒绝
脚本替身通过，文档就绪、全屏、Tab 首尾、组字不拦、菜单开关
```

上次外测的组合断言没有打印实值，不能确认失败的是标题还是次数。本轮试跑一次 `--real`，沙盒拒绝了系统服务扩展，等首次导航超时，未进入 real 32。按任务要求停止该步。以下是当时的原始节选，之后补了进程退出通知、等待字段名和标题通知检查，只重跑了替身。

```text
real 64
loader registry version compare
ExtEscape probe
STA async controller parent bounds zoom color settings
sandbox_extension_issue_mach failed for com.apple.coreservices.launchservicesd: 1 (Operation not permitted)
phase 2 completed 0 history 0 dom 0 title 0 got 0 expected 1
*field==count = 0, lastError=1410 at wait_for:264 phase=2 nav=0 loading=0 ready=0 completed=0 history=0 dom=0 titles=0 last=[(none)] sources=0 requests=0 refs=17
real 64 输出不符，退出码 2
```

## 在外面复测

在给定工作树根目录，保留 cx-things 的 SDK 和 rt、两套 MinGW、macOS SDK、可离线构建的 x86_64 Rust 工具链。运行

```sh
python3 -I base/tests/webview.py --real
```

[脚本](../../base/tests/webview.py) 在 target-cx 建临时系统目录和独立环境，全程 KEAINIE_BASE_HEADLESS=1。应先过 start、fake 64 和 fake 32，再分别看到 real 64 和 real 32，各有下面这些行，最后退出码为 0。这段是预期，尚未跑通。

```text
loader registry version compare
ExtEscape probe
STA async controller parent bounds zoom color settings
cancel completed 14
html local script 42 host-ok message ping json
file disk title DOM preview stream
mapped source loading history resource completed
settings profile cookie value
close refs 0
stage child snapshot green
```

[探针](../../base/tests/webview.c) 取消回环请求，导航到字符串页，核对脚本结果、运行中改标题、宿主对象、消息，再打开 file:///C:/site/disk.html 和映射到本地的 https://127.0.0.1/page.html。台子里的父窗和子窗没有对应的 NSWindow。文件页先核对 CapturePreview 写入的 PNG 文件头，再让台子另拍一次，核对绿色在子窗口 Bounds 内，外面两个点没有变绿。缺图、超时、输出或退出码不符会停。可见窗口、真实键鼠、中文输入法、粘贴板和跨屏仍需单独验。

## 怎么接，哪些还欠着

- 微软 [线程模型](https://learn.microsoft.com/microsoft-edge/webview2/concepts/threading-model)、[导航事件](https://learn.microsoft.com/microsoft-edge/webview2/concepts/navigation-events) 和 IDL 的事件说明。创建 STA 的消息窗口交付完成回调和事件。可撤销的开始之后，提交时按网址变化发 SourceChanged，再发 ContentLoading、HistoryChanged。隔离脚本监听 DOMContentLoaded，导航委托报告完成。[DocumentTitleChanged](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2#add_documenttitlechanged) 可早于或晚于完成。WKWebView.title 用 KVO 观察，完成前再从隔离世界读 document.title，DLL 去掉连续同值。对三张显式设标题的测试页，完成时先核属性，再等通知，中间是否变空都行。按导航号核对加载、DOM 就绪和完成。重定向、并发导航、同文档跳转和完整错误映射没对。
- 苹果 [WKWebView](https://developer.apple.com/documentation/webkit/wkwebview)、NSView、NSResponder 和 [子窗口](../adr/0238-real-mac-window-for-dxmt.md)。需要时才装 webview.so。可见模式把视图挂在客户区或子窗口 Panel，换父窗重挂，按窗口倍数换算 Bounds。台子只在 shot 时发 takeSnapshot，按客户区和窗口树叠图，过期不复用。CapturePreview 用独立的取图请求，Mac 编 PNG 或 JPEG，STA 分块写 IStream。未验 JPEG 和复杂遮挡。
- Controller.MoveFocus、MoveFocusRequestedEventArgs、ZoomFactor。焦点依据第一响应者轮询，极短切换可能漏掉。页内按键交给 WebKit，隔离脚本判断常用表单的 Tab 首尾，宿主没接手才找下一站。未覆盖影子树、子框架和全部可聚焦元素。组合键只接部分字母数字，复制粘贴走响应链。菜单开关作用于主文档菜单事件，开发工具开关接 WebKit 的 inspectable，不能直接开 Chromium 开发工具。缩放可由程序设置，用户缩放在 Ctrl+0 或换页时还原。主文档监听全屏变化。
- 微软 [本地内容](https://learn.microsoft.com/microsoft-edge/webview2/concepts/working-with-local-content)、SetVirtualHostNameToFolderMapping 和 WKURLSchemeHandler。文件页接各盘的文件和同目录资源（2027-01-01 前只认 C 盘）。映射只接 DENY、盘上的子目录、HTTPS 主文档和同源相对资源。逐级 openat，不跟符号链接，单文件限 16 MiB。两条路都用自定义方案，向宿主还原网址，网页看到的来源、安全上下文、CORS 和存储与真浏览器有差异。只收一个主文档过滤器，只读 URI 和方法，不换响应，不拦任意 HTTPS 子资源。
- ExecuteScript、WKUserScript、WKScriptMessageHandlerWithReply。只在主框架接双向消息和文档开始脚本。异步宿主对象只接 VT_DISPATCH 方法及最多两个字符串或数字参数。没有同步代理、属性和子框架。队列限 512 条，单次答复限 128 KiB，拥塞时可能丢事件。
- 公开 SDK 的 ProcessFailed、ScriptDialogOpening 和苹果 [WKUIDelegate](https://developer.apple.com/documentation/webkit/wkuidelegate)。只报内容进程退出。新文档按开关选择 NSAlert 表单或 STA 事件，离屏时不显示默认表单。接 alert、confirm、prompt，不接 beforeunload。权限、下载和脚本对话框可取 Deferral，全部 Complete 后才回答。下载只读 URI，不保存。权限不放行，定位和通知只替换页面常用入口，不能用作权限边界。
- [ServerCertificateErrorDetected](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2_14) 和苹果 [URL 加载错误](https://developer.apple.com/documentation/foundation/1448136-nserror-codes)。只接系统已拒绝、有失败 URL 的主导航证书错误。先发失败完成，再报证书无效，不猜具体原因。ALWAYS_ALLOW、取证书、缓存操作仍答 E_NOTIMPL。不接管系统信任，未测真实 TLS。
- [WKHTTPCookieStore](https://developer.apple.com/documentation/webkit/wkhttpcookiestore) 的增删查按同一份非持久存储串行，前一次完成后再查。按 URI 或精确域名、路径选择删除。Expires 用 Unix 秒，-1 表示会话。SameSite 只明确写 Lax、Strict。策略未知时读策略、写入 None 或新建 HttpOnly 都不支持。非持久存储只在进程内按规范化文件夹名隔离，最后一份视图关闭后重开另建。
- SDK EnvironmentOptions。读取 Language、AdditionalBrowserArguments、目标版本和单点登录。默认选项和文档明确忽略的单个 `--user-data-dir=值` 可用。不转发命令行。非空语言要同时覆盖浏览器界面和请求头，未找到等价的逐视图设置。非空语言、其他开关、单点登录和过高目标版本答 E_NOTIMPL。

## 静态加载器能认到哪一步

微软[分发和检测运行时](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution)说明 Evergreen 可查版本函数，也可查下列字符串值 `pv`（REG_SZ）。机器级和用户级任一有效版本大于 0.0.0.0 即满足登记检查。64 位 Windows 上 HKLM 查 32 位视图。32 位 Windows 上 HKLM 去掉 WOW6432Node，HKCU 不变。

```text
HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}
HKCU\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}
```

- 本项目已能答这两处 pv 和动态 DLL 的 GetAvailableCoreWebView2BrowserVersionString。128.0.2739.42 取自 SDK 的 FaultingModuleVersion 示例，只是兼容号。微软的版本函数还可返回预览通道版本。静态链接时程序不经过 DLL 替换，不能靠登记保证其版本函数或创建成功。
- 同一分发文档要求固定版提供完整文件，browserExecutableFolder 指向含 `msedgewebview2.exe` 的目录。没有公开依据说单个文件存在就能证明可用，文档也没把 WebView2Loader.dll 列为安装凭证。本项目不造这些文件。
- 公开 SDK [CreateCoreWebView2EnvironmentWithOptions](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/webview2-idl#createcorewebview2environmentwithoptions) 允许绝对路径或相对应用目录的路径，禁止含 `\Edge\Application\`。空目录参数默认先机器再用户，按运行时、Beta、Dev、Canary 搜索。本 DLL 识别 WEBVIEW2_BROWSER_EXECUTABLE_FOLDER 覆盖，禁止目录答 ERROR_NOT_SUPPORTED，其余显式固定目录答 ERROR_FILE_NOT_FOUND。
- SDK 还列出影响查找的策略，HKLM 再 HKCU 的 `Software\Policies\Microsoft\Edge\WebView2` 下有 BrowserExecutableFolder、ChannelSearchKind、ReleaseChannels，值名依次找应用用户模型 ID、程序文件名和 `*`。环境变量优先。这些是选择位置和通道的输入，不能证明已安装。未实现策略和静态加载器内部的定位、校验、调用及进程协议。

## 留给真 Windows 的问题

- 用同一公开 SDK 的静态和动态探针，分别给空目录参数、空的固定版目录、含 Edge/Application 的路径、相冲突的环境变量，记录版本查询和创建的 HRESULT 与是否调用完成处理器。仅有 pv 而无运行时文件时两者各答什么？
- 两次 NavigateToString、同 URL 连续导航、重定向中途取消时，逐次记录 NavigationId、SourceChanged、ContentLoading、HistoryChanged、NavigationCompleted 的次序和错误码。
- ExecuteScript 后立即 Close，完成处理器还会不会收到调用，引用怎样释放？
- CompareBrowserVersions 对少于四段、前导零、未知通道和溢出如何答？控制器初始 Bounds 和可见性是什么？隐藏、空页面、三种 MoveFocus 方向，以及键盘缩放的步长、上下限分别是什么？
