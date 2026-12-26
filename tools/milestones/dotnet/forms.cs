// SPDX-License-Identifier: MIT
// WinForms 的窗口（tools/milestones/dotnet.sh 现编）：按钮、编辑框、勾选、列表，右边一块自己画的。点按钮数加一，关窗口退出码是「点了几下 × 10 + 勾没勾」，
// 编辑框里的字写进标准输出。
using System;
using System.Drawing;
using System.IO;
using System.Text;
using System.Windows.Forms;

// 自己画的：左上红、右上绿、左下蓝，右下白底一条黑的斜线
class Board : Control
{
    protected override void OnPaint(PaintEventArgs e)
    {
        e.Graphics.FillRectangle(Brushes.Red, 0, 0, 50, 50);
        using (var green = new SolidBrush(Color.FromArgb(0, 160, 80))) e.Graphics.FillRectangle(green, 50, 0, 50, 50);
        e.Graphics.FillRectangle(Brushes.Blue, 0, 50, 50, 50);
        e.Graphics.FillRectangle(Brushes.White, 50, 50, 50, 50);
        using (var pen = new Pen(Color.Black, 3)) e.Graphics.DrawLine(pen, 50, 50, 100, 100);
    }
}

class Window : Form
{
    readonly Label count = new Label { Location = new Point(160, 28), AutoSize = true, Text = "点了 0 下" };
    readonly TextBox box = new TextBox { Location = new Point(20, 70), Width = 220 };
    readonly CheckBox tick = new CheckBox { Location = new Point(20, 105), Text = "勾上", AutoSize = true };
    int clicks;
    string typed; // 窗口关了以后编辑框也没了，关以前记下

    Window()
    {
        Text = "WinForms 窗口";
        StartPosition = FormStartPosition.Manual;
        Location = new Point(100, 100);
        ClientSize = new Size(400, 240);
        var button = new Button { Location = new Point(20, 20), Size = new Size(120, 32), Text = "加一" };
        button.Click += (s, e) => count.Text = "点了 " + ++clicks + " 下";
        var list = new ListBox { Location = new Point(20, 140), Size = new Size(220, 80) };
        for (int i = 1; i <= 20; i++) list.Items.Add("第 " + i + " 项");
        FormClosing += (s, e) => typed = box.Text;
        Controls.AddRange(new Control[] { button, count, box, tick, list, new Board { Location = new Point(280, 20), Size = new Size(100, 100), Text = "画板" } });
    }

    [STAThread]
    static int Main()
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        var window = new Window();
        Application.Run(window);
        using (var said = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false))) said.Write(window.typed);
        return window.clicks * 10 + (window.tick.Checked ? 1 : 0);
    }
}
