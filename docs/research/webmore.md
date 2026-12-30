# WebView2 剩余 73 槽（B175，2026-12-27）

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
  宿主设保存路径、指定默认目录或接手后才保存。只接已有目录，拒绝设备名、父目录和非 C 盘，下载不覆盖。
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
