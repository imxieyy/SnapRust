// Exercise the production Windows executable through its private session pipe.
// This driver owns both the document and the child process for the entire run.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading;
using System.Windows.Forms;

sealed class ScrollTest
{
    readonly ScrollDocument doc;
    readonly Process app;
    readonly string folder;
    IntPtr editor, bar;
    Rectangle crop { get { return doc.Crop; } }
    readonly uint clipboard;

    ScrollTest(Process process, ScrollDocument document, string temp)
    {
        app = process;
        doc = document;
        folder = temp;
        clipboard = Win.GetClipboardSequenceNumber();
    }

    static void Pump(int ms)
    {
        var timer = Stopwatch.StartNew();
        do { Application.DoEvents(); Thread.Sleep(4); } while (timer.ElapsedMilliseconds < ms);
    }

    void Until(Func<bool> condition, string stage, int timeout = 6000)
    {
        var timer = Stopwatch.StartNew();
        while (!condition())
        {
            if (app.HasExited) throw new Exception("UI exited during " + stage + " code " + app.ExitCode);
            if (timer.ElapsedMilliseconds > timeout) throw new Exception("Timeout: " + stage);
            Pump(10);
        }
    }

    IntPtr WaitWindow(string cls, string title = null)
    {
        IntPtr w = IntPtr.Zero;
        Until(() => (w = Win.Find(app.Id, cls, title, IntPtr.Zero)) != IntPtr.Zero, cls ?? title);
        return w;
    }

    void Send(IntPtr window, int msg, int w, int l)
    {
        if (!Win.Owns(window, app.Id) || !Win.PostMessage(window, msg, (IntPtr)w, (IntPtr)l))
            throw new Exception("Invalid test window");
    }

    static int XY(int x, int y) { return (y << 16) | (x & 65535); }

    void Key(IntPtr window, int vk)
    {
        int scan = (int)Win.MapVirtualKey((uint)vk, 0) << 16;
        Send(window, 0x100, vk, scan | 1);
        Send(window, 0x101, vk, scan | unchecked((int)0xc0000001));
    }

    void Drag(IntPtr window, int start, int end)
    {
        Send(window, 0x200, 0, start);
        Send(window, 0x201, 1, start);
        Pump(40);
        Send(window, 0x200, 1, end);
        Pump(40);
        Send(window, 0x202, 0, end);
    }

    void CheckRegion()
    {
        var area = doc.RectangleToScreen(crop);
        for (int i = 0; i <= 12; i++)
        for (int j = 0; j <= 8; j++)
        {
            var p = new Point(area.Left + i * (area.Width - 1) / 12, area.Top + j * (area.Height - 1) / 8);
            if (Win.GetAncestor(Win.WindowFromPoint(p), 2) != doc.Handle)
                throw new Exception("Test document obscured");
        }
    }

    // Send the resident's Select or direct long-screenshot command.
    // This uses the private pipe rather than desktop-wide hotkeys.
    void Select(bool directScroll)
    {
        doc.ScrollTo(0);
        Win.SetForegroundWindow(doc.Handle);
        Pump(160);
        CheckRegion();
        if (Screen.FromPoint(Cursor.Position).Bounds != doc.Bounds) throw new Exception("Monitor changed");
        Win.AllowSetForegroundWindow(app.Id);
        app.StandardInput.BaseStream.WriteByte((byte)(directScroll ? 'l' : 'S'));
        app.StandardInput.BaseStream.Flush();
        var picker = WaitWindow("SnapRust.RegionPicker");
        Pump(120);
        Win.Rect frame;
        if (!Win.GetWindowRect(picker, out frame) || frame.Left != doc.Left || frame.Top != doc.Top ||
            frame.Right != doc.Right || frame.Bottom != doc.Bottom)
            throw new Exception("Picker is not on the test display");
        Drag(picker, XY(crop.Left, crop.Top), XY(crop.Right, crop.Bottom));
        if (directScroll)
        {
            // The launch action hides the editor as soon as it opens.
            WaitWindow("SnapRust.ScrollBar");
            editor = Win.Find(app.Id, null, "SnapRust · 截图编辑", IntPtr.Zero, false);
            if (editor == IntPtr.Zero) throw new Exception("Direct capture lost its editor");
            return;
        }
        editor = WaitWindow(null, "SnapRust · 截图编辑");
        Pump(300);
    }

