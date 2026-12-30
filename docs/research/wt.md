# XAML Islands 要哪些类（B183）

[上次跟踪](sweep2.md#5-windows-terminal-缺-windowsuixamldurationhelper)里，Windows Terminal 1.25.3551.0 查 Windows.UI.Xaml.DurationHelper 的键失败。[启动表](../../tools/milestones/opens.tsv)记的是五秒内退出 5。能证明缺这个类，还不能证明它就是退出原因。这次只测未打包的桌面小程序，不改[目标清单](targets.md)的分数。

## 从一个控件开始

依据微软的[标准控件宿主](https://learn.microsoft.com/en-us/windows/uwp/xaml-islands/host-standard-control-with-xaml-islands-cpp)、[键盘和焦点](https://learn.microsoft.com/en-us/windows/uwp/xaml-islands/advanced-scenarios-xaml-islands-cpp)及[自定义控件宿主](https://learn.microsoft.com/en-us/windows/uwp/xaml-islands/host-custom-control-with-xaml-islands-cpp)。表中省略 Windows.UI.Xaml. 前缀，列系统 UWP XAML 路径。只有首行和一个具体 UIElement 是先建岛再放内容的最小组合。类名、基类和向已有对象查询的接口分开看。除跟踪点外，表中各项都不能据此断言某款程序实际调用过。

| 用到的场景 | 运行时类 | 入口、可单测的下一步和边界 |
|---|---|---|
| 每个岛 | [Hosting.DesktopWindowXamlSource](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.hosting.desktopwindowxamlsource) | 先初始化 WinRT 单线程单元。先建此对象会初始化本线程的 XAML。向它取得 IDesktopWindowXamlSourceNative，AttachToWindow 一次，取 WindowHandle，子窗初始大小为零，宿主要设大小。先验父子关系、尺寸和 Close。未做。 |
| 先造控件再建岛 | [Hosting.WindowsXamlManager](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.hosting.windowsxamlmanager) | InitializeForCurrentThread 先于控件。每个返回对象持有一次引用，逐个 Close。可先用真机题核对同线程多次初始化和释放。 |
| 岛中放一行字 | [Controls.TextBlock](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.controls.textblock) | 设 Text，赋给宿主 Content。依赖 UIElement、FrameworkElement 和 DependencyObject 的属性、布局、绘制。基类不需要各建一个实例。先验读回文字和替换内容，再验实际可见。 |
| 多个孩子或指定颜色 | Controls.StackPanel、Media.SolidColorBrush、Windows.UI.Colors | 公开示例用 Children 和 Background。Colors 可独立做，画刷和布局另测。原有 Windows.UI.ColorHelper 能取工厂，和 Colors 分开。 |
| 键盘、焦点交接 | [Hosting.XamlSourceFocusNavigationRequest](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.hosting.xamlsourcefocusnavigationrequest)、Hosting.XamlSourceFocusNavigationResult | IDesktopWindowXamlSourceNative2.PreTranslateMessage 处理消息。GotFocus 后 NavigateFocus，TakeFocusRequested 交回宿主。接口通过查询取得，结果从调用返回。 |
| 自定义控件、资源和标记 | Application、ResourceDictionary、DependencyProperty、PropertyMetadata、按需使用的 Markup.XamlReader | 先验默认值、注册和属性回调，再接控件元数据和资源解析。IXamlMetadataProvider 由应用提供。不能把控件库或整套标记加载算作创建空岛的前提。 |
| 动画、布局的值 | DurationHelper、ThicknessHelper、CornerRadiusHelper、PointHelper | [0519](../../base/wine-patches/0519-xaml-helpers.patch) 登记并实测。下一个候选是 [GridLengthHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.gridlengthhelper)，先核实 Auto 的数值字段。 |

## 本轮能独立验的 13 个入口

[ADR 0359](../adr/0359-xaml-helpers.md)。二进制接口号、参数布局和方法顺序沿用旧稿按 Windows SDK 10.0.14393.0 公开的 Windows.UI.Xaml WinRT 接口声明核过的事实，按 Wine 的 IDL 写法另写。只取接口事实，行为以下表的微软文档为准。没有用终端或 WinUI 实现。

| 类 | IInspectable 之后从第 6 槽起 | 已验 |
|---|---|---|
| [DurationHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationhelper) | Automatic、Forever、Compare、FromTimeSpan、GetHasTimeSpan、Add、Equals、Subtract | [DurationType](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationtype) 区分自动、有限、永久。零刻仍是有限时长。按 [Compare](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationhelper.compare?view=winrt-26100) 验自动最小和有限值的符号，和差验非负且能表示的结果。 |
| [ThicknessHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.thicknesshelper) | FromLengths、FromUniformLength | 左、上、右、下四个不同的双精度数，另验等宽。 |
| [CornerRadiusHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.cornerradiushelper) | FromRadii、FromUniformRadius | 左上、右上、右下、左下，另验等半径。 |
| [PointHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.pointhelper) | FromCoordinates | 两个单精度数，包括负坐标。 |

[原题](../../tools/nt-answers/xamlclass.c)只取 IActivationFactory。[新题](../../tools/nt-answers/xamlvalues.c)另写调用端，直接用静态 IID，查回工厂，核对两边的 [IUnknown 身份](https://learn.microsoft.com/en-us/windows/win32/com/rules-for-implementing-queryinterface)和跨类拒绝，再逐槽调用。两种位数原题均从 80040154 0 变成 00000000 1，ColorHelper 保持成功。新题从每种位数 4 错变成 0 错。补后摘录如下。

~~~text
答 WinRT/DurationHelper	00000000 1
答 Windows.UI.Xaml.DurationHelper	00000000 1
答 时长	0 2 4294967298 0
答 Windows.UI.Xaml.ThicknessHelper	00000000 1
答 Windows.UI.Xaml.CornerRadiusHelper	00000000 1
答 Windows.UI.Xaml.PointHelper	00000000 1
答 错误	0
END
~~~

负时长、溢出、特殊值和差、永久与有限值比较先返回 E_NOTIMPL，待[真机题](questions-for-windows.md#wtb183)。GetRuntimeClassName、GetTrustLevel、ActivateInstance 也未实现。未验证系统版本、程序身份或线程模式的差别。没有真 Windows 对照，不能把同一份接口声明写出的两端能互调算作最终验证。

## 本次复测

2026-12-28。从 [sweep2 的原题](../../tools/nt-answers/xamlclass.c)起，先用未加 0519 的本轮运行时做对照，再重编相同的两个库和 WinMD。
xamlclass 和 xamlvalues --edges 各跑两种位数，每轮各自的原始输出逐字相同。旧 0375 已给目录改名，旧补丁 0641 改 0519。
第四批对照列出命令和未答范围。实测永久比有限最后的 0 是题目在调用失败时写的占位，不能按相等处理。
