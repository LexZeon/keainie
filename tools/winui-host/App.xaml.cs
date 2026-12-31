// SPDX-License-Identifier: MIT
// host.exe <界面文件.xaml> <宽> <高> [停几秒]：把一段界面描述原样开成一扇 WinUI 3 窗口，真 Windows 和我们各开一遍，截图和数对着看。
// 界面里名字叫 bar 的 TitleBar 当标题栏；根元素的 Tag 写 mica、acrylic 就挂那种窗口底；点名字叫 go 的按钮就弹它的浮出框。
// 每个有名字的元素多大、透明度多少、自己单独画出来是什么颜色，写进界面文件旁边的 .out。
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Host;

public partial class App : Application
{
    Window window;
    StreamWriter log;
    public App() { InitializeComponent(); UnhandledException += (s, e) => { Say("异常 " + e.Message); }; }
    void Say(string s) { log?.WriteLine(s); log?.Flush(); }

    protected override async void OnLaunched(LaunchActivatedEventArgs a)
    {
        var args = Environment.GetCommandLineArgs();
        log = new StreamWriter(Path.ChangeExtension(args[1], ".out"));
        try
        {
            var root = (FrameworkElement)XamlReader.Load(File.ReadAllText(args[1]));
            window = new Window { Title = "host", Content = root };
            window.AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(40, 40, int.Parse(args[2]), int.Parse(args[3])));
            if (root.FindName("bar") is TitleBar bar) { window.ExtendsContentIntoTitleBar = true; window.SetTitleBar(bar); }
            if (root.Tag as string == "mica") window.SystemBackdrop = new MicaBackdrop();
            if (root.Tag as string == "acrylic") window.SystemBackdrop = new DesktopAcrylicBackdrop();
            var loaded = new TaskCompletionSource();
            root.Loaded += (s, e) => loaded.TrySetResult();
            window.Activated += (s, e) => Say("活动 " + e.WindowActivationState);
            window.Activate();
            await loaded.Task;
            Say("装好 主题 " + root.ActualTheme + " 倍数 " + root.XamlRoot.RasterizationScale);
            await Task.Delay(1500);
            await Tell(root, root);
            if (root.FindName("go") is Button go && go.Flyout != null) { go.Flyout.ShowAt(go); await Task.Delay(1000); Say("弹出"); }
            if (args.Length > 4) { await Task.Delay(int.Parse(args[4]) * 1000); Say("完"); Exit(); }
        }
        catch (Exception e) { Say("错 " + e); }
    }

    // 有名字的都说一遍
    async Task Tell(DependencyObject o, FrameworkElement root)
    {
        if (o is FrameworkElement f && f.Name != "")
        {
            var at = f.TransformToVisual(root).TransformPoint(new Windows.Foundation.Point(0, 0));
            var v = ElementCompositionPreview.GetElementVisual(f);
            var line = $"{f.GetType().Name} {f.Name} 在 {at.X:0},{at.Y:0} 大 {f.ActualWidth:0}x{f.ActualHeight:0} 透明度 {f.Opacity:0.##} 可视块 {v.Opacity:0.##}";
            try
            {
                var b = new RenderTargetBitmap(); await b.RenderAsync(f);
                var p = (await b.GetPixelsAsync()).ToArray(); var seen = new Dictionary<uint, int>();
                for (int i = 0; i + 3 < p.Length; i += 4) { uint c = BitConverter.ToUInt32(p, i); seen[c] = seen.GetValueOrDefault(c) + 1; }
                uint most = 0; int n = 0; foreach (var k in seen) if (k.Value > n) { n = k.Value; most = k.Key; }
                line += $" 单画 {b.PixelWidth}x{b.PixelHeight} 最多 {most:x8} 颜色 {seen.Count}";
            }
            catch (Exception e) { line += " 单画 " + e.HResult.ToString("x8"); }
            Say(line);
        }
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(o); i++) await Tell(VisualTreeHelper.GetChild(o, i), root);
    }
}