    void Start(bool click, bool directScroll = false)
    {
        if (click)
        {
            double dpi = Win.GetDpiForWindow(editor) / 96.0;
            if (doc.Width < 600 * dpi || crop.Right < 589 * dpi || crop.Bottom + 50 * dpi > doc.Height)
                throw new Exception("Need space for a full toolbar below the selection");
            // Scroll has eleven buttons and two dividers to its right on the full bar.
            const int scrollFromRight = 6 + 11 * 32 + 2 * 9 + 16;
            int pos = XY(crop.Right - (int)Math.Round(scrollFromRight * dpi), crop.Bottom + (int)Math.Round(29 * dpi));
            Drag(editor, pos, pos);
        }
        else if (!directScroll) Key(editor, 'L');
        bar = WaitWindow("SnapRust.ScrollBar");
        Until(() => !Win.IsWindowVisible(editor), "editor hidden");
        Pump(260);
        CheckRegion();
        Height(0);
    }

    string Status() { return Win.Text(Win.GetDlgItem(bar, 100)); }

    void Height(int added)
    {
        var expected = " " + (crop.Height + added) + " px";
        Until(() => Status().EndsWith(expected), "status " + expected, 2400);
    }

    void Move(int y)
    {
        CheckRegion();
        doc.ScrollTo(y);
        Height(y);
    }

    void End(bool finish, bool keyboard)
    {
        var timer = Stopwatch.StartNew();
        if (keyboard)
        {
            if (Win.GetForegroundWindow() != bar) throw new Exception("No toolbar focus");
            Key(bar, finish ? 13 : 27);
        }
        else Send(Win.GetDlgItem(bar, finish ? 1 : 2), 0xf5, 0, 0);
        Until(() => !Win.IsWindowVisible(bar) && Win.IsWindowVisible(editor), "restore editor");
        Console.Write("restore_ms={0} ", timer.ElapsedMilliseconds);
        Pump(250);
        if (Win.Find(app.Id, "SnapRust.ScrollEdge", null, IntPtr.Zero) != IntPtr.Zero)
            throw new Exception("Lingering border");
    }

    // The point falls in the dark margin in overview and on the light page
    // in detail. Check each transition before a wheel event can enter detail.
    void CheckReview(bool detail)
    {
        var p = doc.PointToScreen(new Point((doc.Width + crop.Width) / 2 - 102, doc.Height / 2 - 80));
        Func<bool> visible = () => Win.Owns(editor, app.Id) && Win.IsWindowVisible(editor)
            && Win.GetAncestor(Win.WindowFromPoint(p), 2) == editor;
        using (var pixel = new Bitmap(1, 1))
        using (var g = Graphics.FromImage(pixel))
        {
            Until(() => {
                if (!visible()) throw new Exception("Preview obstructed");
                g.CopyFromScreen(p, Point.Empty, pixel.Size);
                if (!visible()) throw new Exception("Preview moved");
                var c = pixel.GetPixel(0, 0);
                return detail ? c.B > 150 && c.G > 100 : c.R < 42 && c.G < 42 && c.B < 42;
            }, detail ? "detail view" : "overview", 1500);
        }
    }

