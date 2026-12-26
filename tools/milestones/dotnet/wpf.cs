// SPDX-License-Identifier: MIT
// WPF 的窗口（tools/milestones/dotnet.sh 现编，不用 XAML 文件，XAML 的字在程序里解）：画布上几个色块、一个按钮、一个编辑框（绑在标题上）。
// 点按钮色块换颜色、数加一；关窗口退出码是「点了几下 × 10 + 7」，编辑框里的字写进标准输出。
// 摆好以后把按钮、编辑框、色块在屏幕上的哪儿写进标准错误：WPF 整个窗口只有一个 HWND，外面看不出控件。
using System;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Shapes;

static class Program
{
    const string Looks = @"
<Window xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml'
        Left='100' Top='100' Width='460' Height='320' Title='{Binding Text, ElementName=box, StringFormat=WPF 窗口：{0}}'>
  <DockPanel Background='#FFF4F4F4'>
    <StackPanel DockPanel.Dock='Left' Width='200' Margin='12'>
      <Button x:Name='button' Height='32' Content='换颜色'/>
      <TextBox x:Name='box' Height='26' Margin='0,12,0,0'/>
      <TextBlock x:Name='count' Margin='0,12,0,0' FontSize='16' Text='点了 0 下'/>
    </StackPanel>
    <Canvas>
      <Rectangle x:Name='square' Width='80' Height='80' Canvas.Left='10' Canvas.Top='20' Fill='#FFFF0000'/>
      <Rectangle x:Name='half' Width='80' Height='80' Canvas.Left='110' Canvas.Top='20' Fill='#FF0000FF' Opacity='0.5'/>
      <Ellipse x:Name='circle' Width='100' Height='100' Canvas.Left='50' Canvas.Top='130' Fill='#FF00A050'/>
    </Canvas>
  </DockPanel>
</Window>";

    [STAThread]
    static int Main()
    {
        int clicks = 0;
        var window = (Window)XamlReader.Parse(Looks);
        var button = (Button)window.FindName("button");
        var box = (TextBox)window.FindName("box");
        var square = (Rectangle)window.FindName("square");
        button.Click += (s, e) => {
            square.Fill = new SolidColorBrush(Color.FromRgb(255, 160, 0));
            ((TextBlock)window.FindName("count")).Text = "点了 " + ++clicks + " 下";
        };
        window.ContentRendered += (s, e) => {
            var where = new StringBuilder();
            foreach (string name in new[] { "button", "box", "count", "square", "half", "circle" }) {
                var part = (FrameworkElement)window.FindName(name);
                Point middle = part.PointToScreen(new Point(part.ActualWidth / 2, part.ActualHeight / 2));
                where.Append("at " + name + " " + (int)middle.X + " " + (int)middle.Y + "\n");
            }
            Console.Error.Write(where);
        };
        new Application().Run(window);
        using (var said = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false))) said.Write(box.Text);
        return clicks * 10 + 7;
    }
}
