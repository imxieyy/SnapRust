// Exercise the packaged editor with a disposable image and shortcut profile.
// All messages go to the test process. No desktop capture or clipboard use.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Threading;

sealed class SaveTest
{
    const int F8 = 0x77;
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr w);
    readonly Process app;
    readonly string folder;
    IntPtr editor;

    SaveTest(Process p, string directory) { app = p; folder = directory; }

    void Until(Func<bool> ready, string reason)
    {
        var timer = Stopwatch.StartNew();
        while (!ready())
        {
            if (app.HasExited || timer.ElapsedMilliseconds > 6500) throw new Exception(reason);
            Thread.Sleep(10);
        }
    }

    IntPtr Find(string cls, string title = null, IntPtr parent = default(IntPtr))
    {
        IntPtr w = IntPtr.Zero;
        Until(() => (w = Win.Find(app.Id, cls, title, parent)) != IntPtr.Zero, "Missing " + (title ?? cls));
        return w;
    }

    void Send(IntPtr w, int msg, int wp = 0, int lp = 0)
    {
        if (app.HasExited || !Win.Owns(w, app.Id) || !Win.PostMessage(w, msg, (IntPtr)wp, (IntPtr)lp))
            throw new Exception("Lost test window");
    }

    void Key(IntPtr w, int key)
    {
        int scan = ((int)Win.MapVirtualKey((uint)key, 0) << 16) | 1;
        Send(w, 0x100, key, scan);
        Send(w, 0x101, key, scan | unchecked((int)0xc0000000));
    }

    IntPtr TypeAnnotation()
    {
        editor = Find(null, "SnapRust · Windows PNG 编辑预览");
        Thread.Sleep(250);
        Key(editor, 'T');
        Thread.Sleep(150);
        Win.Rect r;
        if (!Win.GetWindowRect(editor, out r)) throw new Exception("Missing test bounds");
        int point = (r.Right - r.Left) / 2 | (((r.Bottom - r.Top) / 2) << 16);
        Send(editor, 0x200, 0, point);
        Send(editor, 0x201, 1, point);
        Send(editor, 0x202, 0, point);
        var edit = Find("Edit", null, Find("Static"));
        Send(edit, 0x102, 'A', 1);
        Send(edit, 0x102, 'B', 1);
        Thread.Sleep(150);
        return edit;
    }

    IntPtr SaveAs(IntPtr source, string path)
    {
        Key(source, F8);
        var dialog = Find("#32770", "另存截图");
        Thread.Sleep(300);
        var field = Find("Edit", null, dialog);
        IntPtr result;
        if (!Win.Owns(field, app.Id) ||
            Win.SendMessageTimeout(field, 0xc, IntPtr.Zero, path, 2, 1500, out result) == IntPtr.Zero ||
            result == IntPtr.Zero) throw new Exception("Cannot set output path");
        Thread.Sleep(100);
        Send(Win.GetDlgItem(dialog, 1), 0xf5);
        return dialog;
    }

    void Check()
    {
        string original = Path.Combine(folder, "保留");
        string output = Path.Combine(folder, "文字标注");
        File.WriteAllText(original + ".png", "untouched");
        var dialog = SaveAs(TypeAnnotation(), original);
        // Windows must resolve .png before the overwrite prompt.
        IntPtr prompt = IntPtr.Zero;
        Until(() => {
            prompt = Win.Find(app.Id, "#32770", null, IntPtr.Zero);
            return prompt != IntPtr.Zero && prompt != dialog && !IsWindowEnabled(dialog);
        }, "No overwrite prompt for implicit PNG extension");
        Send(prompt, 0x466, 7); // TDM_CLICK_BUTTON, IDNO
        Until(() => !Win.IsWindowVisible(prompt) && IsWindowEnabled(dialog), "Save dialog did not return");
        Send(Win.GetDlgItem(dialog, 2), 0xf5);
        Until(() => !Win.IsWindowVisible(dialog) && Win.IsWindowVisible(editor), "Cancel lost editor");
        Thread.Sleep(200);
        if (File.Exists(original) || File.ReadAllText(original + ".png") != "untouched")
            throw new Exception("Unexpected overwrite");
        Console.WriteLine("F8 while typing, extension resolution, overwrite refusal and cancellation passed");

        SaveAs(editor, output + ".jpg");
        var warning = Find("#32770", "SnapRust");
        Send(warning, 0x10);
        Until(() => !Win.IsWindowVisible(warning) && Win.IsWindowVisible(editor), "Rejected filename lost editor");
        Thread.Sleep(200);
        if (File.Exists(output + ".jpg") || File.Exists(output + ".jpg.png") || File.Exists(output + ".png"))
            throw new Exception("Unexpected output for non-PNG filename");
        Console.WriteLine("Refused non-PNG filename");

        SaveAs(editor, output);
        Until(() => File.Exists(output + ".png"), "No PNG after retry");
        if (!app.WaitForExit(5000) || app.ExitCode != 0 || File.Exists(output))
            throw new Exception("Unexpected output or exit");
        using (var image = new Bitmap(output + ".png"))
        {
            if (image.Width != 1400 || image.Height != 800 || image.RawFormat.Guid != ImageFormat.Png.Guid)
                throw new Exception("Wrong image format or dimensions");
            for (int y = 240; y < 640; y++)
                for (int x = 480; x < 1000; x++)
                    if (image.GetPixel(x, y).ToArgb() != Color.SteelBlue.ToArgb())
                    {
                        Console.WriteLine("Saved annotation retained after retry, auto .png passed");
                        return;
                    }
            throw new Exception("Missing annotation");
        }
    }

    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length != 1 || !File.Exists(args[0])) return 2;
        Win.SetThreadDpiAwarenessContext((IntPtr)(-4));
        var dir = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "SnapRust-save-" + Guid.NewGuid().ToString("N")));
        var profile = dir.CreateSubdirectory("SnapRust");
        string input = Path.Combine(dir.FullName, "input.png");
        string config = Path.Combine(profile.FullName, "shortcuts.txt");
        try
        {
            File.WriteAllText(config, "save=f8\n");
            using (var image = new Bitmap(1400, 800))
            {
                using (var g = Graphics.FromImage(image)) g.Clear(Color.SteelBlue);
                image.Save(input, ImageFormat.Png);
            }
            var info = new ProcessStartInfo(args[0], "\"" + input + "\"") {
                CreateNoWindow = true, UseShellExecute = false, WorkingDirectory = dir.FullName
            };
            info.EnvironmentVariables["LOCALAPPDATA"] = dir.FullName;
            using (var app = Process.Start(info))
            {
                try { new SaveTest(app, dir.FullName).Check(); }
                finally { if (!app.HasExited) { app.Kill(); app.WaitForExit(); } }
            }
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 1; }
        finally
        {
            File.Delete(config);
            foreach (string name in new[] { "input.png", "保留", "保留.png", "文字标注", "文字标注.png", "文字标注.jpg", "文字标注.jpg.png" })
                File.Delete(Path.Combine(dir.FullName, name));
            if (Directory.GetFileSystemEntries(profile.FullName).Length == 0) profile.Delete();
            if (Directory.GetFileSystemEntries(dir.FullName).Length == 0) dir.Delete();
        }
    }
}