    void MarkTail(bool trim, bool undo)
    {
        // All review gestures below must operate on the stitched texture.
        // Move the fixture back to the top before switching to detail mode.
        doc.ScrollTo(0);
        CheckReview(false);
        Key(editor, 32);
        CheckReview(true);
        Key(editor, 'L');
        CheckReview(false);
        Key(editor, 32);
        CheckReview(true);
        int pos = XY(doc.Left + doc.Width / 2, doc.Top + doc.Height / 2);
        for (int i = 0; i < 40; i++)
        {
            Send(editor, 0x20a, -360 << 16, pos);
            Pump(12);
        }
        Pump(120);
        int bottom = doc.Height - (int)Math.Round(64 * Win.GetDpiForWindow(editor) / 96.0);
        int left = (doc.Width - crop.Width) / 2;
        Key(editor, 'X');
        Pump(120);
        Drag(editor, XY(left + 130, bottom - 210), XY(left + 370, bottom - 148));
        Pump(150);
        Key(editor, 'M');
        Pump(90);
        Drag(editor, XY(left + 390, bottom - 210), XY(left + 550, bottom - 148));
        Pump(120);
        Key(editor, 0x75); // Undo the mosaic.
        Pump(100);
        if (!undo)
        {
            Key(editor, 0x76); // Redo it.
            Pump(120);
        }
        if (trim)
        {
            Key(editor, 'V');
            Pump(150);
            int right = left + crop.Width;
            Drag(editor, XY(right, bottom), XY(right - 100, bottom - 70));
            Pump(160);
        }
    }

    void Save(int height, bool mark, bool trim, int tile)
    {
        var png = Path.Combine(folder, Guid.NewGuid().ToString("N") + ".png");
        Key(editor, 0x77); // F8, bound to Save only in this child.
        var dialog = WaitWindow("#32770");
        Pump(280);
        var edit = Win.Find(app.Id, "Edit", null, dialog);
        IntPtr result;
        if (!Win.Owns(edit, app.Id) ||
            Win.SendMessageTimeout(edit, 0x0c, IntPtr.Zero, png, 2, 1500, out result) == IntPtr.Zero ||
            result == IntPtr.Zero) throw new Exception("Cannot set output path");
        Pump(100);
        try
        {
            Send(Win.GetDlgItem(dialog, 1), 0xf5, 0, 0);
            Until(() => File.Exists(png) && !Win.IsWindowVisible(editor), "PNG export", 10000);
            doc.Verify(png, height, mark, trim, tile);
        }
        finally { File.Delete(png); }
        Console.WriteLine("verified_png={0}x{1}", crop.Width - (trim ? 100 : 0), crop.Height + height - (trim ? 70 : 0));
    }

    void Pin(int height)
    {
        var timer = Stopwatch.StartNew();
        Key(editor, 'P');
        var pin = WaitWindow("SnapRust.Pin");
        Until(() => !Win.IsWindowVisible(editor), "pin replaces editor");
        Win.Rect r;
        if (!Win.GetWindowRect(pin, out r) || r.Left < doc.Left || r.Right > doc.Right ||
            r.Top < doc.Top || r.Bottom > doc.Bottom ||
            Math.Abs((r.Bottom - r.Top) * (double)crop.Width / (crop.Height + height) - (r.Right - r.Left)) > 1)
            throw new Exception("Invalid long pin bounds");
        Console.WriteLine("pin_ms={0} size={1}x{2}", timer.ElapsedMilliseconds, r.Right - r.Left, r.Bottom - r.Top);
        Pump(180);
        Key(pin, 27);
        Until(() => !Win.IsWindowVisible(pin), "pin Escape");
    }

    // Switch focus only between our document and this disposable UI child.
    void FocusWindow(IntPtr target)
    {
        int owner, renderer;
        var a = Win.GetWindowThreadProcessId(doc.Handle, out owner);
        var b = Win.GetWindowThreadProcessId(bar, out renderer);
        var active = Win.GetForegroundWindow();
        if (owner != Process.GetCurrentProcess().Id || renderer != app.Id ||
            (active != doc.Handle && active != bar) || !Win.AttachThreadInput(a, b, true))
            throw new Exception("Cannot pair test windows");
        try
        {
            Win.SetForegroundWindow(target);
            Win.SetFocus(target);
        }
        finally { Win.AttachThreadInput(a, b, false); }
        Until(() => Win.GetForegroundWindow() == target, "switch test focus");
    }

