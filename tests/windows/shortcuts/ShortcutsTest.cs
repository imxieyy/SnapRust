// Exercise a disposable tray and real dialog, without global input injection.
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32.SafeHandles;

sealed class ShortcutsTest
{
    const int Apply = 1, Close = 2, Field = 101, List = 102, Restore = 106;
    const int Clear = 107, Record = 109, Suggest = 110, Fill = 111;
    const int Global = 120, Editor = 121, Guide = 122, Toolbar = 123;
    const int Up = 140, Down = 141, First = 142, Last = 143, DefaultOrder = 144;
    const string DefaultTools = "Close Undo Redo Cover Qr Scroll Move Mosaic Ocr Arrow AnnotateText Brush Ellipse Rectangle Save Copy Pin";
    static readonly string TextFirst = "AnnotateText " + DefaultTools.Replace("AnnotateText ", "");
    static readonly int TextRow = Array.IndexOf(DefaultTools.Split(' '), "AnnotateText");
    static readonly int LastRow = DefaultTools.Split(' ').Length - 1;
    const int Command = 0x111, Click = 0xf5, KeyDown = 0x100;
    const int F13 = 0x7c, F14 = 0x7d, F15 = 0x7e, F16 = 0x7f, F19 = 0x82;
    const int GlobalOcrRow = 5, GlobalScrollRow = 6;
    const int Timeout = 3000;
    readonly string config, order;
    readonly NativeWindow blocker = new NativeWindow();
    Process app, ui;
    IntPtr tray, dialog;

    ShortcutsTest(string file, string toolbarFile) { config = file; order = toolbarFile; }

