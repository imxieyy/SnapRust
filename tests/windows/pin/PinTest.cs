// Exercise the production picker through the private UI session pipe.
// Re-pin the selected image to measure its physical bounds without copying
// it to the system clipboard or keeping any captured pixels on disk.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

sealed class PinTest
{
    enum Scenario { Visible, HideDuringPick, ShowDuringPick, SeparatePng }
    readonly string exe, folder, image;
    readonly Rectangle monitor, sample;
    readonly Form document;

    PinTest(string exe, string folder, Form document, Rectangle monitor)
    {
        this.exe = exe;
        this.folder = folder;
        this.document = document;
        this.monitor = monitor;
        image = Path.Combine(folder, "sample.png");
        sample = new Rectangle(monitor.Left + (monitor.Width - 320) / 2,
                               monitor.Top + (monitor.Height - 180) / 2, 320, 180);
    }

    static void Pump(int ms)
    {
        var timer = Stopwatch.StartNew();
        do { Application.DoEvents(); Thread.Sleep(2); } while (timer.ElapsedMilliseconds < ms);
    }

    static void Until(Func<bool> ready, string operation)
    {
        var timer = Stopwatch.StartNew();
        while (!ready())
        {
            if (timer.ElapsedMilliseconds > 7000) throw new Exception("Timed out during " + operation);
            Pump(5);
        }
    }

    static IntPtr Window(Process p, string cls, string title = null, IntPtr exclude = default(IntPtr))
    {
        IntPtr w = IntPtr.Zero;
        Until(() => {
            if (p.HasExited) throw new Exception("Unexpected exit waiting for " + (cls ?? title));
            w = Win.Find(p.Id, cls, title, IntPtr.Zero);
            return w != IntPtr.Zero && w != exclude;
        }, cls ?? title);
        return w;
    }

    static Rectangle Bounds(IntPtr w)
    {
        Win.Rect r;
        if (!Win.GetWindowRect(w, out r)) throw new Exception("Lost test window");
        return Rectangle.FromLTRB(r.Left, r.Top, r.Right, r.Bottom);
    }

    static void Send(Process p, IntPtr w, int msg, int wp, int lp)
    {
        if (p.HasExited || !Win.Owns(w, p.Id) || !Win.PostMessage(w, msg, (IntPtr)wp, (IntPtr)lp))
            throw new Exception(String.Format("Lost test window for message 0x{0:X}, pid={1}, hwnd={2}", msg, p.Id, w));
    }

    static void Command(Process app, char command)
    {
        if (command == 'S' && !Win.Owns(Win.GetForegroundWindow(), app.Id) && !Win.AllowSetForegroundWindow(app.Id))
            throw new Exception("Cannot grant foreground to test picker");
        app.StandardInput.BaseStream.WriteByte((byte)command);
        app.StandardInput.BaseStream.Flush();
    }

    static IntPtr Pin(Process p, IntPtr editor, IntPtr previous)
    {
        Pump(220); // Let GPUI present and attach the keyboard handler.
        int scan = ((int)Win.MapVirtualKey('P', 0) << 16) | 1;
        Send(p, editor, 0x100, 'P', scan);
        Send(p, editor, 0x101, 'P', scan | unchecked((int)0xc0000000));
        Until(() => !Win.IsWindowVisible(editor), "closing editor");
        return Window(p, "SnapRust.Pin", null, previous);
    }

    static void Toggle(Process app, IntPtr pin, bool visible)
    {
        Command(app, 'h');
        Until(() => Win.Owns(pin, app.Id) && Win.IsWindowVisible(pin) == visible, "toggling pin");
    }

    void CheckDocument(IntPtr pin)
    {
        // A failed click could select the whole underlying window. Verify the
        // synthetic document, including its edges, before opening the picker.
        if (Screen.FromPoint(Cursor.Position).Bounds != monitor || !document.Bounds.Contains(sample))
            throw new Exception("Test display changed");
        for (int x = 0; x <= 12; ++x)
            for (int y = 0; y <= 8; ++y)
            {
                var point = new Point(document.Left + (document.Width - 1) * x / 12,
                                      document.Top + (document.Height - 1) * y / 8);
                var root = Win.GetAncestor(Win.WindowFromPoint(point), 2);
                if (root == IntPtr.Zero || (root != document.Handle && root != pin))
                    throw new Exception("Test document obstructed");
            }
    }

    int Packed(int x, int y)
    {
        return (x - monitor.Left) | ((y - monitor.Top) << 16);
    }

    IntPtr Pick(Process app, Rectangle target, IntPtr pin, Scenario scenario)
    {
        CheckDocument(pin);
        Command(app, 'S');
        var picker = Window(app, "SnapRust.RegionPicker");
        Until(() => Win.GetForegroundWindow() == picker, "picker activation");
        if (Bounds(picker) != monitor) throw new Exception("Picker on wrong display");
        int start = Packed(target.Left, target.Top), end = Packed(target.Right, target.Bottom);
        Send(app, picker, 0x200, 0, start); // Hover before changing visibility.
        Pump(80);
        if (pin != IntPtr.Zero && (scenario == Scenario.HideDuringPick || scenario == Scenario.ShowDuringPick))
            Toggle(app, pin, scenario == Scenario.ShowDuringPick);
        Send(app, picker, 0x201, 1, start);
        // Post a click in one burst. A real mouse move between synthetic
        // down and up messages would correctly turn it into an empty drag.
        if (start != end) {
            Pump(40);
            Send(app, picker, 0x200, 1, end);
        }
        Send(app, picker, 0x202, 0, end);
        return Window(app, null, "SnapRust · 截图编辑");
    }

