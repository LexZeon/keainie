// SPDX-License-Identifier: LGPL-2.1-or-later
// 开一个放满控件的窗体，摆好以后说每个控件在哪、多大，关掉。现编的和事先编好的要一样。
using System;
using System.Drawing;
using System.Windows.Forms;

class F : Form
{
    F()
    {
        Text = "form";
        ClientSize = new Size(700, 500);
        var table = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 6, AutoScroll = true };
        for (int i = 0; i < 20; i++)
        {
            table.Controls.Add(new Button { Text = "b" + i, AutoSize = i % 2 == 0 });
            table.Controls.Add(new TextBox { Text = "t" + i, Multiline = i % 5 == 0 });
            table.Controls.Add(new CheckBox { Text = "check " + i, Checked = i % 3 == 0 });
        }
        var list = new ListView { View = View.Details, Dock = DockStyle.Bottom };
        list.Columns.Add("one", 80);
        list.Items.Add("item").SubItems.Add("sub");
        var tree = new TreeView { Dock = DockStyle.Left };
        tree.Nodes.Add("root").Nodes.Add("leaf");
        var grid = new DataGridView { Dock = DockStyle.Right, ColumnCount = 2 };
        grid.Rows.Add("a", "b");
        var menu = new MenuStrip();
        menu.Items.Add("File").Enabled = false;
        Controls.AddRange(new Control[] { table, list, tree, grid, menu });
    }

    static void Tell(Control c, int depth)
    {
        Console.WriteLine("{0}{1} {2} {3} {4}", new string(' ', depth), c.GetType().Name, c.Bounds, c.PreferredSize, c.Text);
        foreach (Control child in c.Controls) Tell(child, depth + 1);
    }

    [STAThread]
    static void Main()
    {
        Application.EnableVisualStyles();
        var form = new F();
        int ticks = 0;
        var timer = new Timer { Interval = 1 };
        timer.Tick += (a, b) =>
        {
            if (++ticks != 2) return;
            timer.Stop();
            Tell(form, 0);
            using (var picture = new Bitmap(form.Width, form.Height))
            {
                form.DrawToBitmap(picture, new Rectangle(Point.Empty, form.Size));
                long sum = 0;
                for (int y = 0; y < picture.Height; y += 7)
                    for (int x = 0; x < picture.Width; x += 7) sum = sum * 31 + picture.GetPixel(x, y).ToArgb();
                Console.WriteLine("picture {0:X16}", sum);
            }
            form.Close();
        };
        form.Shown += (a, b) => timer.Start();
        Application.Run(form);
    }
}