    void CheckAnnotationGuard()
    {
        Key(editor, 'X');
        Pump(90);
        Drag(editor, XY(crop.X + 100, crop.Y + 90), XY(crop.X + 250, crop.Y + 150));
        Pump(100);
        Key(editor, 'L');
        Pump(280);
        if (!Win.IsWindowVisible(editor) || Win.Find(app.Id, "SnapRust.ScrollBar", null, IntPtr.Zero) != IntPtr.Zero)
            throw new Exception("Annotated capture must be refused");
        Key(editor, 0x75);
        Pump(110);
    }

    // A posted WM_KEYDOWN to an inactive toolbar is deliberately rejected.
    // Generate Escape only while our disposable foreground window owns input.
    void PressEscape(IntPtr target, Action whileHeld = null)
    {
        Pump(80);
        CheckRegion();
        foreach (int key in new[] { 16, 17, 18, 27, 91, 92 })
            if (Win.GetAsyncKeyState(key) < 0) throw new Exception("Testing keys already held");
        if (!Win.Owns(target, Process.GetCurrentProcess().Id) || Win.GetForegroundWindow() != target)
            throw new Exception("Refusing Escape outside the test window");
        try
        {
            Win.keybd_event(27, 1, 0, UIntPtr.Zero);
            if (whileHeld != null) whileHeld();
            Pump(120);
        }
        finally { Win.keybd_event(27, 1, 2, UIntPtr.Zero); }
    }

    void CheckUnrelatedEscape()
    {
        using (var unrelated = new Form { FormBorderStyle = FormBorderStyle.None,
            StartPosition = FormStartPosition.Manual, ShowInTaskbar = false, TopMost = true,
            Bounds = new Rectangle(doc.Left, doc.Top, 32, 32) })
        {
            unrelated.Show();
            unrelated.Activate();
            PressEscape(unrelated.Handle);
            Pump(180);
            if (!Win.IsWindowVisible(bar)) throw new Exception("Unrelated Escape cancelled capture");
            PressEscape(unrelated.Handle, () => {
                // A popup can dismiss on the down event and hand focus
                // back to the page before Escape has been released.
                unrelated.Close();
                doc.Activate();
                Until(() => Win.GetForegroundWindow() == doc.Handle, "popup returned focus");
            });
            Pump(160);
            if (!Win.IsWindowVisible(bar)) throw new Exception("Popup Escape leaked into document");
        }
        doc.Activate();
        Until(() => Win.GetForegroundWindow() == doc.Handle, "document reactivated");
    }

    void DocumentEscape(string mode, int step)
    {
        FocusWindow(doc.Handle);
        if (mode == "documentEsc")
        {
            Move(step);
            CheckUnrelatedEscape();
            Move(step * 2);
        }
        else if (mode == "missEsc")
        {
            Move(step);
            doc.ScrollTo(0);
            Until(() => Status().Contains("回滚"), "misaligned before Escape");
            Height(step);
        }
        else if (mode == "limitEsc") ScrollPage("limit", step);
        PressEscape(doc.Handle);
        Until(() => !Win.IsWindowVisible(bar) && Win.IsWindowVisible(editor), "cancel from document");
        Pump(250);
        if (mode == "startEsc")
        {
            Until(() => Win.GetForegroundWindow() == editor, "editor regained focus");
            Send(editor, 0x100, 27, (1 << 30) | 0x10001); // Held key must not cascade.
            Pump(100);
            if (!Win.IsWindowVisible(editor)) throw new Exception("Held Escape closed the editor");
            Key(editor, 27);
            Until(() => !Win.IsWindowVisible(editor), "second Escape closes editor");
            Console.WriteLine("verified_second_escape");
        }
    }

