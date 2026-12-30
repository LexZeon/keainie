# 网页控件的本地导航

依据为[ICoreWebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2?view=webview2-1.0.3537.50)。

## 程序怎样问，应该看到什么

ICoreWebView2 的 Navigate 传 URI，返回 HRESULT，发起和导航完成是两件事。NavigateToString 给本地 HTML，新页来源为 about:blank。

无效 URI 看 E_INVALIDARG。HTML 上限为 2 × 1024 × 1024 字节。不猜边界处是否计入结尾零，也不由本机头文件推出超限的错误值。

## 验收

现有测试包括 base/tests/webview.c、webview-order.py、webview-abi.py。此项只命中项目自己的引用，排除在 B126 之外。

本轮不改该组件。若单独验导航，须在具备控件的环境给上限前后各一个 UTF-16 单元，分别记调用返回和完成事件。