    // Window handles are borrowed on the driver thread only. All callbacks
    // and marshalled strings live until the corresponding user32 call returns.
    delegate bool Visitor(IntPtr w, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visitor f, IntPtr data);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr w, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr w, int id);
    [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent, IntPtr w);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr w, int msg, IntPtr wp, IntPtr lp, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr w, int msg, IntPtr wp, StringBuilder lp, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", SetLastError=true)] static extern bool RegisterHotKey(IntPtr w, int id, int mods, int vk);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr w, int id);
    [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();

    // Only walk process metadata. The snapshot owns no process handles.
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct ProcessEntry
    {
        public uint Size, Usage;
        public int Pid;
        public UIntPtr Heap;
        public uint Module, Threads;
        public int Parent, Priority;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=260)] public string Name;
    }
    [DllImport("kernel32.dll")] static extern SafeFileHandle CreateToolhelp32Snapshot(uint flags, uint pid);
    [DllImport("kernel32.dll")] static extern bool Process32FirstW(SafeFileHandle snapshot, ref ProcessEntry entry);
    [DllImport("kernel32.dll")] static extern bool Process32NextW(SafeFileHandle snapshot, ref ProcessEntry entry);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern bool QueryFullProcessImageName(IntPtr process, uint flags, StringBuilder path, ref uint size);

    // A newly started process can appear in the snapshot before MainModule
    // exists. Borrow the live process handle for this synchronous query only.
    static string ImagePath(Process process)
    {
        var path = new StringBuilder(32768);
        uint length = (uint)path.Capacity;
        return QueryFullProcessImageName(process.Handle, 0, path, ref length) ? path.ToString() : null;
    }

    Process WaitForChild()
    {
        var expected = ImagePath(app);
        Check(!String.IsNullOrEmpty(expected), "Cannot identify the test tray executable");
        var timer = Stopwatch.StartNew();
        while (!app.HasExited && timer.ElapsedMilliseconds < 8000)
        {
            using (var snapshot = CreateToolhelp32Snapshot(2, 0)) // TH32CS_SNAPPROCESS
            {
                var entry = new ProcessEntry { Size = (uint)Marshal.SizeOf(typeof(ProcessEntry)) };
                Check(!snapshot.IsInvalid && Process32FirstW(snapshot, ref entry), "Cannot inspect test process");
                do
                {
                    if (entry.Parent != app.Id) continue;
                    var child = Process.GetProcessById(entry.Pid);
                    // Hold the verified child handle through shutdown. Never match
                    // a running user's SnapRust by executable name alone.
                    if (child.StartTime >= app.StartTime &&
                        String.Equals(ImagePath(child), expected, StringComparison.OrdinalIgnoreCase)) return child;
                    child.Dispose();
                } while (Process32NextW(snapshot, ref entry));
            }
            Thread.Sleep(40);
        }
        throw new Exception("No direct UI child for the isolated tray");
    }

    static void Check(bool ok, string reason)
    {
        if (!ok) throw new Exception(reason);
    }

    // Ctrl+Alt+Shift+Fn combinations are reserved only by this test. Calling
    // RegisterHotKey is also a way to check for a real registration without
    // ever firing the key. Never unregister another window's shortcut.
    bool Free(int key, int modifiers = 7)
    {
        if (!RegisterHotKey(blocker.Handle, key, modifiers, key))
        {
            Check(Marshal.GetLastWin32Error() == 1409, "Could not check hotkey registration");
            return false;
        }
        Check(UnregisterHotKey(blocker.Handle, key), "Could not release test shortcut");
        return true;
    }

    bool Owned(IntPtr w, Process owner = null)
    {
        owner = owner ?? app;
        int pid;
        return !owner.HasExited && w != IntPtr.Zero && GetWindowThreadProcessId(w, out pid) != 0 && pid == owner.Id;
    }

    IntPtr WaitForWindow(string cls, string title, Process owner = null)
    {
        owner = owner ?? app;
        var timer = Stopwatch.StartNew();
        while (!owner.HasExited && timer.ElapsedMilliseconds < 8000)
        {
            IntPtr found = IntPtr.Zero;
            EnumWindows(delegate(IntPtr w, IntPtr unused) {
                if (!Owned(w, owner)) return true;
                var name = new StringBuilder(100);
                GetClassName(w, name, name.Capacity);
                if (name.ToString() != cls) return true;
                GetWindowText(w, name, name.Capacity);
                if (name.ToString() != title || (cls != "SnapRust.Tray" && !IsWindowVisible(w))) return true;
                if (cls == "SnapRust.RegionPicker" && GetForegroundWindow() != w) return true;
                found = w;
                return false;
            }, IntPtr.Zero);
            if (found != IntPtr.Zero) return found;
            Thread.Sleep(25);
        }
        throw new Exception("Unable to open the isolated " + title + " window");
    }

    IntPtr Control(int id)
    {
        Check(Owned(dialog), "Lost the test dialog");
        IntPtr child = GetDlgItem(dialog, id);
        Check(Owned(child) && IsChild(dialog, child), "Missing test control " + id);
        return child;
    }

    int Send(IntPtr w, int msg, int wp = 0, IntPtr lp = default(IntPtr))
    {
        IntPtr result;
        Check(Owned(w), "Lost ownership of a test window");
        Check(SendMessageTimeout(w, msg, (IntPtr)wp, lp, 2, Timeout, out result) != IntPtr.Zero,
              "Unresponsive dialog command " + msg);
        return result.ToInt32();
    }

    string Text(int id, string value = null)
    {
        IntPtr result;
        var text = new StringBuilder(value ?? "", 128);
        bool read = value == null;
        Check(SendMessageTimeout(Control(id), read ? 13 : 12, (IntPtr)(read ? text.Capacity : 0),
                                 text, 2, Timeout, out result) != IntPtr.Zero && (read || result != IntPtr.Zero),
              "Failed to access test field");
        return text.ToString();
    }

    void Press(int id) { Send(Control(id), Click); }

    void SelectRow(int row)
    {
        var list = Control(List);
        Check(Send(list, 0x186, row) == row, "Cannot select settings row"); // LB_SETCURSEL
        Send(dialog, Command, List | (1 << 16), list); // LBN_SELCHANGE
    }

    void Select(int row, string expected)
    {
        SelectRow(row);
        Check(Text(Field) == expected, "Wrong binding in row " + row + ", expected " + expected);
    }

    void ToolAt(int row, string title, string current, string original)
    {
        var list = Control(List);
        int length = Send(list, 0x18a, row); // LB_GETTEXTLEN
        Check(length > 0 && length < 128, "Unexpected toolbar row length");
        var text = new StringBuilder(length + 1);
        IntPtr result;
        // LB_GETTEXT is marshalled by user32. Only read our isolated list.
        string expected = (row + 1) + "\t" + title + "\t" + current + "\t" + original;
        Check(SendMessageTimeout(list, 0x189, (IntPtr)row, text, 2, Timeout, out result) != IntPtr.Zero &&
              result.ToInt32() > 0 && text.ToString() == expected,
              "Expected " + title + " at toolbar row " + (row + 1));
    }

    void MoveText(int command, int row)
    {
        Press(command);
        Check(Send(Control(List), 0x188) == row, "Toolbar selection lost after move"); // LB_GETCURSEL
        ToolAt(row, "文字标注", "F17", "T");
    }

    void ExerciseToolbarKeys()
    {
        // Both tabs must edit the same action even when the row numbers differ.
        Select(LastRow, "P");
        foreach (int id in new[] { Field, Apply, Record, Clear, Restore })
            Check(IsWindowVisible(Control(id)), "Missing toolbar shortcut control " + id);
        string idle = Text(Record);
        Send(dialog, Command, List | (2 << 16), Control(List)); // LBN_DBLCLK
        Check(Text(Record) != idle, "Double-click did not start toolbar shortcut recording");
        Send(Control(Record), KeyDown, 27);
        Set("F18");
        Saved("pin=f18");
        ToolAt(LastRow, "贴到桌面", "F18", "P");
        Press(Editor);
        Select(0, "F18");
        Press(Restore);
        Select(0, "P");
        Press(Toolbar);
        ToolAt(LastRow, "贴到桌面", "P", "P");
        Check(File.ReadAllText(order).Trim() == TextFirst, "Shortcut edits rearranged the toolbar");
        // Moving Text to the front pushed the fixed Cancel action down one row.
        Select(1, "Esc");
        foreach (int id in new[] { Field, Apply, Record, Clear, Restore })
            Check(!IsWindowVisible(Control(id)) || !IsWindowEnabled(Control(id)),
                  "Fixed Escape action has an editable control " + id);
        Press(Last);
        ToolAt(LastRow, "取消", "Esc", "固定");
        Check(!IsWindowEnabled(Control(Down)) && !IsWindowEnabled(Control(Last)),
              "Unexpected move controls for last item");
        Press(First);
        ToolAt(0, "取消", "Esc", "固定");
        Check(!IsWindowEnabled(Control(Up)) && !IsWindowEnabled(Control(First)),
              "Unexpected move controls for first item");
        Press(Down);
        Check(File.ReadAllText(order).Trim() == TextFirst, "Cancel did not return to its saved position");
    }

    void ExerciseToolbar(bool restart)
    {
        var shortcuts = File.ReadAllText(config);
        Press(Toolbar);
        Check(IsWindowVisible(Control(List)) && Send(Control(List), 0x18b) == 17,
              "Missing toolbar actions");
        foreach (int id in new[] { Up, Down, First, Last, DefaultOrder })
            Check(IsWindowVisible(Control(id)), "Missing toolbar action " + id);
        if (!restart)
        {
            ToolAt(LastRow, "贴到桌面", "P", "P");
            ToolAt(TextRow, "文字标注", "F17", "T");
            // An external move changes the selected row's command before Down.
            Select(TextRow, "F17");
            File.WriteAllText(order, TextFirst);
            Press(Down);
            Check(File.ReadAllText(order) == TextFirst, "A stale row overwrote a newer order");
            ToolAt(0, "文字标注", "F17", "T");
            Press(DefaultOrder);
            Select(TextRow, "F17");
            MoveText(Up, TextRow - 1);
            MoveText(Down, TextRow);
            MoveText(Last, LastRow);
            MoveText(First, 0);
        }
        ToolAt(0, "文字标注", "F17", "T");
        ToolAt(LastRow, "贴到桌面", "P", "P");
        Check(File.ReadAllText(order).Trim() == TextFirst, "Custom toolbar order did not persist");
        if (restart)
        {
            Press(DefaultOrder);
            ToolAt(LastRow, "贴到桌面", "P", "P");
            ToolAt(TextRow, "文字标注", "F17", "T");
            Check(File.ReadAllText(order).Trim() == DefaultTools, "Default toolbar order was not saved");
        }
        Check(File.ReadAllText(config) == shortcuts, "Sorting changed shortcut preferences");
        if (!restart) ExerciseToolbarKeys();
        Press(Editor);
        Check(!IsWindowVisible(Control(Up)) && !IsWindowVisible(Control(DefaultOrder)),
              "Toolbar controls leaked onto the shortcut page");
        Select(4, "F19");
        Press(Global);
        Select(GlobalScrollRow, "Ctrl+Alt+Shift+F16");
        Check(!Free(F13) && !Free(F16), "Sorting released a global shortcut");
    }

    void Set(string chord) { Text(Field, chord); Press(Apply); }

    void Saved(string line)
    {
        Check(Array.IndexOf(File.ReadAllLines(config), line) >= 0, "Missing test preference " + line);
    }

    void OpenSettings()
    {
        Check(Owned(tray) && PostMessage(tray, Command, (IntPtr)10, IntPtr.Zero), "Settings command failed");
        dialog = WaitForWindow("#32770", "SnapRust · 设置");
        Check(IsWindowVisible(Control(Up)) && Send(Control(List), 0x18b) == 17,
              "Settings did not start on the toolbar page");
        Press(Global);
        Check(Send(Control(List), 0x18b) == 11, "Unexpected global action count"); // LB_GETCOUNT
    }

    void OpenAndCancel(int id, int key)
    {
        // WM_HOTKEY contains the registration ID plus the actual modifier and
        // virtual-key pair. Never inject system input or confirm a selection.
        AllowSetForegroundWindow(app.Id);
        Check(Owned(tray) && PostMessage(tray, 0x312, (IntPtr)id, (IntPtr)((key << 16) | 7)),
              "Cannot post tray hotkey");
        if (ui == null) ui = WaitForChild();
        var picker = WaitForWindow("SnapRust.RegionPicker", "SnapRust · 框选截图", ui);
        Check(Owned(picker, ui) && PostMessage(picker, KeyDown, (IntPtr)27, (IntPtr)1),
              "Cannot cancel the test picker");
        Check(SpinWait.SpinUntil(() => !Owned(picker, ui), Timeout) && !ui.HasExited,
              "Picker did not close normally on Esc");
    }

    void Exercise(bool restart)
    {
        tray = WaitForWindow("SnapRust.Tray", "SnapRust");
        OpenSettings();
        Select(0, "Ctrl+Alt+Shift+F13");
        Check(!Free(F13), "Startup did not register the legacy capture shortcut");
        Select(GlobalScrollRow, restart ? "Ctrl+Alt+Shift+F16" : ""); // Global scrolling capture
        if (!restart)
        {
            Check(Free(F14) && Free(F16), "A retired shortcut is still registered");
            Set("Shift+Alt+Ctrl+F14");
            Saved("global_scroll=ctrl-alt-shift-f14");
            Check(!Free(F14), "Global shortcut was saved but not registered");
            Set("Ctrl+Alt+Shift+F15"); // Reserved by the driver throughout the test.
            Saved("global_scroll=ctrl-alt-shift-f14");
            Select(GlobalScrollRow, "Ctrl+Alt+Shift+F14");
            Check(!Free(F14), "Failed replacement released the old shortcut");
            Set("Ctrl+Alt+Shift+F16");
            Saved("global_scroll=ctrl-alt-shift-f16");
            Check(Free(F14) && !Free(F16), "Replacement did not transfer the registration");
        }
        else
        {
            Check(!Free(F16), "Saved global shortcut did not register on restart");
            ExerciseToolbar(true);
            Press(Close);
            Check(SpinWait.SpinUntil(() => !Owned(dialog), Timeout), "Settings did not close");
            // On restart only these two bindings are enabled, in this order.
            OpenAndCancel(1, F13);
            OpenAndCancel(2, F16);
            OpenSettings();
            Select(GlobalScrollRow, "Ctrl+Alt+Shift+F16");
            Press(Clear);
            Select(GlobalScrollRow, ""); // The global default is empty, so the override goes away.
            Check(!Array.Exists(File.ReadAllLines(config), s => s.StartsWith("global_scroll=") &&
                s != "global_scroll="), "Cleared global shortcut remained on disk");
            Check(Free(F16), "Cleared shortcut remained registered");
        }

        Press(Editor);
        Check(Send(Control(List), 0x18b) == 17, "Missing editor actions");
        Select(4, restart ? "F19" : "L"); // Editor scrolling capture
        if (!restart)
        {
            Set("Ctrl+Alt+Shift+F16");
            Select(4, "L"); // Editor shortcuts cannot shadow global ones.
            string idle = Text(Record);
            Press(Record);
            Check(Text(Record) != idle, "Recorder did not start");
            Send(Control(Record), KeyDown, 27); // Cancel only the recorder.
            Check(Text(Record) == idle, "Esc did not cancel recording");
            Select(4, "L");
            // An already registered key goes to the tray even while recording.
            // It must report a conflict instead of opening the picker.
            Press(Record);
            Send(tray, 0x312, 1, (IntPtr)((F13 << 16) | 7));
            Check(Text(103).Contains("全局快捷键") && Text(Record) != idle,
                  "Registered key did not report a conflict during recording");
            Send(Control(Record), KeyDown, 27);
            Select(4, "L");
            Press(Record);
            Send(Control(Record), KeyDown, F19);
            Saved("scroll=f19");
            ExerciseToolbar(false);
        }
        else
        {
            Press(Record);
            Send(Control(Record), KeyDown, 46); // Delete explicitly unbinds.
            Saved("scroll=");
            Press(Restore);
            Select(4, "L");
        }
        Saved("annotate_text=f17"); // Preserve an unrelated legacy setting.
        if (restart)
        {
            Press(Global);
            Select(GlobalScrollRow, "");
            bool scrollFree = Free('L', 3);
            Press(Suggest);
            Select(GlobalScrollRow, scrollFree ? "Ctrl+Alt+L" : "");
            if (scrollFree) Saved("global_scroll=ctrl-alt-l");
            bool ocrFree = Free('O', 3);
            Press(Fill);
            Select(GlobalOcrRow, ocrFree ? "Ctrl+Alt+O" : "");
            if (ocrFree) Saved("global_ocr=ctrl-alt-o");
            Select(0, "Ctrl+Alt+Shift+F13");
            Saved("global_toggle=");
            Check(!Array.Exists(File.ReadAllLines(config), s => s.StartsWith("global_clipboard=") ||
                s.StartsWith("global_history=")), "Retired shortcut preferences survived the next save");
        }
        Press(Guide);
        Check(IsWindowVisible(Control(List)) && Send(Control(List), 0x18b) > 0 &&
              !IsWindowVisible(Control(Field)), "Quick reference is empty or editable");
        Press(Close);
        Check(Owned(tray) && PostMessage(tray, 0x10, IntPtr.Zero, IntPtr.Zero), "Tray shutdown failed");
        Check(app.WaitForExit(5000) && app.ExitCode == 0, "Tray did not exit normally");
        if (ui != null) Check(ui.WaitForExit(5000) && ui.ExitCode == 0, "UI did not exit normally");
        Check(Free(F13) && Free(F16), "A hotkey was not released after exit");
    }

    void Run(string exe, string folder)
    {
        var start = new ProcessStartInfo(exe) { UseShellExecute = false, CreateNoWindow = true };
        start.EnvironmentVariables["LOCALAPPDATA"] = folder;
        blocker.CreateHandle(new CreateParams { Parent = (IntPtr)(-3) }); // HWND_MESSAGE
        try
        {
            Check(Free(F13) && Free(F14) && Free(F16) && RegisterHotKey(blocker.Handle, F15, 7, F15),
                  "Test requires available Ctrl+Alt+Shift+F13 through F16");
            foreach (bool restart in new[] { false, true })
            {
                using (app = Process.Start(start))
                {
                    try { Exercise(restart); }
                    finally
                    {
                        if (ui != null)
                        {
                            if (!ui.HasExited) { ui.Kill(); ui.WaitForExit(5000); }
                            ui.Dispose();
                            ui = null;
                        }
                        if (!app.HasExited) { app.Kill(); app.WaitForExit(5000); }
                    }
                }
            }
        }
        finally
        {
            UnregisterHotKey(blocker.Handle, F15);
            blocker.DestroyHandle();
        }
    }

    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length != 1 || !File.Exists(args[0])) return 2;
        var folder = Path.Combine(Path.GetTempPath(), "SnapRust-shortcuts-" + Guid.NewGuid().ToString("N"));
        var local = Directory.CreateDirectory(Path.Combine(folder, "SnapRust"));
        var config = Path.Combine(local.FullName, "shortcuts.txt");
        var order = Path.Combine(local.FullName, "selection-toolbar.txt");
        try
        {
            File.WriteAllText(config, "capture=ctrl-alt-shift-f13\nglobal_clipboard=ctrl-alt-shift-f14\nglobal_history=ctrl-alt-shift-f16\nglobal_toggle=\nannotate_text=f17\n");
            new ShortcutsTest(config, order).Run(args[0], folder);
            Console.WriteLine("Toolbar ordering, restart and reset, shortcut tabs, recording, conflict, replacement, capture and scroll picker cancellation, clear, restore and recommendations passed.");
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 1; }
        finally
        {
            File.Delete(config);
            File.Delete(order);
            if (Directory.GetFileSystemEntries(local.FullName).Length == 0) local.Delete();
            if (Directory.GetFileSystemEntries(folder).Length == 0) Directory.Delete(folder);
        }
    }
}