    [DllImport("user32.dll")]
    static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);

    void Check(Process app, Process file, Scenario scenario)
    {
        Process owner = file ?? app;
        var editor = file == null ? Pick(app, sample, IntPtr.Zero, scenario)
                                  : Window(file, null, "SnapRust · Windows PNG 编辑预览");
        var first = Pin(owner, editor, IntPtr.Zero);
        // File preview may start on the primary screen. Only reposition the
        // pin created by our own file process. Preserve its size and Z order.
        if (file != null && !document.Bounds.Contains(Bounds(first)) &&
            (!Win.Owns(first, file.Id) || !SetWindowPos(first, IntPtr.Zero, sample.X, sample.Y, 0, 0, 0x15)))
            throw new Exception("Cannot move file pin to test display");
        Pump(120);
        var original = Bounds(first);
        var hit = new Point(original.Left + original.Width / 2, original.Top + original.Height / 2);
        if (original.Size != sample.Size || !document.Bounds.Contains(original) ||
            Win.GetAncestor(Win.WindowFromPoint(hit), 2) != first)
            throw new Exception("Initial test pin missing or obstructed");
        if (scenario == Scenario.ShowDuringPick) Toggle(app, first, false);
        editor = Pick(app, new Rectangle(hit, Size.Empty), first, scenario);
        var second = Pin(app, editor, first);
        var expected = scenario == Scenario.HideDuringPick ? document.Bounds : original;
        var actual = Bounds(second);
        if (actual.Size != expected.Size || Math.Abs(actual.X - expected.X) > 1 ||
            Math.Abs(actual.Y - expected.Y) > 1)
            throw new Exception(scenario + " expected " + expected + ", got " + actual);
        Send(app, second, 0x10, 0, 0);
        Send(owner, first, 0x10, 0, 0);
        Command(app, 'Q');
        Console.WriteLine("{0} verified {1}x{2}", scenario, actual.Width, actual.Height);
    }

    Process Start(string args, bool session)
    {
        var info = new ProcessStartInfo(exe, args) {
            RedirectStandardInput = session, RedirectStandardError = true, RedirectStandardOutput = true,
            UseShellExecute = false, CreateNoWindow = true
        };
        info.EnvironmentVariables["LOCALAPPDATA"] = folder;
        return Process.Start(info);
    }

    static void Stop(Process p)
    {
        if (p == null) return;
        using (p)
            if (!p.WaitForExit(2500)) { p.Kill(); p.WaitForExit(); }
    }

    void Run()
    {
        using (var bitmap = new Bitmap(sample.Width, sample.Height))
        using (var g = Graphics.FromImage(bitmap))
        {
            g.Clear(Color.SteelBlue);
            g.FillEllipse(Brushes.White, 22, 22, 100, 70);
            bitmap.Save(image, System.Drawing.Imaging.ImageFormat.Png);
        }
        foreach (Scenario scenario in Enum.GetValues(typeof(Scenario)))
        {
            document.Activate();
            Pump(100);
            Console.WriteLine("Testing {0}", scenario);
            var app = Start("--snaprust-ui-session", true);
            Process file = null;
            try
            {
                if (scenario == Scenario.SeparatePng) file = Start("\"" + image + "\"", false);
                Check(app, file, scenario);
            }
            finally { Stop(file); Stop(app); }
            Pump(150);
        }
    }

    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length != 1 || !File.Exists(args[0])) return 2;
        Win.SetThreadDpiAwarenessContext((IntPtr)(-4));
        var encoding = Console.InputEncoding;
        var dir = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "SnapRust-pin-" + Guid.NewGuid().ToString("N")));
        try
        {
            Console.InputEncoding = new UTF8Encoding(false);
            var monitor = Screen.FromPoint(Cursor.Position).Bounds;
            var area = Rectangle.Inflate(monitor, -monitor.Width / 6, -monitor.Height / 6);
            using (var doc = new Form {
                StartPosition = FormStartPosition.Manual, FormBorderStyle = FormBorderStyle.None,
                TopMost = true, ShowInTaskbar = true, BackColor = Color.SlateBlue, Bounds = area
            })
            {
                doc.Show();
                doc.Bounds = area;
                doc.Activate();
                Pump(300);
                if (Bounds(doc.Handle) != area || area.Width <= 320 || area.Height <= 180)
                    throw new Exception("Display too small or test document resized");
                new PinTest(args[0], dir.FullName, doc, monitor).Run();
            }
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e); return 1; }
        finally
        {
            Console.InputEncoding = encoding;
            File.Delete(Path.Combine(dir.FullName, "sample.png"));
            if (Directory.GetFileSystemEntries(dir.FullName).Length == 0) dir.Delete();
        }
    }
}
