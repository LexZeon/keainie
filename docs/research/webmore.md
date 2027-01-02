# WebView2 剩余 73 槽（B175，2026-12-27）

这一节是当天的样子。请求拦截、正文大小、子框架、映射文件夹后来都变了，看最后两节。

依据微软 [Win32 公开接口](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/)、
[线程模型](https://learn.microsoft.com/microsoft-edge/webview2/concepts/threading-model)、
BSD 许可的接口表和苹果公开的 WebKit 委托。[决策](../adr/0366-webview2-decisions.md)。
本轮只验替身。原来 108 槽里的 35 个已经接线，新增 24 个。另 49 个保留按签名退栈的错误返回。
[按原编号逐项查](webview2-order.md)。分档按预计使用面，没有真实调用次数。

## 能走到哪里

- [Environment2](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2environment2)、WebResourceRequest、WebResourceResponse、HttpRequestHeaders、HttpResponseHeaders。
  接 GET、POST、请求流、状态码、原因短语、头表和迭代。先报可取消的 NavigationStarting，再对命中过滤器的主文档报一次 WebResourceRequested。
  支持多条通配过滤器和延迟答复。改写只重发同源请求，外站和自定义私有方案不放行。没有通用的 HTTPS 子资源拦截。
  正文用十六进制穿过 ExtEscape，送往 Mac 时连头在内限 2 MiB，返回限 128 KiB，正文最多 30000 字节。
  WebKit 没有给出的请求正文、流式或过长的正文不能原样改写。响应事件可取公开头和状态，
  本地文件和宿主响应可取能放下的非空正文。普通站点不重取正文。网络响应没有原始原因短语，响应事件的请求只保留地址和方法。
  缺失、重名头的 GetHeader 和改表后继续用旧迭代器，等[真机题](questions-for-windows.md)，先答 E_NOTIMPL。
- [NewWindowRequested](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2newwindowrequestedeventargs) 和 WKUIDelegate。
  接窗口特征、延迟答复、同环境未导航控件的交接。只转交 URL，没有把脚本的 window.opener 和新页面连起来，不自动另开窗口。
  [ContextMenuRequested](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2contextmenurequestedeventargs)
  接主文档右击、位置、链接、图片、选区和延迟处理，宿主可自画或让 WebKit 继续处理。
  AppKit 的原生项没有导出，菜单集合为空，不能插入项目或让原生菜单执行指定命令。未验真鼠标。
- [DownloadStarting](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2downloadstartingeventargs) 和 WKDownload。
  宿主设保存路径、指定默认目录或接手后才保存。只接已有目录，拒绝设备名、父目录和没有盘符的地方，下载不覆盖。
  回传上限 32 MiB，字节进度是写入进度。未做默认浮窗、暂停和续传。
  [PrintToPdf](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2_7) 接默认设置和绝对路径，同一视图一次一份。
  替身只给四个测试字节，核对回调、覆盖和失败，不代表得到有效 PDF，也未验分页、纸张或自定义设置。
- 导航、脚本、Cookie 和缩放原有路径重跑。覆盖脚本消息、取消、证书失败、会话 Cookie 增删查、程序设倍数和用户缩放还原。
  仍按[上轮边界](webview2.md)使用非持久库，未接子框架、显式写 HttpOnly 和 SameSite=None。没有读取 Safari 或改证书检查。
- [COM 错误处理](https://learn.microsoft.com/windows/win32/learnwin32/error-handling-in-com)。
  第二档正常参数答 E_NOTIMPL，清空输出，不保留处理器、不发成功事件。空输出指针答 E_POINTER，非创建线程答 RPC_E_WRONG_THREAD，
  已关闭的对象答 HRESULT_FROM_WIN32(ERROR_INVALID_STATE)。这些是兼容层的能力边界。

## 复测

在根目录运行。与通常的 SDK 核验分开，替身模式优先用 cx-things/rt，缺时用 rt。
脚本在 target-cx 临时目录摆 DLL 和独立的 C 盘，退出后清理。委托替身不建 WKWebView。

    mkdir -p target-cx
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1
    export TMPDIR="$PWD/target-cx/" CLANG_MODULE_CACHE_PATH="$PWD/target-cx/modules"
    python3 -I base/tests/webview.py --fixture-only
    node base/tests/webview-js.mjs
    make -j 3 -C target-cx -f "$PWD/base/tests/webview.mk" root="$PWD" state

改前新增断言、改后两种位数共有的输出和 Mac 替身节选如下。

    put_DefaultDownloadFolderPath(profile,L"C:\\site") = 80004001, expected 00000000
    原表 108，已接 35，本轮第一档 24，第二档 31，第三档 18
    start 装了 48 份
    fake tier 2 HRESULT 31
    fake post headers response binary deferral menu
    fake download bytes pdf overwrite failure
    close refs 0
    替身通过，POST、同源改写、跨站拒绝、替换响应、下载取消、PDF 分块和满队列

工作树没有 cx-things/WebView2.idl 和同目录 WebView2.h。沿用原表，新增的 Environment2 和十张对象表没有与独立 SDK 逐槽比过。
替身和 DLL 共用同一份声明，无法互相证明 IID 或次序正确。验收前把公开 SDK 两份文件放到以上位置，运行
以下命令，先核验再跑两种位数，脚本默认不加载真实网页。不能把替身输出当成真 Windows 答案。

    python3 -I base/tests/webview.py --abi-only
    python3 -I base/tests/webview.py

# 问得到、答得出（2026-12-30，ADR 0403）

DevToys（WPF 加 Blazor）、Readest（Tauri）、Tiny RDM（Wails）三款都没开成，头一个根是接口问不到、一答「没做」程序就退出。
登记的版本是 128，微软《Versioning》说程序靠 QueryInterface 分辨有没有，所以 SDK 1.0.2739.15 那一版有的接口都要问得到，
更新的（ICoreWebView2_26、Environment15、Profile9、ControllerOptions3 起）答 E_NOINTERFACE。
接口定义只用 NuGet 包里 BSD 许可的 WebView2.idl，默认值和错误码照各接口的公开说明。
哪些是软件真会碰的，照开源的 [wry](https://github.com/tauri-apps/wry)（MIT/Apache-2.0，Tauri 用它）和
[go-webview2](https://github.com/wailsapp/go-webview2)（MIT，Wails 用它）调了什么来排。

判断分三种。真做：Mac 有对应的公开开关。只记住：读写成功、值对，但没有对应的东西可关，关了和没关看不出坏处。
答没做：程序会以为办成了、其实没办，那种不能装作成功。

| 接口 | 真做 | 只记住 | 仍答 E_NOTIMPL，程序会怎样 |
|---|---|---|---|
| Settings 到 Settings9 | 脚本、网页消息、对话框、宿主对象、右键菜单、开发者工具（可被 Safari 的网页检查器连上）、Ctrl 加滚轮和加减键缩放、出错页、用户代理、浏览器快捷键（重新载入、缩放）、捏合、轻扫前进后退、信誉检查 | 状态栏（从来不画）、自动填写和存密码（WebKit 不替宿主存）、PDF 工具条、网页里 `app-region: drag` 拖窗口 | 无 |
| Controller 到 4 | 底色、缩放比、Bounds 按像素还是按缩放比、跟着屏幕变、外面拖进来的东西收不收；MoveFocus 没有窗口可接焦点时算没有事做 | | 无 |
| Profile 到 8 | 名字各有一份存储、无痕、浅色深色、清数据（分种类、分时段）、Cookie、默认下载夹 | 跟踪防护等级、存密码、自动填写 | 删配置、记住权限、扩展。桌面软件少用，答错就不提供那个功能 |
| ICoreWebView2 到 _25 | 导航、脚本、带结果的脚本、消息、请求过滤、下载、存 PDF、截图、全屏、新窗口、右键 | 挂起和恢复、内存等级、下载浮窗的位置、状态栏文字；OpenDevToolsWindow 答成功、没有窗口 | 静音（答成了却还在响是骗人）、开发工具协议、网站图标、共享内存、打印到打印机、另存网页。自动化和打印类软件会缺那一样，别的照跑 |
| Environment 到 14 | 控制器选项、请求和回应、打印设置、版本 | 进程列表是空的（网页进程归 WebKit 管） | 画进合成器的控制器（WinUI 3 用）、无障碍提供者、自定义右键项、共享内存、文件句柄 |
| 启动参数和环境选项 | `--autoplay-policy=no-user-gesture-required`（不给就要先点一下才出声） | 别的开关是给 Chromium 的，照文档跳过；语言、单点登录、要求的最低版本 | `--proxy-server`、`--proxy-pac-url` 仍拒绝建环境：忽略了流量会绕过用户要的代理 |
| 事件 | 导航、来源、标题、消息、权限、下载、证书、按键、缩放比、焦点 | 能登记、现在不会响：音频播放、静音、状态栏、网站图标、网页通知、外部协议、客户端证书、要账号密码、新版本、配置删除 | 无 |

`--ignore-certificate-errors` 只是跳过，坏证书照样拦下。Profile.IsInPrivateModeEnabled 一直答是，因为存储确实不落盘（ADR 0351）。
出错页的那句话是系统译好的，地址栏读到的仍是要去的网址，ContentLoading 的 IsErrorPage 为真，完成事件仍报失败。
JSON 结果不再把 `/` 写成 `\/`，和网页的 JSON.stringify 一致，宿主常拿它直接比网址。

题是 `base/tests/webview-set.c`，两种位数各 49 行，`webview-more.py` 编和跑，夜里的网页组里有。改前（报告里的重现题）：
Settings2 到 9 全问不到，状态栏和出错页读写都答 80004001，MoveFocus 答 80004005。
没有真 Windows 的答案可对：出题的那台机器没有 WebView2 加载器，值只对着公开文档写。

# 每一样都来问程序（2026-12-30，ADR 0403）

DevToys、Readest、Tiny RDM 的页面全靠 WebResourceRequested 当场答。改前只有主文档问，样式、脚本、接口都取不到，
来源还成了 `keainie-response://`。用公开文档的
[WebResourceRequested](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2webresourcerequestedeventargs)、
[SetVirtualHostNameToFolderMapping](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2_3)
和苹果的 [proxyConfigurations](https://developer.apple.com/documentation/webkit/wkwebsitedatastore/proxyconfigurations)、
[nw_framer](https://developer.apple.com/documentation/network/nw_framer_t) 写，题照 wry 和 go-webview2 的用法出。

题是 `base/tests/webview-site.c`，两种位数各 214 行：

- Blazor、Tauri、https 假主机、Wails 四种写法各开一页。来源、document.URL、安全来源、样式、脚本、图、字体、模块、WASM、Worker、
  localStorage、fetch、XHR、404、状态文字和头、二进制 POST、跨源先预检再 POST、没给许可的跨源、子框架、blob 框架，
  连同程序那头看到的方法、种类、网址逐行对。
- 映射的文件夹：主文档和子资源、类型、范围请求、没有的 404，三种跨源方式各按 SDK 的定义。
- 本机起两个真服务：程序改过的头真的送到，两条 Set-Cookie 都存下，没写过滤器的和只是结尾一样的都不经手，
  没人认的证书直连、经过宿主都拦下并报给程序。
- 40 MiB 的回答、20 MiB 的正文送去再取回、300 个一起、100 个依次、七万字的脚本结果、一百万字的消息。
- 几扇网页共用一个环境：同一个网址也问对那一扇，连同跨源的、Worker 里的；关掉一扇再开一扇还对；程序自己设的用户代理一字不差。
- HEAD：程序写明多长，网页就看到多长。几万字的安全策略：准的跑、不准的拦。
- 自己放声音：没给开关时网页收到 NotAllowedError，给了就放得起来（放的是一段静音，真出声没有验）。

快慢（`webview-site.exe time`，机器上同时有别的活，三轮的范围，两种位数）：

| 事 | 毫秒 |
|---|---|
| 取 40 MiB | 84 到 205 |
| 送 20 MiB 再取回 | 430 到 562 |
| 300 个小请求一起 | 188 到 370 |
| 100 个小请求依次 | 199 到 448 |

改前这几样一样也办不到，没有改前的数。口令、认领、换名和分片的替身题在 `webview-state.m`。

记几条照出来的脾气，免得再踩：

- 0 开头的地址连一分多钟才报不行，Blazor 的 `0.0.0.1` 没人答时整页就卡住。这种主机不去网上取，当场答连不上。
- 代理断开连接，WebKit 会重问三四遍；答 502 又会被当成一次成功的回答。转去不存在的方案最干净。
- WebKit 一个回答头只收 16384 字，多的截掉，直连普通服务也一样。Tauri 把每段脚本的摘要都写进安全策略，Readest 的有几万字，
  截断以后整页脚本全被拦。只替网页文档的安全策略挪了地方（见 ADR 0403），别的超长头照旧被截。
- 从网页外面跑的脚本自带「用户点过」的身份，试自动播放得让页面自己的脚本来放。
- WebSocket、分块发来的请求正文答 501。WebResourceResponseReceived 只报主文档。
- 环境选项里登记自定义方案（ICoreWebView2EnvironmentOptions4）没做，这三款都没用。

# 加载器静态链在程序里（2026-12-30，ADR 0403）

Tauri 和 Wails 旁边没有 WebView2Loader.dll，换 dll 那招碰不到它们。步骤照开源的 go-webview2
（MIT，webviewloader 的 `find_dll_installed.go`、`find_dll.go`、`env_create.go`）：用 32 位视图读
`Software\Microsoft\EdgeUpdate\ClientState\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}` 的 `EBWebView`，先 HKLM 后 HKCU；路径最后一段是版本号，
低于 86.0.616.0 的不要；装 `EBWebView\<x64 或 x86>\EmbeddedBrowserWebView.dll`，调 `CreateWebViewEnvironmentWithOptionsInternal`，
完了问 `DllCanUnloadNow`。微软自己的静态库没有看。

改前这个值答错误 2，程序就说没装运行时。题是 `base/tests/webview-static.c`，两种位数各 12 行：登记、版本、版本资源、
列出来的名字、装上的路径、两个入口、建环境、开一页。

# 三款软件（2026-12-30）

官方发布重新下的，摘要核对过。没有网：进程只许连本机，外面的网址在代理里一律拒绝。没开真窗口，图是台子截的；
点按钮用台子的 `js` 命令在网页里点，真鼠标、真键盘没有试。

| 软件 | 改前 | 现在 |
|---|---|---|
| Tiny RDM 1.2.7（Wails） | 弹框要下载 WebView2 | 开到主界面，字和图标都在；换成浅色、关掉收集数据，存盘，重开还是那样；点关闭正常退出。没连数据库 |
| Readest 0.12.26（Tauri） | 弹框说找不到 WebView2 | 开到书架；导入一本自己造的 epub，点开有目录、正文、页码；先关书再关主窗口，正常退出。没登录 |
| DevToys 2.0.9.0（WPF 加 Blazor） | 一开就退 | 开到主界面，字、图标、工具列表都在，正常退出。欢迎框要勾「我明白并同意」，停在这里，没有用到小工具 |

DevToys 还差地区名 `sr-SP` 那一处，是另一件活；试的时候借了那边修好的 kernelbase。

软件照出来、题没先想到的五样，都补了题再修：

- 台子不开窗口，WebKit 就当网页没人看，动画帧一张不走，Tiny RDM 停在转圈，截图也常常截不到。现在台子把网页放进一扇从不摆出来的窗口。
- Readest 的正文全白：安全策略太长，见上一节。
- Readest 导入说「空文件」：它先用 HEAD 问多大，我们照空的正文写成 0。
- Readest 的阅读窗口关不掉：两扇窗口同一个网址，请求全记在头一扇头上，程序把事件发错了窗口。
- 台子一倍、网页却按这台 Mac 的两倍屏算，窗口里多一道线。现在跟台子。

还不对的：

- 用户代理是 WebKit 自己的，写着 Macintosh，Readest 因此当自己在 Mac 上。这是照实说，会不会让软件少给 Windows 的功能没有逐个查。
- wry 要在网页控件的子窗口上登记拖放，我们没有那层子窗口，往 Tauri 软件里拖文件多半不行，没有试。

用法看了这几家的开源代码：[wry](https://github.com/tauri-apps/wry)（MIT/Apache-2.0）、
[go-webview2](https://github.com/wailsapp/go-webview2)（MIT）、[DevToys](https://github.com/DevToys-app/DevToys)（MIT）。

# 画进合成画面的那种开法（2027-01-01）

`CreateCoreWebView2CompositionController`：宿主不给网页留子窗口，给一块可视块，鼠标由宿主转进来。WinUI 3 的网页控件只走这条路，
以前我们答没做，这类软件里有网页的地方全是空白。

- 看得见的东西还是那个 WKWebView，摆在宿主窗口里 `Bounds` 说的位置。WinUI 3 在 `Bounds` 里写的就是控件在窗口里的真实位置，
  先在一扇临时窗口上建，再 `put_ParentWindow` 换过去，跟着搬。
- 没给可视块（`put_RootVisualTarget`）时页面当自己藏着，给空的就从画面上拿掉，照公开文档。
- `SendMouseInput`、`SendPointerInput` 只应声：视图自己收得到鼠标，转交的那份不再送一遍。光标总答箭头，视图自己换。
- 非客户区总答「客户区」，拖放答不收。

题是 `base/tests/webview-face.c`，两种位数各 30 行，和别的网页题一起在夜里跑。真软件：WinUI 3 的小窗口里开一页，点、打字、滚都对；
Starward 的更新说明整页画得出来。台子的 `click`、`wheel` 落在网页上时也交给网页了，以后不用开真窗口就能点网页。

还没有的：宿主自己的弹层盖不到网页上面（视图在画面之上）；只靠可视块定位置、`Bounds` 从零起的宿主；拿画面捕捉抓网页的
（WPF 的合成版控件）；`CreateCoreWebView2PointerInfo`、`GetAutomationProviderForWindow`。登在 BACKLOG 的 B329。