    int ScrollPage(string mode, int step)
    {
        int added = 0;
        if (mode == "hover" || mode == "periodic")
        {
            doc.ScrollTo(32);
            Pump(550);
            Height(0);
        }
        else if (doc.IsTable)
        {
            int count = mode == "table" ? 26 : 40;
            int delta = mode == "table" ? 320 : 32;
            for (int i = 1; i <= count; i++)
            {
                added = i * delta;
                if (mode == "short")
                {
                    CheckRegion();
                    // One wheel notch advances exactly 32 physical pixels.
                    int center = XY(doc.Left + doc.Width / 2, doc.Top + doc.Height / 2);
                    if (!Win.PostMessage(doc.Handle, 0x20a, (IntPtr)(-120 << 16), (IntPtr)center))
                        throw new Exception("Cannot scroll test document");
                    Height(added);
                    if (i == 15) Pump(450);
                }
                else if (mode == "fast" && i % 3 != 0 && i != count)
                {
                    CheckRegion();
                    doc.ScrollTo(added);
                    Pump(18);
                }
                else Move(added);
                if (i == 2 && mode == "table") Console.Write("second_px={0} ", crop.Height + added);
            }
        }
        else if (mode == "tiny")
        {
            added = 1;
            Move(added);
        }
        else if (mode == "reverse")
        {
            Move(step);
            Move(2 * step);
            doc.ScrollTo(step);
            Until(() => Status().Contains("回滚"), "reverse rejected");
            Height(2 * step);
            doc.ScrollTo(2 * step + crop.Height);
            Pump(350);
            Height(2 * step);
            added = 3 * step;
            Move(added);
        }
        else if (mode == "continuous")
        {
            for (int i = 1; i <= 40; i++)
            {
                CheckRegion();
                added = i * (step / 5);
                doc.ScrollTo(added);
                Pump(48);
            }
        }
        else if (mode == "limit" || mode == "overflow")
        {
            int limit = Math.Min(16000, (64 * 1024 * 1024 / 4) / crop.Width);
            while (crop.Height + added + step < limit)
            {
                added += step;
                Move(added);
            }
            if (mode == "limit")
            {
                added = limit - crop.Height;
                Move(added);
            }
            // Go one row past the budget even when the step divides it exactly.
            else doc.ScrollTo(limit - crop.Height + 1);
            Until(() => Status().Contains("上限"), "capacity");
            Height(added);
            doc.ScrollTo(0);
            Pump(320);
            Height(added);
        }
        else if (mode != "still")
        {
            for (int i = 1; i <= 8; i++) Move(i * step);
            added = 8 * step;
        }
        if (mode == "last")
        {
            // Paint one more step and finish without waiting for an acknowledgement.
            added += step;
            doc.ScrollTo(added);
        }
        return added;
    }

    void CheckCase(string mode)
    {
        Console.Write(mode + " ");
        doc.Configure(mode);
        Select(mode == "shortcut");
        if (mode == "guard") CheckAnnotationGuard();
        Start(mode == "icon", mode == "shortcut");
        int step = Math.Min(320, crop.Height / 3);
        int added = 0;
        if (mode == "restart")
        {
            Move(step);
            End(false, false);
            doc.ScrollTo(0);
            Start(false);
        }
        if (mode == "focus")
        {
            FocusWindow(doc.Handle);
            Key(bar, 27);
            Key(bar, 13);
            Pump(320);
            if (!Win.IsWindowVisible(bar)) throw new Exception("Inactive bar accepted a key");
            FocusWindow(bar);
        }
        if (mode == "documentEsc" || mode == "startEsc" || mode == "missEsc" || mode == "limitEsc")
            DocumentEscape(mode, step);
        else if (mode == "finishEsc")
        {
            Move(step);
            if (Win.GetForegroundWindow() != bar) throw new Exception("No toolbar focus");
            Send(Win.GetDlgItem(bar, 1), 0xf5, 0, 0);
            Key(bar, 27);
            Until(() => !Win.IsWindowVisible(bar) && Win.IsWindowVisible(editor), "cancel after finish");
            Pump(250);
        }
        else if (mode == "cancel" || mode == "escape" || mode == "display")
        {
            for (int i = 1; i <= 4; i++) Move(i * step);
            if (mode == "display")
            {
                // Notify only the test control. No system display settings change.
                added = 4 * step;
                Send(bar, 0x7e, 32, XY(doc.Width, doc.Height));
                Until(() => !Win.IsWindowVisible(bar) && Win.IsWindowVisible(editor), "display change");
                Pump(200);
            }
            else End(false, mode == "escape");
        }
        else if (mode == "idle")
        {
            Move(step);
            var clock = Stopwatch.StartNew();
            Until(() => {
                if (!Win.IsWindowVisible(bar)) return Win.IsWindowVisible(editor);
                CheckRegion();
                Pump(150);
                return false;
            }, "auto finish", 63000);
            if (clock.ElapsedMilliseconds < 59000) throw new Exception("Premature timeout");
            Console.Write("idle_ms={0} ", clock.ElapsedMilliseconds);
            added = step;
            Pump(220);
        }
        else
        {
            added = ScrollPage(mode, step);
            End(true, mode == "reverse");
        }
        bool mark = mode == "mark" || mode == "trim" || mode == "undo" || mode == "markedPin";
        bool trim = mode == "trim";
        if (mark) MarkTail(trim, mode == "undo");
        if (mode == "pin" || mode == "markedPin") Pin(added);
        else if (mode != "startEsc")
        {
            int tile = mark && mode != "undo" ? (int)Math.Round(12 * Win.GetDpiForWindow(editor) / 96.0) : 0;
            Save(added, mark, trim, tile);
        }
        if (Win.GetClipboardSequenceNumber() != clipboard) throw new Exception("Clipboard changed during test");
    }

