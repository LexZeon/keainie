# 0366 WebView2 的导航决定和文件交付

- 状态：试做，B175。[分档](../research/webview2-order.md)、[本轮验证](../research/webmore.md)
- 日期：2026-12-27
- 承接 [0351](0351-webview2.md)。仍只接动态加载器，两种位数共用同一份协议。

## 导航先等宿主

微软公开的 [WebResourceRequested](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2webresourcerequestedeventargs)
允许宿主改请求、给响应和延迟答复。苹果的 [WKNavigationDelegate](https://developer.apple.com/documentation/webkit/wknavigationdelegate)
在主导航开始前只给一次决定机会。原来放行后才通知资源事件，宿主即使答了也来不及。

现在把原始请求和决定函数留在主线程，STA 先报 NavigationStarting，再让命中过滤器的主文档共用这份请求。
取消、原样放行、同源重发、用宿主响应代替原请求，四者只走一个。宿主给的响应走一次性的 WKURLSchemeHandler。
网页看到独立的来源，不能借响应取得目标站点或本地文件的权限。没有接管 TLS，不重发请求去取响应正文。
改写请求不能带着原站凭据换站。（2026-12-30 起宿主的响应改走本机代理，网页看到的来源就是原来的网址，子资源也都问，见 [0403](0403-webview2-sites.md)。）菜单也等宿主答复，默认菜单只在当前页仍在且宿主没接手时才交回 AppKit。

## 文件的两边

苹果 [WKDownloadDelegate](https://developer.apple.com/documentation/webkit/wkdownloaddelegate) 要一个还不存在的本地文件。
只给进程临时目录里的独占子目录，名字不取网页给的值。收完再分块回 STA。苹果的
[WKWebView](https://developer.apple.com/documentation/webkit/wkwebview) 直接生成 PDF，不进打印队列。
两个出口都预留完成通知，Windows 路径只在 DLL 处理，只接环境 C 盘。先用 CREATE_NEW 写临时文件，
收到成功完成后才移到目标。PrintToPdf 可以替换，下载见下节。关闭时撤销决定，收走临时文件。
当前办法要等下载完成再回传，有大小上限，也不能用收到的块数估计网速。

## 后来（2026-12-30，验收）

原来下载一律不覆盖。微软的 [ResultFilePath](https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2downloadstartingeventargs)
写明，宿主指定的路径已有文件就覆盖，目录还没有就建好。软件常把更新包下到固定的缓存名，第二回起全失败，内容也丢了。
现在宿主设过路径的照文档做，仍是整份写完才替换，取消和失败时旧文件不动。宿主没设路径、落在默认文件夹的仍不覆盖。
