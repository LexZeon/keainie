# 0359　XAML 静态值类随运行时登记，宿主另做

试做，2026-12-28，B183。

[原题和跟踪](../research/sweep2.md#5-windows-terminal-缺-windowsuixamldurationhelper)把查不到类与建窗口分开了。按微软的 [RoGetActivationFactory](https://learn.microsoft.com/en-us/windows/win32/api/roapi/nf-roapi-rogetactivationfactory)，调用方既能取 IActivationFactory，也能直接指定静态接口。按 [XAML Islands 的宿主说明](https://learn.microsoft.com/en-us/windows/uwp/xaml-islands/host-standard-control-with-xaml-islands-cpp)，初始化线程、挂子窗口、放入控件另有各自的入口。

[0519](../../base/wine-patches/0519-xaml-helpers.patch) 把四个静态类放在已有 ColorHelper 的 windows.ui.xaml.dll。由 widl 从类声明生成登记资源，沿用 [ADR 0262 的登记过程](0262-registry-seed-from-runtime-scripts.md)，两种位数随库一起换。每类一个常驻工厂，静态接口委托给它查询和计数，参数和结果都按值传递。无需在 Rust 端按类名补键，也无需创建窗口或初始化 XAML 线程。

登记范围限于能取到对应静态接口的类。宿主没有可用的子窗口、内容树和关闭语义之前不登记成功。负时长、溢出和特殊值的运算保留未实现，等[真机题](../research/questions-for-windows.md#wtb183)。验收分取工厂、调方法和真程序三层，前两层过了不改启动分数。