    void Run(string cases)
    {
        Console.WriteLine("Monitor {0}x{1} at {2} DPI. Selection {3}x{4}.",
            doc.Width, doc.Height, Win.GetDpiForWindow(doc.Handle), crop.Width, crop.Height);
        foreach (var name in cases.Split(',')) CheckCase(name);
    }

    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length != 2 || !File.Exists(args[0])) return 2;
        Win.SetThreadDpiAwarenessContext((IntPtr)(-4));
        var encoding = Console.InputEncoding;
        var folder = Path.Combine(Path.GetTempPath(), "SnapRust-scroll-" + Guid.NewGuid().ToString("N"));
        var local = Directory.CreateDirectory(Path.Combine(folder, "SnapRust"));
        var config = Path.Combine(local.FullName, "shortcuts.txt");
        File.WriteAllText(config, "save=f8\nundo=f6\nredo=f7\n");
        try
        {
            var monitor = Screen.FromPoint(Cursor.Position).Bounds;
            using (var document = new ScrollDocument(monitor))
            {
                document.Show();
                document.Activate();
                Pump(150);
                if (document.Bounds != monitor) throw new Exception("Document bounds changed");
                // The inherited single-byte command protocol has no BOM.
                Console.InputEncoding = new UTF8Encoding(false);
                var start = new ProcessStartInfo(args[0], "--snaprust-ui-session") {
                    RedirectStandardError = true, RedirectStandardInput = true, RedirectStandardOutput = true,
                    UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden
                };
                start.EnvironmentVariables["LOCALAPPDATA"] = folder;
                using (var process = Process.Start(start))
                {
                    bool completed = false;
                    try
                    {
                        new ScrollTest(process, document, folder).Run(args[1]);
                        completed = true;
                    }
                    finally
                    {
                        // A failed check may leave a modal save dialog or a live capture.
                        // Close only the disposable child, preserving the original failure.
                        if (completed && !process.HasExited)
                        {
                            process.StandardInput.BaseStream.WriteByte((byte)'Q');
                            process.StandardInput.Close();
                        }
                        if (!process.WaitForExit(completed ? 2000 : 0))
                        {
                            process.Kill();
                            process.WaitForExit();
                            if (completed) throw new Exception("UI did not quit");
                        }
                    }
                }
            }
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 1; }
        finally
        {
            Console.InputEncoding = encoding;
            File.Delete(config);
            if (Directory.GetFileSystemEntries(local.FullName).Length == 0) local.Delete();
            if (Directory.GetFileSystemEntries(folder).Length == 0) Directory.Delete(folder);
        }
    }
}
