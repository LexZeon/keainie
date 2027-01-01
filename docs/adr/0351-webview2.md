# 0351 让底座的 WebView2 控件借用 WKWebView

- 状态：试做，前一轮两种位数的 COM 替身通过，本轮改动待底座联测，真网页待验
- 日期：2026-12-27
- 依据：[第一性 2、3](0202-first-principles.md)、[主线程](0237-mac-main-thread-for-mac.md)、[子窗口](0238-real-mac-window-for-dxmt.md)、B147、B152
- 对应 B175。[实测、欠账和复测办法](../research/webview2.md)

## 接口和边界

微软 [WebView2 Win32 接口](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/) 和 SDK 的 WebView2.idl 给出了调用次序、接口号、参数和回调约定。只替换动态装入的 WebView2Loader.dll，两个位数各一份。程序名、用户装在哪里都不参与判断。静态链进程序的加载器当时没有接，后来接了，见 [0403](0403-webview2-sites.md)。不仿照浏览器的私有进程协议。只提取用到的接口定义，[BSD 声明](../../base/dlls/webview/LICENSE.txt)随源码和运行时。

[线程模型](https://learn.microsoft.com/microsoft-edge/webview2/concepts/threading-model)要求回到创建控件的 STA。由 DLL 建消息窗口，异步任务只往窗口排唤醒消息，处理器留在 DLL 里。调用事件处理器前暂借引用，调用后重新查名单。由 STA 轮询取回网页事件，遇到能取消的导航先留着 WebKit 的决定函数，等 STA 答。关闭时撤掉委托、拒绝还在等的请求、释放事件引用。不能让 Mac 主线程同步等 Windows 的窗口过程。

用公开的 ExtEscape 跑我们自己定义的[定长头和字符串](../../base/dlls/webview/wire.h)，底座核长度、拷贝后才交给主线程。这样不用给借来的 Wine 打补丁，0460～0469 都没用。两种位数的探针都已把定长头送进 Rust 并原样读回。

## 为什么另编一份库

苹果 [WKWebView](https://developer.apple.com/documentation/webkit/wkwebview) 要在主线程使用。复用子窗口的 Panel 和顶层窗口的客户区，把像素换成点。按 late! 的做法延后装库。把 Objective-C 委托、block 和框架链接放进 webview.so，避免在主库里静态引用 WebKit 类，只查版本时看库文件，创建环境时试装库，缺库答 ERROR_FILE_NOT_FOUND。无头验收只建离屏视图。台子的 shot 在锁外发起 takeSnapshot，按 HWND 交回客户区大小的预乘像素，再按窗口树合成。CapturePreview 另取一张，由 STA 分块写入调用方给的流。两条路都不能替真窗口验裁剪、键鼠和焦点。

依据 Controller、NSResponder 和 WKContentWorld，网页接住的鼠标和键盘事件只交给 AppKit。用独立脚本世界监听文档就绪、全屏和常用表单的 Tab 边界。宿主有机会先在 MoveFocusRequested 里接走焦点。标题监听 WKWebView.title 的变化，完成时也读一次。

[WKURLSchemeHandler](https://developer.apple.com/documentation/webkit/wkurlschemehandler) 用在 WebKit 没有接管的方案上。把宿主明确映射的 HTTPS 主文档和宿主指定的 C 盘文件分成两种方案，文件页只给同目录资源。页内相对链接沿用新方案。控件向宿主还原网址，网页脚本看到的来源仍然变了。不改系统信任、不接管真站的证书检查。

2027-01-01 起磁盘文件哪个盘都认，不只 C 盘：真机没有这条限制，软件常常就放在「下载」里直接开（Z 盘），OrcaSlicer 的向导就卡在这。该守的照旧：只读普通文件、不跟符号链接、单个限 16 MiB，网站不能导航到本地文件，页面的脚本读不了别的本地文件。

2026-12-30 起宿主答的内容和映射的文件夹改走本机代理，来源就是原来的网址，子资源也都问宿主，见 [0403](0403-webview2-sites.md)。自定义方案只剩宿主指定的磁盘文件在用。

[WKWebsiteDataStore.nonPersistent()](https://developer.apple.com/documentation/webkit/wkwebsitedatastore/nonpersistent()) 每个规范化的 userDataFolder 一份，限当前进程。最后一个视图关闭就从共用表移走，旧操作还在收尾也不交给新会话。公开接口没有让我们指定任意目录来放完整的网站数据。先不落盘，不借用默认存储。权限和下载只试了送事件后拒绝，授权、持久化和可靠的定位、通知权限边界要另验。
